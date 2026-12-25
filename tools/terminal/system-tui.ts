// SPDX-License-Identifier: MIT
// Adapted from ReConsole's system-tui.ts. Copyright (c) 2026 The ReConsole contributors.
import { existsSync } from "node:fs";
import os from "node:os";
import process from "node:process";

const argv = process.argv.slice(2);
const once = argv.includes("--once");
const leaseIndex = argv.indexOf("--lease");
const lease = leaseIndex < 0 ? undefined : argv[leaseIndex + 1];

function positiveInteger(value: unknown): number | undefined {
  const number = Number(value);
  return Number.isFinite(number) && number > 0 ? Math.floor(number) : undefined;
}

const columnOption = argv.indexOf("--cols");
const rowOption = argv.indexOf("--rows");
const forcedColumns =
  columnOption < 0 ? undefined : positiveInteger(argv[columnOption + 1]);
const forcedRows = rowOption < 0 ? undefined : positiveInteger(argv[rowOption + 1]);

function terminalSize(): { columns: number; rows: number } {
  const columns =
    forcedColumns ?? process.stdout.columns ?? positiveInteger(process.env.COLUMNS) ?? 80;
  const rows =
    forcedRows ?? process.stdout.rows ?? positiveInteger(process.env.LINES) ?? 24;
  return {
    columns: Math.max(1, Math.floor(columns)),
    rows: Math.max(1, Math.floor(rows)),
  };
}

const ESC = "\x1b";
const colors = {
  reset: `${ESC}[0m`,
  bold: `${ESC}[1m`,
  cyan: `${ESC}[36m`,
  green: `${ESC}[32m`,
};

const icons = {
  system: String.fromCodePoint(0xf108),
  os: String.fromCodePoint(process.platform === "win32" ? 0xf17a : process.platform === "darwin" ? 0xf179 : 0xf17c),
  cpu: String.fromCodePoint(0xf2db),
  gauge: String.fromCodePoint(0xf0a4),
  memory: String.fromCodePoint(0xf1c0),
  font: String.fromCodePoint(0xf031),
  bun: String.fromCodePoint(0xe7b5),
  rss: String.fromCodePoint(0xf0a0),
  clock: String.fromCodePoint(0xf017),
  terminal: String.fromCodePoint(0xf120),
  folder: String.fromCodePoint(0xf07b),
  animation: String.fromCodePoint(0xf04b),
  quit: String.fromCodePoint(0xf05c),
  rocket: String.fromCodePoint(0xf135),
};

// Exercise the terminal's configured font stack instead of overriding it.
const host = os.hostname();
const directory = process.cwd().replace(/[\x00-\x1f\x7f-\x9f]/g, "?");
const cpus = os.cpus();
const cpuName = cpus[0]?.model.trim() || "unknown";

function clip(value: string, width: number): string {
  if (width <= 0) return "";
  let result = "";
  let used = 0;
  for (const char of value) {
    const charWidth = Bun.stringWidth(char);
    if (used + charWidth > width) break;
    result += char;
    used += charWidth;
  }
  return result;
}

function fit(value: string, width: number): string {
  const clipped = clip(value, width);
  return clipped + " ".repeat(Math.max(0, width - Bun.stringWidth(clipped)));
}

function panel(title: string, content: string[], width: number, height: number): string[] {
  if (width < 4 || height < 2) {
    return Array.from({ length: Math.max(0, height) }, (_, index) =>
      fit(content[index] ?? title, width),
    );
  }

  const inner = width - 2;
  const label = clip(` ${title} `, inner);
  const lines = [`┌${label}${"─".repeat(inner - Bun.stringWidth(label))}┐`];
  const contentHeight = height - 2;

  for (let index = 0; index < contentHeight; index++) {
    lines.push(`│${fit(content[index] ?? "", inner)}│`);
  }
  lines.push(`└${"─".repeat(inner)}┘`);
  return lines;
}

function clamp(value: number, low: number, high: number): number {
  return Math.min(high, Math.max(low, value));
}

function bar(ratio: number, width: number): string {
  const safeWidth = Math.max(1, width);
  const filled = Math.round(clamp(ratio, 0, 1) * safeWidth);
  return `[${"#".repeat(filled)}${" ".repeat(safeWidth - filled)}]`;
}

function formatBytes(bytes: number): string {
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toFixed(unit > 1 ? 1 : 0)} ${units[unit]}`;
}

function formatUptime(seconds: number): string {
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const parts = [];
  if (days) parts.push(`${days}d`);
  parts.push(`${hours}h`, `${minutes}m`);
  return parts.join(" ");
}

type CpuSample = { idle: number; total: number };

function cpuSample(cpus: os.CpuInfo[]): CpuSample {
  return cpus.reduce<CpuSample>(
    (sample, cpu) => {
      const times = cpu.times;
      const total =
        times.user + times.nice + times.sys + times.idle + times.irq;
      sample.idle += times.idle;
      sample.total += total;
      return sample;
    },
    { idle: 0, total: 0 },
  );
}

let previousCpu = cpuSample(cpus);
let cpuUsage = 0;

function updateCpuUsage(): void {
  const current = cpuSample(os.cpus());
  const total = current.total - previousCpu.total;
  const idle = current.idle - previousCpu.idle;
  cpuUsage = total > 0 ? clamp(1 - idle / total, 0, 1) : 0;
  previousCpu = current;
}

function systemLines(width: number, columns: number, rows: number): string[] {
  const total = os.totalmem();
  const used = total - os.freemem();
  const barWidth = clamp(Math.floor(width * 0.3), 8, 28);
  const rss = process.memoryUsage().rss;

  return [
    `${icons.system}  Host       ${host}`,
    `${icons.os}  OS         ${os.type()} ${os.release()} ${process.arch}`,
    `${icons.cpu}  CPU        ${cpuName} × ${cpus.length}`,
    `${icons.gauge}  CPU load   ${bar(cpuUsage, barWidth)} ${(cpuUsage * 100).toFixed(1).padStart(5)}%`,
    `${icons.memory}  Memory     ${bar(total > 0 ? used / total : 0, barWidth)} ${formatBytes(used)} / ${formatBytes(total)}`,
    `${icons.font}  Text       Aa 09  中文  日本語  한글  e\u0301  │─┼─│`,
    `${icons.bun}  Bun        ${Bun.version}   PID ${process.pid}`,
    `${icons.rss}  Bun RSS    ${formatBytes(rss)}`,
    `${icons.clock}  Uptime     ${formatUptime(os.uptime())}`,
    `${icons.terminal}  Terminal   ${columns} × ${rows}`,
    `${icons.folder}  Directory  ${directory}`,
  ];
}

function animationLines(
  width: number,
  contentHeight: number,
  seconds: number,
  frame: number,
): string[] {
  if (contentHeight <= 0) return [];

  const inner = Math.max(1, width - 2);
  const spinner = "|/-\\"[frame % 4];
  const prefix = contentHeight === 1 ? "" : `frame ${String(frame).padStart(6)}  ${spinner}  `;
  const travel = Math.max(1, inner - 2 - prefix.length);
  const phase = (seconds * 0.45) % 2;
  const position = Math.round((phase <= 1 ? phase : 2 - phase) * (travel - 1));
  const track = `[${" ".repeat(position)}${icons.rocket}${" ".repeat(Math.max(0, travel - position - 1))}]`;

  if (contentHeight === 1) return [track];

  const lines = [`${prefix}${track}`];
  const fieldRows = contentHeight - 3;
  if (fieldRows > 0) {
    const wave = new Uint32Array(inner);
    for (let x = 0; x < inner; x++) {
      wave[x] = Math.round((Math.sin(x * 0.16 + seconds * 3.2) + 1) / 2 * (fieldRows - 1));
    }
    for (let y = 0; y < fieldRows; y++) {
      let line = "";
      for (const position of wave) line += position === y ? "*" : " ";
      lines.push(line);
    }
  }

  lines.push("");
  lines.push(`${icons.quit}  q / Ctrl+C: quit`);
  return lines.slice(0, contentHeight);
}

function buildFrame(columns: number, rows: number, frame: number, now: number): string[] {
  const seconds = now / 1000;
  const clock = new Date().toLocaleTimeString();
  const header = `${colors.bold}${colors.cyan}${fit(`${icons.system}  SYSTEM MONITOR  ${clock} `, columns)}${colors.reset}`;
  const available = rows - 1;

  if (available >= 14) {
    const systemHeight = clamp(Math.floor(available * 0.55), 8, 14);
    const animationHeight = available - systemHeight;
    return [
      header,
      ...panel(`${icons.system} System`, systemLines(columns - 4, columns, rows), columns, systemHeight),
      ...panel(
        `${icons.animation} Animation`,
        animationLines(columns, animationHeight - 2, seconds, frame),
        columns,
        animationHeight,
      ),
    ];
  }

  const compact = [
    `${icons.system}  System     ${host}  ${os.type()} ${os.release()}`,
    `${icons.cpu}  CPU        ${bar(cpuUsage, clamp(columns - 28, 4, 24))} ${(cpuUsage * 100).toFixed(1)}%`,
    `${icons.memory}  Memory     ${formatBytes(os.totalmem() - os.freemem())} / ${formatBytes(os.totalmem())}`,
    `${icons.bun}  Bun        ${Bun.version}  PID ${process.pid}  ${columns}×${rows}`,
  ];
  const animationHeight = Math.max(0, available - compact.length);
  const compactLines = [
    ...compact.map((line) => `${colors.green}${fit(line, columns)}${colors.reset}`),
    ...panel(
      `${icons.animation} Animation`,
      animationLines(columns, animationHeight - 2, seconds, frame),
      columns,
      animationHeight,
    ),
  ];
  return [header, ...compactLines].slice(0, rows);
}

function render(frame: number, now: number): void {
  const { columns, rows } = terminalSize();
  const lines = buildFrame(columns, rows, frame, now);
  // Each line fills the width. Avoid bottom-right autowrap and don't erase
  // the right-hand border with EL when the last column is occupied.
  process.stdout.write(lines.map((line, y) => `${ESC}[${y + 1};1H${line}`).join(""));
}

let stopped = false;

function cleanup(): void {
  if (stopped) return;
  stopped = true;
  if (process.stdin.isTTY && typeof process.stdin.setRawMode === "function") {
    process.stdin.setRawMode(false);
  }
  if (!once && process.stdout.isTTY) {
    process.stdout.write(`${ESC}[0m${ESC}[?7h${ESC}[?25h${ESC}[?1049l`);
  }
}

function stop(): void {
  cleanup();
  process.exit(0);
}

async function main(): Promise<void> {
  if (once) {
    await Bun.sleep(100);
    updateCpuUsage();
    const { columns, rows } = terminalSize();
    process.stdout.write(`${buildFrame(columns, rows, 0, performance.now()).join("\n")}\n`);
    return;
  }

  if (!process.stdout.isTTY) throw new Error("Use --once for redirected output");
  process.stdout.write(`${ESC}[?1049h${ESC}[?25l${ESC}[?7l${ESC}[2J${ESC}[H`);

  if (process.stdin.isTTY && typeof process.stdin.setRawMode === "function") {
    process.stdin.setRawMode(true);
    process.stdin.resume();
    process.stdin.on("data", (data) => {
      const input = data.toString("utf8").toLowerCase();
      if (input.includes("q") || input.includes("\u0003")) stop();
    });
  }

  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
  process.on("exit", cleanup);

  let frame = 0;
  let lastCpuUpdate = performance.now();
  while (!stopped) {
    if (lease && !existsSync(lease)) stop();
    const now = performance.now();
    if (now - lastCpuUpdate >= 500) {
      updateCpuUsage();
      lastCpuUpdate = now;
    }
    render(frame++, now);
    await Bun.sleep(33);
  }
}

await main().catch((error) => {
  cleanup();
  console.error(error);
  process.exitCode = 1;
});
