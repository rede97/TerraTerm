# TerraTerm for Windows

[Home](../README.md) · [简体中文](desktop.zh-CN.md) · [Quick start](#quick-start) · [Palette map](#palette-map) · [Sessions and tabs](#sessions-and-tabs) · [Keyboard shortcuts](#keyboard-shortcuts) · [Command line](#command-line) · [Build and package](#build-and-package)

TerraTerm brings local shells, SSH connections, and serial consoles into one workspace. Run a build in one tab, watch the logs in another, and reconnect to the same processes when you return. The interface uses Rust and [CPUI](https://github.com/DEEIX-AI/cpui). [ReConsole](https://github.com/rede97/ReConsole) hosts the terminal sessions independently of the window.

- **Local shells:** Discover installed shells such as PowerShell, WSL, and Git Bash. Import Windows Terminal profiles or pair a custom command with any working folder.
- **SSH and serial:** Choose Windows OpenSSH or built-in russh. Serial connections support Term and RAW text modes.
- **Appearance and input:** Switch between English and Simplified Chinese, choose Cursor Mono, VS Code Dark or Terra Light, preview your font fallback order, and adjust the position of the Chinese IME candidate window.

## Quick start

Download the [Windows x64 installer](https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe), verify its [SHA-256 checksum](https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe.sha256) and run it. Start TerraTerm from the Start menu. Both the per-user installer and the portable ZIP include matching `reconsole.exe`, `luncher.exe` and persistent `OpenConsole.exe`. No `conpty.dll` is required. Installing does not enable sharing or startup.

Setup offers **Open TerraTerm here** for folders, folder backgrounds and drives. On Windows 11, look under **Show more options**. The command opens the default profile in that directory instead of restoring old tabs. Run Setup again to change the menu option.

Installed copies check GitHub at startup and daily while running. TerraTerm downloads the x64 installer in the background, verifies its SHA-256 against the GitHub release asset and starts it silently when the last window closes. If other windows, detached sessions or the bundled ReConsole service still hold files, installation waits until a later exit. No sessions are stopped. **Settings → General → Updates** shows the channel and status. Portable copies check manually and link to the release instead of replacing files.

**Stable** installations never receive previews. To try a **Beta**, install a [prerelease](https://github.com/rede97/TerraTerm/releases) such as `v0.2.0-beta.1` manually. It follows newer betas until the matching or a later stable version ships, then returns to stable automatically.

Versions without the updater, including 0.1.0, need one manual upgrade. Save your work and close TerraTerm first. If files are in use, interactive Setup and Uninstall show the verified services, sessions (including detached ones), and SSH connections for this installation and Windows sign-in. **Recheck** after closing programs yourself, or cancel without changing anything.

**End all and continue** requires acknowledging the risk of data loss. It ends the reviewed local sessions and their programs, then stops the bundled managers. Other installations and remote hosts are excluded. A changed session or a file still in use blocks replacement. Older uninstallers and sessions that cannot be verified require manual cleanup. Uninstalling leaves your settings in place.

<details>
<summary>Build from source</summary>

Install Git, stable Rust with the MSVC toolchain, and Visual Studio's **Desktop development with C++** workload. Run the following commands in PowerShell:

```powershell
git clone https://github.com/rede97/TerraTerm.git
git clone https://github.com/rede97/ReConsole.git console_test
git -C console_test checkout --detach a24837ece5b81c4ec59b37e2c0adb84978c83fdc
cd TerraTerm
cargo build --locked --bins
```

These commands assume a fresh directory. If `../console_test` already exists, preserve local changes and check the matching revision in this branch's [Windows workflow](../.github/workflows/windows.yml). Cargo needs the sibling SDK at compile time. Building TerraTerm **does not build the host or service**. Follow [ReConsole's Windows build instructions](https://github.com/rede97/ReConsole/blob/a24837ece5b81c4ec59b37e2c0adb84978c83fdc/docs/building.md#windows) and copy persistent `OpenConsole.exe`, `reconsole.exe`, `luncher.exe` and `LICENSE-Microsoft-Terminal` into `target\debug\` alongside `terraterm.exe`. Never substitute the system executable of the same name or replace Windows files.

Start TerraTerm:

```powershell
.\target\debug\terraterm.exe
```

</details>

TerraTerm opens Command Prompt on first launch. Click `+` to start another default terminal, or use the arrow to choose **Local Shell** or **Local OpenSSH**. Each SSH alias shows `user@address:port` from the local configuration; OpenSSH still resolves the original alias when connecting. Press `Ctrl+,` to change the default terminal.

Turn on **Settings → Serial → Show serial ports** to show serial options in the launchers and a **Local Serial** column in the new tab menu. By default, opening that menu does not scan COM ports. The **New local serial terminal** command, existing sessions and history remain available either way.

## SSH and serial

Choose **New SSH host** in the new tab menu or **Settings → SSH → TerraTerm · ssh.json** to enter an alias, address, user and port, plus optional identity and forwarding rules. You can also edit `%LOCALAPPDATA%\TerraTerm\ssh.json` and refresh. Copy an imported alias to make an editable profile. TerraTerm never writes `~/.ssh/config` or saves passwords. OpenSSH is the default. Hold **Shift** when selecting a host to use built-in russh instead. Verify its host key fingerprint on first connection. A hexagonal tab number identifies a temporary russh connection that cannot persist or detach. Use OpenSSH for advanced options such as ProxyJump.

In a russh tab, press `Ctrl+Shift+L`, click the arrows left of Find, or click the tab number. Use `Tab` to switch between local and remote forwarding. Enter `8080:127.0.0.1:80` (or `8080:80`) and press `Enter` to add a rule. With the input empty, select with ↑ / ↓ and press `Del` twice to remove a rule. `Esc` cancels. Changes last until disconnect.

Choose a default mode in **Settings → Serial**. Click a detected COM port in the new tab menu to connect. **Term** lets OpenConsole handle VT input, Enter and display for Linux, U-Boot and full-screen programs.

Choose **RAW** to select **Log** (normalize bare LF to CRLF), **AT** (edit and echo lines locally, send CRLF on Enter) or a custom profile. RAW processes text without interpreting VT sequences. It is not binary passthrough. Shared templates appear as RAW profiles and load their communication settings when selected.

In a serial tab, click the USB button left of Find or choose **Serial link settings** in the command palette to reconfigure the port live. Switching between Term and RAW keeps the baud rate, framing and flow control, and switching back restores your RAW input and newline settings. Temporary changes do not rewrite defaults, shared profiles or launch history. Reattachment restores the live screen; replay uses the original launch parameters, not recorded device traffic.

## Folders and profiles

Drag a file or folder from Explorer onto the terminal to insert its path at the cursor. Multiple paths are separated by spaces; paths containing spaces are quoted. TerraTerm does not press Enter or upload files. An SSH session receives the **local Windows paths** as text, not paths on the server. Read-only views do not accept drops.

ReConsole shares custom shell and serial profiles across clients using the same host, user and namespace. Existing custom shells migrate on first use; conflicting entries get numbered names rather than overwriting an existing template. Every launch creates a separate session. Discovery, defaults and SSH profiles stay local to TerraTerm.

Switch off individual entries in **Settings → Profiles** or **Settings → SSH** to hide them from this client's launcher and palette. Switch them back on to restore them. Templates, sessions and history are unaffected. When the default shell is hidden, `+` uses the first enabled shell or opens Profiles if none are enabled.

Choose **New profile…** in the new-tab menu or go to **Settings → Profiles**. Both use the same editor. Save a name and command, for example `omp` and `omp`. The folder is chosen at launch, not stored in the profile. You can also copy a discovered profile before editing it.

Click the folder icon to the right of a local shell, or select the shell in `Ctrl+T` and press `Tab` or `Ctrl+Enter`. Use the Explorer sidebar, address bar or search box to choose a working directory. Clicking the shell name or pressing `Enter` launches normally. **Open folder…** (`Ctrl+Shift+O`) lets you choose the directory first. The arrow beside it opens launch history instead.

On first launch, the terminal window opens centered at two thirds of the work area's width and height, with a minimum of 720 × 480 logical pixels. Each window remembers its position, normal size and maximized state even when tab restoration is off. If you reopen a maximized window, **Restore** returns it to its previous normal size.

Click the far-left sidebar button or press `Ctrl+Shift+B`. The sidebar floats over the terminal without resizing it. Pin it to reserve space and reopen it with the window, or click the sidebar button again to collapse it. **Drag the right edge** to adjust its width in either mode. Release to save, press `Esc` to cancel, or double-click the edge to restore the default width.

The refresh button beside the sidebar pin and **Refresh sidebar** in the command palette act on the current view. **Local** refreshes local sessions. **Remote** reloads pinned hosts and SSH profiles and updates session details on connected hosts without connecting offline hosts or changing which hosts are expanded.

The sidebar shows live sessions only. **Session** is a fixed heading: its history button opens the launch history palette for that host and service, and **+** opens its terminal picker. Both actions are available even when no sessions are running, subject to the remote service’s capabilities.

`Ctrl+Shift+R` lists and searches running sessions only. Press `Ctrl+Shift+H` or click the history button beside **Session** to open launch history separately.

Local and remote history group terminals by working directory, most recently used first. Serial launches are grouped by port. Hover for the full path. Arrow keys move between the indented launches, skipping headings. Click a launch to repeat it, the arrow to choose a different terminal in that folder or on that serial device, or **×** to remove just that entry. The trash button clears only the selected service's history after confirmation, never its sessions.

Right-click a tab or a running session, or click the **Info** icon beside a session, to open the same searchable **Session actions** palette. The heading identifies the selected session, not necessarily the active tab. **Session details** shows its profile, executable, directory, host PID, grid, uptime and available scrollback and connection information. Remote arguments are not displayed. Profile names reflect current templates. `F5` refreshes details; `Esc` returns to the previous picker.

Selecting a tab in another window of this app focuses that window. A session occupied by another client opens as a live, read-only text snapshot without input, resizing or scrollback replay. After the owner detaches, click the eye beside Search to request input. Access is exclusive and never forced. Closing a viewer or remote tab does not stop its host. Built-in russh connections are not shared.

On Windows, sharing requires the same user, logon, integrity level and trusted host path. If ReConsole is installed separately, set `TERRATERM_RECONSOLE_DIR` before starting TerraTerm to its trusted local installation directory (an absolute path containing the persistent `OpenConsole.exe`). This replaces the bundled host for both launch and verification. Finish sessions using the old path before switching.

### Session timeline and host status

Local and Remote use the same timeline for ReConsole sessions, newest first. The dot shows who controls input: teal **In control** for this window, green **Available** for a free session, amber **In use** for another client. Hover over the time column for activity and click it for session actions. A dash means no start time was reported. Click a title to return to a tab, attach or view a busy session read-only where supported. **Started in** marks a launch directory, not a live path.

**Temporary** identifies an unmarked terminal in this window. Marking its tab persistent removes the label without changing who controls input. **Temporary · russh** is a direct SSH connection: closing it disconnects SSH, and it cannot be detached or restored as a ReConsole session.

Choose **Configure host → Host status** for a separate live view. Only that view subscribes to metrics. It shows CPU and memory, GPU and dedicated video memory where available, and the ReConsole instance and live session counts. Charts cover the last minute at about one sample per second; a gap is not a zero. Closing or minimizing the view stops sampling. Older services still show their negotiated version without opening a metrics channel.

### Remote ReConsole

The **Local** sidebar shows the current namespace at the bottom. The server icon to its right opens **Settings → Service** for this computer. A remote request starts ReConsole automatically when needed. **Anyone who can sign in to the SSH account can manage all its sessions and run programs as that user.** There is no separate ReConsole login.

**Settings → Service → Start ReConsole at sign-in** starts the selected local instance in the background when you sign in to Windows. It does not open TerraTerm, restore terminals after a reboot or change the current service state. The switch is disabled if the bundled `luncher.exe` is missing or another installation owns the startup entry. If Windows blocks the entry, check **Task Manager → Startup apps**.

Stopping or restarting the manager disconnects clients but leaves hosted sessions running. A subsequent SSH connection can start the service again even with sign-in startup off.

**Active SSH clients** shows self-reported names, applications, platforms and channel counts. These labels are not credentials. Set your name in **Settings → General → SSH client**, or leave it blank for `desktop-<computer>-terraterm`.

The **remote computer** needs an SSH server. On Windows, Setup adds the installation folder to the current user's `PATH` automatically. For a portable ZIP, add the trusted folder to the SSH account's `PATH` yourself. In a new SSH session run `where.exe reconsole.exe` to check which copy is found first, especially if you also installed standalone ReConsole.

**Remote → Add remote host** accepts enabled, saved hosts only. Select the host and service name (`default` unless changed), then choose **Add and connect**. SSH is the only login. Make sure `reconsole` is on the server’s non-interactive SSH `PATH`.

Choose **Configure host → Edit remote host** to change the saved SSH host selection, service name or compression in the same form you used to add it. **Save** does not sign in. If you change the host or service, choose **Connect** to view the new destination. Open terminals stay on their original service. Change SSH addresses and credentials in **SSH settings**.

**Compression** controls whether TerraTerm requests Zstd from ReConsole. This is the standard Remote compression method on Desktop and Android. It does not turn on SSH zlib or require changes to the SSH server.

The setting is saved per host and service. **New connections use the new setting.** Existing terminals and subscriptions stay connected. To apply a change to the current session list immediately, disconnect and reconnect that host.

- **Auto** (default, including existing entries) keeps any SSH compression already negotiated. Otherwise it uses Zstd if the service supports it, or the original stream if it does not. It never signs in again to enable SSH compression.
- **Off** never requests Zstd. This is useful on a fast LAN. It does not disable SSH compression.
- **On** requires Zstd for interactive terminals even if SSH compression is active. If unavailable, update the remote ReConsole service and bridge, or select Auto or Off.

Interactive output is streamed without waiting to fill a buffer. **Auto** and **On** can also compress history pages, session lists and their updates, and read-only screen snapshots. These work uncompressed on services without the separate large-reply capability. Each reply is independent: only bodies of at least 1 KiB that get smaller are compressed. Keystrokes, pastes, control commands, heartbeats and host status never use application compression.

Damaged data stops the affected request or channel rather than switching formats or replaying commands. System OpenSSH tabs still use their own `Compression` setting (`ssh -C`); Remote does not run `ssh.exe`.

Desktop and Android show the host name, SSH address, and connection status next to the service name on three lines. **Limit** means the host is connected with reduced functionality. Hover over the host on Desktop or open Host details on Android to see the software release, negotiated protocol and limitations.

Each pinned host has **Configure host** and **Connect / Disconnect** controls. In the sidebar, clicking an offline host's name does nothing. Use **Connect** first, then click the name to expand or collapse its sessions. Collapsing the host, hiding the sidebar or switching to Local leaves its subscription connected. Disconnect stops only that subscription, not open terminals or remote processes.

**Launch history** searches only the selected host and service. Clearing history requires confirmation and never affects local history or other services. See the [Palette map](#palette-map) for the keyboard paths.

Both clients require a ReConsole SSH handshake before sending any operation. **Protocol v2.0** accepts other v2 minor revisions using the lower revision and shared features. A different major or a service without a handshake blocks access. Upgrade the older side, including the remote bridge and manager together, then restart that manager. No program is relaunched on a handshake failure.

Expand a host and click **Session → +**. On Linux, `Enter` starts the account's default shell in its home directory, with `/bin/sh` as the fallback. No saved profile is required. The list also shows programs found on that host, such as Bash, Zsh and `omp`. Press `Tab` or `Ctrl+Enter` on a program to browse remote directories, or use **Open folder…** to pick a directory first. Type an absolute path or `~/project` and press `Enter` to go there.

**New remote profile…** saves a command and arguments on the selected host and service. `F2` or the pencil edits a saved shell profile. The directory is chosen at launch, not saved in the profile. Use an absolute executable path for programs outside the service's `PATH`. Do not put secrets in arguments.

**Remote always uses built-in russh**, whether the profile comes from `ssh.json` or `~/.ssh/config`. No local OpenSSH client is required. Verify each host's fingerprint on first use, including jump hosts. TerraTerm keeps its own trusted host keys, so an alias previously used with OpenSSH may prompt again. Sign in with a private key, SSH agent, password, or keyboard-interactive authentication. Passwords are not saved.

SSH config is a source of saved addresses, not an executable configuration. TerraTerm reads `HostName`, `User`, `Port`, `IdentityFile`, local `Include` files and `ProxyJump` chains. It does not run `ProxyCommand` or `Match exec`. Use `ProxyJump` instead of external proxy commands. Remote does not start profile port forwards.

Windows, tabs and lists using the same login and route share a connection. It disconnects after 60 seconds without open channels. Use **Connect** to reconnect; operations are never replayed automatically. Closing a remote tab does not stop the hosted session.

Interactive remote tabs use the title set by the running program. Reconnecting restores the current screen and title without replaying old commands. Existing sessions keep the host they started with.

For future logins, choose **Configure host → Install SSH public key** on the connected host. Check the account and the fingerprint, then confirm. Only the public half of your key is sent. The key authorizes SSH access to the entire account, not just ReConsole. Subsequent connections still authenticate using the matching private key. To revoke access, remove the key from the SSH account’s `authorized_keys` and close existing connections.

Shift-click a free session to view it without taking input. Unpinning a host does not remove SSH keys.

### Scrollback

**Settings → Service → Scrollback history** controls new sessions on the local service. On a connected remote host, choose **Configure host → Scrollback history**. Each service has its own limit: 10,000 rows by default, up to 100,000. Zero disables host history. Changes affect new launches, including launches from History, not running sessions.

Windows and Linux hosts retain rows that scroll off the main screen, including while detached. Scrolling up loads earlier rows on demand. Reconnecting starts with an empty client cache, not a second copy of past output. Repainting or resizing the active page does not record a movie of its changes. The oldest rows can be dropped earlier to stay within the host's memory limit. Full-screen applications may manage their own scrolling.

**Settings → General → Local scrollback rows** applies to built-in SSH, older hosts and connections without paged history. This buffer lasts only for the current connection; it cannot recover output missed while disconnected.

## Palette map

The sidebar and the command palette are two ways to reach the same actions. Press `Ctrl+Shift+P`, type part of a command, then use `↑` / `↓` and `Enter`. `Esc` cancels a confirmation or returns from a nested picker.

```mermaid
flowchart TD
    P["Command palette · Ctrl+Shift+P"] --> L["Choose a terminal · Ctrl+T"]
    P --> S["ReConsole sessions · Ctrl+Shift+R"]
    P --> H["Recent launches · Ctrl+Shift+H"]
    P --> R["Remote hosts"]
    P --> T["Current tab: details, duplicate, move, keep, detach"]
    P --> V["Sidebar: Local / Remote, refresh, pin, width"]
    P --> C["Settings: SSH, service, profiles, shortcuts"]
    L --> A["Shell, OpenSSH or serial"]
    L --> F["Open folder → choose profile"]
    S --> X["Session timeline · History / +"]
    V --> X
    H --> Y["Launch history"]
    R -->|F2| M["Configure host"]
    R -->|Ctrl+Enter| W["Connect / disconnect list"]
    R -->|Enter when online| X
    R -->|Tab| Y
    M --> B["Host status, scrollback, SSH key, refresh, unpin"]
    M --> N["Start a new session → remote profile"]
    M --> X
    M --> Y
    X -->|Enter| O["Switch, attach or view"]
    X -->|F2| I["Session details"]
    X -->|Right-click or Info| Z["Session actions"]
    Z --> I
    X -->|Del| D["Confirm termination"]
    Y -->|Enter| E["Replay as a new session"]
    Y -->|Tab| G["Choose another profile at this location"]
    Y -->|Del| U["Forget only this launch"]
```

**Example:** search for **Remote hosts**, select the host and service, and press `Ctrl+Enter` to connect. The selection stays put. When the host is online, press `Enter` for its timeline. `Shift+Enter` requests read-only viewing where supported. `F2` opens details. An explicit termination in the details panel requires `Ctrl+Enter` to confirm.

While selecting a remote host or viewing its actions, timeline or history, the shortcuts for **Choose a terminal**, **ReConsole sessions** and **Recent launches** target that service. Outside these pickers they target Local. `>` / `Tab` changes the history profile, `×` / `Del` forgets an entry, and `F5` refreshes history. A replay-only entry cannot change profiles. **Abort…** in session actions requires confirmation and ends the process for all clients. **Detach** or **Close connection** leaves it running.

### Local session and history shortcuts
Select a running session from this window or a detached session. Press `Del` to highlight it in red, then press `Del` again to terminate it. `Esc`, changing the selection or editing the search cancels confirmation. Sessions in use by another window cannot be ended here.

Open a history row to start a **new** instance with its original command and directory. Use `>` or `Tab` to choose another shell in that directory, and `Esc` to return. Click `×` or press `Del` to forget a launch, or `Ctrl+Shift+Delete` then `Enter` to clear history. `F5` refreshes the list. Removing history never stops a process. Old TerraTerm-generated registrations are reclaimed only after confirmed exit.

ReConsole merges launches with identical arguments and initial directory, or serial parameters and device. Renaming, editing or deleting a template does not affect previous launches. Press `Tab` on a serial entry to adjust it before reconnecting. Direct `-- PROGRAM` launches, unsaved previews and SSH do not update history. Windows Jump List shortcuts use `--recent ID`, not command lines.

## Sessions and tabs

Local shells, local OpenSSH and serial terminals start as unmarked sessions hosted by the local ReConsole. Click the **tab number** to mark a tab persistent; click again to unmark it. Neither action restarts the process or changes launch history. The close and restore rules below apply to these locally hosted tabs. Closing a direct russh tab ends its SSH connection. Closing a Remote or read-only tab disconnects only that client, not the host. Neither kind is saved in the local restore list.

Hover over a tab to see its full title and session information without switching tabs. The close dialog shows the number and title of the tab you clicked above its session ID and host PID.

Right-click a tab to view details, duplicate, move to a new window, detach or end its session. **Move to new window** keeps the live screen, connection and persistence state. **Duplicate tab** starts the original command in its initial folder. Serial copies prompt for another device. A duplicate russh tab authenticates separately without copying occupied forwarding listeners. Built-in SSH cannot detach or persist.

Try it in Command Prompt: run `set TERRA_DEMO=hello`, mark the tab, close the **window**, then reopen TerraTerm and run `echo %TERRA_DEMO%`. If it prints `hello`, you're back in the same process.

Local input and grid changes are sent in the background. Detaching leaves accepted writes with the original process, not a new tab. If the terminal reports **Input not sent**, that input was rejected as a whole. Wait for the queue to drain or paste a smaller block. TerraTerm does not resend rejected input automatically.

| Action | What happens to the process | Next launch |
| --- | --- | --- |
| Close a window with only persistent tabs | Keeps running in the background | By default, reconnects in tab order with the active tab restored. |
| Close a window with unmarked tabs | **End unmarked** stops only unmarked local hosted sessions. **Detach all** keeps all locally hosted tabs. | Reconnects to the tabs kept running by default. |
| Click the unlink icon, press `Ctrl+]` or choose **Detach** | Leaves the process running but removes the tab from the window and its restore list. | Reconnect manually from Sessions. |
| Hold `Alt` and click the red `×` instead of unlink, or choose **Abort** | Terminates | The tab stays closed. |

To turn off automatic reconnection, go to **Settings → General → Reconnect tabs on startup**. Without launch arguments, TerraTerm prefers a free window layout with saved tabs in the current instance. It only reconnects to a matching, running session that no other window is using. It never reruns an exited command. Processes do not survive a system reboot.

**Open default terminal on startup** is a separate General setting. When no tabs are restored, turn it off to start on the shortcuts page instead. Explicit launches such as `--new`, `--cwd` and `--profile` still work. With no tabs open, click an action or use its current shortcut to choose a terminal, reopen recent launches, find sessions or search commands.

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

[JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) is bundled under the [SIL Open Font License](../assets/fonts/OFL.txt). For scripts it doesn't cover, you can add a locally installed font to the list.

The last line in the preview tests Nerd Font icons. If you see missing glyphs, install a [Nerd Font](https://www.nerdfonts.com/font-downloads), restart TerraTerm, search for `Nerd`, and add it to your font list.

## Keyboard shortcuts

Open **Settings → Shortcuts** to search commands and change a binding. Click its key, press a new combination, then press `Enter` to save or `Esc` to cancel. Use `Backspace` or `Delete` to clear a binding. Changes take effect immediately.

In the terminal, **right-click** copies and clears the selection, or pastes the system clipboard if nothing is selected. `Shift + right-click` opens the context menu. **Middle-click is off by default.** Search for “click” in **Settings → Shortcuts** to configure each button alone or with `Shift`, `Ctrl` or `Alt`. **Paste last selection (Linux)** shares the last selected text across tabs in this window without changing the clipboard. When an application like Vim or tmux requests mouse events, plain clicks go to the application; hold `Shift` for local actions.

Hold `Ctrl` over a link to preview its destination, then click to open it. HTTP(S) addresses and terminal hyperlinks (OSC 8) work in local and remote terminals. A local shell also supports Windows paths and `file:///` links. Relative paths such as `.\src\main.rs`, `../README.md` and `src/lib.rs:42` use the latest folder reported by the shell (OSC 7 or 9;9) or shown in a standard Command Prompt or PowerShell prompt. If neither is available, TerraTerm uses the launch folder. Quote paths with spaces. Programs, scripts and unfamiliar file types are shown in Explorer rather than run.

| Default shortcut | Action |
| --- | --- |
| `Ctrl+Shift+P` | Open the command palette |
| `Ctrl+T` | Choose a terminal type |
| `Ctrl+Shift+O` | Open a folder with a profile |
| `Ctrl+P` / `Ctrl+Tab` | Find a tab by name or number / return to the previous tab |
| `Ctrl+Shift+B` | Toggle sidebar |
| `Ctrl+Shift+R` | Running sessions |
| `Ctrl+Shift+H` | Recent launches |
| `Ctrl+Shift+F` | Find text in the contiguous range of loaded rows |
| `Ctrl+Shift+C` / `Ctrl+Shift+A` | Copy the selection / select all contiguous loaded rows |
| `Ctrl+Shift+N` / `Ctrl+Shift+Tab` | New window / switch to the least recently used tab |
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

TerraTerm stores settings and window layouts in `%LOCALAPPDATA%\TerraTerm\`. `--instance` separates sessions and layouts, not preferences. Independent processes merge changes to different preferences when saving; for the same preference, the last successful edit wins.

## Build and package

Prepare the sibling SDK first, as described in **Build from source** under [Quick start](#quick-start). See [AGENTS.md](../AGENTS.md) for the development guide and [PLAN.md](../PLAN.md) for design priorities.

```powershell
cargo check --locked --all-targets
cargo test --locked --lib --bin terraterm
cargo build --locked --release --bins
```

For a local release build, put the same runtime files in `target\release\`. In Git Bash run `bash tools/package.sh PATH/reconsole-tty-windows-x64.zip SHA256 --installer` with a trusted host archive and its SHA-256 digest. The script builds the matching manager and launcher and verifies a pinned portable Inno Setup compiler. Both the installer and portable ZIP go to `target/dist/`. Omit `--installer` for the ZIP only. CI releases using path dependencies require a full `reconsole_rev` commit SHA. Leave `core_rev` blank to use the workflow's pinned Core SDK revision.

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

### Diagnostics and bug reports

In **Settings → General → Diagnostics**, choose **Export ZIP** and select a folder. Nothing is uploaded. Include the steps to reproduce the problem and the approximate time. The ZIP contains build and Windows versions, recent event codes and any available performance samples or crash reports. Logs do not record terminal text, keystrokes, commands, hostnames or credentials. A crash minidump **can contain sensitive memory**. It is excluded by default; only include it for a trusted recipient.

TerraTerm keeps the six most recent runs under `%LOCALAPPDATA%\TerraTerm\diagnostics\`, without deleting data from running processes. Stable builds record errors; Beta and debug builds also record connection and session events. Beta enables `perf.log` by default. For other builds, use `cargo build --locked --release --features perf-counters --bin terraterm`. Active terminals sample about once a second. The file restarts after 3,600 samples.

If a local tab reports unexpected EOF, check the session list before restarting the command. The host may still be running. Note the time, reconnect once and export diagnostics. In `events.log`, `vt.truncated` means the stream ended mid-record; `vt.read`, `vt.decode` and `vt.reply` identify other failure stages. Match the host PID to `vt.attach` in a Beta build. A rise in `waits` alone is normal under load. A rise in `stalls` or `write_timeouts` indicates a viewer that stopped draining output. Older hosts report `flow=unreported`.

Compare `wheels` (input batches) with `reports` (VT wheel events), and `changed_rows` with `painted_rows` (including buffer repair). `wheel_to_output_proxy` measures from a wheel report to the next output from **any** tab, not SSH round-trip time or display latency.

Timings report average and peak microseconds. `frame`, `layout`, `paint` and `update` cover the frame, layout, painting and output processing. `frame_p95_us` and `frame_p99_us` describe the slow end of the sampled frame times. `write` measures enqueueing accepted input on the UI thread. `ipc_queue` and `ipc_write` separate the local writer's wait and IPC time, including resizes and VT replies. `tab_turn` measures one scheduling pass; `tab_visits` counts tabs processed and `tab_yields` counts passes that postponed background tabs.

A single frame may repaint several separate regions. `paint_region_avg_us` is per callback, not per frame. Compare `pane_bg_total_us` (solid pane background) and `pane_content_total_us` (styled rows and overlays) over the same sample interval. For a per-frame estimate divide these totals by `frame_n` when nonzero. The overall `paint` timing also includes window chrome and presentation.

## Credits and license

TerraTerm carries forward [TTerm](https://github.com/rede97/tterm)'s interface design. Its terminal view builds on [ConView](https://github.com/rede97/conview), and its rendering and tab interactions draw on [WinC](https://github.com/DEEIX-AI/Winc).

TerraTerm is licensed under [GPL-3.0-or-later](../LICENSE). See [NOTICE](../NOTICE), the [TTerm license](../LICENSE-TTerm), and [Apache-2.0](../LICENSE-Apache-2.0) for third-party notices and terms. Include Microsoft's license when redistributing `OpenConsole.exe`.
