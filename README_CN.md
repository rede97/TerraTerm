<div align="center">
  <img src="assets/terraterm.png" alt="" width="72">
  <h1>TerraTerm</h1>
  <p><strong>关掉窗口，回来继续。</strong></p>
  <p>Windows 原生终端，集成本地 Shell、SSH 和串口，也能用 Android 手机接回远程会话。</p>
  <p><a href="https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe"><strong>Windows x64 安装包</strong></a> · <a href="https://github.com/rede97/TerraTerm/releases/tag/v0.2.0-beta.4">Beta 安装包与便携版</a> · <a href="https://github.com/rede97/TerraTerm/releases">全部版本</a> · <a href="README.md">English</a></p>
</div>

![TerraTerm 的多标签、会话侧栏和运行中的终端](docs/images/workspace.png)

## 换个窗口，不换进程

- **让构建继续跑。** 点击标签编号将会话设为常驻。关掉窗口再打开，仍是原来的 Shell、工作目录和环境变量。
- **用手机接着看。** 通过 SSH 连接 Windows 或 Linux 上的 [ReConsole](https://github.com/rede97/ReConsole)，接回空闲会话，上翻查看离开期间的输出。
- **快速切换工具。** `Ctrl+T` 打开 PowerShell、WSL、Git Bash、SSH 或串口，`Ctrl+Shift+R` 查找已运行的会话。

![从启动器选择本地 Shell、OpenSSH 主机或串口](docs/images/launcher.png)

**Remote 共享会话**需要客户端和主机都支持 [ReConsole v2 握手](docs/desktop.zh-CN.md#远程-reconsole)。普通 SSH 连接只需 SSH 服务。

[Windows 指南](docs/desktop.zh-CN.md) · [Android 指南](docs/ANDROID_CN.md) · [快捷键](docs/desktop.zh-CN.md#快捷键) · [从源码构建](docs/desktop.zh-CN.md#构建与打包) · [GPL-3.0-or-later](LICENSE) · [第三方声明](NOTICE)
