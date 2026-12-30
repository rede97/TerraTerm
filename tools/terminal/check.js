// SPDX-License-Identifier: GPL-3.0-or-later
// Opt-in terminal checks. Inspect only the process launched here.
import { strict as assert } from "node:assert";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({ options: {
  visual: { type: "boolean" }, debug: { type: "boolean" }, exe: { type: "string" },
  system: { type: "boolean" }, portable: { type: "boolean" },
} });
const interactive = values.visual || values.system;
const system = join(import.meta.dir, "system-tui.ts");
if (values.portable || !interactive) {
  for (const [cols, rows] of [[1, 1], [37, 12], [80, 24], [120, 42]]) {
    const result = Bun.spawnSync([process.execPath, system, "--once", "--cols", String(cols), "--rows", String(rows)]);
    assert.equal(result.exitCode, 0, result.stderr.toString());
    const lines = Bun.stripANSI(result.stdout.toString()).replace(/\r?\n$/, "").split(/\r?\n/);
    assert.equal(lines.length, rows);
    for (const [i, line] of lines.entries()) {
      assert.equal(Bun.stringWidth(line), cols, `System TUI ${cols}x${rows}, row ${i + 1}`);
    }
    if (rows >= 15) {
      assert.match(lines[1], /^┌.*System.*┐$/);
      assert.match(lines.at(-1), /^└─+┘$/);
      assert.ok(lines.some(line => line.includes("中文")));
      assert.ok(lines.some(line => line.includes("Animation")));
    }
    console.log(`PASS System TUI ${cols}x${rows}`);
  }
  if (values.portable || process.platform !== "win32") process.exit(0);
}
const script = values.system ? system : join(import.meta.dir, "demo.js");
if (process.platform !== "win32") {
  const child = Bun.spawn([process.execPath, script], { stdin: "inherit", stdout: "inherit", stderr: "inherit" });
  process.exit(await child.exited);
}

const { dlopen, ptr } = await import("bun:ffi");
const exe = values.exe ? resolve(values.exe) : resolve(import.meta.dir, "../../target",
  values.debug ? "debug" : "release", "terraterm.exe");
for (const file of [exe, join(dirname(exe), "OpenConsole.exe")]) {
  if (!existsSync(file)) throw new Error(`Missing ${file}. See README → Build and package.`);
}

const { symbols: win } = dlopen("user32.dll", {
  SetThreadDpiAwarenessContext: { args: ["i64"], returns: "i64" },
  GetTopWindow: { args: ["ptr"], returns: "ptr" },
  GetWindow: { args: ["ptr", "u32"], returns: "ptr" },
  IsWindowVisible: { args: ["ptr"], returns: "i32" },
  GetWindowThreadProcessId: { args: ["ptr", "ptr"], returns: "u32" },
  GetWindowTextW: { args: ["ptr", "ptr", "i32"], returns: "i32" },
  GetClientRect: { args: ["ptr", "ptr"], returns: "i32" },
  GetDpiForWindow: { args: ["ptr"], returns: "u32" },
  GetDC: { args: ["ptr"], returns: "ptr" },
  ReleaseDC: { args: ["ptr", "ptr"], returns: "i32" },
  PostMessageW: { args: ["ptr", "u32", "u64", "i64"], returns: "i32" },
});
const { symbols: gdi } = dlopen("gdi32.dll", {
  CreateCompatibleDC: { args: ["ptr"], returns: "ptr" },
  CreateCompatibleBitmap: { args: ["ptr", "i32", "i32"], returns: "ptr" },
  SelectObject: { args: ["ptr", "ptr"], returns: "ptr" },
  BitBlt: { args: ["ptr", "i32", "i32", "i32", "i32", "ptr", "i32", "i32", "u32"], returns: "i32" },
  GetPixel: { args: ["ptr", "i32", "i32"], returns: "u32" },
  DeleteDC: { args: ["ptr"], returns: "i32" },
  DeleteObject: { args: ["ptr"], returns: "i32" },
});

const caption = Buffer.alloc(2048);
function title(hwnd) {
  const length = win.GetWindowTextW(hwnd, ptr(caption), caption.length / 2);
  return caption.toString("utf16le", 0, length * 2);
}
function findWindow(pid) {
  const owner = new Uint32Array(1);
  for (let h = win.GetTopWindow(null); h; h = win.GetWindow(h, 2 /* GW_HWNDNEXT */)) {
    win.GetWindowThreadProcessId(h, ptr(owner));
    if (owner[0] === pid && win.IsWindowVisible(h) && title(h).includes("TerraTerm")) return h;
  }
}

// Sample an in-memory copy, not thousands of synchronous desktop reads. Keep
// the test window unobstructed; Explorer's taskbar is intentionally not scraped.
function capture(hwnd, height, inspect) {
  const rect = new Int32Array(4);
  if (!win.GetClientRect(hwnd, ptr(rect))) throw new Error("Lost test window");
  const scale = win.GetDpiForWindow(hwnd) / 96;
  const w = rect[2], h = Math.min(rect[3], Math.ceil(height * scale));
  const dc = win.GetDC(hwnd);
  const copy = gdi.CreateCompatibleDC(dc);
  const bitmap = gdi.CreateCompatibleBitmap(dc, w, h);
  const old = gdi.SelectObject(copy, bitmap);
  try {
    if (!gdi.BitBlt(copy, 0, 0, w, h, dc, 0, 0, 0xcc0020)) throw new Error("Cannot capture test window");
    return inspect((x, y) => gdi.GetPixel(copy, x, y), w, h, scale);
  } finally {
    gdi.SelectObject(copy, old);
    gdi.DeleteObject(bitmap);
    gdi.DeleteDC(copy);
    win.ReleaseDC(hwnd, dc);
  }
}

function bar(hwnd) {
  return capture(hwnd, 32, (pixel, w, h, scale) => {
    // Cursor theme, first tab. Measure the longest colored run, not glyphs.
    let best = { color: "clear", width: 0 };
    for (let y = Math.floor(26 * scale); y < h; y++) {
      let last, run = 0;
      for (let x = Math.floor(30 * scale); x < Math.min(w, 224 * scale); x++) {
        const p = pixel(x, y);
        const r = p & 255, g = p >> 8 & 255, b = p >> 16 & 255;
        const color = g > r + 60 && g > b + 40 ? "green" : r > g + 90 ? "red" :
          r > 180 && g > 110 && g > b + 50 ? "yellow" : null;
        run = last === color ? run + 1 : 1;
        last = color;
        if (color && run > 5 && run > best.width) best = { color, width: run };
      }
    }
    return best;
  });
}

function animation(hwnd) {
  return capture(hwnd, Infinity, (pixel, w, h, scale) => {
    const ink = [];
    for (let y = Math.floor(36 * scale); y < h; y += 4) {
      for (let x = Math.floor(w / 4); x < w * 3 / 4; x += 4) {
        const p = pixel(x, y);
        if ((p >> 16 & 255) > 100) ink.push(y * w + x);
      }
    }
    return ink;
  });
}

// The parent harness may already have redirected LOCALAPPDATA. Resolve
// font files before launching the application with isolated preferences.
const roots = [process.env.LOCALAPPDATA, join(homedir(), "AppData/Local")].filter(Boolean);
const fontFiles = ["JetBrainsMonoNerdFontMono-Regular.ttf", "SymbolsNerdFontMono-Regular.ttf"]
  .map(name => roots.map(root => join(root, "Microsoft/Windows/Fonts", name)).find(existsSync))
  .filter(Boolean);
const fonts = [...fontFiles, "JetBrainsMono NFM", "JetBrains Mono", "Symbols Nerd Font Mono"];
const root = mkdtempSync(join(tmpdir(), "terraterm-check-"));
const control = join(root, "phase");
const instance = `check-${process.pid}`;
const args = [exe, "--instance", instance, "--", process.execPath, script];
mkdirSync(join(root, "TerraTerm"));
writeFileSync(join(root, "TerraTerm/settings.json"), JSON.stringify({
  language: "en-us",
  ui_font_size: 13,
  size: values.system ? 14 : 10,
  fonts: fonts.join(", "),
}));
writeFileSync(control, "3");
args.push(values.system ? "--lease" : values.visual ? "--visual" : "--controlled", control);
const app = Bun.spawn(args, { env: { ...process.env, LOCALAPPDATA: root }, stdout: "ignore", stderr: "inherit" });
let hwnd;
async function until(label, read, timeout = 5000) {
  const deadline = performance.now() + timeout;
  do {
    if (app.exitCode !== null) throw new Error(`TerraTerm exited during ${label}`);
    const result = read();
    if (result) return result;
    await Bun.sleep(40);
  } while (performance.now() < deadline);
  throw new Error(`Timed out: ${label}. ${hwnd ? title(hwnd) + " " + JSON.stringify(bar(hwnd)) : "No window"}`);
}

function tabInk() {
  return capture(hwnd, 32, (pixel, w, h, scale) => {
    // Exclude the number badge, close control and animated progress stripe.
    let hash = 0;
    for (let y = Math.ceil(6 * scale); y < 25 * scale; y++) {
      for (let x = Math.ceil(60 * scale); x < Math.min(w, 175 * scale); x++) {
        hash = Math.imul(hash, 31) + pixel(x, y) | 0;
      }
    }
    return hash;
  });
}

async function checkTitles() {
  let ink = tabInk();
  const expected = ["Terra; 构建", "\uf120 Deploy", "\uf135 Deploy", "bun"];
  for (const [i, name] of expected.entries()) {
    writeFileSync(control, `title-${i}`);
    await until(`title ${name}`, () => title(hwnd).startsWith(`[42%]  ${name}  · `));
    // The two Deploy labels differ only by their private-use glyph.
    if (i === 2 && !fontFiles.length) {
      console.log("SKIP distinct icon pixels: no per-user Nerd Font fixture found");
    } else {
      await until(`tab rendering ${name}`, () => tabInk() !== ink);
      if (i === 2) console.log("PASS distinct Nerd Font icon pixels");
    }
    ink = tabInk();
    console.log(`PASS tab title: ${name} + progress`);
  }
}

async function check() {
  // Measure 100% in the same window so UI scaling and edge rounding cancel.
  let full;
  for (const [step, prefix, color, percent] of [
    ["full", "[100%]", "green", 100], [3, "[running]", "green", 30], [1, "[42%]", "green", 42],
    [4, "[paused 60%]", "yellow", 60], [2, "[error 75%]", "red", 75],
    [0, "bun", "clear", 0], [5, "[done]", "clear", 0],
    [6, "[failed]", "clear", 0], [7, "[finished]", "clear", 0], [0, "bun", "clear", 0],
  ]) {
    writeFileSync(control, String(step));
    const actual = await until(`${prefix} ${color} ${percent}%`, () => {
      if (!title(hwnd).startsWith(prefix)) return;
      const mark = bar(hwnd);
      if (mark.color !== color) return;
      full ??= mark.width;
      if (Math.abs(mark.width - full * percent / 100) <= 4) return mark;
    });
    console.log(`PASS ${prefix}  tab: ${actual.color} ${actual.width}px`);
    if (step === 1) await checkTitles();
  }
  writeFileSync(control, "anime");
  const first = await until("gostty content", () => {
    const frame = animation(hwnd);
    return frame.length > 300 && frame;
  });
  const before = new Set(first);
  await until("gostty advancing", () => {
    const frame = animation(hwnd);
    // Count changed locations, not just a blinking caret or a single glyph.
    let changed = 0;
    for (const p of frame) if (!before.has(p)) changed++;
    return frame.length > 300 && changed > 30;
  });
  console.log("PASS gostty: changing frames");
}

const dpi = win.SetThreadDpiAwarenessContext(-4n);
try {
  hwnd = await until("startup", () => findWindow(app.pid), 10000);
  if (interactive) {
    if (values.system) {
      console.log("System TUI: resize the window to check reflow. Q or Ctrl+C to quit.");
    } else {
      console.log("Use English input: Space pause/play · N next · R restart · A gostty · T title · 0–7 hold state · Q quit");
      console.log("Switch to another window to observe Explorer's progress and attention flashes.");
    }
    await until("console startup", () => title(hwnd).includes(` ·  ${instance} / `), 10000);
    while (app.exitCode === null && !title(hwnd).startsWith("TerraTerm · ReConsole /")) await Bun.sleep(200);
  } else {
    await check();
    console.log("For Explorer taskbar feedback, rerun with --visual.");
  }
} finally {
  if (interactive) rmSync(control, { force: true });
  else writeFileSync(control, "q");
  try {
    if (hwnd && app.exitCode === null) {
      await until("session exit", () => title(hwnd).startsWith("TerraTerm · ReConsole /"));
      win.PostMessageW(hwnd, 0x10 /* WM_CLOSE */, 0n, 0n);
    }
    const timeout = setTimeout(() => app.kill(), 3000);
    const status = await app.exited;
    clearTimeout(timeout);
    if (status !== 0) throw new Error(`TerraTerm exited with status ${status}`);
  } finally {
    win.SetThreadDpiAwarenessContext(dpi);
    if (app.exitCode !== null) rmSync(root, { recursive: true, force: true });
  }
}
