# TerraTerm Windows 使用指南

[首页](../README_CN.md) · [English](desktop.md) · [快速开始](#快速开始) · [会话与标签](#会话与标签) · [快捷键](#快捷键) · [命令行](#命令行) · [构建与打包](#构建与打包)

TerraTerm 把本地 Shell、SSH 和串口放在同一个工作区。界面用 Rust 和 [CPUI](https://github.com/DEEIX-AI/cpui) 绘制，终端进程由 [ReConsole](https://github.com/rede97/ReConsole) 独立托管。你可以在一个标签跑构建，在另一个标签看日志，关掉窗口后再连回原来的进程。

- **本地终端**：发现已安装的 PowerShell、WSL、Git Bash 等 Shell，读取 Windows Terminal 配置，也可以把自定义命令与任意工作目录组合使用。
- **远程与设备**：使用本机 OpenSSH 或内建 russh 连接主机。串口支持 Term 终端和 RAW 文本模式。
- **界面与输入**：提供中英文界面以及 Cursor Mono、VS Code Dark 和 Terra 浅色主题，支持字体回退顺序、实时预览和中文输入法候选窗定位。

## 快速开始

下载 [Windows x64 安装包](https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe)，核对 [SHA-256 校验值](https://github.com/rede97/TerraTerm/releases/latest/download/terraterm-setup-x64.exe.sha256)后运行。从开始菜单打开 TerraTerm。安装包与便携 ZIP 均包含配套的 `reconsole.exe`、`luncher.exe` 和持久版 `OpenConsole.exe`，不需要 `conpty.dll`。安装不会自动开启共享或自启。

安装时可选择添加「在此处打开 TerraTerm」。在资源管理器里右键文件夹、目录空白处或盘符，即可在该目录启动默认终端，不恢复旧标签。Windows 11 可在「显示更多选项」中找到该命令。重新运行安装包可修改此选项。

安装版启动时自动检查 GitHub，持续运行期间每天检查一次。新版本会在后台下载，与 GitHub 发布资产的 SHA-256 核对一致后，在最后一个窗口关闭时静默安装，无需确认。若其他窗口、已分离的会话或随附的 ReConsole 服务仍在占用文件，安装将延后到下次空闲退出，不会强关会话或重启电脑。「设置 → 通用 → 更新」可查看当前通道、状态或立即检查。便携版只提供手动检查和下载链接。

**稳定版**不会收到测试版。想试用 **Beta**，请手动安装一次[预发布版本](https://github.com/rede97/TerraTerm/releases)，例如 `v0.2.0-beta.1`。之后自动跟进新版 Beta；同版本或更高版本的正式版发布后，自动回到稳定版通道。

0.1.0 等没有更新功能的旧版本需要先手动升级一次。升级或卸载前请先保存工作并关闭 TerraTerm。文件仍被占用时，交互式安装和卸载程序会列出当前 Windows 登录用户在此安装目录下可核实的服务、会话（含已分离会话）和 SSH 连接数。可以自行关闭后点「重新检测」，也可以取消。

**「全部结束并继续」会终止会话中的程序，未保存的数据可能永久丢失。** 勾选风险确认后才能执行。安装程序先结束已确认的本地会话，再停止随附的管理服务，不处理其他安装目录或远程主机。会话发生变化或文件仍被占用时，不会继续替换。旧版卸载器或无法核实的会话需要手动处理。卸载会保留设置。

<details>
<summary>从源码构建</summary>

需要 Git、Rust stable（MSVC 工具链）和 Visual Studio 的「使用 C++ 的桌面开发」组件。以下命令在 PowerShell 中运行。

```powershell
git clone https://github.com/rede97/TerraTerm.git
cd TerraTerm
cargo build --locked --bins
```

当前开发版需要相邻的 `../console_test` 中配套的 ReConsole SDK、服务和宿主。构建 TerraTerm **不会构建这些程序**。按 ReConsole 的构建说明生成持久版 `OpenConsole.exe`、`reconsole.exe` 和 `luncher.exe`，将它们与 `LICENSE-Microsoft-Terminal` 放到 `target\debug\`，与 `terraterm.exe` 同目录。不要使用或替换系统同名文件。

```powershell
.\target\debug\terraterm.exe
```

</details>

首次启动默认打开命令提示符。点顶栏 `+` 新建默认终端，点旁边的下拉箭头选择本地 Shell、本地 OpenSSH 或本地串口。三类终端都由本机 ReConsole 托管，远端只需提供 SSH 服务。主机别名旁显示本地 SSH 配置中的 `用户@地址:端口`，连接时仍将别名交给 OpenSSH 解析。按 `Ctrl+,` 可以修改默认终端。

## SSH 与串口

在新建标签菜单或**设置 → SSH → TerraTerm · ssh.json** 中点击「新增 SSH 主机」，填写别名、地址、用户名和端口，可选私钥文件及端口转发。也可直接编辑 `%LOCALAPPDATA%\TerraTerm\ssh.json` 后刷新。只读的 OpenSSH 主机可以复制为自己的配置。TerraTerm 不改写 `~/.ssh/config`，也不保存密码。默认由本机 OpenSSH 连接；按住 **Shift** 选择主机改用内建 russh。首次连接请核对主机指纹。内建连接的标签数字为六边形，不能常驻或分离。需要 ProxyJump 等高级配置时请用 OpenSSH。

在 russh 标签中按 `Ctrl+Shift+L`、点击搜索左侧的双向箭头或点击标签数字打开转发面板。`Tab` 切换本地与远程。输入 `8080:127.0.0.1:80`（可简写为 `8080:80`），按 `Enter` 添加。留空时用 ↑ / ↓ 选择规则，连按两次 `Del` 移除，`Esc` 取消。修改仅对当前连接生效。

在**设置 → 串口**选择默认模式，点击新建标签菜单中的 COM 口即可连接。配置不绑定设备。选择 **Term** 时，由 OpenConsole 解析 VT，接管输入、回车和显示，适合 Linux、U-Boot 和全屏程序。

选择 **RAW** 后可选 **Log**（为单独的 LF 补 CR）、**AT**（逐行编辑并回显，回车发送 CRLF）或自定义配置。RAW 按配置处理文本，不解析 VT 控制序列，不是二进制透传。共享模板在此作为 RAW 配置使用，选择模板会载入其中的通信参数。

在串口标签中点击搜索左侧的 USB 图标，或从命令面板选择「串口参数」，即可在线调整。切换 Term / RAW 不改变波特率、帧格式或流控，切回 RAW 可恢复原来的输入和换行设置。临时调整不改写默认值、共享模板或历史。重连恢复运行中的屏幕；启动历史只复用初始参数，不重放设备数据。

## 工作目录和终端配置

自定义 Shell 和串口配置保存在 ReConsole。同一主机、用户和命名空间下的客户端共用这些模板。首次启动会迁移本地 Shell 配置；同名异内容时加编号，不覆盖。每次启动都是独立会话。自动发现的终端、默认选择和 SSH 列表不共享。

在「设置 → 配置」或「设置 → SSH」关闭某一项的开关，可从本客户端的下拉菜单和命令面板隐藏它。重新启用即可恢复，不删除模板、历史或会话。默认 Shell 被禁用时，`+` 使用第一个启用项；全部禁用时打开配置页。

在新建标签的下拉菜单中点「新建配置…」，或进入「设置 → 配置」，两处使用同一个编辑器。只需填写名称和命令，例如名称和命令都填 `omp`。工作目录在启动时选择，不保存在自定义配置中。也可以先复制自动发现的配置再编辑。

点击本地 Shell 右侧的文件夹图标，或在 `Ctrl+T` 面板选中 Shell 后按 `Tab` 或 `Ctrl+Enter`，在 Windows 资源管理器式对话框中通过侧栏、地址栏或搜索选择目录并启动。点击名称或按 `Enter` 仍直接启动。点击「打开文件夹…」（`Ctrl+Shift+O`）可先选目录再选配置；点击它右侧的箭头则打开启动历史。

点击顶栏最左侧的侧栏按钮或按 `Ctrl+Shift+B`。侧栏默认悬浮，不改变终端尺寸；点图钉可固定在终端旁。再次点击侧栏按钮可收起。**Local** 显示同一用户、同一命名空间的运行会话和启动历史。`Ctrl+Shift+R` 仍可快速搜索会话和历史；`Ctrl+Shift+H` 只搜索历史。按 `↑`/`↓` 选择，`Enter` 打开，`Esc` 退出。

点击 **Session** 数量右侧的 `+` 打开创建面板。在 **History** 条目上悬停可查看完整路径，点击条目按原配置启动，点击右侧箭头可在原主机、原目录重新选择终端，串口记录则保留原设备。点 `×` 只移除该条，点垃圾桶并确认只清空相应主机的启动历史，不会结束会话。终端窗口最小为 720 × 480 逻辑像素。

会话行显示终端标题和工作目录。终端未上报目录时显示启动目录。点击左侧状态图标查看配置、命令、目录、宿主 PID 和运行时间；旧版宿主未上报的字段会标明。配置名按现有模板匹配，不是启动时的历史快照。会话行的 × 需要确认才会终止进程，所有连接都会断开。历史行的 × 只删除这一项。内建 russh 的 × 只断开连接。

同一应用的会话会定位到原窗口。其他客户端占用的会话以只读文本快照持续更新，不发送输入、不调整对方窗口尺寸，也不回放滚动历史。原客户端分离后，点击只读标签旁的眼睛尝试接入；不会强制抢占。关闭只读视图或远程标签不会终止宿主。内建 russh 不由 ReConsole 托管，不能共享。

Windows 上共享会话需要相同的用户、登录会话、权限级别和受信宿主路径。若 ReConsole 单独安装，可在启动 TerraTerm 前将环境变量 `TERRATERM_RECONSOLE_DIR` 设为受信任的 ReConsole 安装目录（含持久版 `OpenConsole.exe` 的本机绝对路径）。该目录会替代内置宿主，不能混用两个目录。请先处理旧目录中仍在运行的会话。

### 远程 ReConsole

侧栏图钉旁的服务器图标可打开本机「设置 → 服务」。如果管理器没有运行，Remote 请求会自动拉起它，无须额外登录 ReConsole。**通过 SSH 登录此账户的客户端可以管理该实例的全部会话，并以你的身份启动程序。**

「登录时启动」是可选项，用于登录 Windows 时在后台启动管理器，不会打开 TerraTerm。停止或重启管理器会断开客户端，但不会结束托管的终端。下一次 SSH 连接仍可自动启动服务。

「活动 SSH 客户端」显示客户端自报的名称、应用、平台和通道数。这些标签不是认证凭据。「设置 → 通用 → SSH 客户端」中可修改客户端名称，留空时默认为 `desktop-计算机名-terraterm`。

**被访问的电脑**需要运行 SSH 服务端。Windows 安装程序会自动将安装目录加入当前用户的 `PATH`；使用便携版时请自行将可信目录加入 SSH 登录账户的 `PATH`。在新建的 SSH 会话中执行 `where.exe reconsole.exe`，核对最先找到的版本，尤其是同时安装了独立版 ReConsole 时。

**Remote → 添加远程主机** 只允许选择已保存且启用的主机。选择主机，填写服务名（默认 `default`），点击「添加并连接」。通过 SSH 登录即可访问远端 ReConsole。确认非交互 SSH 环境的 `PATH` 中可以找到 `reconsole`。

桌面端和 Android 的主机列表按主机名、SSH 地址、状态和实例名分三行显示。「协议受限」表示已连接，但部分功能不可用。桌面端将鼠标悬停在主机行上，Android 打开「主机详情」，即可查看软件版本、协商协议和受限原因。

SSH 登录后、发送操作前先进行 ReConsole 握手。当前支持 **协议 v2.0**：主版本相同则采用较低的次版本和双方共有的功能。主版本不同或旧服务不支持握手时拒绝接入，不会自动重试启动命令。请升级较旧的一端；远端需同时更新桥接程序和管理器，并重启对应管理器。

展开主机，点击 **Session → +**。Linux 上直接按 `Enter`，即可在远端主目录启动该账户的默认 Shell，不可用时使用 `/bin/sh`，无需预先创建配置。面板还会列出主机上检测到的 Bash、Zsh、`omp` 等程序。选中程序按 `Tab` 或 `Ctrl+Enter` 浏览远端目录，也可用「打开文件夹…」先选目录。输入绝对路径或 `~/project`，按 `Enter` 可直接转到该目录。

「新建远端配置…」把程序和参数保存在所选主机的服务实例上。按 `F2` 或点击铅笔编辑已保存的 Shell 配置。目录在启动时选择，不写进配置。服务 `PATH` 以外的程序可填写远端绝对路径。请勿把密码或令牌放进参数。

**Remote 统一使用内建 russh**，从 `ssh.json` 或 `~/.ssh/config` 选择主机都不需要本机安装 OpenSSH 客户端。首次登录请逐一核对目标主机和跳板机的指纹。TerraTerm 单独保存可信主机密钥，因此用 OpenSSH 连过的主机也可能再次提示确认。支持私钥、SSH Agent、密码和交互式认证，不保存密码。

SSH config 只作为配置来源。TerraTerm 读取 `HostName`、`User`、`Port`、`IdentityFile`、本地 `Include` 文件和 `ProxyJump` 跳板链，不执行 `ProxyCommand` 或 `Match exec`。需要跳板时请使用 `ProxyJump`。Remote 不会启用配置中的端口转发规则。

相同登录身份和路径的窗口、标签与列表复用 SSH 连接。最后一个通道关闭后空闲 60 秒断开。断线后重新打开主机即可连接，不会自动重放操作。关闭远程标签不会停止远端托管的会话。

远程交互标签优先显示程序设置的标题。重连直接恢复当前画面和标题，不重放旧命令。升级前已运行的会话仍使用原宿主。

若希望今后免输 SSH 登录密码，展开主机，选择「安装 SSH 公钥」，核对目标账户和指纹后确认。只发送公钥，私钥留在本机。**公钥可用于登录整个 SSH 账户，不限于 ReConsole。** 之后由 SSH 使用对应私钥认证。要撤销访问，请从主机账户的 `authorized_keys` 删除该公钥并关闭已有连接。

展开主机查看会话和历史，点击历史项会在该主机上启动新会话。按住 Shift 点击空闲会话可只读查看，不占用输入。收起主机只停止列表订阅。移除主机不会删除 SSH 公钥。

### 回滚历史

本机在「设置 → 服务 → 服务回滚历史」中设置。远端在 **Remote** 展开目标主机，点击钥匙旁的齿轮。每个服务实例分别设置，默认 10,000 行，最多 100,000 行，设为 0 关闭宿主回滚。只对新建会话生效，包括从启动历史新开的会话；重连原会话不会更改其上限。

Windows 和 Linux 宿主保留滚出主屏的行，分离期间也继续记录。向上滚动时按需读取，重新连接后只使用宿主仍保留的历史，不拼接旧的客户端缓存。重绘和调整窗口大小不会被录制成逐帧回放。遇到特别长或样式复杂的输出，宿主可能因内存限制提前淘汰最早的行。全屏程序可能自行处理滚动。

「设置 → 通用 → 本地回滚行数」用于内建 SSH、旧宿主和未启用宿主分页的连接。它只保存本次连接收到的内容，不能找回断线期间的输出。

### 本地会话和历史快捷操作

选中当前窗口或已分离的运行中会话，按 `Del` 将该行标红，再按一次 `Del` 才会终止进程。`Esc`、改变选择或修改搜索会取消确认。其他窗口占用的会话不能在这里终止。

选择历史记录会在原目录用原命令**新开实例**。点 `>` 或按 `Tab` 在同一目录换用其他 Shell，`Esc` 返回原列表。点 `×` 或按 `Del` 移除一条记录，按 `Ctrl+Shift+Delete` 后按 `Enter` 确认清空。`F5` 刷新列表。移除历史不会停止进程。旧版 TerraTerm 自动命名的注册在确认退出后才回收。

历史按完整命令参数和初始目录，或串口参数和 COM 设备去重，不以配置名区分。重命名、修改或删除模板不影响已有历史。串口历史按 `Tab` 可调整参数再启动。`-- PROGRAM`、未保存配置的试运行和 SSH 不写入历史。Windows 任务栏跳转列表使用 `--recent ID`，不传递命令行。

## 会话与标签

除内建 russh 外，新终端由 ReConsole 托管，默认未标记。点击**标签数字**设为常驻，方框会变成左上带白色太阳的灰蓝色地球。再点一次取消常驻。切换状态不会重启进程或改变启动历史。

右键标签可查看会话详情、复制、移动到新窗口、分离或终止会话。「移到新窗口」保留原会话、屏幕和常驻状态，串口和内建 SSH 不重连。「复制标签」用原命令和初始目录新建会话；复制串口时选择其他设备；复制 russh 时重新认证，不复制已占用的转发监听。内建 SSH 不能分离或常驻。

在命令提示符里执行 `set TERRA_DEMO=hello`，点数字设为常驻，关闭**窗口**，再打开 TerraTerm，执行 `echo %TERRA_DEMO%`。如果看到 `hello`，就连回了刚才的进程。

| 操作 | 进程 | 下次启动 |
| --- | --- | --- |
| 关闭只有常驻标签的窗口 | 留在后台 | 默认自动重连，并恢复标签顺序和活动标签 |
| 关闭含未标记标签的窗口 | 「终止未标记会话」只结束未标记的进程；「全部分离」将所有会话设为常驻 | 默认重连保留下来的会话 |
| 点击常驻标签的断链图标、按 `Ctrl+]` 或选择「分离」 | 自动设为常驻，移除标签 | 从会话列表手动重连 |
| 按住 `Alt`，断链变为红色 `×` 后点击，或选择「终止」 | 终止 | 不恢复 |

自动重连可以在「设置 → 通用」关闭。它只连接仍在运行、身份匹配且未被其他窗口占用的会话，不重新执行已退出的命令，也不能让进程跨系统重启存活。

在「设置 → 通用」开启「便捷标签确认」后，点击标签 × 不再弹窗，左侧按钮为「分离」，原 × 位置的红色按钮为「终止」。按 `Esc` 或点击其他位置取消。两种模式下都可按住 `Alt` 点击 × 直接终止，或按住 `Ctrl` 点击 × 直接分离。可在「设置 → 快捷键」修改或取消绑定。

**整理标签**：横向拖动标签调整顺序。按 `Ctrl` 点选多个标签，或按 `Shift` 选择连续范围，再一起拖动。拖出窗口可拆成新窗口，拖到同一应用的另一窗口标签栏可合并。`Ctrl+Shift+N` 在同一应用内新建窗口。按 `Esc` 取消拖动。不支持跨进程拖放。

## 终端字体

在「设置 → 外观」选择「Terra 浅色」可切换到暖白界面。开启「显示终端来源」后，标签栏的空白拖动区会显示当前连接类型和主机名或串口号。远程 ReConsole 标签使用青蓝色圆形数字标，内建 russh 使用同色六边形。

「配色方案」包含 Terra Light 和 TTerm 的全部 13 套配色。可跟随界面皮肤，也可单独选择终端配色。复制已有方案或从当前配色新建，可修改前景、背景、光标、光标文字、选区及 16 种 ANSI 颜色，保存后已打开的标签同步更新。

在「设置 → 外观」中，「界面字号」只调整标签栏、菜单和设置的文字，不改变终端网格。恢复默认后跟随系统。「终端字号」单独调整终端内容和字体预览。

在「终端布局」中可以设置四边内边距（0–10 px，默认 2 px）。默认「向下对齐」，将不足一行的空白留在顶部；「向上对齐」则留在底部。切换对齐方式不改变终端行数。

如果再显示一行所差的高度不超过行高的 10%，且对侧内边距足够，终端会借用这部分内边距补齐一行。例如，20.9 行可补到 21 行。向上对齐时借底部，向下对齐时借顶部，列数不变。

将「终端对齐」设为「向下对齐」后，可开启「顶部补行」，用顶部空隙显示上一行的下半部分。窗口能放下 20.5 行时，终端仍上报 20 行。没有历史记录或进入备用屏（如 Vim、btop）时，顶部留白，网格仍然向下对齐。

打开「设置 → 外观 → 字体族」，点击添加或移除字体，拖动已选字体调整优先级。首项决定终端网格，缺字时按顺序回退，最后由 CPUI 选择平台字体。预览与终端共用渲染器，点击「应用」即可更新已打开的标签，不会重启终端进程。

内置 [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono)，采用 [SIL 开放字体许可](../assets/fonts/OFL.txt)。如需指定中文或其他文字的字形，可将本地语言字体加入列表。

预览末行用于检查 Nerd Font 图标。如果有缺字，安装 [Nerd Font](https://www.nerdfonts.com/font-downloads) 后重启 TerraTerm，搜索 `Nerd` 并将字体加入列表。

## 快捷键

在「设置 → 快捷键」中搜索命令，点击对应的按键后录入新组合，按 `Enter` 保存或 `Esc` 取消。按 `Backspace` 或 `Delete` 清空绑定。保存后立即生效。

在终端内，**右键**有选区时复制并取消选中，无选区时粘贴系统剪贴板；`Shift + 右键` 打开菜单。**中键默认关闭**。在「设置 → 快捷键」搜索「鼠标」，可为中键、右键及各自搭配 `Shift`、`Ctrl` 或 `Alt` 的操作分别选择行为。选择「粘贴上次选中内容（Linux）」后，同一窗口中的标签共享最近一次选中的文本，不会覆盖系统剪贴板。Vim、tmux 等程序启用鼠标上报时，普通点击交给程序，按住 `Shift` 可使用本地操作。

| 默认快捷键 | 操作 |
| --- | --- |
| `Ctrl+Shift+P` | 打开命令面板 |
| `Ctrl+T` | 选择新终端类型 |
| `Ctrl+Shift+O` | 选择文件夹及终端配置 |
| `Ctrl+P` / `Ctrl+Tab` | 按名称或序号切换标签 / 切回最近使用的标签 |
| `Ctrl+Shift+B` | 展开或收起侧边栏 |
| `Ctrl+Shift+R` | 运行中的会话和启动历史 |
| `Ctrl+Shift+H` | 最近启动 |
| `Ctrl+Shift+F` | 查找终端内容 |
| `Ctrl+Shift+L` | 当前内建 russh 连接的端口转发 |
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

`-- PROGRAM ...` 和 `--ssh` 打开的标签也可随时设为常驻。ReConsole 会保存启动参数，请勿把密码、令牌或私钥内容写入命令行。SSH 认证交给 OpenSSH 处理。

设置与窗口布局保存在 `%LOCALAPPDATA%\TerraTerm\`。

## 构建与打包

```powershell
cargo check --locked --all-targets
cargo test --locked --lib --bin terraterm
cargo build --locked --release --bins
```

运行 Release 版本时，把相同的运行文件放入 `target\release\`。在 Git Bash 中执行 `bash tools/package.sh PATH/reconsole-tty-windows-x64.zip SHA256 --installer`，传入可信的宿主包及其 SHA-256。脚本从同一份 ReConsole 源码构建管理器，并下载和校验固定版本的便携 Inno Setup 编译器。安装包和便携 ZIP 均生成在 `target/dist/`，省略 `--installer` 只生成 ZIP。CI 使用路径依赖发布时须提供配套的 `reconsole_rev` 完整提交号，并用 `core_rev` 指定支持控制台标题的 Core SDK 提交。

### 发布前终端测试（按需运行）

在 Windows 桌面安装 [Bun](https://bun.sh/)，构建 TerraTerm 并将持久版 OpenConsole 放在程序旁边。无需 `bun install`，日常测试默认跳过，发布包不包含 Bun 或动画素材。

```powershell
bun tools/terminal/check.js
bun tools/terminal/check.js --visual
bun tools/terminal/check.js --system
cargo test --locked --lib terminal_taskbar_feedback -- --ignored
```

默认测试 `target\release\terraterm.exe`，可加 `--debug` 或 `--exe "路径\terraterm.exe"` 指定其他版本。自动检查时请保持测试窗口可见、无遮挡。脚本通过 OpenConsole 在独立实例中运行，检查窗口标题、标签进度条的颜色和长度、状态清除及 gostty 画面变化。Rust 检查验证任务栏状态和闪烁请求，不读取 Explorer 的实际画面。

`--visual` 用于目视检查。切换到英文输入，按 `A` 播放 gostty，`空格` 暂停或继续，`N` 下一项，`R` 重播，`Q` 退出。`0`–`7` 依次停在空闲、进度、错误、忙碌、暂停、成功、失败、无退出码结束。让它自动播放并切换到其他窗口，观察任务栏闪烁。

按 `T` 循环测试 OSC 0 和 OSC 2 标签标题：中文、同一段文字配两个不同的 Nerd Font 图标、清空复原。自动测试也会检查进度显示期间的标题变化。动态标题只用于显示，不修改已保存的配置或会话名称。

OSC 9;4 控制进度。OSC 133 命令结束后，标签进度条消失，标题显示结果，任务栏成功时以系统正常进度色满格显示、失败时红色满格、无退出码时清空。进度达到 100% 本身不触发完成提醒。

`--system` 打开来自 ReConsole 的系统监视器。调整窗口大小，检查面板边框、实时指标、波形动画、中日韩文字、组合字符和 Nerd Font 图标。按 `Q` 或 `Ctrl+C` 退出。仅测试实例将本机已安装的 `JetBrainsMono NFM` 和 `Symbols Nerd Font Mono` 用作回退，不修改你的设置。没有 Nerd Font 时，图标可能显示为方框。

Windows、Linux、macOS 均可用 `bun tools/terminal/check.js --portable` 检查四种网格尺寸，无需图形界面或 OpenConsole。也可直接在现有终端运行 `bun tools/terminal/system-tui.ts` 或 `bun tools/terminal/demo.js`。输出单帧用 `bun tools/terminal/system-tui.ts --once --cols 80 --rows 24`。跨平台的是测试脚本，不代表 TerraTerm 已移植到 Linux、macOS。

### 诊断与问题反馈

在「设置 → 通用 → 诊断」中选择「导出 ZIP」，指定保存目录。请在反馈时附上复现步骤和大致时间。压缩包包含构建信息、Windows 版本、近期事件、已有的性能统计和崩溃报告。日志不记录终端内容、按键、命令、主机名或凭据。程序不会自动上传任何诊断文件。**崩溃转储可能含敏感内存数据**，默认不导出，仅向可信接收方提供。

`%LOCALAPPDATA%\TerraTerm\diagnostics\` 保留最近六次启动的记录，不清理仍在运行的进程。稳定版记录错误，Beta 和调试版还记录连接与会话事件。Beta 默认启用 `perf.log`，其他版本可用 `cargo build --locked --release --features perf-counters --bin terraterm` 开启。终端活动时约每秒采样一次，每 3,600 组从头覆盖。

比较 `wheels`（滚轮输入批次）与 `reports`（发给应用的滚轮事件）、`changed_rows`（变化行）与 `painted_rows`（实际重绘行，含缓冲区修复）。`frame`、`layout`、`paint`、`update`、`write` 分别记录整帧、布局、绘制、输出处理和输入写入的平均与最大耗时，单位为微秒。`wheel_to_output_proxy` 是从上报滚轮到**任意标签**下一次收到输出的间隔，并非 SSH 往返延迟或画面显示延迟。

## 致谢与许可

TerraTerm 延续 [TTerm](https://github.com/rede97/tterm) 的界面设计，基于 [ConView](https://github.com/rede97/conview) 的终端视图，并借鉴 [WinC](https://github.com/DEEIX-AI/Winc) 的渲染和标签交互。

项目采用 [GPL-3.0-or-later](../LICENSE)。第三方代码与许可见 [NOTICE](../NOTICE)、[TTerm 许可](../LICENSE-TTerm) 和 [Apache-2.0](../LICENSE-Apache-2.0)。重新分发 `OpenConsole.exe` 时须一并保留微软许可。
