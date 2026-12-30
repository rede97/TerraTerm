// SPDX-License-Identifier: GPL-3.0-or-later
// bun tools/terminal/link/live.js <reconsole.exe> <terminal-link.exe>
import { strict as assert } from "node:assert";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const complete = "TTLINK-COMPLETE";

async function stream() {
  // Opening prose from the supplied AI sample. Fragment sizes and cadence are simulated.
  const answer = `在每个 Token 都强制 Flush 的情况下，Gzip 的压缩率反而最高，Zstd 的延迟最低，而 Brotli 没有表现出明显优势。\r\n` +
    `真正值得关注的是网络协议开销。\r\n\r\n` +
    `Keep the decoder alive across reads. Flush at the first deadline, not after the last byte.\r\n` +
    `\r\n    while let Some(chunk) = input.next().await {\r\n` +
    `        decoder.feed(&chunk?, |event| view.apply(event))?;\r\n` +
    `    }\r\n    decoder.finish()?;\r\n\r\n` +
    `最后用中文、ANSI 颜色和长行测试分片。Compare the final screen and scrollback, not just the byte count.\r\n`;
  let i = 0;
  for (const fragment of answer.match(/\r\n|[A-Za-z]{1,4}|[^A-Za-z]/gu)) {
    process.stdout.write(fragment);
    await Bun.sleep([9, 15, 11, 23, 10][i++ % 5]);
  }
}

async function plan() {
  const tasks = [
    "Read the existing decoder and list output boundaries",
    "记录每次读取的时间戳和字节数",
    "Replay split UTF-8 and ANSI sequences",
    "Check cursor position after a partial repaint",
    "比较滚动历史和最终屏幕内容",
    "Exercise resize during synchronized output",
    "Measure wire bytes and input latency",
    "Summarize results and remaining risks",
  ];
  for (let frame = 0; frame <= 96; frame++) {
    const tick = Math.floor(frame * 5 / 6); // occasionally repaint the same state
    const done = Math.floor(tick / 10);
    const lines = [`\x1b[1;36mPLAN  /  Terminal replay     ${done}/${tasks.length} complete`, ""];
    for (const [i, task] of tasks.entries()) {
      const state = i < done ? "\x1b[32m[x]" : i === done ? "\x1b[33m[>]" : "\x1b[90m[ ]";
      lines.push(`  ${state} ${task}`);
    }
    lines.push("", `  \x1b[36m${"|/-\\"[tick % 4]}  检查进度  ${"#".repeat(tick / 4).padEnd(20, "-")}  ${tick}/80`);
    let output = "\x1b[?2026h";
    lines.forEach((line, i) => { output += `\x1b[${i + 1};1H\x1b[2K${line}\x1b[m`; });
    process.stdout.write(output + "\x1b[?2026l");
    await Bun.sleep(16);
  }
}

async function actor(kind) {
  const timer = setTimeout(() => process.exit(1), 15000);
  process.stdin.setRawMode(true);
  const key = byte => new Promise(resolve => {
    function receive(data) {
      if (!data.includes(byte)) return;
      process.stdin.off("data", receive);
      resolve();
    }
    process.stdin.on("data", receive);
  });
  const start = key(0x3f);
  writeFileSync("ready", "");
  await start;
  process.stdout.write("\x1b[2J\x1b[H");
  await (kind === "ai-stream" ? stream() : plan());
  const release = key(0x21);
  process.stdout.write(`\r\n${complete}\r\n`);
  await release;
  process.stdin.setRawMode(false);
  process.stdin.pause();
  clearTimeout(timer);
}

// Commands run inside the attached shell. Expansion keeps the end marker out of input echo.
const commands = [
  "ver", "md src tests build", "dir /b /on", "cd src",
  "for %i in (parser renderer transport) do md %i", "dir /b /on",
  "ren renderer display", "dir /b /on", "cd ..", "set /a 1024*32",
  "set result=COMPLETE", "if exist src\\display\\ echo TTLINK-%result%",
];

async function capture(kind, { rc, tool, ns, service, options }) {
  const cwd = join(options.cwd, kind);
  mkdirSync(cwd);
  const shell = kind === "shell";
  const program = shell ? [options.env.ComSpec, "/D", "/Q", "/E:ON"]
    : [process.execPath, import.meta.path, "--actor", kind];
  let seat, bridge, bench, finished = false;
  try {
    seat = service("run", "-d", "--no-recent", "-w", cwd, "--", ...program);
    assert(seat.host.pid > 0);
    const deadline = performance.now() + 5000;
    while (!shell && !existsSync(join(cwd, "ready"))) {
      assert(performance.now() < deadline);
      await Bun.sleep(10);
    }
    bridge = Bun.spawn([rc, "bridge", ns], { ...options, timeout: 16000 });
    const send = async value => {
      const bytes = Buffer.isBuffer(value) ? value : Buffer.from(JSON.stringify(value));
      const header = Buffer.alloc(4);
      header.writeUInt32LE(bytes.length);
      bridge.stdin.write(header);
      bridge.stdin.write(bytes);
      await bridge.stdin.flush();
    };
    const input = text => send(Buffer.from("\0" + text));
    const reader = bridge.stdout.getReader();
    let pending = Buffer.alloc(0);
    async function reply(request) {
      await send(request);
      async function fill(n) {
        while (pending.length < n) {
          const { done, value } = await reader.read();
          assert(!done);
          pending = Buffer.concat([pending, value]);
        }
      }
      await fill(4);
      const end = 4 + pending.readUInt32LE();
      assert(end <= 65540);
      await fill(end);
      const frame = pending.subarray(0, end);
      pending = pending.subarray(end);
      return { frame, ok: JSON.parse(frame.subarray(4).toString()).ok };
    }
    const hello = await reply({ op: "hello", client: { app: "terraterm", platform: "windows", name: "test" },
      protocol: { major: 2, minor: 0 }, capabilities: ["scrollback"] });
    assert(hello.ok.protocol.major === 2 && hello.ok.capabilities.includes("scrollback"));
    const attach = await reply({ op: "attach_for", name: seat.name, pid: seat.host.pid, cols: 120, rows: 35, view: 1 });
    assert(attach.ok.scrollback.version === 1 && !("compression" in attach.ok));

    bench = Bun.spawn([tool, "--ssh", "--bridge-stdin"], { ...options, timeout: 30000 });
    const report = new Response(bench.stdout).text();
    bench.stdin.write(attach.frame);
    if (pending.length) bench.stdin.write(pending);
    await bench.stdin.flush();
    let total = pending.length, tail = Buffer.alloc(0);
    if (!shell) await input("?");
    const drive = shell ? (async () => {
      for (const command of commands) {
        await Bun.sleep(75);
        await input(command + "\r");
      }
    })() : null;
    const pump = async () => {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        total += value.length;
        bench.stdin.write(value);
        await bench.stdin.flush();
        if (finished) continue;
        tail = Buffer.concat([tail, value]);
        if (tail.includes(complete)) {
          assert(service("snapshot", seat.name).text.includes(complete));
          await input(shell ? "exit\r" : "!");
          finished = true;
        }
        tail = tail.subarray(1 - complete.length);
      }
      await bench.stdin.end();
    };
    await Promise.all([drive, pump()]);
    assert(finished && await bridge.exited === 0 && await bench.exited === 0);
    const rows = (await report).trim().split("\n").map(line => JSON.parse(line));
    assert(rows.length === 6);
    for (const [i, row] of rows.entries()) {
      assert(row.hold_us === (i < 3 ? 0 : 8000));
      assert(row.transport === ["plain", "ssh-zlib", "zstd-1"][i % 3]);
      assert(row.source_bytes === total && row.records.vt_bytes > 0 && row.records.commits >= (shell ? 2 : 10));
      assert.deepEqual(row.records, rows[0].records);
    }
    for (const row of rows) console.log(JSON.stringify({ ...row, workload: kind }));
  } finally {
    for (const child of [bridge, bench]) {
      if (child && child.exitCode === null) {
        child.kill();
        await child.exited;
      }
    }
    // Stopping the service alone would leave a detached host running.
    if (seat && (!finished || bridge.exitCode !== 0)) service("stop", seat.name);
  }
}

async function main(rc, tool) {
  const system = process.env.SystemRoot;
  assert(system);
  const ns = `link-${crypto.randomUUID().slice(0, 12)}`;
  const root = mkdtempSync(join(tmpdir(), "terminal-link-"));
  const env = { SystemRoot: system, WINDIR: system, ComSpec: join(system, "System32", "cmd.exe"),
    PATH: join(system, "System32"), PROMPT: "link$G", TEMP: root, TMP: root,
    USERPROFILE: root, LOCALAPPDATA: root, APPDATA: root };
  const options = { env, cwd: root, stdin: "pipe", stdout: "pipe", stderr: "ignore" };
  function service(...args) {
    const p = Bun.spawnSync([rc, "--service", ns, "--json", ...args], { env, cwd: root, stderr: "ignore", timeout: 6000 });
    assert(p.exitCode === 0);
    return p.stdout.length ? JSON.parse(p.stdout.toString()) : null;
  }
  try {
    service("service", "start");
    try {
      for (const kind of ["ai-stream", "todo-plan", "shell"]) {
        await capture(kind, { rc, tool, ns, service, options });
      }
    } finally {
      service("service", "stop");
    }
  } finally {
    rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}

if (process.argv[2] === "--actor") await actor(process.argv[3]);
else if (process.platform !== "win32" || process.argv.length !== 4) {
  throw new Error("Usage on Windows: bun tools/terminal/link/live.js <reconsole.exe> <terminal-link.exe>");
} else {
  try { await main(resolve(process.argv[2]), resolve(process.argv[3])); }
  catch (error) {
    // Errors from the host or a malformed frame may contain terminal data.
    const line = error.stack?.match(/live\.js:\d+:\d+/)?.[0] ?? "live.js";
    console.error(`Live terminal comparison failed at ${line}.`);
    process.exitCode = 1;
  }
}
