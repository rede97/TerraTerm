// SPDX-License-Identifier: GPL-3.0-or-later
pub(super) const NAME: &str = "简体中文";

pub(super) fn translate(text: &'static str) -> &'static str {
    match text {
        // ---- Chrome. ----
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
        "Local" => "本地",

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
        "Confirm clear" => "确认清空",
        "Open with profile…" => "选择终端配置…",
        "Open with profile" => "选择终端配置",
        "Folder not found" => "找不到文件夹",
        "Profile not found" => "找不到终端配置",
        "Quick connect…" => "临时连接…",
        "No serial ports found" => "未检测到串口",

        // ---- Command palette. ----
        "Select" => "选择",
        "Open" => "打开",
        "Command palette" => "命令面板",
        "Switch tab" => "切换标签",
        "Move to a new column" => "移到新分栏",
        "Move into this column" => "移入此栏",
        "Merge all columns" => "合并所有分栏",
        "This column has only one tab" => "当前分栏只有一个标签",
        "The window is too narrow for another column" => "窗口太窄，无法继续分栏",
        "ReConsole sessions" => "ReConsole 会话",
        "New local terminal" => "新建本地终端",
        "New profile…" => "新建配置…",
        "Quick SSH connection" => "临时 SSH 连接",
        "New SSH terminal" => "新建 SSH 终端",
        "New serial terminal" => "新建串口终端",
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
        "Windows OpenSSH handles host key verification and login." => {
            "由 Windows OpenSSH 处理主机密钥验证和登录。"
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
        "Log · security log" => "Log · 安全日志",
        "AT · commands" => "AT · 指令",
        "After Ctrl+A press R to reconnect, B to change the baud rate, N to switch the AT line ending, Q to quit" => {
            "Ctrl+A 后按 R 重连、B 切速率、N 切换 AT 行尾、Q 退出"
        }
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
        "Default parameters" => "默认参数",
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
        "The port a new serial terminal starts with." => "新建串口终端时预填的端口。",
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
        "Missing serial helper" => "找不到串口辅助程序",
        "Invalid helper path" => "辅助程序路径无效",
        "Invalid TerraTerm serial registration" => "TerraTerm 串口会话注册信息无效",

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
