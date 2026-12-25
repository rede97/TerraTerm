// SPDX-License-Identifier: GPL-3.0-or-later
// TTerm's Demo/Anime TTY, running as the actual console client, not a UI overlay.
import { existsSync, readFileSync } from "node:fs";
import { stdin, stdout } from "node:process";
import frames from "./anime-data.json";

const osc = text => `\x1b]${text}\x07`;
const clear = osc("9;4;0");
const titles = [
  osc("0;Terra; 构建"),
  "\x1b]2;\uf120 Deploy\x1b\\",
  osc("2;\uf135 Deploy"),
  osc("2;"),
];
const home = "\x1b[2J\x1b[H";
const restore = `${clear}\x1b[0m\x1b[?25h\x1b[?1049l`;
const phases = [
  ["Idle", clear, "No progress"],
  ["Progress", osc("9;4;1;42"), "42%"],
  ["Error", osc("9;4;2;75"), "Red 75% + attention"],
  ["Busy", osc("9;4;3"), "Indeterminate progress"],
  ["Paused", osc("9;4;4;60"), "Yellow 60%"],
  ["Success", osc("133;D;0"), "Done / system accent 100% + attention"],
  ["Failure", osc("133;D;23"), "Failed / red 100% + attention"],
  ["Finished", osc("133;D"), "No exit code / clear + attention"],
];

// Keep the original 77 x 41 centering. Scale down on smaller grids instead of
// wrapping or scrolling the bottom row. Each frame is a single console write.
function anime(frame, cols, rows) {
  const scale = Math.min(1, cols / 77, rows / 41);
  const w = Math.floor(77 * scale), h = Math.floor(41 * scale);
  const left = Math.floor((cols - w) / 2) + 1, top = Math.floor((rows - h) / 2) + 1;
  let output = home;
  for (let y = 0; y < h; y++) {
    const line = frame[Math.floor(y * 41 / h)];
    output += `\x1b[${top + y};${left}H`;
    let x = 0, sample = 0;
    for (let i = 0; i < line.length && sample < w;) {
      if (line.startsWith("<c>", i)) { output += "\x1b[34m"; i += 3; }
      else if (line.startsWith("</c>", i)) { output += "\x1b[0m"; i += 4; }
      else {
        if (x++ === Math.floor(sample * 77 / w)) { output += line[i]; sample++; }
        i++;
      }
    }
    output += "\x1b[0m";
  }
  return output;
}

// Give the shell's attention flash (throttled to once per two seconds) time
// to settle. 100% progress is deliberately separate from command completion.
const sequence = ["anime", 3, 1, 4, 2, 0, 5, 6, 7, 0];
function render(phase, tick) {
  const { columns, rows } = stdout;
  if (phase === "anime") {
    return (tick === 0 ? clear : "") + anime(frames[tick % frames.length], columns, rows);
  }
  let [name, signal, expected] = phases[phase];
  const percent = phase === 1 ? Math.min(tick, 100) : phase === 2 ? 75 : phase === 4 ? 60 : 0;
  if (phase === 1) {
    signal = osc(`9;4;1;${percent}`);
    expected = `${percent}%`;
  }
  const ink = [90, 32, 31, 36, 33, 32, 31, 37][phase];
  const filled = Math.floor(percent / 5);
  const bar = percent ? `  [${"#".repeat(filled)}${"-".repeat(20 - filled)}]` : "";
  return signal + home + [
    "\x1b[1;36mTerraTerm  /  OpenConsole\x1b[0m",
    "", `  \x1b[1;${ink}m${phase}  ${name}${bar}  ${"|/-\\"[tick % 4]}\x1b[0m`,
    `  OSC ${signal.slice(2, -1)}   ${expected}`,
    "", "  0 Idle     1 Progress   2 Error     3 Busy     4 Pause",
    "  5 Success  6 Failure    7 Finished  A gostty",
    "", "  Space play/pause   N next   R restart   T title   Q exit",
    "  Switch windows to check taskbar attention.",
  ].join("\r\n");
}

async function play(lease) {
  let step = 0, tick = 0, title = 0, paused = false, quit = false;
  let phase = sequence[step], redraw = true;
  const select = (next, hold) => {
    phase = next;
    tick = next === 1 && hold ? 42 : 0;
    paused = hold;
    redraw = true;
  };
  stdin.setRawMode(true);
  stdin.on("data", data => {
    for (const key of data.toString().toLowerCase()) {
      if (key === "q" || key === "\x03") quit = true;
      else if (key === " ") paused = !paused;
      else if (key === "t") stdout.write(titles[title++ % titles.length]);
      else if (key === "r" || key === "a") { step = 0; select("anime", false); }
      else if (key === "n") { step = (step + 1) % sequence.length; select(sequence[step], false); }
      else if (/^[0-7]$/.test(key)) { step = sequence.indexOf(+key); select(+key, true); }
    }
  });
  stdout.on("resize", () => { redraw = true; });
  // A detached OpenConsole keeps the client alive even when the test window
  // is closed. The launcher removes its lease on exit.
  while (!quit && (!lease || existsSync(lease))) {
    if (redraw || !paused) stdout.write(render(phase, tick));
    redraw = false;
    if (!paused && ++tick >= (phase === "anime" ? frames.length : phase === 1 ? 115 : 52)) {
      step = (step + 1) % sequence.length;
      select(sequence[step], false);
    }
    await Bun.sleep(phase === "anime" ? 35 : 50);
  }
}

// The driver advances only after it observes the previous screen. Bound the
// lifetime even if the driver disappears while the host is detached.
async function controlled(path) {
  let previous, tick = 0;
  const end = Date.now() + 60_000;
  while (Date.now() < end) {
    const command = readFileSync(path, "utf8").trim();
    if (command === "q") return;
    if (command.startsWith("title-") && command !== previous) {
      stdout.write(titles[Number(command.slice(6))]);
      previous = command;
    } else if (command && (command !== previous || command === "anime")) {
      if (command !== previous) tick = command === "1" ? 42 : 0;
      if (command === "full") stdout.write(render(1, 100));
      else stdout.write(render(command === "anime" ? command : +command, tick));
      tick++;
      previous = command;
    }
    await Bun.sleep(command === "anime" ? 35 : 20);
  }
  throw new Error("Terminal check timed out");
}

if (!stdout.isTTY || !stdin.isTTY) throw new Error("Run inside a terminal");
const [mode, path] = process.argv.slice(2);
stdout.write("\x1b[?1049h\x1b[?25l");
try {
  if (mode === "--controlled") await controlled(path);
  else await play(path);
} finally {
  stdout.write(restore);
  if (mode !== "--controlled") { stdin.setRawMode(false); stdin.pause(); }
}
