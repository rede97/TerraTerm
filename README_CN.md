<div align="center">
  <img src="assets/terraterm.png" alt="" width="72">
  <h1>TerraTerm</h1>
  <p><strong>关掉窗口，回来继续。</strong></p>
  <p>Windows 原生终端，集成本地 Shell、SSH 和串口，也能用 Android 手机接回远程会话。</p>
  <p><a href="https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe"><strong>Windows x64 安装包</strong></a> · <a href="https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-windows-x64.zip">便携版 ZIP</a> · <a href="https://github.com/rede97/TerraTerm/releases">全部版本</a> · <a href="README.md">English</a></p>
</div>

![TerraTerm 的多标签、会话侧栏和运行中的终端](docs/images/workspace.png)

## 换个窗口，不换进程

- **让构建继续跑。** 点击标签编号将会话设为常驻。关掉窗口再打开，仍是原来的 Shell、工作目录和环境变量。
- **补看离开期间的输出。** 分离后宿主继续保留回滚历史，重新接入时上翻即可按需加载。
- **快速切换工具。** `Ctrl+T` 打开 PowerShell、WSL、Git Bash、SSH 或串口，`Ctrl+Shift+R` 查找已运行的会话。

![从启动器选择本地 Shell、OpenSSH 主机或串口](docs/images/launcher.png)

## Android · 在手机上接着用

[下载签名 APK](https://github.com/rede97/TerraTerm/releases/download/android-v0.1.0/terraterm-android.apk) · [SHA-256 校验](https://github.com/rede97/TerraTerm/releases/download/android-v0.1.0/terraterm-android.apk.sha256) · [Android 0.1.0 发布说明](https://github.com/rede97/TerraTerm/releases/tag/android-v0.1.0)

<table>
  <tr>
    <td width="30%" align="center"><img src="docs/images/android-dashboard.zh-CN.png" width="210" alt="Android 概览预览，展示在线、协议受限和离线三种主机状态"></td>
    <td valign="middle">
      <p><strong>概览</strong><br>选择 Windows 或 Linux 主机，接回已分离的 Shell。切换到「我的会话」，只看当前由这台手机控制的终端。</p>
      <p><strong>终端</strong><br>点标题切换会话。两排辅助键提供 Esc、Ctrl 和方向键，也可以先在本地编辑命令，确认后再发送。</p>
      <p><strong>设置</strong><br>选择配色、调整键盘、管理本机 SSH 身份。私钥保存在 Android Keystore 中，不离开手机。</p>
      <p><sub>Android 10+ · Kotlin · Jetpack Compose · Material 3</sub></p>
    </td>
  </tr>
</table>

## 关掉窗口，为什么进程还在？

[ReConsole](https://github.com/rede97/ReConsole) 为每个会话启动独立的宿主进程。客户端断开后，宿主继续运行；重新连接时接回的是原进程，不会重新执行启动命令。

```mermaid
flowchart LR
    D["桌面端<br/>Rust · CPUI"] -->|本地| S["ReConsole SDK"]
    D -->|SSH| B["ReConsole<br/>桥接程序"]
    A["Android<br/>Kotlin 客户端"] -->|SSH| B
    B -->|v2| M["ReConsole<br/>管理器"]
    S -->|命名管道| W["Windows<br/>OpenConsole.exe"]
    M -->|命名管道| W
    M -->|Unix 套接字| L["Linux<br/>PTY 宿主"]
```

**兼容性：** Android 0.1.0 和桌面端 Remote 都通过 SSH 进行 [ReConsole v2 握手](docs/desktop.zh-CN.md#远程-reconsole)，无需额外开放端口。从 Android Beta 升级时，请同时更新远程桥接程序和正在运行的管理器。Windows 桌面端的普通 SSH 连接只需 SSH 服务。

**Remote 压缩：** TerraTerm 桌面端和 Android 端的标准方案是使用 ReConsole 提供的应用层 Zstd，无需开启 SSH zlib。默认的「自动」模式会在 SSH 已压缩下行数据时避免重复压缩。

[Windows 指南](docs/desktop.zh-CN.md) · [Android 指南](docs/ANDROID_CN.md) · [快捷键](docs/desktop.zh-CN.md#快捷键) · [从源码构建](docs/desktop.zh-CN.md#构建与打包) · [GPL-3.0-or-later](LICENSE) · [第三方声明](NOTICE)
