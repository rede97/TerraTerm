// SPDX-License-Identifier: GPL-3.0-or-later
pub(super) const NAME: &str = "简体中文";

pub(super) fn translate(text: &'static str) -> &'static str {
    match text {
        // ---- Chrome. ----
        "Could not move tabs" => "无法移动标签页",
        "Toggle sidebar" => "切换侧边栏",
        "Show local sidebar" => "显示本地侧边栏",
        "Show remote sidebar" => "显示远程侧边栏",
        "Refresh sidebar" => "刷新侧边栏",
        "Refresh local sessions" => "刷新本机会话",
        "Refresh remote hosts" => "刷新远程主机",
        "Pin or unpin sidebar" => "固定或取消固定侧边栏",
        "Widen sidebar" => "加宽侧边栏",
        "Narrow sidebar" => "缩窄侧边栏",
        "Reset sidebar width" => "重置侧边栏宽度",
        "Stop keeping in background" => "取消常驻后台",
        "Pin sidebar" => "固定侧边栏",
        "Drag to resize · Double-click to reset" => "拖动调整宽度 · 双击恢复默认",
        "Float over terminal" => "悬浮在终端上方",
        "Not reported" => "未上报",
        "Copy fingerprint" => "复制指纹",
        "Working directory" => "工作目录",
        "Uptime" => "运行时间",
        "s" => "秒",
        "m" => "分",
        "h" => "时",
        "d" => "天",
        "Started" => "启动于",
        "Started in" => "启动于",
        "Terminal" => "终端",
        "In control" => "本机控制",
        "Available" => "空闲",
        "Unnamed" => "未命名",
        "Host status" => "主机状态",
        "Host uptime" => "开机时长",
        "Memory" => "内存",
        "Video memory" => "显存",
        "GPU usage and video memory unavailable" => "无法获取 GPU 利用率和显存用量",
        "This service does not support read-only viewing." => "此服务不支持只读查看。",
        "cores" => "核",
        "threads" => "线程",
        "Last 60 seconds · 0–100%" => "最近 60 秒 · 0–100%",
        "Waiting for host metrics…" => "正在等待主机指标…",
        "This service does not report host metrics. Update ReConsole on the host to enable live charts." => {
            "此服务不提供主机指标。请升级远端 ReConsole 以查看实时图表。"
        }
        "Retry" => "重试",
        "Profile" => "配置",
        "Temporary" => "临时",
        "Detached" => "已分离",
        "Error" => "错误",
        "Paused" => "已暂停",
        "Finished" => "已完成",
        "Invalid session name" => "会话名称无效",
        "This session is attached. Aborting ends the process for every client and discards unsaved work." => {
            "此会话正在使用中。终止将断开所有客户端，并丢弃未保存的工作。"
        }
        "Service" => "服务",
        "Service settings" => "服务设置",
        "Cannot list SSH clients. Check the local service and update ReConsole." => {
            "无法列出 SSH 客户端，请检查本机服务并更新 ReConsole。"
        }
        "The service or its settings changed. Refresh and review it again." => {
            "服务或设置已变更，请刷新并重新核对。"
        }
        "Active SSH clients" => "活动 SSH 客户端",
        "TerraTerm files are in use" => "TerraTerm 文件正在使用中",
        "ReConsole services" => "ReConsole 服务",
        "Running terminal sessions" => "运行中的终端会话",
        "SSH clients" => "SSH 客户端",
        "Only verified sessions and services for this Windows sign-in and installation will be stopped. Remote hosts and other installations are not included." => {
            "只处理当前 Windows 登录用户在此安装目录下已核实的会话和服务，不影响远程主机或其他安装。"
        }
        "Save your work first. Ending sessions stops their programs, disconnects clients and may permanently lose unsaved data. Close TerraTerm before continuing." => {
            "请先保存工作并关闭 TerraTerm。结束会话会终止其中的程序、断开客户端连接，未保存的数据可能永久丢失。"
        }
        "No running ReConsole sessions or services could be verified for this installation. Close TerraTerm and any programs using this folder, then recheck." => {
            "未能确认此安装目录下有可安全停止的 ReConsole 会话或服务。请关闭 TerraTerm 和占用此目录的其他程序，再重新检测。"
        }
        "I understand that unsaved work may be lost" => "我已了解未保存的数据可能丢失",
        "Cancel installation" => "取消安装",
        "Cancel uninstall" => "取消卸载",
        "Recheck" => "重新检测",
        "End all and continue" => "全部结束并继续",
        "Connections" => "连接数",
        "No active SSH clients." => "暂无活动 SSH 客户端。",
        "Clients report their own name, app and platform. These labels do not verify identity." => {
            "名称、应用和平台由客户端自行上报，不能用于验证身份。"
        }
        "Connected clients will be disconnected." => "已连接的客户端将断开。",
        "Anyone signed in to this account over SSH can manage all sessions. Connecting over SSH starts ReConsole if it is stopped." => {
            "通过 SSH 登录此账户的用户可管理全部会话。如服务未运行，远程连接会自动启动它。"
        }
        "SSH client" => "SSH 客户端",
        "Client name" => "客户端名称",
        "Shown to remote ReConsole services for identification only. Use up to 64 letters (A–Z), digits, - or _. Clear to use the computer name." => {
            "供远端 ReConsole 识别客户端。限 64 个英文字母、数字、- 或 _，留空时根据计算机名自动生成。"
        }
        "ReConsole, scrollback, startup and active SSH clients" => {
            "ReConsole、回滚历史、启动选项与活动 SSH 客户端"
        }
        "Scrollback history" => "服务回滚历史",
        "Scrollback rows" => "回滚行数",
        "New sessions keep rows that scroll off the main screen, even while disconnected. Set to 0 to turn off history on this service." => {
            "仅对新会话生效。断开连接后仍保留滚出主屏的行。设为 0 可关闭此服务的回滚历史。"
        }
        "Cannot read scrollback settings for this service." => "无法读取此服务的回滚设置。",
        "Cannot save scrollback settings for this service." => "无法保存此服务的回滚设置。",
        "Invalid scrollback settings from the remote service." => "远程服务返回的回滚设置无效。",
        "Scrollback settings saved." => "回滚设置已保存。",
        "Add and connect" => "添加并连接",
        "Install SSH public key" => "安装 SSH 公钥",
        "Paste your OpenSSH public key" => "粘贴 OpenSSH 格式的公钥",
        "Enter one Ed25519, ECDSA P-256 or RSA public key." => {
            "请输入一条 Ed25519、ECDSA P-256 或 RSA 公钥。"
        }
        "Install only your own key. Its private key will allow SSH login to this account." => {
            "请只安装你自己的公钥。对应私钥可通过 SSH 登录此账户。"
        }
        "Install" => "安装",
        "Installing…" => "正在安装…",
        "SSH public key installed." => "SSH 公钥已安装。",
        "SSH public key already installed." => "SSH 公钥已存在。",
        "The returned fingerprint does not match the selected key." => {
            "服务端返回的指纹与所选公钥不符。"
        }
        "Check the client name in Settings → General." => "请检查“设置 → 通用”中的客户端名称。",
        "No ReConsole handshake after SSH login. Check the service name and SSH PATH, or upgrade the remote bridge and service." => {
            "SSH 已登录，但 ReConsole 未响应握手。请检查服务名和 SSH 的 PATH，或升级远端桥接程序与服务。"
        }
        "Incompatible ReConsole protocol" => "ReConsole 协议不兼容",
        "This service did not complete the required ReConsole handshake" => {
            "远端服务未完成所需的 ReConsole 握手"
        }
        "Invalid ReConsole handshake. Check the bridge and service versions." => {
            "ReConsole 握手响应无效，请核对桥接程序和服务版本。"
        }
        "SSH connected, but the ReConsole manager is unavailable. Check service status, permissions and the installed bridge." => {
            "SSH 已登录，但无法访问 ReConsole 管理器。请检查服务状态、权限和桥接程序。"
        }
        "Upgrade ReConsole on the remote host." => "请升级远端 ReConsole。",
        "Upgrade TerraTerm on this device." => "请升级本机 TerraTerm。",
        "Client" => "客户端",
        "Protocol" => "协议",
        "Online" => "在线",
        "Pending" => "连接中",
        "Offline" => "离线",
        "Limit" => "协议受限",
        "Unavailable on this service" => "此服务不支持",
        "Read-only viewing" => "只读查看",
        "In use · read-only viewing unavailable" => "已占用 · 不支持只读查看",
        "Service stopped" => "服务已停止",
        "Start service" => "启动服务",
        "Restart service" => "重启服务",
        "Restart service?" => "重启服务？",
        "Confirm restart" => "确认重启",
        "Automatic startup" => "开机启动",
        "Start at sign-in" => "登录时启动",
        "Start ReConsole at sign-in" => "ReConsole 开机自启",
        "Start this service in the background when you sign in to Windows. This does not open TerraTerm or change the running service." => {
            "登录 Windows 时在后台启动当前服务实例，不打开 TerraTerm。切换此选项不会立即启停服务。"
        }
        "Startup settings unavailable. Check the matching luncher.exe and the installation that registered this service." => {
            "无法读取启动配置。请检查同目录的 luncher.exe 及注册该服务的安装目录。"
        }
        "Cannot update startup settings. Check luncher.exe and which installation owns this service." => {
            "无法更新启动配置。请检查 luncher.exe 和注册该服务的安装目录。"
        }
        "Running" => "运行中",
        "Stop service" => "停止服务",
        "Stop service?" => "停止服务？",
        "Terminal sessions will keep running. You can reconnect after restarting the service." => {
            "终端会话会继续运行，重新启动服务后可再次连接。"
        }
        "Confirm stop" => "确认停止",
        "Copied" => "已复制",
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
        "Cannot start ReConsole. Check for another manager or a conflicting installation." => {
            "无法启动 ReConsole，请检查其他运行中的管理器或安装冲突。"
        }
        "Cannot stop ReConsole. Refresh and check the running service." => {
            "无法停止 ReConsole，请刷新并检查正在运行的服务。"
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
        "Edit remote host" => "编辑远程主机",
        "Saving does not connect to a new destination or move open terminals." => {
            "保存后不会自动连接新目标，已打开的终端仍留在原主机和服务上。"
        }
        "Config" => "配置",
        "History" => "历史",
        "Configure host" => "配置主机",
        "Transfer compression" => "传输压缩",
        "Compression" => "传输压缩",
        "Off" => "关闭",
        "Auto" => "自动",
        "On" => "开启",
        "Auto avoids double compression. On requires Zstd for terminals. Both can compress large history pages, session lists and read-only views." => {
            "「自动」避免重复压缩；「开启」要求交互终端支持 Zstd。两种模式都可按需压缩较大的历史页、会话列表和旁观画面。"
        }
        "This service does not support Zstd. Update ReConsole or set transfer compression to Auto." => {
            "此服务不支持 Zstd。请升级远端 ReConsole，或将传输压缩改为「自动」。"
        }
        "Connect to view running sessions." => "连接后可查看运行中的会话。",
        "Remote hosts" => "远程主机",
        "Remote host actions" => "远程主机操作",
        "Remote sessions" => "远程会话",
        "Search remote sessions…" => "搜索远程会话…",
        "Search remote hosts…" => "搜索远程主机或服务…",
        "Search host actions…" => "搜索主机操作…",
        "SSH settings" => "SSH 设置",
        "Unpinning does not stop remote sessions." => "移除主机不会终止远程会话。",
        "Unpin host" => "移除主机",
        "Reload SSH profiles" => "重新加载 SSH 配置",
        "Choose a saved SSH host to view its ReConsole sessions and history." => {
            "选择已保存的 SSH 主机，查看其 ReConsole 会话和启动历史。"
        }
        "SSH profile missing, changed or disabled" => "SSH 配置不存在、已变更或被禁用",
        "This host and service are already pinned" => "已添加此主机和服务",
        "Loading…" => "正在加载…",
        "Choose a saved host" => "选择已保存的主机",
        "Save a host in Settings → SSH or ~/.ssh/config first." => {
            "请先在设置 → SSH 或 ~/.ssh/config 中添加主机。"
        }
        "Service name" => "服务名",
        "Built-in SSH · Verify the host key and sign in when prompted." => {
            "内建 SSH · 请根据提示核对主机密钥并登录。"
        }
        "Remote does not support ProxyCommand. Use ProxyJump instead." => {
            "远程连接不支持 ProxyCommand，请改用 ProxyJump。"
        }
        "Remote cannot resolve conditional SSH options or unsupported Include files." => {
            "远程连接无法解析 SSH 条件配置或不支持的 Include 文件。"
        }
        "Invalid or cyclic SSH ProxyJump route (maximum 16 hops)." => {
            "SSH 跳板路径无效、存在循环或超过 16 跳。"
        }
        "SSH login cancelled." => "已取消 SSH 登录。",
        "SSH connection failed." => "SSH 连接失败。",
        "Invalid ReConsole service reply" => "ReConsole 服务响应无效",
        "Invalid terminal size" => "终端尺寸无效",
        "Invalid ReConsole session or launch ID" => "ReConsole 会话名或启动记录 ID 无效",
        "The new session is not running" => "新会话未运行",
        "Invalid ReConsole service name" => "ReConsole 服务名无效",
        "ReConsole bridge disconnected. Check SSH authentication, known hosts and the remote service." => {
            "ReConsole 连接已断开。请检查 SSH 身份验证、主机密钥和远端服务。"
        }
        "ReConsole bridge timed out" => "ReConsole 连接超时",
        "The remote session exited" => "远程会话已退出",
        "Update ReConsole on the remote host to use this operation" => {
            "此操作需要更新远端 ReConsole"
        }
        "The remote ReConsole service rejected the request" => {
            "远端 ReConsole 拒绝请求，请检查权限及会话是否被占用"
        }
        "ReConsole request is too large" => "ReConsole 请求过大",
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
        "Terminal output was interrupted (EOF). The program may still be running. Reconnect from the session list." => {
            "终端输出意外中断（EOF）。程序可能仍在运行，请从会话列表重新接入。"
        }
        "Drop to insert paths" => "松开以输入路径",
        "Cannot insert these paths. Drop valid files or folders without control characters." => {
            "无法输入这些路径。请拖入有效的文件或文件夹，路径中不能包含控制字符。"
        }
        "The input queue is full. No paths were inserted." => "输入队列已满，未输入路径。",
        "Input not sent. Wait for the queue to clear or paste less text." => {
            "输入未发送。请等队列腾出空间，或减少单次粘贴的内容。"
        }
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
        "Search running sessions…" => "搜索运行中的会话…",
        "Search launch history…" => "搜索启动历史…",
        "No recent local launches" => "暂无本地启动历史",
        "Choose a folder for this shell" => "选择工作目录并启动此终端",
        "Could not open the folder picker" => "无法打开目录选择器",
        "Remove from history" => "从历史中移除",
        "Clear history" => "清空历史",
        "Choose folder" => "选择目录",
        "Search folders or enter a path…" => "搜索目录或输入远端路径…",
        "Parent folder" => "上级目录",
        "Home directory" => "主目录",
        "Select this folder" => "选用此目录",
        "Drives" => "驱动器",
        "Go to folder" => "转到目录",
        "Back" => "返回",
        "Use this folder" => "在此目录启动",
        "More folders…" => "更多目录…",
        "New remote profile…" => "新建远端配置…",
        "Launch options" => "启动选项",
        "No saved serial profiles on this host" => "此主机没有已保存的串口配置",
        "Default shell" => "默认 Shell",
        "Update remote ReConsole for automatic profile discovery." => {
            "更新远端 ReConsole 可自动发现已安装的程序。"
        }
        "Saving…" => "正在保存…",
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
        "Session actions" => "会话操作",
        "Search session actions…" => "搜索会话操作…",
        "Terminal size" => "终端尺寸",
        "Controller" => "控制端",
        "Observers" => "旁观人数",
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
        "Command line, for example bash -l, zsh or omp" => "命令行，例如 bash -l、zsh 或 omp",
        "Saved on the remote host. Do not include passwords or tokens." => {
            "配置保存在远端主机，请勿填写密码或令牌。"
        }
        "Unclosed quote or incomplete escape" => "引号未闭合或转义不完整",
        "Serial commands are not allowed in shell profiles." => "Shell 配置不能使用串口命令。",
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
        "Background updates" => "后台更新",
        "Stable" => "稳定版",
        "Beta" => "Beta 测试版",
        "Manual check" => "手动检查",
        "Check for updates" => "检查更新",
        "Portable copy · check GitHub for a newer release." => "便携版可在 GitHub 检查更新。",
        "Up to date. New versions download automatically and install on exit." => {
            "已是最新版本。新版本会自动下载，在退出时静默安装。"
        }
        "Checking GitHub Releases…" => "正在检查 GitHub 更新…",
        "No newer release is available." => "已是最新版本。",
        "New release available." => "有新版本可用。",
        "Open release" => "前往下载",
        "Downloading and verifying the installer…" => "正在下载并校验安装包…",
        "Ready to install on exit. Detached sessions and a running ReConsole service can postpone the update." => {
            "已就绪，退出后安装。若仍有已分离的会话或 ReConsole 服务占用文件，安装将延后。"
        }
        "Could not start the update worker." => "无法启动更新任务。",
        "The release has no verifiable Windows x64 installer." => {
            "该版本没有可验证的 Windows x64 安装包。"
        }
        "GitHub limited the update check. Try again later." => {
            "GitHub 限制了更新请求，请稍后再试。"
        }
        "Could not check GitHub Releases. Check your connection." => {
            "无法获取 GitHub 发布信息，请检查网络连接。"
        }
        "Installer verification failed. Nothing will be installed." => {
            "安装包校验失败，已阻止安装。"
        }
        "Could not download the update. Check the connection and available disk space." => {
            "更新下载失败，请检查网络连接及剩余磁盘空间。"
        }
        "Could not open link" => "无法打开链接",
        "Ctrl+click to open" => "按住 Ctrl 单击打开",
        "Could not open file or folder" => "无法打开文件或文件夹",
        "Diagnostics" => "诊断",
        "Diagnostic logs" => "诊断日志",
        "Save a ZIP locally. Nothing is uploaded." => "将 ZIP 压缩包保存到本地，不会上传任何数据。",
        "Export ZIP…" => "导出 ZIP…",
        "Choose a folder for the diagnostics ZIP" => "选择诊断压缩包的保存目录",
        "Include the latest crash minidump in this export" => {
            "附带最近一次崩溃的微型转储（仅本次）"
        }
        "Minidumps may contain sensitive data. Share with care." => {
            "崩溃转储可能包含敏感数据，请谨慎分享。"
        }
        "Choosing a folder…" => "正在选择保存目录…",
        "Exporting diagnostics…" => "正在导出诊断数据…",
        "Diagnostics saved:" => "诊断数据已保存：",
        "Export failed. Check folder permissions and free space." => {
            "导出失败，请检查目录写入权限和剩余磁盘空间。"
        }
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
        "Show serial ports" => "显示串口",
        "Show serial options in launchers and scan for COM ports when opening the new tab menu." => {
            "在启动器中显示串口选项，打开新建标签下拉菜单时检测 COM 端口。"
        }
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

        "Reconnect tabs on startup" => "启动时自动重连标签",
        "Open default terminal on startup" => "启动时打开默认终端",
        "Applies only to normal startup with no restored tabs. Turn off to show shortcuts instead. Explicit launches are unaffected." => {
            "没有恢复标签时打开默认终端。关闭后显示快捷操作页，不影响指定命令启动。"
        }
        "Inline tab confirmation" => "便捷标签确认",
        "Click × to show Detach and Abort on the tab instead of opening a dialog." => {
            "点击 × 后，直接在标签上显示「分离」和「终止」，不再弹窗。"
        }
        "Reconnect persistent tabs left open at window close. Click a tab number to toggle persistence. Manually detached tabs stay in Sessions." => {
            "重连关闭窗口时仍打开的常驻标签。点击标签数字可切换常驻状态。手动分离的会话可从会话列表重连。"
        }
        "Local scrollback rows" => "本地回滚行数",
        "For built-in SSH and older hosts without scrollback pages. Set to 0 to disable. For ReConsole sessions, see Service." => {
            "适用于内置 SSH 和不支持回滚分页的旧版宿主。设为 0 即关闭。ReConsole 会话的回滚上限请在“服务”中设置。"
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
