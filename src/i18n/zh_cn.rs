// SPDX-License-Identifier: GPL-3.0-or-later
pub(super) const NAME: &str = "简体中文";

pub(super) fn translate(text: &'static str) -> &'static str {
    match text {
        // ---- Chrome. ----
        "Could not move tabs" => "无法移动标签页",
        "Toggle sidebar" => "切换侧边栏",
        "Pin sidebar" => "固定侧边栏",
        "Float over terminal" => "悬浮在终端上方",
        "Not reported" => "未上报",
        "Aborting requires management access" => "需要管理权限才能终止会话",
        "On the host, open Share this PC. Approve only if the device fingerprints match." => {
            "请在主机上打开“共享本机”，两端设备指纹一致时再批准。"
        }
        "Copy fingerprint" => "复制指纹",
        "Working directory" => "工作目录",
        "Uptime" => "运行时间",
        "Profile" => "配置",
        "Connected here" => "本窗口已连接",
        "Detached" => "已分离",
        "Error" => "错误",
        "Paused" => "已暂停",
        "Finished" => "已完成",
        "Invalid session name" => "会话名称无效",
        "This session is attached. Aborting ends the process for every client and discards unsaved work." => {
            "此会话正在使用中。终止将断开所有客户端，并丢弃未保存的工作。"
        }
        "Share this PC" => "共享本机",
        "Observe" => "只读",
        "Control" => "控制",
        "Manage" => "管理",
        "All sessions" => "所有会话",
        "Service" => "服务",
        "Service settings" => "服务设置",
        "ReConsole, SSH, sign-in and paired devices" => "ReConsole、SSH、登录自启与已配对设备",
        "Service stopped" => "服务已停止",
        "Allow SSH" => "允许 SSH",
        "Start service" => "启动服务",
        "Restart service" => "重启服务",
        "Restart service?" => "重启服务？",
        "Confirm restart" => "确认重启",
        "Startup and access" => "启动与访问",
        "Start at sign-in" => "登录时启动",
        "Start on SSH request" => "SSH 按需启动",
        "Start ReConsole when you sign in to Windows, without opening TerraTerm." => {
            "登录 Windows 时在后台启动 ReConsole，不打开 TerraTerm。"
        }
        "Allow paired devices to connect through this account’s SSH login. Applies on the next service start." => {
            "允许已配对设备通过当前账户的 SSH 登录接入。下次启动服务时生效。"
        }
        "Let an authorized SSH request start a stopped service. This does not start OpenSSH." => {
            "允许已授权的 SSH 请求唤起已停止的服务。此选项不会启动 OpenSSH。"
        }
        "Turn off SSH on-demand startup first." => "请先关闭 SSH 按需启动。",
        "Turn off sign-in startup first." => "请先关闭登录时启动。",
        "Turn on Allow SSH first." => "请先开启“允许 SSH”。",
        "Restart to apply the saved SSH setting. Existing connections have not changed." => {
            "重启服务后才会应用已保存的 SSH 设置，当前连接未改变。"
        }
        "SSH will be allowed after restart." => "重启后将允许 SSH 访问。",
        "SSH will be off after restart." => "重启后将关闭 SSH 访问。",
        "SSH on-demand startup remains enabled. An authorized connection can start the service again." => {
            "SSH 按需启动仍然开启，已授权的连接可再次唤起服务。"
        }
        "Start the service to view and revoke device access." => "启动服务后可查看和撤销设备授权。",
        "Startup settings unavailable. Check the matching luncher.exe and the installation that registered this service. Only manual controls are available." => {
            "无法读取启动配置。请检查同目录的 luncher.exe 及注册该服务的安装目录。当前仅可手动管理服务。"
        }
        "Cannot update startup settings. Check luncher.exe and which installation owns this service." => {
            "无法更新启动配置。请检查 luncher.exe 和注册该服务的安装目录。"
        }
        "Allow SSH for this start" => "本次启动允许 SSH",
        "To pair, turn on Allow SSH and start the service in Settings." => {
            "配对前，请在服务设置中开启“允许 SSH”并启动服务。"
        }
        "SSH is off. Turn on Allow SSH in Settings and restart the service to pair." => {
            "当前服务未允许 SSH。请在服务设置中开启“允许 SSH”，重启服务后再配对。"
        }
        "Device access" => "设备授权",
        "Hide pairing" => "收起配对",
        "Running" => "运行中",
        "SSH allowed" => "已允许 SSH",
        "SSH off" => "未允许 SSH",
        "Stop service" => "停止服务",
        "Paired devices" => "已配对设备",
        "No paired devices." => "暂无已配对设备。",
        "Revoke" => "撤销授权",
        "Stop service?" => "停止服务？",
        "Revoke device access?" => "撤销设备授权？",
        "Connected clients will be disconnected and the current invite will expire." => {
            "已连接的客户端将断开，当前配对邀请将失效。"
        }
        "Terminal sessions will keep running. You can reconnect after restarting the service." => {
            "终端会话会继续运行，重新启动服务后可再次连接。"
        }
        "Confirm stop" => "确认停止",
        "This device will disconnect and must pair again. Its sessions keep running." => {
            "此设备将断开连接，再次接入须重新配对。会话会继续运行。"
        }
        "Confirm revocation" => "确认撤销授权",
        "Device pairing" => "设备配对",
        "Shown to remote hosts for new pairings. Use up to 64 letters (A–Z), digits, - or _. Clear to use the computer name." => {
            "新配对时向远程主机显示。限 64 个英文字母、数字、- 或 _。清空后根据计算机名自动生成。"
        }
        "Pairing method" => "配对方式",
        "Numeric code" => "数字配对码",
        "Pairing key" => "配对 Key",
        "QR code" => "二维码",
        "Approval allows running programs as you, managing all current and future sessions, browsing directories, profiles and history." => {
            "批准后，对方可用你的身份运行程序、管理所有现有和未来的会话，并访问目录、配置和历史记录。"
        }
        "Generating a new invite invalidates the previous one." => {
            "重新生成后，原配对邀请立即失效。"
        }
        "One use. Approve within 10 minutes." => "仅可使用一次，须在 10 分钟内完成审批。",
        "Generate code" => "生成配对码",
        "Generate key" => "生成 Key",
        "Generate QR code" => "生成二维码",
        "Cancel invite" => "取消邀请",
        "Copied" => "已复制",
        "Copy key" => "复制 Key",
        "Copy code" => "复制配对码",
        "Pending approval" => "等待审批",
        "Compare the fingerprint with the requesting device. Approving grants management of all current and future sessions." => {
            "请与申请设备核对指纹。批准后，此设备可管理所有现有和未来的会话。"
        }
        "Approve" => "批准",
        "The other device needs verified, non-interactive OpenSSH login as this user and reconsole on the SSH PATH." => {
            "对方设备须验证主机密钥，能以当前用户免交互登录 OpenSSH，且 SSH 环境的 PATH 中须有 reconsole。"
        }
        "On the other device, open Add remote host → Pair device. Share this invitation privately." => {
            "请在另一台设备上打开“添加远程主机 → 配对设备”。仅向可信设备传递此邀请。"
        }
        "Scan with a compatible client. Keep this QR code private." => {
            "请用支持扫码配对的客户端扫描，勿公开此二维码。"
        }
        "Update ReConsole and restart its service before pairing." => {
            "请更新 ReConsole 并重启其服务后再配对。"
        }
        "Install reconsole.exe beside TerraTerm or set TERRATERM_RECONSOLE_DIR to its local folder." => {
            "请将 reconsole.exe 安装到 TerraTerm 同目录，或将 TERRATERM_RECONSOLE_DIR 设为其本机目录。"
        }
        "ReConsole timed out. Refresh before trying again." => {
            "ReConsole 请求超时，请先刷新再重试。"
        }
        "Cannot run the local reconsole.exe. Check its installation and permissions." => {
            "无法运行本机 reconsole.exe，请检查安装和权限。"
        }
        "Cannot check ReConsole. Verify the installation and Windows account." => {
            "无法查询 ReConsole 状态，请检查安装和 Windows 帐户。"
        }
        "Cannot read devices. Check the local service and update ReConsole." => {
            "无法读取设备列表，请检查本机服务并更新 ReConsole。"
        }
        "Cannot create an invite. Check that the service allows SSH." => {
            "无法创建邀请，请确认服务已允许 SSH。"
        }
        "The service or device changed. Refresh and review it again." => {
            "服务或设备已变更，请刷新并重新核对。"
        }
        "Cannot start ReConsole. Check for another manager or a conflicting installation." => {
            "无法启动 ReConsole，请检查其他运行中的管理器或安装冲突。"
        }
        "Cannot stop ReConsole. Refresh and check the running service." => {
            "无法停止 ReConsole，请刷新并检查正在运行的服务。"
        }
        "Cannot cancel the invite. Refresh and check the service." => {
            "无法取消邀请，请刷新并检查服务。"
        }
        "Approval failed. Check the device fingerprint or create a new invitation." => {
            "审批失败，请核对设备指纹或重新生成配对邀请。"
        }
        "Cannot revoke this device. Refresh and check its registration." => {
            "无法撤销此设备的授权，请刷新并检查注册状态。"
        }
        "Cannot start a ReConsole worker. Try again." => "无法启动 ReConsole 工作线程，请重试。",
        "Session source" => "会话来源",
        "No running sessions" => "暂无运行中的会话",
        "Some sessions use a different OpenConsole. Check TERRATERM_RECONSOLE_DIR." => {
            "部分会话使用其他目录的 OpenConsole。请检查 TERRATERM_RECONSOLE_DIR。"
        }
        "Connect · Shift+click to view only" => "接入 · 按住 Shift 点击可只读查看",
        "No recent launches" => "暂无启动历史",
        "Start a new session" => "新建会话",
        "Switch / view" => "切换 / 只读查看",
        "In use · switch window or view only" => "使用中 · 切换到原窗口或只读查看",
        "Close connection" => "关闭连接",
        "Read only" => "只读",
        "Remote control" => "远程交互",
        "Closing this view never stops the host. Input is exclusive; ask the active client to detach first." => {
            "关闭此视图不会终止会话。输入权独占，请先让当前客户端分离。"
        }
        "Connect when free" => "尝试接入",
        "Read only · connect when free" => "正在只读查看 · 对方分离后点击接入",
        "Add remote host" => "添加远程主机",
        "Unpin host" => "移除主机",
        "Reload SSH profiles" => "重新加载 SSH 配置",
        "Choose a saved SSH host to view its ReConsole sessions and history." => {
            "选择已保存的 SSH 主机，查看其 ReConsole 会话和启动历史。"
        }
        "SSH profile missing, changed or disabled" => "SSH 配置不存在、已变更或被禁用",
        "This host and service are already pinned" => "已添加此主机和服务",
        "History requires unrestricted management access" => "查看历史需要不限会话的管理权限",
        "Loading…" => "正在加载…",
        "Choose a saved host" => "选择已保存的主机",
        "Cannot open this device key for this service" => "无法为此服务打开设备密钥",
        "Save a host in Settings → SSH or ~/.ssh/config first." => {
            "请先在设置 → SSH 或 ~/.ssh/config 中添加主机。"
        }
        "Service name" => "服务名",
        "Pair device" => "配对设备",
        "Existing key" => "已有密钥",
        "Device name" => "设备名",
        "This device" => "本机设备名",
        "Device key" => "设备密钥",
        "Pairing" => "配对凭据",
        "Paste a key or enter 8 digits" => "粘贴配对 Key 或输入 8 位数字",
        "Generate a pairing key or code in Share this PC on the remote host." => {
            "请在远程主机的“共享本机”中生成配对 Key 或数字配对码。"
        }
        "Requires non-interactive OpenSSH and a verified host key." => {
            "需能用 OpenSSH 免交互登录，并已验证主机密钥。"
        }
        "Invalid ReConsole service reply" => "ReConsole 服务响应无效",
        "Invalid terminal size" => "终端尺寸无效",
        "Invalid ReConsole session or launch ID" => "ReConsole 会话名或启动记录 ID 无效",
        "The new session is not running" => "新会话未运行",
        "Invalid ReConsole service name" => "ReConsole 服务名无效",
        "Use a local path for the ReConsole device key" => "请使用本机设备密钥文件的绝对路径",
        "Invalid OpenSSH alias" => "OpenSSH 别名无效",
        "ReConsole bridge disconnected. Check OpenSSH authentication, known hosts and the remote service." => {
            "ReConsole 连接已断开。请检查 OpenSSH 身份验证、主机密钥和远端服务。"
        }
        "ReConsole bridge timed out" => "ReConsole 连接超时",
        "ReConsole device access denied. Check pairing, approval and permissions." => {
            "ReConsole 拒绝访问，请检查设备配对、审批与权限。"
        }
        "The remote session exited" => "远程会话已退出",
        "Update ReConsole on the remote host to use this operation" => {
            "此操作需要更新远端 ReConsole"
        }
        "The remote ReConsole service rejected the request" => {
            "远端 ReConsole 拒绝请求，请检查权限及会话是否被占用"
        }
        "ReConsole request is too large" => "ReConsole 请求过大",
        "Cannot start Windows OpenSSH" => "无法启动 Windows OpenSSH",
        "Cannot open the ReConsole device key. Check pairing and service name." => {
            "无法打开 ReConsole 设备密钥，请检查配对和服务名。"
        }
        "Check the device name in Settings → General." => "请检查“设置 → 通用”中的设备名。",
        "Enter a valid pairing key or 8-digit code." => "请输入有效的配对 Key 或 8 位数字配对码。",
        "Cannot create the device key. Choose a new file in a local folder." => {
            "无法创建设备密钥，请选择本机新文件。"
        }
        "Fingerprint:" => "指纹：",
        "Choose a terminal" => "选择终端",
        "Minimize" => "最小化",
        "Maximize or restore" => "最大化或还原",
        "Close window" => "关闭窗口",
        "Close tab" => "关闭标签",
        "Persistent session" => "常驻会话",
        "Unmarked session" => "未标记会话",
        "Click to keep this session in the background" => "点击设为常驻，关闭窗口后继续运行",
        "Click to stop keeping this session in the background" => {
            "点击取消常驻，关闭窗口时询问是否保留"
        }
        "New default terminal" => "新建默认终端",

        "Settings" => "设置",
        "Close tab?" => "关闭标签？",
        "Close window?" => "关闭窗口？",
        "Abort" => "终止",
        "Press Del again to end" => "再按一次 Del 终止会话",
        "Click ×" => "点击 ×",
        "Abort · End the process" => "终止 · 结束进程",
        "Detach · Keep running in the background" => "分离 · 保持后台运行",
        "Detach keeps the process running. Reconnect from Sessions." => {
            "分离会保留后台进程，可从会话列表手动重连。"
        }
        "Ending the process discards unsaved work." => "终止会结束进程，未保存的工作将丢失。",
        "Persistent sessions will keep running. End unmarked sessions or keep them all in the background?" => {
            "常驻会话会继续在后台运行。要终止未标记的会话，还是将它们也设为常驻并分离？"
        }
        "Detach all" => "全部分离",
        "End unmarked" => "终止未标记会话",
        "Detached · reconnect from Sessions" => "已分离 · 可从会话列表重连",

        // ---- Activity. ----
        "error" => "错误",
        "paused" => "暂停",
        "[running]  " => "[进行中]  ",
        "[done]  " => "[成功]  ",
        "[failed]  " => "[失败]  ",
        "[finished]  " => "[已结束]  ",

        // ---- Terminal and its context menu. ----
        "Copy" => "复制",
        "Paste" => "粘贴",
        "Select all" => "全选",
        "Find" => "查找",
        "Scrolled back" => "向上回溯",
        "lines · drag the scrollbar · Shift + ←/→ to scroll sideways" => {
            "行 · 拖动滚动条 · Shift + ←/→ 横向查看"
        }
        "History is unavailable · scroll to retry" => "历史暂不可用 · 滚动重试",
        "History was truncated · at the oldest kept line" => "历史已截断 · 已定位到最早保留行",
        "Reading history…" => "正在读取历史…",
        "Older history was dropped" => "更早的历史已被回收",

        // ---- Find bar. ----
        "Find…" => "查找…",
        "Previous (Shift+Enter)" => "上一个 (Shift+Enter)",
        "Next (Enter)" => "下一个 (Enter)",
        "Close (Esc)" => "关闭 (Esc)",

        // ---- New terminal flyout. ----
        "Local Shell" => "本地 Shell",
        "Remote" => "远程",
        "Local ReConsole" => "本地 ReConsole",
        "Built-in russh" => "内建 russh",
        "Local OpenSSH" => "本地 OpenSSH",
        "Local Serial" => "本地串口",

        "Serial" => "串口",
        "Open folder…" => "打开文件夹…",
        "Recent launches" => "最近启动",
        "Running sessions" => "运行中",
        "Launch history" => "启动历史",
        "Search running sessions and history…" => "搜索运行中的会话和启动历史…",
        "Search launch history…" => "搜索启动历史…",
        "No recent local launches" => "暂无本地启动历史",
        "Choose a folder for this shell" => "选择工作目录并启动此终端",
        "Could not open the folder picker" => "无法打开目录选择器",
        "Remove from history" => "从历史中移除",
        "Clear history" => "清空历史",
        "Choose folder" => "选择目录",
        "Search folders…" => "搜索目录…",
        "Back" => "返回",
        "Use this folder" => "在此目录启动",
        "More folders…" => "更多目录…",
        "No saved profiles on this host" => "此主机暂无已保存的 ReConsole 配置",
        "Remove all launch history? Running sessions will not be affected." => {
            "确定清空全部启动历史？不会影响运行中的会话。"
        }
        "Confirm clear" => "确认清空",
        "Open with profile…" => "选择终端配置…",
        "Open with profile" => "选择终端配置",
        "Folder not found" => "找不到文件夹",
        "Profile not found" => "找不到终端配置",
        "Connect by address…" => "输入地址连接…",
        "No serial ports found" => "未检测到串口",

        // ---- Command palette. ----
        "Select" => "选择",
        "Open" => "打开",
        "Command palette" => "命令面板",
        "Switch tab" => "切换标签",
        "Move to new window" => "移到新窗口",
        "Could not open a new window" => "无法打开新窗口",
        "Duplicate tab" => "复制标签",
        "Duplicate to another port…" => "复制到其他串口…",
        "Keep in background" => "常驻后台",
        "Abort…" => "终止…",
        "Move to a new column" => "移到新分栏",
        "Move into this column" => "移入此栏",
        "Merge all columns" => "合并所有分栏",
        "This column has only one tab" => "当前分栏只有一个标签",
        "The window is too narrow for another column" => "窗口太窄，无法继续分栏",
        "ReConsole sessions" => "ReConsole 会话",
        "New local terminal" => "新建本地终端",
        "New profile…" => "新建配置…",
        "Connect with local OpenSSH" => "使用本地 OpenSSH 连接",
        "New local serial terminal" => "新建本地串口终端",
        "Session details" => "会话详情",
        "Detach the current tab" => "分离当前标签",
        "Find in the terminal" => "查找终端内容",
        "Toggle full screen" => "切换全屏",
        "Toggle zen mode" => "切换禅模式",
        "New window" => "新建窗口",
        "Session" => "会话",
        "View" => "视图",
        "Window" => "窗口",
        "Type a command…" => "输入命令…",
        "Search names or commands…" => "搜索名称或命令…",
        "Search terminals…" => "搜索终端…",
        "Search hosts…" => "搜索主机…",
        "Jump to a tab — its number or name" => "跳转到标签 — 序号或名称",
        "No matches" => "没有匹配项",
        "Switch" => "切换",
        "Reconnect" => "重连",
        "In use" => "已占用",
        "New profile" => "新建配置",
        "Edit profile" => "编辑配置",
        "Discovered profiles" => "自动发现的配置",
        "Loading profiles…" => "正在加载配置…",
        "Copy as custom profile" => "复制为自定义配置",
        "Remove profile?" => "移除此配置？",
        "Start" => "启动",
        "Edit" => "编辑",
        "Save" => "保存",
        "A profile with this name already exists." => "已有同名配置。",
        "This profile has changed. Reopen it and try again." => "此配置已更改，请重新打开后再试。",
        "Profile name" => "配置名称",
        "Command line, for example cmd.exe /d" => "命令行，例如 cmd.exe /d",
        "Arguments are written to the local registry; do not put passwords or tokens in them." => {
            "参数将写入本机注册记录，请勿填写密码或令牌。"
        }
        "ReConsole runs OpenSSH on this PC. The remote host only needs an SSH server." => {
            "ReConsole 在本机托管 OpenSSH 客户端，远程主机只需提供 SSH 服务。"
        }
        "The session was disconnected" => "会话已断开",
        "Device" => "设备",
        "Choose a device" => "选择设备",
        "Mode" => "模式",
        "Baud rate" => "波特率",
        "Data / parity / stop" => "数据 / 校验 / 停止",
        "Flow control" => "流控",
        "None" => "无",
        "Odd" => "奇",
        "Even" => "偶",
        "RAW profile" => "RAW 配置",
        "Built-in RAW profiles" => "内置 RAW 配置",
        "Input / Enter" => "输入 / 回车",
        "Direct" => "直通",
        "Local echo" => "本地回显",
        "Line editing" => "逐行编辑",
        "Output newline" => "输出换行",
        "Keep unchanged" => "原样保留",
        "Bare LF → CRLF" => "单独的 LF → CRLF",
        "Every CR → CRLF" => "每个 CR → CRLF",
        "Force CRLF" => "统一为 CRLF",
        "Force LF" => "统一为 LF",
        "Force CR" => "统一为 CR",
        "Remove CR and LF" => "移除 CR 和 LF",
        "RAW · Text processing without VT interpretation, not binary passthrough." => {
            "RAW · 按配置处理文本，不解析 VT 控制序列，不是二进制透传。"
        }
        "RAW processes text without interpreting VT sequences." => {
            "按配置处理输入和换行，不解析 VT 控制序列。"
        }
        "Switch off a profile to hide it from the new tab menu and palette on this client." => {
            "关闭开关后，该配置将从本机的新建标签菜单和命令面板中隐藏。"
        }
        "Enable a shell below" => "请在下方启用 Shell",
        "Enable a shell in Settings" => "请在设置中启用 Shell",
        "Shared Shell profiles · ReConsole" => "共享 Shell 配置 · ReConsole",
        "Shared RAW profiles · ReConsole" => "共享 RAW 配置 · ReConsole",
        "New RAW profile" => "新建 RAW 配置",
        "Edit RAW profile" => "编辑 RAW 配置",
        "No flow control" => "无流控",
        "Configure port…" => "配置串口…",
        "Serial link settings" => "串口参数",
        "Term · VT handles input, Enter and display for Linux and U-Boot." => {
            "Term · VT 接管输入、回车和显示，适合 Linux、U-Boot 等交互式控制台。"
        }
        "Log · Device output with bare LF normalized to CRLF." => {
            "Log · 打印设备日志，单独的 LF 换行自动补成 CRLF。"
        }
        "AT · Local line editing and echo. Enter sends CRLF." => {
            "AT · 本地编辑和回显命令，回车发送 CRLF。"
        }
        "Temporary · forwarding" => "临时 · 可调整转发",
        "Temporary · russh" => "临时 · russh",
        "Built-in SSH · temporary" => "内建 SSH · 临时会话",
        "Temporary russh · click the number for port forwarding" => {
            "临时 russh 会话 · 点击数字管理端口转发"
        }
        "Built-in SSH is temporary and cannot detach." => {
            "内建 SSH 仅在当前窗口运行，不能常驻或分离。"
        }
        "Disconnecting closes all forwards." => "断开后将关闭所有端口转发。",
        "Built-in SSH connections and their forwards will close. Only ReConsole sessions can stay in the background." => {
            "内建 SSH 和端口转发将断开。只有 ReConsole 托管的会话能留在后台。"
        }
        "End unmarked ReConsole sessions or keep them running?" => {
            "要终止未标记的托管会话，还是让它们继续运行？"
        }
        "Keep hosted sessions" => "保留托管会话",
        "Disconnect…" => "断开连接…",
        "Disconnect" => "断开连接",
        "Done" => "完成",
        "Port forwarding" => "端口转发",
        "Connecting…" => "正在连接…",
        "Updating port forwarding…" => "正在更新转发规则…",
        "Confirm removal" => "确认移除",
        "Direction" => "切换方向",
        "No active forwards. Enter a listener and a target above." => {
            "暂无转发。输入监听端口:目标地址:目标端口，也可简写为 8080:80。"
        }
        "Use listen-port:host:target-port or listen-port:target-port." => {
            "请输入 监听端口:目标地址:目标端口，或 监听端口:目标端口。"
        }
        "Local (-L)" => "本地 (-L)",
        "Remote (-R)" => "远程 (-R)",
        "Listen address" => "监听地址",
        "Target" => "目标",
        "Target host" => "目标主机",
        "Add" => "添加",
        "Verify the host key fingerprint before trusting this server." => {
            "首次连接。请核对服务器的主机密钥指纹，确认无误后再信任。"
        }
        "Trust and save" => "信任并保存",
        "Key passphrase" => "私钥口令",
        "Password" => "密码",
        "New SSH host" => "新增 SSH 主机",
        "New SSH host…" => "新增 SSH 主机…",
        "Edit ssh.json" => "编辑 ssh.json",
        "Hold Shift when connecting to use temporary russh instead of OpenSSH." => {
            "连接时按住 Shift，可改用临时的内建 russh 会话。"
        }
        "OpenSSH · read only" => "OpenSSH · 只读",
        "Add a host here to save it in ssh.json. OpenSSH config stays unchanged." => {
            "在这里添加主机并保存到 ssh.json，不会修改 OpenSSH 配置。"
        }
        "Remove SSH host?" => "移除 SSH 主机？",
        "Edit SSH host" => "编辑 SSH 主机",
        "Alias" => "别名",
        "Host name" => "主机地址",
        "User" => "用户",
        "Port" => "端口",
        "Identity file" => "私钥文件",
        "Optional · ~/.ssh/id_ed25519" => "可选 · ~/.ssh/id_ed25519",
        "Use a loopback listen address, valid target and ports 1–65535." => {
            "请使用回环监听地址和有效的目标主机，端口范围为 1–65535。"
        }
        "Enter an alias, hostname, user and port 1–65535." => {
            "请填写别名、主机地址、用户和有效端口（1–65535）。"
        }
        "This listening port is already assigned." => "该监听端口已被使用。",
        "Use an absolute local key path or ~/.ssh/key." => {
            "请填写本机私钥的绝对路径或 ~/.ssh/key。"
        }
        "SSH aliases must be unique." => "SSH 别名不能重复。",
        "SSH host key changed or cannot be verified. Connection refused." => {
            "SSH 主机密钥已变更或无法验证，已拒绝连接。"
        }
        "SSH authentication failed." => "SSH 认证失败。",
        "SSH server rejected the terminal request." => "SSH 服务器拒绝了终端请求。",
        "Forward is no longer active." => "该转发规则已失效。",
        "Refresh" => "刷新",
        "Connect" => "连接",
        "Just once" => "仅本次",
        "Save and start" => "保存并启动",
        "Connect the port" => "连接串口",
        "Copy name" => "复制名称",
        "Close…" => "关闭…",
        "Detach" => "分离",
        "Cancel" => "取消",

        // ---- Font picker. ----
        "Font settings" => "字体设置",
        "Search fonts…" => "搜索字体…",
        "Built-in" => "内置",
        "System" => "系统",
        "Monospaced" => "等宽字体",
        "Font priority" => "字体优先级",
        "Primary" => "主字体",
        "Drag to set fallback order." => "拖动排序，缺字时依次回退",
        "Select a font on the left" => "从左侧选择字体",
        "Terminal preview" => "终端预览",
        "Get Nerd Fonts ↗" => "获取 Nerd Fonts ↗",
        "Cannot preview the selected fonts" => "无法预览所选字体",
        "Choose up to 16 fonts" => "最多选择 16 款字体",
        "Loading installed fonts…" => "正在加载系统字体…",
        "No results" => "无结果",
        "Apply" => "应用",
        "Add to the font list" => "添加到字体列表",
        "Remove from the font list" => "从字体列表移除",

        // ---- Settings page. ----
        "General" => "通用",
        "Appearance" => "外观",
        "Profiles" => "配置",
        "About" => "关于",
        "Native terminal workspace powered by ReConsole" => "基于 ReConsole 的原生终端工作区",
        "Updates" => "更新",
        "Automatic updates" => "自动更新",
        "Check for updates automatically" => "自动检查更新",
        "Manual check" => "手动检查",
        "Check for updates" => "检查更新",
        "Check for a new version at startup." => "启动时检查是否有新版本。",
        "Check for a new version now." => "立即检查是否有新版本。",
        "Not yet available" => "暂未开放",
        "Could not open link" => "无法打开链接",
        "Interface skin" => "界面皮肤",
        "Terra Light" => "Terra 浅色",
        "Show terminal source" => "显示终端来源",
        "Show the connection type and host or port in the tab bar’s drag area." => {
            "在标签栏的空白拖动区显示连接类型和主机名或串口号。"
        }
        "Color scheme" => "配色方案",
        "Changes terminal colors only." => "仅更改终端配色，不影响界面皮肤。",
        "Follow skin" => "跟随皮肤",
        "New scheme" => "新建方案",
        "copy" => "副本",
        "Custom" => "自定义",
        "Duplicate" => "创建副本",
        "Edit color scheme" => "编辑配色方案",
        "New color scheme" => "新建配色方案",
        "Name" => "名称",
        "Enter a scheme name." => "请输入方案名称。",
        "This scheme name is already in use." => "该方案名称已被使用。",
        "Delete color scheme?" => "删除配色方案？",
        "This cannot be undone." => "此操作无法撤销。",
        "Delete" => "删除",
        "Core" => "基础颜色",
        "Background" => "背景",
        "Foreground" => "前景",
        "Cursor" => "光标",
        "Cursor text" => "光标文字",
        "Selection" => "选区",
        "Normal" => "标准色",
        "Bright" => "高亮色",
        "Black" => "黑色",
        "Red" => "红色",
        "Green" => "绿色",
        "Yellow" => "黄色",
        "Blue" => "蓝色",
        "Magenta" => "品红色",
        "Cyan" => "青色",
        "White" => "白色",
        "Interface" => "界面",
        "Terminal font" => "终端字体",
        "Terminal layout" => "终端布局",
        "Padding" => "内边距",
        "Space on all four sides of the terminal, in pixels (0–10)." => {
            "终端内容与四边的间距，范围 0–10 px。"
        }
        "Terminal alignment" => "终端对齐",
        "Fill top gap" => "顶部补行",
        "When bottom-aligned, fill the gap above the first row with scrollback." => {
            "向下对齐时，用历史内容填充顶部不足一行的空隙。"
        }
        "Keep the first or last row flush with the padding." => {
            "向下对齐时，不足一行的空白留在顶部。"
        }
        "Top" => "向上对齐",
        "Bottom" => "向下对齐",
        "Default terminal" => "默认终端",
        "Quick connect" => "快速连接",
        "Default serial mode" => "默认串口模式",
        "Default RAW profile" => "默认 RAW 配置",
        "Input method" => "输入法",
        "Language" => "语言",
        "Search settings" => "搜索设置",
        "Search results" => "搜索结果",
        "No matching settings" => "未找到匹配的设置",
        "Restore default" => "恢复默认",
        "Interface language" => "界面语言",
        "The language of the interface and of these settings." => "界面与设置使用的语言。",
        "Follow the system" => "跟随系统",

        "Reconnect tabs on startup" => "启动时自动重连标签",
        "Inline tab confirmation" => "便捷标签确认",
        "Click × to show Detach and Abort on the tab instead of opening a dialog." => {
            "点击 × 后，直接在标签上显示「分离」和「终止」，不再弹窗。"
        }
        "Reconnect persistent tabs left open at window close. Click a tab number to toggle persistence. Manually detached tabs stay in Sessions." => {
            "重连关闭窗口时仍打开的常驻标签。点击标签数字可切换常驻状态。手动分离的会话可从会话列表重连。"
        }
        "New session history" => "新会话历史",
        "How much scrollback each new session keeps, in MiB." => {
            "每个新会话保留的回滚内容上限，单位 MiB。"
        }
        "Input method position" => "输入法定位",
        "The candidate window follows the terminal cursor, or stays in the bottom left." => {
            "候选窗跟随终端光标，或固定在左下角。"
        }
        "Applies to settings, menus, the command palette and the tab bar." => {
            "作用于设置、菜单、命令面板与标签栏。"
        }
        "Font family" => "字体族",
        "Interface font size" => "界面字号",
        "Tabs, menus and settings, in pixels. Reset to follow the system." => {
            "调整标签栏、菜单和设置的字号（像素）。恢复默认后跟随系统。"
        }
        "Terminal font size" => "终端字号",
        "Terminal text and font preview, in pixels." => "调整终端内容和字体预览的字号（像素）。",
        "Default terminal for new tabs" => "新建标签的默认终端",
        "Used by the + button and the command palette." => "+ 按钮与命令面板使用。",
        "Used when you click a detected COM port in the new tab menu." => {
            "点击新建标签菜单中检测到的 COM 端口时，使用此配置直接连接。"
        }
        "Data bits" => "数据位",
        "Parity" => "校验",
        "Stop bits" => "停止位",
        "Configure…" => "配置…",
        "System cmd" => "系统 cmd",
        "Choose a profile again" => "请重新选择配置",
        "Automatic" => "自动识别",
        "Bottom left" => "固定在左下角",
        "Follow the native cursor" => "跟随原生光标",
        "Custom profiles" => "自定义配置",
        "Remove" => "移除",
        "Hosts" => "主机",
        "~/.ssh/config has no Host entries." => "~/.ssh/config 中没有 Host 条目。",
        "License" => "许可",
        "Detected: {}" => "已检测到：{}",
        "Version" => "版本",

        "System directory path is too long" => "系统目录路径过长",
        "Environment variable changed while expanding profile" => "展开配置时环境变量已更改",
        "Enter a single command line" => "请输入一行命令",
        "Unclosed executable path quote" => "程序路径的引号未闭合",
        "Expected a space after the executable path" => "程序路径后需要空格",
        "Enter an executable name" => "请输入程序名称",
        "Invalid working directory" => "工作目录无效",
        "No user directory" => "找不到用户目录",
        "Enter a profile name" => "请输入配置名称",
        "Expected [user@]host[:port] or ssh://[user@]host[:port]" => {
            "请输入 [user@]host[:port] 或 ssh://[user@]host[:port]"
        }
        "Enter only an SSH username, never a password" => "仅填写 SSH 用户名，请勿输入密码",
        "SSH port must be between 1 and 65535" => "SSH 端口范围为 1 到 65535",
        "Expected a COM port such as COM1" => "请输入串口名称，例如 COM1",
        "Baud rate must be positive" => "波特率必须为正数",
        "Expected 5–8 data bits" => "数据位范围为 5 到 8",
        "Expected 1 or 2 stop bits" => "停止位必须为 1 或 2",
        "Windows does not support 5 data bits with 2 stop bits" => {
            "Windows 不支持 5 个数据位与 2 个停止位的组合"
        }

        // ---- Sessions and the workspace. ----
        "Cannot reach ReConsole" => "无法连接 ReConsole",
        "The program name is missing" => "缺少程序名",
        "Another window uses it; not taken over" => "其他窗口正在使用，未抢占",
        "The process exited; the command was not run again" => "进程已退出，未重新执行命令",
        "The session cannot be verified" => "无法验证会话",
        "The host changed; choose it by hand" => "原宿主已更换，请手动选择",
        "The session was disconnected; the process was not ended" => "原会话已断开，未终止进程",
        "No executable was given" => "未指定可执行文件",
        "The session thread exited" => "会话线程已退出",
        "The session identity changed" => "会话身份已变更",

        // ---- Shortcuts. ----
        "Shortcuts" => "快捷键",
        "Switch to the previous tab" => "切回上一个标签",
        "Switch to the least recently used tab" => "切换到最久未使用的标签",
        "Unbound" => "未绑定",
        "Terminal · Middle click" => "终端 · 鼠标中键",
        "Terminal · Right click" => "终端 · 鼠标右键",
        "Terminal · Shift + Middle click" => "终端 · Shift + 鼠标中键",
        "Terminal · Shift + Right click" => "终端 · Shift + 鼠标右键",
        "Terminal · Ctrl + Middle click" => "终端 · Ctrl + 鼠标中键",
        "Terminal · Ctrl + Right click" => "终端 · Ctrl + 鼠标右键",
        "Terminal · Alt + Middle click" => "终端 · Alt + 鼠标中键",
        "Terminal · Alt + Right click" => "终端 · Alt + 鼠标右键",
        "Disabled" => "关闭",
        "Copy selection or paste" => "有选区复制，否则粘贴",
        "Copy selection" => "复制选中内容",
        "Paste clipboard" => "粘贴剪贴板内容",
        "Paste last selection (Linux)" => "粘贴上次选中内容（Linux）",
        "Open context menu" => "打开右键菜单",
        "Abort · Click tab ×" => "终止 · 点击标签 ×",
        "Detach · Click tab ×" => "分离 · 点击标签 ×",
        "Matching commands:" => "匹配的命令：",
        "View shortcuts" => "查看快捷键",
        "Search commands or shortcuts" => "搜索命令或快捷键",
        "Command" => "命令",
        "Shortcut" => "快捷键",
        "Already assigned to:" => "已绑定到：",
        "This shortcut is reserved or unsupported." => "该组合键已保留或不受支持。",
        "Enter to save · Esc to cancel · Backspace or Delete to clear" => {
            "Enter 保存 · Esc 取消 · Backspace 或 Delete 清空"
        }
        "Click a shortcut to change it." => "点击快捷键即可修改。",
        "Reset all" => "全部重置",
        "No matching commands" => "没有匹配的命令",
        "Press keys…" => "请按下组合键…",

        other => other,
    }
}
