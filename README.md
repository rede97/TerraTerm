<div align="center">
  <h1><img src="assets/banner.png" alt="TerraTerm — One Terminal. Every Environment." width="100%"></h1>

  **English** · [简体中文](README_CN.md)

  **A native Windows terminal that keeps your sessions running after you close the window.**

  [Quick start](#quick-start) · [Sessions and split panes](#sessions-and-split-panes) · [Keyboard shortcuts](#keyboard-shortcuts) · [Command line](#command-line) · [Build and package](#build-and-package)
</div>

TerraTerm brings local shells, SSH connections, and serial consoles into one workspace. Run a build in one pane, watch the logs in another, and reconnect to the same processes when you return. The interface uses Rust and [CPUI](https://github.com/DEEIX-AI/cpui). [ReConsole](https://github.com/rede97/ReConsole) hosts the terminal sessions independently of the window.

- **Local shells:** Discover installed shells such as PowerShell, WSL, and Git Bash. Import Windows Terminal profiles or define your own commands and working directories.
- **SSH and serial:** Use Windows OpenSSH to connect to a host from `~/.ssh/config` or enter an address directly. Serial connections support terminal, log, and AT command modes.
- **Appearance and input:** Switch between English and Simplified Chinese, choose Cursor Mono or VS Code Dark, preview your font fallback order, and adjust the position of the Chinese IME candidate window.

## Quick start

The current version targets **Windows x64**. To build from source, install Git, stable Rust with the MSVC toolchain, and Visual Studio's **Desktop development with C++** workload. Run the following commands in PowerShell:

```powershell
git clone https://github.com/rede97/TerraTerm.git
cd TerraTerm
cargo build --locked --bins
```

Cargo fetches a pinned version of the ReConsole SDK, but **it does not build the terminal host**. Copy ReConsole's persistent `OpenConsole.exe` and `LICENSE-Microsoft-Terminal` into `target\debug\`, alongside `terraterm.exe` and `terraterm-serial.exe`. Do not use the executable of the same name that ships with Windows or replace any system files.

<details>
<summary>Need OpenConsole.exe? Get the persistent host from ReConsole</summary>

If you're signed in to the [GitHub CLI](https://cli.github.com/), download the x64 portable package from this [ReConsole Windows build](https://github.com/rede97/ReConsole/actions/runs/51327690529). The following commands verify the archive and extract only the host and its license:

```powershell
gh run download 51327690529 -R rede97/ReConsole -n windows-x64 -D target\reconsole
$zip = 'target\reconsole\reconsole-windows-x64.zip'
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne 'E3D37E32452C09D0AED0A9D32BC66A9617E3520F0B83ACBC232C5761E3F7048E') {
    throw 'ReConsole portable package checksum mismatch'
}
tar.exe -xf $zip -C target\debug OpenConsole.exe LICENSE-Microsoft-Terminal
```

GitHub Actions artifacts expire. If this build is no longer available, look for a matching portable package on [ReConsole Releases](https://github.com/rede97/ReConsole/releases) or follow the [Windows host build instructions](https://github.com/rede97/ReConsole/tree/6126245e4bfa84cc4566eb6ff5052e6c61308f7a/hosts/reconsole-tty-windows).

</details>

Start TerraTerm:

```powershell
.\target\debug\terraterm.exe
```

TerraTerm opens Command Prompt on first launch. Click `+` to start another default terminal, or use the arrow next to it to choose a shell, SSH host, or serial port. Press `Ctrl+,` to change the default terminal.

## Sessions and split panes

Try it in Command Prompt: run `set TERRA_DEMO=hello`, close the **window** rather than the tab, then reopen TerraTerm and run `echo %TERRA_DEMO%`. If it prints `hello`, you're back in the same process.

| Action | What happens to the process | Next launch |
| --- | --- | --- |
| Close the window with regular tabs open | Keeps running in the background | By default, TerraTerm reconnects and restores the tab order, pane widths, and active tabs. |
| Press `Ctrl+]` or choose **Detach** | Keeps running in the background | Reconnect manually from the session list. |
| Click a tab's `×` and choose **Close and end** | Terminates | The tab stays closed. |
| Close a window with temporary tabs | Choose whether to end temporary sessions or detach all sessions. | Temporary tabs never reopen automatically. |

To turn off automatic reconnection, go to **Settings → General → Reconnect tabs on startup**. TerraTerm only reconnects to a matching, running session that no other window is using. It never reruns an exited command. Processes do not survive a system reboot.

**Arrange your workspace:** Drag tabs horizontally to reorder them. `Ctrl`-click individual tabs or `Shift`-click a range to move several at once. Drop a tab on the left or right edge of a terminal to create a pane, or in the middle of another pane to join it. Drag a divider to resize adjacent panes, double-click it to equalize their widths, or press `Esc` to cancel a drag.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+Shift+P` | Open the command palette |
| `Ctrl+T` | Choose a terminal type |
| `Ctrl+P` / `Ctrl+Tab` | Find a tab by name or number / return to the previous tab |
| `Ctrl+Shift+R` | List and reconnect to ReConsole sessions |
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
.\terraterm.exe --instance work         # Use a separate session namespace
.\terraterm.exe --attach build          # Attach to an existing session named build
.\terraterm.exe -- powershell.exe -NoLogo
.\terraterm.exe --ssh user@example.com
```

`-- PROGRAM ...` and `--ssh` create temporary tabs. **Temporary means no automatic reconnection, not private execution.** ReConsole stores launch arguments. Keep passwords, tokens, and private key material out of command lines. Let OpenSSH handle SSH authentication.

TerraTerm stores settings and window layouts in `%LOCALAPPDATA%\TerraTerm\`. Update controls are not yet enabled.

## Build and package

```powershell
cargo check --locked --all-targets
cargo test --locked --lib --bin terraterm
cargo build --locked --release --bins
```

To run the release build, copy the persistent host and its license into `target\release\` as well. To create a portable x64 package, run the [packaging script](tools/package.sh) in Git Bash. Pass it the **standalone host archive** `reconsole-tty-windows-x64.zip` from a trusted build and its SHA-256 digest, not the full portable package used above. The script writes the package to `target/dist/`.

## Credits and license

TerraTerm carries forward [TTerm](https://github.com/rede97/tterm)'s interface design. Its terminal view builds on [ConView](https://github.com/rede97/conview), and its rendering, tabs, and split panes draw on [WinC](https://github.com/DEEIX-AI/Winc).

TerraTerm is licensed under [GPL-3.0-or-later](LICENSE). See [NOTICE](NOTICE), the [TTerm license](LICENSE-TTerm), and [Apache-2.0](LICENSE-Apache-2.0) for third-party notices and terms. Include Microsoft's license when redistributing `OpenConsole.exe`.
