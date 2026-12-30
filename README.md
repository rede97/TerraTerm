<div align="center">
  <img src="assets/terraterm.png" alt="" width="72">
  <h1>TerraTerm</h1>
  <p><strong>Close the window. Keep the shell.</strong></p>
  <p>A native Windows terminal for local shells, SSH and serial ports, with an Android companion.</p>
  <p><a href="https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe"><strong>Windows x64 installer</strong></a> · <a href="https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-windows-x64.zip">Portable ZIP</a> · <a href="https://github.com/rede97/TerraTerm/releases">All releases</a> · <a href="README_CN.md">简体中文</a></p>
</div>

![TerraTerm showing three tabs, the session sidebar and a running terminal](docs/images/workspace.png)

## One session, more than one window

- **Leave a build running.** Click a tab number to keep its process alive. Reopen TerraTerm to return to the same shell, working directory and environment.
- **Read what you missed.** The host keeps scrollback while you're away. Reconnect and scroll up to load earlier output on demand.
- **Switch tools without switching apps.** Press `Ctrl+T` to launch PowerShell, WSL, Git Bash, SSH or a serial console. `Ctrl+Shift+R` finds sessions already running.

![TerraTerm launcher with local shells, OpenSSH hosts and serial ports](docs/images/launcher.png)

## Android · Take a session with you

[Download the signed APK](https://github.com/rede97/TerraTerm/releases/download/android-v0.1.0/terraterm-android.apk) · [SHA-256](https://github.com/rede97/TerraTerm/releases/download/android-v0.1.0/terraterm-android.apk.sha256) · [Android 0.1.0 release notes](https://github.com/rede97/TerraTerm/releases/tag/android-v0.1.0)

<table>
  <tr>
    <td width="30%" align="center"><img src="docs/images/android-dashboard.png" width="210" alt="Android dashboard preview showing online, limited and offline hosts"></td>
    <td valign="middle">
      <p><strong>Dashboard</strong><br>Pick a Windows or Linux host and resume a detached shell. Switch to <em>My sessions</em> to see just the terminals you control from this phone.</p>
      <p><strong>Terminal</strong><br>Tap the title to switch sessions. Two rows of keys put Esc, Ctrl and arrows within reach. Draft a command locally before sending it.</p>
      <p><strong>Settings</strong><br>Choose a color scheme, adjust the keyboard and manage your SSH identity. Private keys stay in Android Keystore.</p>
      <p><sub>Android 10+ · Kotlin · Jetpack Compose · Material 3</sub></p>
    </td>
  </tr>
</table>

## How sessions stay alive

Each [ReConsole](https://github.com/rede97/ReConsole) session has its own host process. It keeps the terminal running when a client disconnects. Reattaching connects to that process instead of replaying the launch command.

```mermaid
flowchart LR
    D["Desktop<br/>Rust · CPUI"] -->|Local| S["ReConsole SDK"]
    D -->|SSH| B["ReConsole<br/>Bridge"]
    A["Android<br/>Kotlin client"] -->|SSH| B
    B -->|v2| M["ReConsole<br/>Manager"]
    S -->|Named pipes| W["Windows<br/>OpenConsole.exe"]
    M -->|Named pipes| W
    M -->|Unix sockets| L["Linux<br/>PTY host"]
```

**Compatibility:** Android 0.1.0 and desktop Remote require the [ReConsole v2 handshake](docs/desktop.md#remote-reconsole) over SSH, with no extra listening port. Upgrading from the Android beta? Update both the remote bridge and the running manager. Plain SSH on Windows needs only an SSH server.

**Remote compression:** TerraTerm Desktop and Android use ReConsole’s optional application-level Zstd compression. You do not need to enable SSH zlib. The default **Auto** setting avoids double compression when SSH already compresses downloads.

[Windows guide](docs/desktop.md) · [Android guide (中文)](docs/ANDROID_CN.md) · [Shortcuts](docs/desktop.md#keyboard-shortcuts) · [Build](docs/desktop.md#build-and-package) · [GPL-3.0-or-later](LICENSE) · [Notices](NOTICE)
