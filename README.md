<div align="center">
  <h1><img src="assets/banner.png" alt="TerraTerm — One Terminal. Every Environment." width="100%"></h1>

  **English** · [简体中文](README_CN.md)

  **A native Windows terminal that keeps your sessions running after you close the window.**

  [Quick start](#quick-start) · [Sessions and tabs](#sessions-and-tabs) · [Terminal fonts](#terminal-fonts) · [Keyboard shortcuts](#keyboard-shortcuts) · [Command line](#command-line) · [Build and package](#build-and-package)
</div>

TerraTerm brings local shells, SSH connections, and serial consoles into one workspace. Run a build in one tab, watch the logs in another, and reconnect to the same processes when you return. The interface uses Rust and [CPUI](https://github.com/DEEIX-AI/cpui). [ReConsole](https://github.com/rede97/ReConsole) hosts the terminal sessions independently of the window.

- **Local shells:** Discover installed shells such as PowerShell, WSL, and Git Bash. Import Windows Terminal profiles or pair a custom command with any working folder.
- **SSH and serial:** Use Windows OpenSSH to connect to a host from `~/.ssh/config` or enter an address directly. Serial connections support terminal, log, and AT command modes.
- **Appearance and input:** Switch between English and Simplified Chinese, choose Cursor Mono or VS Code Dark, preview your font fallback order, and adjust the position of the Chinese IME candidate window.

## Quick start

Download the [Windows x64 installer](https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe), verify its [SHA-256 checksum](https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe.sha256) and run it. Start TerraTerm from the Start menu. The per-user installer includes the serial helper and persistent `OpenConsole.exe`. No separate ReConsole installation or `conpty.dll` is required.

Finish running sessions, including detached ones, before upgrading or uninstalling. Uninstalling leaves your settings and session data in place.

<details>
<summary>Build from source</summary>

Install Git, stable Rust with the MSVC toolchain, and Visual Studio's **Desktop development with C++** workload. Run the following commands in PowerShell:

```powershell
git clone https://github.com/rede97/TerraTerm.git
cd TerraTerm
cargo build --locked --bins
```

Cargo fetches the pinned ReConsole SDK but **does not build the terminal host**. Copy `OpenConsole.exe` and `LICENSE-Microsoft-Terminal` from `%LOCALAPPDATA%\Programs\TerraTerm` into `target\debug\`, alongside `terraterm.exe` and `terraterm-serial.exe`. To build the persistent host yourself, follow the [Windows workflow](.github/workflows/windows.yml). Never substitute the system executable of the same name or replace Windows files.

Start TerraTerm:

```powershell
.\target\debug\terraterm.exe
```

</details>

TerraTerm opens Command Prompt on first launch. Click `+` to start another default terminal, or use the arrow next to it to choose a shell, SSH host, or serial port. Press `Ctrl+,` to change the default terminal.

## Folders and profiles

Choose **New profile…** in the new-tab menu or go to **Settings → Profiles**. Both use the same editor. Save a name and command, for example `omp` and `omp`. The folder is chosen at launch, not stored in the profile. You can also copy a discovered profile before editing it.

Click the folder icon to the right of a local shell, or select the shell in `Ctrl+T` and press `Ctrl+Enter`. Use the Explorer sidebar, address bar or search box to choose a working directory. Clicking the shell name launches normally. To choose the directory first, use **Open folder…** (`Ctrl+Shift+O`) and select a profile.

The far-left **ReConsole sessions** button lists running sessions above launch history. Switch to a tab or reconnect to a detached process in the first section. The **Recent launches** button beside the new-tab dropdown opens history alone. Use `Ctrl+Shift+P` for the command palette. In each palette, type to filter, use `↑`/`↓` to select, `Enter` to open and `Esc` to dismiss.

Select a running session from this window or a detached session. Press `Del` to highlight it in red, then press `Del` again to terminate it. `Esc`, changing the selection or editing the search cancels confirmation. Sessions in use by another window cannot be ended here.

Open a history row to start a **new** instance with its original command and directory. Use `>` or `Tab` to choose another shell in that directory, and `Esc` to return. Click `×` or press `Del` to forget a launch, or `Ctrl+Shift+Delete` then `Enter` to clear history. `F5` refreshes the list. Removing history never stops a process. Old TerraTerm-generated registrations are reclaimed only after confirmed exit.

ReConsole merges identical directory and argument combinations. Editing a profile does not change an earlier command. History is independent of persistence: direct `-- PROGRAM` launches, unsaved profile previews, SSH and serial connections do not update this list. Windows Jump List shortcuts use `--recent ID`, not command lines. Older TerraTerm history files are left untouched and are not imported automatically.

## Sessions and tabs

Every new terminal starts as an unmarked ReConsole session. Click the **tab number** to keep it running in the background. The square turns into a blue-gray planet with a white sun. Click again to unmark it. Neither action restarts the process or changes launch history.

Try it in Command Prompt: run `set TERRA_DEMO=hello`, mark the tab, close the **window**, then reopen TerraTerm and run `echo %TERRA_DEMO%`. If it prints `hello`, you're back in the same process.

| Action | What happens to the process | Next launch |
| --- | --- | --- |
| Close a window with only persistent tabs | Keeps running in the background | By default, reconnects in tab order with the active tab restored. |
| Close a window with unmarked tabs | **End unmarked** stops only those tabs. **Detach all** makes all tabs persistent. | Reconnects to the tabs kept running by default. |
| Click the unlink icon, press `Ctrl+]` or choose **Detach** | Makes the session persistent and removes its tab | Reconnect manually from Sessions. |
| Hold `Alt` and click the red `×` instead of unlink, or choose **Abort** | Terminates | The tab stays closed. |

To turn off automatic reconnection, go to **Settings → General → Reconnect tabs on startup**. TerraTerm only reconnects to a matching, running session that no other window is using. It never reruns an exited command. Processes do not survive a system reboot.

Enable **Settings → General → Inline tab confirmation** to replace the tab’s close dialog with two buttons: **Detach** on the left and **Abort** in red at the original ×. Press `Esc` or click elsewhere to cancel. In either mode, `Alt`-click × to abort immediately or `Ctrl`-click × to detach. Change or unbind these modifiers in **Settings → Shortcuts**.

**Arrange your tabs:** Drag tabs horizontally to reorder them. `Ctrl`-click individual tabs or `Shift`-click a range to move several at once. Press `Esc` to cancel a drag. Split panes are temporarily disabled. Existing sessions reopen as tabs in a single pane.

## Terminal fonts

**Settings → Appearance → Color scheme** includes all 13 TTerm palettes. Choose **Follow skin** to match the interface, or select a terminal palette independently. Duplicate a palette or create one from the current colors. Edit the foreground, background, cursor, cursor text, selection and 16 ANSI colors, then save to apply it to open tabs.

In **Settings → Appearance**, **Interface font size** changes tabs, menus and settings without resizing terminal cells. Reset it to follow the system. **Terminal font size** changes the terminal grid and its preview independently.

Under **Terminal layout**, set padding on all four sides from 0 to 10 px (default 2). **Bottom** keeps the last row near the bottom edge and puts any space too small for a row at the top. **Top** does the reverse. Switching alignment does not change the row count.

If the next row is short by at most 10% of its height, TerraTerm uses the opposite edge’s padding to fit it. For example, 20.9 rows become 21 only if the padding can cover the difference. **Top** borrows from the bottom, **Bottom** from the top. Columns are unaffected.

Set **Terminal alignment** to **Bottom** and enable **Fill top gap** to show the bottom of the previous line above the grid. A window that fits 20½ rows still reports 20 rows. Without history or on the alternate screen (e.g. Vim or btop), the gap stays empty and the grid remains bottom-aligned.

Open **Settings → Appearance → Font family**. Click a font to add or remove it, then drag the selected fonts into priority order. The first font sets the grid. TerraTerm tries the others for missing glyphs, then uses CPUI's platform fallbacks. The preview uses the terminal renderer. **Apply** updates open tabs without restarting their processes.

[JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) is bundled under the [SIL Open Font License](assets/fonts/OFL.txt). For scripts it doesn't cover, you can add a locally installed font to the list.

The last line in the preview tests Nerd Font icons. If you see missing glyphs, install a [Nerd Font](https://www.nerdfonts.com/font-downloads), restart TerraTerm, search for `Nerd`, and add it to your font list.

## Keyboard shortcuts

Open **Settings → Shortcuts** to search commands and change a binding. Click its key, press a new combination, then press `Enter` to save or `Esc` to cancel. Use `Backspace` or `Delete` to clear a binding. Changes take effect immediately.

| Default shortcut | Action |
| --- | --- |
| `Ctrl+Shift+P` | Open the command palette |
| `Ctrl+T` | Choose a terminal type |
| `Ctrl+Shift+O` | Open a folder with a profile |
| `Ctrl+P` / `Ctrl+Tab` | Find a tab by name or number / return to the previous tab |
| `Ctrl+Shift+R` | Running sessions and launch history |
| `Ctrl+Shift+H` | Recent launches |
| `Ctrl+Shift+F` | Find text in the terminal |
| `Ctrl+W` / `Ctrl+]` | Choose whether to end or detach / detach immediately |
| `Ctrl+,` | Open the settings window |
| `F11` / `Shift+F11` | Toggle full screen / Zen mode |

## Command line

Run these examples from the directory containing `terraterm.exe`:

```powershell
.\terraterm.exe                         # Restore the last workspace
.\terraterm.exe --new                   # Skip restore and open the default terminal
.\terraterm.exe --cwd C:\Windows        # Start in a specific directory
.\terraterm.exe --cwd "C:\work tree\reconsole" --profile omp
.\terraterm.exe --instance work         # Use a separate session namespace
.\terraterm.exe --attach build          # Attach to an existing session named build
.\terraterm.exe -- powershell.exe -NoLogo
.\terraterm.exe --ssh user@example.com
```

`-- PROGRAM ...` and `--ssh` tabs can be marked persistent just like local shells. ReConsole stores launch arguments. Keep passwords, tokens, and private key material out of command lines. Let OpenSSH handle SSH authentication.

TerraTerm stores settings and window layouts in `%LOCALAPPDATA%\TerraTerm\`. Update controls are not yet enabled.

## Build and package

```powershell
cargo check --locked --all-targets
cargo test --locked --lib --bin terraterm
cargo build --locked --release --bins
```

For a local release build, put the same runtime files in `target\release\`. To build the Windows installer in Git Bash, run `bash tools/package.sh PATH/reconsole-tty-windows-x64.zip SHA256 --installer` with a trusted standalone host archive and its SHA-256 digest. The script downloads and verifies a pinned, portable Inno Setup compiler. Omit `--installer` for a portable ZIP. Output goes to `target/dist/`.

### Optional terminal release checks

On a Windows desktop, install [Bun](https://bun.sh/) and build TerraTerm with the persistent host alongside it. No `bun install` is needed. These checks are opt-in; the portable package includes neither Bun nor the fixtures.

```powershell
bun tools/terminal/check.js
bun tools/terminal/check.js --visual
bun tools/terminal/check.js --system
cargo test --locked --lib terminal_taskbar_feedback -- --ignored
```

The Bun driver defaults to `target\release\terraterm.exe`. Pass `--debug` or `--exe "path\to\terraterm.exe"` to test another build. Keep the isolated test window visible and unobstructed. It runs the Bun demo via OpenConsole and checks window titles, tab progress colors and widths, clearing, and moving gostty frames. The Rust check verifies Explorer progress flags and attention decisions, not the shell's actual pixels.

In `--visual`, use `A` for gostty, `Space` to pause/resume, `N` to advance, `R` to restart and `Q` to exit. Keys `0`–`7` hold idle, progress, error, busy, paused, success, failure and finished respectively. Leave it playing and switch to another window to check taskbar flashes.

Press `T` to cycle through OSC 0 and OSC 2 titles: Chinese text, two Nerd Font icons with the same label, and reset. The automatic check also verifies the title while progress is active. Tab titles are temporary and never rename the saved profile or session.

Progress uses OSC 9;4. OSC 133 completion clears the tab's progress and updates the title. Success fills the taskbar with the system's normal progress color, failure fills it red, and completion without an exit code clears it. A full progress bar alone is not a completion alert.

`--system` opens the ReConsole system monitor. Resize it to check the borders, live metrics, wave animation, mixed-width text and Nerd Font glyphs. Press `Q` or `Ctrl+C` to exit. Only the test instance adds `JetBrainsMono NFM` and `Symbols Nerd Font Mono` as fallbacks. Without either font installed, icons may appear as boxes.

For Linux, macOS or Windows, `bun tools/terminal/check.js --portable` checks four grid sizes without a GUI or native host. Run `bun tools/terminal/system-tui.ts` or `bun tools/terminal/demo.js` directly in an existing terminal. For one frame, use `bun tools/terminal/system-tui.ts --once --cols 80 --rows 24`. These portable checks exercise the scripts, not a Linux or macOS build of TerraTerm.

### CPU rendering diagnostics

The default build has no performance instrumentation. For a diagnostic build, run `cargo build --locked --release --features perf-counters --bin terraterm`. While the terminal is active it writes samples about once a second to `%LOCALAPPDATA%\TerraTerm\perf-<pid>.log` and flushes on exit. Each file restarts after 3,600 samples. No keystrokes or terminal text are logged.

Compare `wheels` (input batches) with `reports` (VT wheel events), and `changed_rows` with `painted_rows` (including buffer repair). `frame`, `layout`, `paint`, `update` and `write` report average and peak time in microseconds. `wheel_to_output_proxy` measures from a wheel report to the next output from **any** tab, not SSH round-trip time or display latency. Rebuild without the feature for everyday use.

## Credits and license

TerraTerm carries forward [TTerm](https://github.com/rede97/tterm)'s interface design. Its terminal view builds on [ConView](https://github.com/rede97/conview), and its rendering and tab interactions draw on [WinC](https://github.com/DEEIX-AI/Winc).

TerraTerm is licensed under [GPL-3.0-or-later](LICENSE). See [NOTICE](NOTICE), the [TTerm license](LICENSE-TTerm), and [Apache-2.0](LICENSE-Apache-2.0) for third-party notices and terms. Include Microsoft's license when redistributing `OpenConsole.exe`.
