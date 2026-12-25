// SPDX-License-Identifier: GPL-3.0-or-later
//! Interface language: Chinese and English, chosen in Settings or taken from
//! the system. `tr` takes the Chinese text a call site shows and returns the
//! English one while English is active, so a string without a translation
//! still shows.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lang {
    /// The system's interface language.
    #[default]
    Auto,
    ZhCn,
    EnUs,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Auto, Lang::ZhCn, Lang::EnUs];

    /// What the language picker calls it, in the language it names.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr("跟随系统"),
            Self::ZhCn => "简体中文",
            Self::EnUs => "English",
        }
    }
}

/// 0 auto, 1 Chinese, 2 English: the language the interface shows in.
static ACTIVE: AtomicU8 = AtomicU8::new(0);

/// Sets the language the interface shows in.
pub fn set(lang: Lang) {
    let resolved = match lang {
        Lang::Auto => system(),
        other => other,
    };
    ACTIVE.store(
        match resolved {
            Lang::EnUs => 2,
            _ => 1,
        },
        Ordering::Relaxed,
    );
}

/// Whether English is active.
fn english() -> bool {
    ACTIVE.load(Ordering::Relaxed) == 2
}

pub fn locale() -> cpui::Locale {
    if english() {
        cpui::Locale::en()
    } else {
        cpui::Locale::zh_cn()
    }
}

/// The system's interface language: Chinese for a Chinese Windows, English
/// otherwise.
fn system() -> Lang {
    #[cfg(windows)]
    {
        // The low ten bits of the user's UI language are its primary language
        // id, and 0x04 is Chinese.
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        if id & 0x3ff == 0x04 {
            return Lang::ZhCn;
        }
        return Lang::EnUs;
    }
    #[cfg(not(windows))]
    {
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .unwrap_or_default();
        if locale.to_lowercase().starts_with("zh") {
            Lang::ZhCn
        } else {
            Lang::EnUs
        }
    }
}

/// The text of the interface in the active language.
pub fn tr(text: &'static str) -> &'static str {
    if !english() {
        return text;
    }
    match text {
        // ---- Chrome. ----
        "命令面板  Ctrl+Shift+P" => "Command palette  Ctrl+Shift+P",
        "ReConsole 会话  Ctrl+Shift+R" => "ReConsole sessions  Ctrl+Shift+R",
        "查找  Ctrl+Shift+F" => "Find  Ctrl+Shift+F",
        "设置  Ctrl+," => "Settings  Ctrl+,",
        "最小化" => "Minimize",
        "最大化或还原" => "Maximize or restore",
        "关闭窗口" => "Close window",
        "关闭标签" => "Close tab",
        "临时会话" => "Temporary session",
        "新建默认终端" => "New default terminal",
        "选择终端  Ctrl+T" => "Choose a terminal  Ctrl+T",
        "设置" => "Settings",
        "关闭标签？" => "Close tab?",
        "关闭窗口？" => "Close window?",
        "关闭并终止" => "Close and end",
        "分离到后台" => "Detach",
        "分离会保留后台进程，可从会话列表手动重连。" => {
            "Detach keeps the process running. Reconnect from Sessions."
        }
        "终止会结束进程，未保存的工作将丢失。" => {
            "Ending the process discards unsaved work."
        }
        "普通会话将分离。临时会话不会自动恢复，是否终止？" => {
            "Regular sessions will detach. Temporary sessions won’t reopen automatically. End them now?"
        }
        "全部分离" => "Detach all",
        "终止临时会话" => "End temporary sessions",
        "新建临时终端" => "New temporary terminal",
        "临时会话 · 不自动恢复" => "Temporary · no auto-restore",
        "已分离 · 可从会话列表重连" => "Detached · reconnect from Sessions",

        // ---- Activity. ----
        "错误" => "error",
        "暂停" => "paused",
        "[进行中]  " => "[running]  ",
        "[成功]  " => "[done]  ",
        "[失败]  " => "[failed]  ",
        "[已结束]  " => "[finished]  ",

        // ---- Terminal and its context menu. ----
        "复制" => "Copy",
        "粘贴" => "Paste",
        "全选" => "Select all",
        "查找" => "Find",
        "向上回溯" => "Scrolled back",
        "行 · 拖动滚动条 · Shift + ←/→ 横向查看" => {
            "lines · drag the scrollbar · Shift + ←/→ to scroll sideways"
        }
        "历史暂不可用 · 滚动重试" => "History is unavailable · scroll to retry",
        "历史已截断 · 已定位到最早保留行" => {
            "History was truncated · at the oldest kept line"
        }
        "正在读取历史…" => "Reading history…",
        "更早的历史已被回收" => "Older history was dropped",

        // ---- Find bar. ----
        "查找…" => "Find…",
        "上一个 (Shift+Enter)" => "Previous (Shift+Enter)",
        "下一个 (Enter)" => "Next (Enter)",
        "关闭 (Esc)" => "Close (Esc)",

        // ---- New terminal flyout. ----
        "本地" => "Local",
        "SSH" => "SSH",
        "串口" => "Serial",
        "自定义 Shell…" => "Custom shell…",
        "临时连接…" => "Quick connect…",
        "未检测到串口" => "No serial ports found",

        // ---- Command palette. ----
        "命令面板" => "Command palette",
        "切换标签" => "Switch tab",
        "移到新分栏" => "Move to a new column",
        "移入此栏" => "Move into this column",
        "合并所有分栏" => "Merge all columns",
        "当前分栏只有一个标签" => "This column has only one tab",
        "窗口太窄，无法继续分栏" => "The window is too narrow for another column",
        "ReConsole 会话" => "ReConsole sessions",
        "新建本地终端" => "New local terminal",
        "自定义 Shell" => "Custom shell",
        "临时 SSH 连接" => "Quick SSH connection",
        "新建 SSH 终端" => "New SSH terminal",
        "新建串口终端" => "New serial terminal",
        "连接已有会话" => "Connect an existing session",
        "会话详情" => "Session details",
        "移除已退出的会话？" => "Remove the exited session?",
        "分离当前标签" => "Detach the current tab",
        "查找终端内容" => "Find in the terminal",
        "切换全屏" => "Toggle full screen",
        "切换禅模式" => "Toggle zen mode",
        "新建窗口" => "New window",
        "会话" => "Session",
        "视图" => "View",
        "窗口" => "Window",
        "输入命令…" => "Type a command…",
        "搜索名称或命令…" => "Search names or commands…",
        "搜索会话…" => "Search sessions…",
        "搜索终端…" => "Search terminals…",
        "搜索主机…" => "Search hosts…",
        "跳转到标签 — 序号或名称" => "Jump to a tab — its number or name",
        "没有匹配项" => "No matches",
        "切换" => "Switch",
        "重连" => "Reconnect",
        "已占用" => "In use",
        "不可用" => "Unavailable",
        "已退出 · 移除" => "Exited · remove",
        "命令及工作目录" => "Command and working directory",
        "工作目录" => "Working directory",
        "工作目录（可选）" => "Working directory (optional)",
        "选择目录" => "Choose a directory",
        "配置名称" => "Profile name",
        "命令行，例如 cmd.exe /d" => "Command line, for example cmd.exe /d",
        "参数将写入本机注册记录，请勿填写密码或令牌。" => {
            "Arguments are written to the local registry; do not put passwords or tokens in them."
        }
        "由 Windows OpenSSH 处理主机密钥验证和登录。" => {
            "Windows OpenSSH handles host key verification and login."
        }
        "会话已断开" => "The session was disconnected",
        "删除注册记录和对应凭据。仅能移除已确认退出的会话。" => {
            "Deletes the registry record and its credentials. Only a session confirmed exited can be removed."
        }
        "设备" => "Device",
        "选择设备" => "Choose a device",
        "模式" => "Mode",
        "波特率" => "Baud rate",
        "数据 / 校验 / 停止" => "Data / parity / stop",
        "流控" => "Flow control",
        "无" => "None",
        "奇" => "Odd",
        "偶" => "Even",
        "Log · 安全日志" => "Log · security log",
        "AT · 指令" => "AT · commands",
        "Ctrl+A 后按 R 重连、B 切速率、N 切换 AT 行尾、Q 退出" => {
            "After Ctrl+A press R to reconnect, B to change the baud rate, N to switch the AT line ending, Q to quit"
        }
        "刷新" => "Refresh",
        "连接" => "Connect",
        "仅本次" => "Just once",
        "保存并启动" => "Save and start",
        "连接串口" => "Connect the port",
        "复制名称" => "Copy name",
        "关闭…" => "Close…",
        "分离" => "Detach",
        "取消" => "Cancel",
        "确认移除" => "Remove",

        // ---- Font picker. ----
        "字体设置" => "Font settings",
        "搜索字体…" => "Search fonts…",
        "内置" => "Built-in",
        "系统" => "System",
        "字体回退链" => "Font fallback chain",
        "从字体列表添加字体。" => "Add fonts from the list.",
        "预览" => "Preview",
        "无结果" => "No results",
        "安装更多 Nerd Fonts →" => "Install more Nerd Fonts →",
        "应用" => "Apply",
        "添加到字体列表" => "Add to the font list",
        "从字体列表移除" => "Remove from the font list",

        // ---- Settings page. ----
        "通用" => "General",
        "外观" => "Appearance",
        "配置" => "Profiles",
        "关于" => "About",
        "基于 ReConsole 的原生终端工作区" => {
            "Native terminal workspace powered by ReConsole"
        }
        "更新" => "Updates",
        "自动更新" => "Automatic updates",
        "自动检查更新" => "Check for updates automatically",
        "手动检查" => "Manual check",
        "检查更新" => "Check for updates",
        "启动时检查是否有新版本。" => "Check for a new version at startup.",
        "立即检查是否有新版本。" => "Check for a new version now.",
        "暂未开放" => "Not yet available",
        "无法打开链接" => "Could not open link",
        "界面皮肤" => "Interface skin",
        "字体" => "Font",
        "默认终端" => "Default terminal",
        "默认参数" => "Default parameters",
        "输入法" => "Input method",
        "语言" => "Language",
        "搜索设置" => "Search settings",
        "搜索结果" => "Search results",
        "未找到匹配的设置" => "No matching settings",
        "恢复默认" => "Restore default",
        "界面语言" => "Interface language",
        "界面与设置使用的语言。" => {
            "The language of the interface and of these settings."
        }
        "跟随系统" => "Follow the system",
        "简体中文" => "Simplified Chinese",
        "启动时自动重连标签" => "Reconnect tabs on startup",
        "仅重连关闭窗口时仍打开的普通标签。临时标签和手动分离的标签不会重连。" => {
            "Only regular tabs left open when you close the window reconnect. Temporary and manually detached tabs are excluded."
        }
        "新会话历史" => "New session history",
        "每个新会话保留的回滚内容上限，单位 MiB。" => {
            "How much scrollback each new session keeps, in MiB."
        }
        "输入法定位" => "Input method position",
        "候选窗跟随终端光标，或固定在左下角。" => {
            "The candidate window follows the terminal cursor, or stays in the bottom left."
        }
        "作用于设置、菜单、命令面板与标签栏。" => {
            "Applies to settings, menus, the command palette and the tab bar."
        }
        "字体族" => "Font family",
        "字号" => "Font size",
        "终端字体的像素大小。" => "The terminal font's size in pixels.",
        "新建标签的默认终端" => "Default terminal for new tabs",
        "+ 按钮与命令面板使用。" => "Used by the + button and the command palette.",
        "新建串口终端时预填的端口。" => "The port a new serial terminal starts with.",
        "数据位" => "Data bits",
        "校验" => "Parity",
        "停止位" => "Stop bits",
        "配置…" => "Configure…",
        "系统 cmd" => "System cmd",
        "请重新选择配置" => "Choose a profile again",
        "自动识别" => "Automatic",
        "固定在左下角" => "Bottom left",
        "跟随原生光标" => "Follow the native cursor",
        "尚无自定义配置，在命令面板中选择“自定义 Shell…”创建。" => {
            "No custom profiles yet; create one with “Custom shell…” in the command palette."
        }
        "自定义配置" => "Custom profiles",
        "移除" => "Remove",
        "主机" => "Hosts",
        "~/.ssh/config 中没有 Host 条目。" => "~/.ssh/config has no Host entries.",
        "许可" => "License",
        "已检测到：{}" => "Detected: {}",
        "版本" => "Version",

        "系统目录路径过长" => "System directory path is too long",
        "展开配置时环境变量已更改" => {
            "Environment variable changed while expanding profile"
        }
        "请输入一行命令" => "Enter a single command line",
        "程序路径的引号未闭合" => "Unclosed executable path quote",
        "程序路径后需要空格" => "Expected a space after the executable path",
        "请输入程序名称" => "Enter an executable name",
        "工作目录无效" => "Invalid working directory",
        "找不到用户目录" => "No user directory",
        "请输入配置名称" => "Enter a profile name",
        "请选择已存在的本地工作目录" => "Choose an existing local working directory",
        "请输入 [user@]host[:port] 或 ssh://[user@]host[:port]" => {
            "Expected [user@]host[:port] or ssh://[user@]host[:port]"
        }
        "仅填写 SSH 用户名，请勿输入密码" => {
            "Enter only an SSH username, never a password"
        }
        "SSH 端口范围为 1 到 65535" => "SSH port must be between 1 and 65535",
        "请输入串口名称，例如 COM1" => "Expected a COM port such as COM1",
        "波特率必须为正数" => "Baud rate must be positive",
        "数据位范围为 5 到 8" => "Expected 5–8 data bits",
        "停止位必须为 1 或 2" => "Expected 1 or 2 stop bits",
        "Windows 不支持 5 个数据位与 2 个停止位的组合" => {
            "Windows does not support 5 data bits with 2 stop bits"
        }
        "找不到串口辅助程序" => "Missing serial helper",
        "辅助程序路径无效" => "Invalid helper path",

        // ---- Sessions and the workspace. ----
        "无法连接 ReConsole" => "Cannot reach ReConsole",
        "默认配置已失效，请在设置中重新选择" => {
            "The default profile is gone; choose another in Settings"
        }
        "缺少程序名" => "The program name is missing",
        "其他窗口正在使用，未抢占" => "Another window uses it; not taken over",
        "进程已退出，未重新执行命令" => {
            "The process exited; the command was not run again"
        }
        "无法验证会话" => "The session cannot be verified",
        "原宿主已更换，请手动选择" => "The host changed; choose it by hand",
        "原会话已断开，未终止进程" => {
            "The session was disconnected; the process was not ended"
        }
        "未指定可执行文件" => "No executable was given",
        "会话线程已退出" => "The session thread exited",
        "会话身份已变更" => "The session identity changed",

        other => other,
    }
}
