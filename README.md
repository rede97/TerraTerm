<div align="center">
  <h1><img src="assets/banner.png" alt="TerraTerm — One Terminal. Every Environment." width="100%"></h1>

  **English** · [简体中文](README_CN.md)

  **A native Windows terminal that keeps your sessions running after you close the window.**

  [Quick start](#quick-start) · [Sessions and tabs](#sessions-and-tabs) · [Terminal fonts](#terminal-fonts) · [Keyboard shortcuts](#keyboard-shortcuts) · [Command line](#command-line) · [Build and package](#build-and-package)
</div>

TerraTerm brings local shells, SSH connections, and serial consoles into one workspace. Run a build in one tab, watch the logs in another, and reconnect to the same processes when you return. The interface uses Rust and [CPUI](https://github.com/DEEIX-AI/cpui). [ReConsole](https://github.com/rede97/ReConsole) hosts the terminal sessions independently of the window.

- **Local shells:** Discover installed shells such as PowerShell, WSL, and Git Bash. Import Windows Terminal profiles or pair a custom command with any working folder.
- **SSH and serial:** Choose Windows OpenSSH or built-in russh. Serial connections support Term and RAW text modes.
- **Appearance and input:** Switch between English and Simplified Chinese, choose Cursor Mono, VS Code Dark or Terra Light, preview your font fallback order, and adjust the position of the Chinese IME candidate window.

## Quick start

Download the [Windows x64 installer](https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe), verify its [SHA-256 checksum](https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe.sha256) and run it. Start TerraTerm from the Start menu. Both the per-user installer and the portable ZIP include matching `reconsole.exe`, `luncher.exe` and persistent `OpenConsole.exe`. No `conpty.dll` is required. Installing does not enable sharing or startup.

Finish running sessions, including detached ones, stop the bundled ReConsole manager and close TerraTerm before upgrading or uninstalling. Uninstalling leaves your settings and session data in place.

<details>
<summary>Build from source</summary>

Install Git, stable Rust with the MSVC toolchain, and Visual Studio's **Desktop development with C++** workload. Run the following commands in PowerShell:

```powershell
git clone https://github.com/rede97/TerraTerm.git
cd TerraTerm
cargo build --locked --bins
```

This development build needs the matching ReConsole checkout at `../console_test`. Building TerraTerm **does not build the host or service**. Follow ReConsole's build instructions and copy persistent `OpenConsole.exe`, `reconsole.exe`, `luncher.exe` and `LICENSE-Microsoft-Terminal` into `target\debug\` alongside `terraterm.exe`. Never substitute the system executable of the same name or replace Windows files.

Start TerraTerm:

```powershell
.\target\debug\terraterm.exe
```

</details>

TerraTerm opens Command Prompt on first launch. Click `+` to start another default terminal, or use the arrow to choose **Local Shell**, **Local OpenSSH** or **Local Serial**. ReConsole hosts all three on this PC. The remote machine only needs an SSH server. Each SSH alias shows `user@address:port` from the local configuration; OpenSSH still resolves the original alias when connecting. Press `Ctrl+,` to change the default terminal.

## SSH and serial

Choose **New SSH host** in the new tab menu or **Settings → SSH → TerraTerm · ssh.json** to enter an alias, address, user and port, plus optional identity and forwarding rules. You can also edit `%LOCALAPPDATA%\TerraTerm\ssh.json` and refresh. Copy an imported alias to make an editable profile. TerraTerm never writes `~/.ssh/config` or saves passwords. OpenSSH is the default. Hold **Shift** when selecting a host to use built-in russh instead. Verify its host key fingerprint on first connection. A hexagonal tab number identifies a temporary russh connection that cannot persist or detach. Use OpenSSH for advanced options such as ProxyJump.

In a russh tab, press `Ctrl+Shift+L`, click the arrows left of Find, or click the tab number. Use `Tab` to switch between local and remote forwarding. Enter `8080:127.0.0.1:80` (or `8080:80`) and press `Enter` to add a rule. With the input empty, select with ↑ / ↓ and press `Del` twice to remove a rule. `Esc` cancels. Changes last until disconnect.

Choose a default mode in **Settings → Serial**. Click a detected COM port in the new tab menu to connect. **Term** lets OpenConsole handle VT input, Enter and display for Linux, U-Boot and full-screen programs.

Choose **RAW** to select **Log** (normalize bare LF to CRLF), **AT** (edit and echo lines locally, send CRLF on Enter) or a custom profile. RAW processes text without interpreting VT sequences. It is not binary passthrough. Shared templates appear as RAW profiles and load their communication settings when selected.

In a serial tab, click the USB button left of Find or choose **Serial link settings** in the command palette to reconfigure the port live. Switching between Term and RAW keeps the baud rate, framing and flow control, and switching back restores your RAW input and newline settings. Temporary changes do not rewrite defaults, shared profiles or launch history. Reattachment restores the live screen; replay uses the original launch parameters, not recorded device traffic.

## Folders and profiles

ReConsole shares custom shell and serial profiles across clients using the same host, user and namespace. Existing custom shells migrate on first use; conflicting entries get numbered names rather than overwriting an existing template. Every launch creates a separate session. Discovery, defaults and SSH profiles stay local to TerraTerm.

Switch off individual entries in **Settings → Profiles** or **Settings → SSH** to hide them from this client's launcher and palette. Switch them back on to restore them. Templates, sessions and history are unaffected. When the default shell is hidden, `+` uses the first enabled shell or opens Profiles if none are enabled.

Choose **New profile…** in the new-tab menu or go to **Settings → Profiles**. Both use the same editor. Save a name and command, for example `omp` and `omp`. The folder is chosen at launch, not stored in the profile. You can also copy a discovered profile before editing it.

Click the folder icon to the right of a local shell, or select the shell in `Ctrl+T` and press `Tab` or `Ctrl+Enter`. Use the Explorer sidebar, address bar or search box to choose a working directory. Clicking the shell name or pressing `Enter` launches normally. To choose the directory first, use **Open folder…** (`Ctrl+Shift+O`) and select a profile.

Click the far-left sidebar button or press `Ctrl+Shift+B`. The sidebar floats over the terminal without resizing it. Pin it to reserve space, or click the sidebar button again to collapse it. **Local** lists running sessions and launch history for the same user and namespace. `Ctrl+Shift+R` still searches both lists; `Ctrl+Shift+H` searches history alone. Use `↑`/`↓` to select, `Enter` to open and `Esc` to dismiss.

Click **+** beside **Session** to open the launcher. On a remote host, choose one of its saved ReConsole profiles; `Tab` on a shell browses directories on that host. The trash button beside **History** clears only the selected host's history after confirmation, never its sessions. Both remote actions require unrestricted management access. Terminal windows have a minimum size of 720 × 480 logical pixels.

Each session shows its title and working directory, falling back to the launch directory when the terminal does not report one. Click its status icon for the matching profile, command, directory, host PID and uptime. Profile names reflect current templates, not a historical record. A session's × asks before ending the process for every client; remote termination requires management access. For built-in russh it disconnects instead. A history row's × removes only that entry.

Selecting a tab in another window of this app focuses that window. A session occupied by another client opens as a live, read-only text snapshot without input, resizing or scrollback replay. After the owner detaches, click the eye beside Search to request input. Access is exclusive and never forced. Closing a viewer or remote tab does not stop its host. Built-in russh connections are not shared.

On Windows, sharing requires the same user, logon, integrity level and trusted host path. If ReConsole is installed separately, set `TERRATERM_RECONSOLE_DIR` before starting TerraTerm to its trusted local installation directory (an absolute path containing the persistent `OpenConsole.exe`). This replaces the bundled host for both launch and verification. Finish sessions using the old path before switching.

### Remote ReConsole

On the computer you want to access, open **Settings → Service** for the current local instance. Turn on **Allow SSH** and start the service, or restart it to apply a change. Restarting disconnects clients and invalidates the invitation but leaves hosted sessions running. Use **Device access** to review fingerprints, approve requests and revoke devices. None of these controls target the host selected in the remote sidebar.

Choose **Start at sign-in** to start the manager when you log on to Windows, or **Start on SSH request** to let a paired device wake it. These modes are mutually exclusive. Neither enables Windows OpenSSH itself. Turn off on-demand startup first to keep the service stopped. Before moving a portable copy, turn off both modes and use its `luncher.exe --service NAME uninstall` to release its registration.

Use the key beside the sidebar pin to pair quickly. Generate a **Pairing key** to copy, show the same key as a **QR code** for a compatible scanner, or explicitly generate an **8-digit code** instead. Only one invitation is valid at a time. Share it privately and compare the device fingerprints before approving. **Approval must finish within 10 minutes of generation.** Each invitation can be used once. Approved devices can manage all current and future sessions, including running programs as you. Revoking a device does not stop its sessions.

Configure system OpenSSH separately. Opt into the installer's user PATH task or add the trusted portable directory to the SSH account's PATH. Verify the selected installation using `ssh HOST where.exe reconsole.exe`. New pairings use the client name in **Settings → General → Device pairing**. Leave it empty for `desktop-<computer>-terraterm`. Renaming the client does not change previous registrations or expand their permissions.

**Remote → Add remote host** accepts enabled entries from `~/.ssh/config` or `ssh.json`, not temporary destinations. Unlike a local OpenSSH tab, this connects to **ReConsole on the remote machine**. Use a current ReConsole version supporting observation and PID-checked attachment, with `reconsole` on the remote SSH PATH. Verify the SSH host key and set up non-interactive OpenSSH login first.

Choose a saved host and paste the pairing key (it includes the service name) or enter the numeric code and service name. The SSH destination always comes from the saved host, not the QR code. Alternatively, import an existing local `.rckey` for that service. On a CLI-only host, use `reconsole service start --allow-ssh`, then `reconsole pair` or `reconsole pair --digits`. After comparing fingerprints, run `reconsole devices approve NAME FINGERPRINT`. For a named instance put `--service NAME` before the subcommand.

Expand a host to see its sessions and history. Selecting a history entry starts a new session there. Shift-click a free session to view it without taking input. Collapsing a host stops its list subscription only. Unpinning a host does not delete the device key or revoke the device; manage permissions on the host.

### Local session and history shortcuts
Select a running session from this window or a detached session. Press `Del` to highlight it in red, then press `Del` again to terminate it. `Esc`, changing the selection or editing the search cancels confirmation. Sessions in use by another window cannot be ended here.

Open a history row to start a **new** instance with its original command and directory. Use `>` or `Tab` to choose another shell in that directory, and `Esc` to return. Click `×` or press `Del` to forget a launch, or `Ctrl+Shift+Delete` then `Enter` to clear history. `F5` refreshes the list. Removing history never stops a process. Old TerraTerm-generated registrations are reclaimed only after confirmed exit.

ReConsole merges launches with identical arguments and initial directory, or serial parameters and device. Renaming, editing or deleting a template does not affect previous launches. Press `Tab` on a serial entry to adjust it before reconnecting. Direct `-- PROGRAM` launches, unsaved previews and SSH do not update history. Windows Jump List shortcuts use `--recent ID`, not command lines.

## Sessions and tabs

Except for built-in russh, new terminals start as unmarked ReConsole sessions. Click the **tab number** to keep it running in the background. The square turns into a blue-gray planet with a white sun. Click again to unmark it. Neither action restarts the process or changes launch history.

Right-click a tab to view details, duplicate, move to a new window, detach or end its session. **Move to new window** keeps the live screen, connection and persistence state. **Duplicate tab** starts the original command in its initial folder. Serial copies prompt for another device. A duplicate russh tab authenticates separately without copying occupied forwarding listeners. Built-in SSH cannot detach or persist.

Try it in Command Prompt: run `set TERRA_DEMO=hello`, mark the tab, close the **window**, then reopen TerraTerm and run `echo %TERRA_DEMO%`. If it prints `hello`, you're back in the same process.

| Action | What happens to the process | Next launch |
| --- | --- | --- |
| Close a window with only persistent tabs | Keeps running in the background | By default, reconnects in tab order with the active tab restored. |
| Close a window with unmarked tabs | **End unmarked** stops only those tabs. **Detach all** makes all tabs persistent. | Reconnects to the tabs kept running by default. |
| Click the unlink icon, press `Ctrl+]` or choose **Detach** | Makes the session persistent and removes its tab | Reconnect manually from Sessions. |
| Hold `Alt` and click the red `×` instead of unlink, or choose **Abort** | Terminates | The tab stays closed. |

To turn off automatic reconnection, go to **Settings → General → Reconnect tabs on startup**. TerraTerm only reconnects to a matching, running session that no other window is using. It never reruns an exited command. Processes do not survive a system reboot.

Enable **Settings → General → Inline tab confirmation** to replace the tab’s close dialog with two buttons: **Detach** on the left and **Abort** in red at the original ×. Press `Esc` or click elsewhere to cancel. In either mode, `Alt`-click × to abort immediately or `Ctrl`-click × to detach. Change or unbind these modifiers in **Settings → Shortcuts**.

**Arrange your tabs:** Drag tabs horizontally to reorder them. `Ctrl`-click individual tabs or `Shift`-click a range to move several at once. Drag outside the window to tear them off, or drop them on another tab strip in the same application to merge. `Ctrl+Shift+N` creates a window in the same app. Press `Esc` to cancel. Dragging between independent processes is not supported.

## Terminal fonts

In **Settings → Appearance**, choose **Terra Light** for a warm white interface. Enable **Show terminal source** to see the active connection type and host or serial port in the draggable part of the tab bar. Remote ReConsole tabs have a teal circle around the number; built-in russh tabs use a hexagon in the same color.

**Color scheme** includes Terra Light and all 13 TTerm palettes. Choose **Follow skin** to match the interface, or select a terminal palette independently. Duplicate a palette or create one from the current colors. Edit the foreground, background, cursor, cursor text, selection and 16 ANSI colors, then save to apply it to open tabs.

In **Settings → Appearance**, **Interface font size** changes tabs, menus and settings without resizing terminal cells. Reset it to follow the system. **Terminal font size** changes the terminal grid and its preview independently.

Under **Terminal layout**, set padding on all four sides from 0 to 10 px (default 2). **Bottom** keeps the last row near the bottom edge and puts any space too small for a row at the top. **Top** does the reverse. Switching alignment does not change the row count.

If the next row is short by at most 10% of its height, TerraTerm uses the opposite edge’s padding to fit it. For example, 20.9 rows become 21 only if the padding can cover the difference. **Top** borrows from the bottom, **Bottom** from the top. Columns are unaffected.

Set **Terminal alignment** to **Bottom** and enable **Fill top gap** to show the bottom of the previous line above the grid. A window that fits 20½ rows still reports 20 rows. Without history or on the alternate screen (e.g. Vim or btop), the gap stays empty and the grid remains bottom-aligned.

Open **Settings → Appearance → Font family**. Click a font to add or remove it, then drag the selected fonts into priority order. The first font sets the grid. TerraTerm tries the others for missing glyphs, then uses CPUI's platform fallbacks. The preview uses the terminal renderer. **Apply** updates open tabs without restarting their processes.

[JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) is bundled under the [SIL Open Font License](assets/fonts/OFL.txt). For scripts it doesn't cover, you can add a locally installed font to the list.

The last line in the preview tests Nerd Font icons. If you see missing glyphs, install a [Nerd Font](https://www.nerdfonts.com/font-downloads), restart TerraTerm, search for `Nerd`, and add it to your font list.

## Keyboard shortcuts

Open **Settings → Shortcuts** to search commands and change a binding. Click its key, press a new combination, then press `Enter` to save or `Esc` to cancel. Use `Backspace` or `Delete` to clear a binding. Changes take effect immediately.

In the terminal, **right-click** copies and clears the selection, or pastes the system clipboard if nothing is selected. `Shift + right-click` opens the context menu. **Middle-click is off by default.** Search for “click” in **Settings → Shortcuts** to configure each button alone or with `Shift`, `Ctrl` or `Alt`. **Paste last selection (Linux)** shares the last selected text across tabs in this window without changing the clipboard. When an application like Vim or tmux requests mouse events, plain clicks go to the application; hold `Shift` for local actions.

| Default shortcut | Action |
| --- | --- |
| `Ctrl+Shift+P` | Open the command palette |
| `Ctrl+T` | Choose a terminal type |
| `Ctrl+Shift+O` | Open a folder with a profile |
| `Ctrl+P` / `Ctrl+Tab` | Find a tab by name or number / return to the previous tab |
| `Ctrl+Shift+B` | Toggle sidebar |
| `Ctrl+Shift+R` | Running sessions and launch history |
| `Ctrl+Shift+H` | Recent launches |
| `Ctrl+Shift+F` | Find text in the terminal |
| `Ctrl+Shift+L` | Port forwarding for the current russh connection |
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

For a local release build, put the same runtime files in `target\release\`. In Git Bash run `bash tools/package.sh PATH/reconsole-tty-windows-x64.zip SHA256 --installer` with a trusted host archive and its SHA-256 digest. The script builds the matching manager and verifies a pinned portable Inno Setup compiler. Both the installer and portable ZIP go to `target/dist/`. Omit `--installer` for the ZIP only. CI releases using path dependencies require a full `reconsole_rev` commit SHA. Set `core_rev` to the corresponding title-capable Core SDK commit.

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
