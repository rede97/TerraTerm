<div align="center">
  <h1><img src="assets/banner.png" alt="TerraTerm — One Terminal. Every Environment." width="100%"></h1>

  [English](README.md) · **简体中文**

  **Windows 原生终端。关掉窗口，回来继续。**

  [快速开始](#快速开始) · [会话与标签](#会话与标签) · [终端字体](#终端字体) · [快捷键](#快捷键) · [命令行](#命令行) · [构建与打包](#构建与打包)
</div>

TerraTerm 把本地 Shell、SSH 和串口放在同一个工作区。界面用 Rust 和 [CPUI](https://github.com/DEEIX-AI/cpui) 绘制，终端进程由 [ReConsole](https://github.com/rede97/ReConsole) 独立托管。你可以在一个标签跑构建，在另一个标签看日志，关掉窗口后再连回原来的进程。

- **本地终端**：发现已安装的 PowerShell、WSL、Git Bash 等 Shell，读取 Windows Terminal 配置，也可以把自定义命令与任意工作目录组合使用。
- **远程与设备**：通过 Windows OpenSSH 连接 `~/.ssh/config` 中的主机，或直接输入地址。串口支持终端、日志和 AT 指令模式。
- **界面与输入**：提供中英文界面、Cursor Mono 和 VS Code Dark 两套主题，支持字体回退顺序、实时预览和中文输入法候选窗定位。

## 快速开始

当前版本面向 **Windows x64**，从源码构建。需要 Git、Rust stable（MSVC 工具链）和 Visual Studio 的「使用 C++ 的桌面开发」组件。以下命令在 PowerShell 中运行。

```powershell
git clone https://github.com/rede97/TerraTerm.git
cd TerraTerm
cargo build --locked --bins
```

Cargo 会获取固定版本的 ReConsole SDK，但**不会构建终端宿主**。将 ReConsole 提供的持久版 `OpenConsole.exe` 和 `LICENSE-Microsoft-Terminal` 放到 `target\debug\`，与 `terraterm.exe`、`terraterm-serial.exe` 同目录。不要使用 Windows 系统自带的同名文件，也不要替换系统文件。

<details>
<summary>还没有 OpenConsole.exe？从 ReConsole 获取</summary>

如果已安装并登录 [GitHub CLI](https://cli.github.com/)，可以从 [ReConsole 的 Windows 构建](https://github.com/rede97/ReConsole/actions/runs/51327690529) 下载 x64 便携包，校验后只解出宿主和许可：

```powershell
gh run download 51327690529 -R rede97/ReConsole -n windows-x64 -D target\reconsole
$zip = 'target\reconsole\reconsole-windows-x64.zip'
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne 'E3D37E32452C09D0AED0A9D32BC66A9617E3520F0B83ACBC232C5761E3F7048E') {
    throw 'ReConsole 便携包校验失败'
}
tar.exe -xf $zip -C target\debug OpenConsole.exe LICENSE-Microsoft-Terminal
```

Actions 构建产物有保留期限。如果链接已过期，可从 [ReConsole Releases](https://github.com/rede97/ReConsole/releases) 获取匹配架构的完整便携包，或按 [Windows 宿主构建说明](https://github.com/rede97/ReConsole/tree/6126245e4bfa84cc4566eb6ff5052e6c61308f7a/hosts/reconsole-tty-windows) 从源码构建。

</details>

```powershell
.\target\debug\terraterm.exe
```

首次启动默认打开命令提示符。点顶栏 `+` 新建默认终端，点旁边的下拉箭头选择其他 Shell、SSH 或串口。按 `Ctrl+,` 可以修改默认终端。

## 工作目录和终端配置

在新建标签的下拉菜单中点「新建配置…」，或进入「设置 → 配置」，两处使用同一个编辑器。只需填写名称和命令，例如名称和命令都填 `omp`。工作目录在启动时选择，不保存在自定义配置中。也可以先复制自动发现的配置再编辑。

点「打开文件夹…」（`Ctrl+Shift+O`），选择目录，再选择本地终端配置。下次在下拉菜单中点最近的文件夹可沿用上次的配置，点右侧 `>` 可换用其他配置或从历史中移除该目录。旧版自定义配置里的工作目录会迁移到此列表。

右键点击 Windows 任务栏图标，可在新窗口重新打开 `reconsole - omp` 这样的组合。快捷方式按名称查找最新配置，不保存命令行。需要 Windows 允许在跳转列表中显示最近打开的项目。

## 会话与标签

想试试持久会话？在默认命令提示符里执行 `set TERRA_DEMO=hello`，直接关闭**窗口**，再打开 TerraTerm，执行 `echo %TERRA_DEMO%`。如果看到 `hello`，就连回了刚才的进程。

| 操作 | 进程 | 下次启动 |
| --- | --- | --- |
| 关闭窗口，保留普通标签 | 留在后台 | 默认自动重连，并恢复标签顺序和活动标签 |
| 按 `Ctrl+]` 或选择「分离」 | 留在后台 | 不自动打开，可从会话列表手动重连 |
| 点标签 `×`，选择「终止」 | 终止 | 不恢复 |
| 关闭含临时标签的窗口 | 询问是终止临时会话还是全部分离 | 临时标签不自动恢复 |

自动重连可以在「设置 → 通用」关闭。它只连接仍在运行、身份匹配且未被其他窗口占用的会话，不重新执行已退出的命令，也不能让进程跨系统重启存活。

在「设置 → 通用」开启「便捷标签确认」后，点击标签 × 不再弹窗，左侧按钮为「分离」，原 × 位置的红色按钮为「终止」。按 `Esc` 或点击其他位置取消。两种模式下都可按住 `Alt` 点击 × 直接终止，或按住 `Ctrl` 点击 × 直接分离。可在「设置 → 快捷键」修改或取消绑定。

**整理标签**：横向拖动标签调整顺序。按 `Ctrl` 点选多个标签，或按 `Shift` 选择连续范围，再一起拖动。按 `Esc` 取消拖动。分屏暂时关闭，原有分栏中的会话以单栏标签形式恢复。

## 终端字体

「设置 → 外观 → 配色方案」包含 TTerm 的全部 13 套配色。可跟随界面皮肤，也可单独选择终端配色。复制已有方案或从当前配色新建，可修改前景、背景、光标、光标文字、选区及 16 种 ANSI 颜色，保存后已打开的标签同步更新。

在「设置 → 外观」中，「界面字号」只调整标签栏、菜单和设置的文字，不改变终端网格。恢复默认后跟随系统。「终端字号」单独调整终端内容和字体预览。

在「终端布局」中可以设置四边内边距（0–10 px，默认 2 px）。默认「向下对齐」，将不足一行的空白留在顶部；「向上对齐」则留在底部。切换对齐方式不改变终端行数。

如果再显示一行所差的高度不超过行高的 10%，且对侧内边距足够，终端会借用这部分内边距补齐一行。例如，20.9 行可补到 21 行。向上对齐时借底部，向下对齐时借顶部，列数不变。

将「终端对齐」设为「向下对齐」后，可开启「顶部补行」，用顶部空隙显示上一行的下半部分。窗口能放下 20.5 行时，终端仍上报 20 行。没有历史记录或进入备用屏（如 Vim、btop）时，顶部留白，网格仍然向下对齐。

打开「设置 → 外观 → 字体族」，点击添加或移除字体，拖动已选字体调整优先级。首项决定终端网格，缺字时按顺序回退，最后由 CPUI 选择平台字体。预览与终端共用渲染器，点击「应用」即可更新已打开的标签，不会重启终端进程。

内置 [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono)，采用 [SIL 开放字体许可](assets/fonts/OFL.txt)。如需指定中文或其他文字的字形，可将本地语言字体加入列表。

预览末行用于检查 Nerd Font 图标。如果有缺字，安装 [Nerd Font](https://www.nerdfonts.com/font-downloads) 后重启 TerraTerm，搜索 `Nerd` 并将字体加入列表。

## 快捷键

在「设置 → 快捷键」中搜索命令，点击对应的按键后录入新组合，按 `Enter` 保存或 `Esc` 取消。按 `Backspace` 或 `Delete` 清空绑定。保存后立即生效。

| 默认快捷键 | 操作 |
| --- | --- |
| `Ctrl+Shift+P` | 打开命令面板 |
| `Ctrl+T` | 选择新终端类型 |
| `Ctrl+Shift+O` | 选择文件夹及终端配置 |
| `Ctrl+P` / `Ctrl+Tab` | 按名称或序号切换标签 / 切回最近使用的标签 |
| `Ctrl+Shift+R` | 查看和重连 ReConsole 会话 |
| `Ctrl+Shift+F` | 查找终端内容 |
| `Ctrl+W` / `Ctrl+]` | 选择终止或分离 / 直接分离 |
| `Ctrl+,` | 打开独立设置窗口 |
| `F11` / `Shift+F11` | 全屏 / 禅模式 |

## 命令行

在 `terraterm.exe` 所在目录运行：

```powershell
.\terraterm.exe                         # 恢复上次工作区
.\terraterm.exe --new                   # 跳过恢复，新开默认终端
.\terraterm.exe --cwd C:\Windows        # 在指定目录启动
.\terraterm.exe --cwd "C:\work tree\reconsole" --profile omp
.\terraterm.exe --instance work         # 使用独立的会话命名空间
.\terraterm.exe --attach build          # 连接已有的 build 会话
.\terraterm.exe -- powershell.exe -NoLogo
.\terraterm.exe --ssh user@example.com
```

`-- PROGRAM ...` 和 `--ssh` 创建临时标签。临时只表示不自动恢复，**不表示不留记录**。ReConsole 会保存启动参数，请勿把密码、令牌或私钥内容写入命令行。SSH 认证交给 OpenSSH 处理。

设置与窗口布局保存在 `%LOCALAPPDATA%\TerraTerm\`。界面中的更新选项尚未启用。

## 构建与打包

```powershell
cargo check --locked --all-targets
cargo test --locked --lib --bin terraterm
cargo build --locked --release --bins
```

运行 Release 版本时，同样把持久宿主和许可放入 `target\release\`。制作 x64 便携包时，在 Git Bash 中使用 [打包脚本](tools/package.sh)，传入来自可信构建的**独立宿主包** `reconsole-tty-windows-x64.zip` 及其 SHA-256，而不是上面提到的完整便携包。产物位于 `target/dist/`。

### 发布前终端测试（按需运行）

在 Windows 桌面安装 [Bun](https://bun.sh/)，构建 TerraTerm 并将持久版 OpenConsole 放在程序旁边。无需 `bun install`，日常测试默认跳过，发布包不包含 Bun 或动画素材。

```powershell
bun tools/terminal/check.js
bun tools/terminal/check.js --visual
bun tools/terminal/check.js --system
cargo test --locked --lib terminal_taskbar_feedback -- --ignored
```

默认测试 `target\release\terraterm.exe`，可加 `--debug` 或 `--exe "路径\terraterm.exe"` 指定其他版本。自动检查时请保持测试窗口可见、无遮挡。脚本通过 OpenConsole 在独立实例的临时标签中运行，检查窗口标题、标签进度条的颜色和长度、状态清除及 gostty 画面变化。Rust 检查验证任务栏状态和闪烁请求，不读取 Explorer 的实际画面。

`--visual` 用于目视检查。切换到英文输入，按 `A` 播放 gostty，`空格` 暂停或继续，`N` 下一项，`R` 重播，`Q` 退出。`0`–`7` 依次停在空闲、进度、错误、忙碌、暂停、成功、失败、无退出码结束。让它自动播放并切换到其他窗口，观察任务栏闪烁。

按 `T` 循环测试 OSC 0 和 OSC 2 标签标题：中文、同一段文字配两个不同的 Nerd Font 图标、清空复原。自动测试也会检查进度显示期间的标题变化。动态标题只用于显示，不修改已保存的配置或会话名称。

OSC 9;4 控制进度。OSC 133 命令结束后，标签进度条消失，标题显示结果，任务栏成功时以系统正常进度色满格显示、失败时红色满格、无退出码时清空。进度达到 100% 本身不触发完成提醒。

`--system` 打开来自 ReConsole 的系统监视器。调整窗口大小，检查面板边框、实时指标、波形动画、中日韩文字、组合字符和 Nerd Font 图标。按 `Q` 或 `Ctrl+C` 退出。仅测试实例将本机已安装的 `JetBrainsMono NFM` 和 `Symbols Nerd Font Mono` 用作回退，不修改你的设置。没有 Nerd Font 时，图标可能显示为方框。

Windows、Linux、macOS 均可用 `bun tools/terminal/check.js --portable` 检查四种网格尺寸，无需图形界面或 OpenConsole。也可直接在现有终端运行 `bun tools/terminal/system-tui.ts` 或 `bun tools/terminal/demo.js`。输出单帧用 `bun tools/terminal/system-tui.ts --once --cols 80 --rows 24`。跨平台的是测试脚本，不代表 TerraTerm 已移植到 Linux、macOS。

### CPU 渲染性能诊断

默认构建不包含性能计数器。运行 `cargo build --locked --release --features perf-counters --bin terraterm` 编译诊断版本。终端活动时约每秒写入一次 `%LOCALAPPDATA%\TerraTerm\perf-<进程号>.log`，退出时写入最后一组。单文件每 3,600 组从头覆盖，不记录按键或终端文本。

比较 `wheels`（滚轮输入批次）与 `reports`（发给应用的滚轮事件）、`changed_rows`（变化行）与 `painted_rows`（实际重绘行，含缓冲区修复）。`frame`、`layout`、`paint`、`update`、`write` 分别记录整帧、布局、绘制、输出处理和输入写入的平均与最大耗时，单位为微秒。`wheel_to_output_proxy` 是从上报滚轮到**任意标签**下一次收到输出的间隔，并非 SSH 往返延迟或画面显示延迟。日常使用时去掉该 feature 重新构建即可。

## 致谢与许可

TerraTerm 延续 [TTerm](https://github.com/rede97/tterm) 的界面设计，基于 [ConView](https://github.com/rede97/conview) 的终端视图，并借鉴 [WinC](https://github.com/DEEIX-AI/Winc) 的渲染和标签交互。

项目采用 [GPL-3.0-or-later](LICENSE)。第三方代码与许可见 [NOTICE](NOTICE)、[TTerm 许可](LICENSE-TTerm) 和 [Apache-2.0](LICENSE-Apache-2.0)。重新分发 `OpenConsole.exe` 时须一并保留微软许可。
