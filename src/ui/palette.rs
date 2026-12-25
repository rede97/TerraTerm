// SPDX-License-Identifier: GPL-3.0-or-later
//! TTerm command palette (`src/ui/kit/palette.css`) and its dialogs
//! (`src/ui/kit/confirm.css`), drawn as opaque CPUI overlays.
pub(super) mod flyout;

use super::{
    Tab,
    kit::{self, ButtonKind, CLEAR, white},
    pane::render::CHROME_MONO,
    theme::{FS_BODY, FS_CAPTION, FS_CTRL, FS_LABEL, FS_MD, Skin, Tokens, WEIGHT_TITLE, WEIGHT_UI},
};
use crate::{
    i18n::tr,
    profiles::{self, Profile},
    serial::{self, Flow, Mode, Parity},
    settings::{Bookmark, Settings},
};
use cpui::{
    FileDialog, IconName as Icon, Key, Place, Response, Shortcut, Sizing, Style, Theme, Ui,
};
use reconsole::{SessionInfo, Status};
use std::io;

fn icon(command: &[String]) -> Icon {
    if serial::from_command(command).is_some() {
        return Icon::Usb;
    }
    if command
        .first()
        .and_then(|s| std::path::Path::new(s).file_stem())
        .is_some_and(|s| s.eq_ignore_ascii_case("ssh"))
    {
        Icon::Globe
    } else {
        Icon::Terminal
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Commands,
    Tabs,
    Sessions,
    Local,
    Custom,
    Ssh,
    Temporary,
    Serial,
    Details,
    Terminate,
    CloseWindow,
    Forget,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Commands => tr("命令面板"),
            Self::Tabs => tr("切换标签"),
            Self::Sessions => tr("ReConsole 会话"),
            Self::Local => tr("新建本地终端"),
            Self::Custom => tr("自定义 Shell"),
            Self::Ssh => "SSH · OpenSSH",
            Self::Temporary => tr("临时 SSH 连接"),
            Self::Serial => tr("新建串口终端"),
            Self::Details => tr("会话详情"),
            Self::Terminate => tr("关闭标签？"),
            Self::CloseWindow => tr("关闭窗口？"),
            Self::Forget => tr("移除已退出的会话？"),
        }
    }

    /// Dialog pages use the confirm chrome; the others use the palette.
    fn dialog(self) -> bool {
        matches!(
            self,
            Self::Custom
                | Self::Temporary
                | Self::Serial
                | Self::Details
                | Self::Terminate
                | Self::CloseWindow
                | Self::Forget
        )
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Commands => tr("输入命令…"),
            Self::Tabs => tr("跳转到标签 — 序号或名称"),
            Self::Sessions => tr("搜索会话…"),
            Self::Local => tr("搜索终端…"),
            Self::Ssh => tr("搜索主机…"),
            _ => tr("搜索名称或命令…"),
        }
    }

    /// `.pal-footer`: the key hints of a secondary page; the command root has none.
    fn footer(self) -> Vec<(&'static str, &'static str)> {
        match self {
            Self::Commands => Vec::new(),
            Self::Sessions | Self::Ssh => vec![("↑↓", tr("选择")), ("↵", tr("连接"))],
            Self::Temporary => vec![("↵", tr("连接"))],
            _ => vec![("↑↓", tr("选择")), ("↵", tr("打开"))],
        }
    }
}

#[derive(Clone)]
pub enum Action {
    Show(Page),
    Flyout,
    Settings,
    CloseTab(String),
    Default,
    Temporary,
    StartOnce(Profile),
    EndTemporary,
    DetachAll,
    Select(String),
    Split,
    Merge,
    Details(String),
    Detach(String),
    Join(String),
    Start(Profile),
    Find,
    Fullscreen,
    Zen,
    SaveProfile(Profile),
    ConnectSerial(Profile),
    Remove(String),
    Forget(String),
    Stop(Bookmark),
    Window,
    Close,
}

pub fn shortcut(ui: &Ui<'_>) -> Option<Action> {
    let input = ui.input();
    if !input.preedit.is_empty() {
        return None;
    }
    use Action::*;
    let has = |s| input.shortcuts.contains(&s);
    if has(Shortcut::command('p').shift()) {
        Some(Show(Page::Commands))
    } else if has(Shortcut::command('p')) {
        Some(Show(Page::Tabs))
    } else if has(Shortcut::command('r').shift()) {
        Some(Show(Page::Sessions))
    } else if has(Shortcut::command('t')) {
        Some(Flyout)
    } else if has(Shortcut::command(',')) {
        Some(Settings)
    } else if has(Shortcut::command('w')) {
        Some(CloseTab(String::new()))
    } else if has(Shortcut::command('n').shift()) {
        Some(Window)
    } else if has(Shortcut::new(Key::F11).shift()) {
        Some(Zen)
    } else if has(Shortcut::new(Key::F11)) {
        Some(Fullscreen)
    } else {
        None
    }
}

struct Item {
    label: String,
    meta: String,
    icon: Option<Icon>,
    badge: Option<String>,
    kbd: Option<String>,
    group: Option<&'static str>,
    mono: bool,
    search: String,
    action: Option<Action>,
}

impl Item {
    fn new(
        label: impl Into<String>,
        meta: impl Into<String>,
        icon: Option<Icon>,
        action: Option<Action>,
    ) -> Self {
        let label = label.into();
        let meta = meta.into();
        let search = format!("{label} {meta}").to_lowercase();
        Self {
            label,
            meta,
            icon,
            badge: None,
            kbd: None,
            group: None,
            mono: false,
            search,
            action,
        }
    }

    fn group(mut self, group: &'static str) -> Self {
        self.group = Some(group);
        self
    }

    fn kbd(mut self, kbd: &str) -> Self {
        self.kbd = Some(kbd.into());
        self
    }

    fn badge(mut self, badge: String) -> Self {
        self.badge = Some(badge);
        self
    }

    fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

#[derive(Default)]
pub struct Palette {
    page: Option<Page>,
    items: Vec<Item>,
    query: String,
    selected: usize,
    submitted: bool,
    target: String,
    name: String,
    command: String,
    cwd: String,
    pub ports: Vec<String>,
    pub serial: serial::Settings,
    pub local: Vec<Profile>,
    pub hosts: Vec<String>,
    pub sessions: Vec<SessionInfo>,
    error: String,
}

impl Palette {
    pub fn open(&self) -> bool {
        self.page.is_some()
    }

    pub fn show(&mut self, page: Page, tabs: &[Tab], settings: &Settings) {
        self.page = Some(page);
        self.query.clear();
        self.error.clear();
        self.selected = 0;
        if page == Page::Serial {
            self.serial = settings.serial.clone();
        }
        if matches!(page, Page::Custom | Page::Local) {
            self.name.clear();
            self.command.clear();
            self.cwd.clear();
        }
        self.populate(tabs);
    }

    pub fn close(&mut self) {
        self.page = None;
    }

    pub fn ports(&mut self, ports: Vec<String>) {
        self.ports = ports;
    }

    pub fn populate(&mut self, tabs: &[Tab]) {
        use Action::*;
        self.items.clear();
        match self.page {
            Some(Page::Commands) => {
                for (label, icon, kbd, group, action) in [
                    (
                        tr("新建本地终端"),
                        Icon::Terminal,
                        "Ctrl+T",
                        tr("会话"),
                        Show(Page::Local),
                    ),
                    (
                        tr("新建临时终端"),
                        Icon::Terminal,
                        "",
                        tr("会话"),
                        Temporary,
                    ),
                    (
                        tr("新建 SSH 终端"),
                        Icon::Globe,
                        "",
                        tr("会话"),
                        Show(Page::Ssh),
                    ),
                    (
                        tr("临时 SSH 连接"),
                        Icon::ArrowUpRight,
                        "",
                        tr("会话"),
                        Show(Page::Temporary),
                    ),
                    (
                        tr("新建串口终端"),
                        Icon::Usb,
                        "",
                        tr("会话"),
                        Show(Page::Serial),
                    ),
                    (
                        tr("连接已有会话"),
                        Icon::Layers,
                        "Ctrl+Shift+R",
                        tr("会话"),
                        Show(Page::Sessions),
                    ),
                    (
                        tr("切换标签"),
                        Icon::List,
                        "Ctrl+P",
                        tr("会话"),
                        Show(Page::Tabs),
                    ),
                    (
                        tr("会话详情"),
                        Icon::Info,
                        "",
                        tr("会话"),
                        Details(String::new()),
                    ),
                    (
                        tr("关闭标签"),
                        Icon::Close,
                        "Ctrl+W",
                        tr("会话"),
                        CloseTab(String::new()),
                    ),
                    (
                        tr("分离当前标签"),
                        Icon::Unlink,
                        "Ctrl+]",
                        tr("会话"),
                        Detach(String::new()),
                    ),
                    (
                        tr("查找终端内容"),
                        Icon::Search,
                        "Ctrl+Shift+F",
                        tr("视图"),
                        Find,
                    ),
                    (
                        tr("移到新分栏"),
                        Icon::FloatingWindow,
                        "",
                        tr("视图"),
                        Split,
                    ),
                    (tr("合并所有分栏"), Icon::Layers, "", tr("视图"), Merge),
                    (tr("设置"), Icon::Settings, "Ctrl+,", tr("视图"), Settings),
                    (tr("切换全屏"), Icon::Expand, "F11", tr("视图"), Fullscreen),
                    (tr("切换禅模式"), Icon::Shrink, "Shift+F11", tr("视图"), Zen),
                    (
                        tr("新建窗口"),
                        Icon::FloatingWindow,
                        "Ctrl+Shift+N",
                        tr("窗口"),
                        Window,
                    ),
                    (tr("关闭窗口"), Icon::Close, "Alt+F4", tr("窗口"), Close),
                ] {
                    let mut item = Item::new(label, "", Some(icon), Some(action)).group(group);
                    if !kbd.is_empty() {
                        item = item.kbd(kbd);
                    }
                    self.items.push(item);
                }
            }
            Some(Page::Tabs) => {
                for (index, tab) in tabs.iter().enumerate() {
                    self.items.push(
                        Item::new(
                            &tab.mark.label,
                            if tab.temporary() {
                                tr("临时会话")
                            } else {
                                &tab.mark.name
                            },
                            None,
                            Some(Select(tab.mark.name.clone())),
                        )
                        .mono()
                        .badge(format!("{}", index + 1)),
                    );
                }
            }
            Some(Page::Local) => {
                for p in &self.local {
                    let Some(exe) = p.command.first() else {
                        continue;
                    };
                    let hint = std::path::Path::new(exe)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(exe);
                    self.items.push(Item::new(
                        &p.name,
                        hint,
                        Some(Icon::Terminal),
                        Some(Start(p.clone())),
                    ));
                }
                self.items.push(Item::new(
                    tr("自定义 Shell…"),
                    tr("命令及工作目录"),
                    Some(Icon::Plus),
                    Some(Show(Page::Custom)),
                ));
            }
            Some(Page::Ssh) => {
                self.items.push(Item::new(
                    tr("临时连接…"),
                    "user@host:port",
                    Some(Icon::Plus),
                    Some(Show(Page::Temporary)),
                ));
                for host in &self.hosts {
                    if let Ok(profile) = profiles::ssh(host) {
                        self.items.push(Item::new(
                            host,
                            "~/.ssh/config",
                            Some(Icon::Globe),
                            Some(Start(profile)),
                        ));
                    }
                }
            }
            Some(Page::Sessions) => {
                for s in &self.sessions {
                    let (hint, action) = if tabs.iter().any(|t| t.mark.name == s.name) {
                        (tr("切换"), Some(Select(s.name.clone())))
                    } else {
                        match s.status {
                            Status::Detached => (tr("重连"), Some(Join(s.name.clone()))),
                            Status::Attached => (tr("已占用"), None),
                            Status::Unavailable => (tr("不可用"), None),
                            Status::Exited => (tr("已退出 · 移除"), Some(Remove(s.name.clone()))),
                        }
                    };
                    let exe = s
                        .command
                        .first()
                        .and_then(|c| std::path::Path::new(c).file_stem())
                        .and_then(|s| s.to_str())
                        .unwrap_or("");
                    self.items.push(Item::new(
                        &s.name,
                        format!("{exe}   {hint}"),
                        Some(icon(&s.command)),
                        action,
                    ));
                }
            }
            _ => {}
        }
    }

    /// `.pal-row`: icon, index badge, label, key chip and the right-hand meta.
    fn row(ui: &mut Ui<'_>, t: &Tokens, item: &Item, picked: bool, key: &str) -> Response {
        let live = item.action.is_some();
        let (_, hit) = kit::interactive_keyed(ui, key, Style::row().w_fill().mx(4.), |ui, over| {
            let background = if picked {
                t.selected
            } else if over {
                t.hover
            } else {
                CLEAR
            };
            ui.row()
                .absolute()
                .inset(0.)
                .rounded(t.radius_ctrl)
                .bg(background)
                .children(|_| {});
            ui.row()
                .w_fill()
                .items_center()
                .gap(10.)
                .px(12.)
                .py(7.)
                .children(|ui| {
                    if let Some(icon) = item.icon {
                        ui.icon(icon).size(15.).text_color(if picked && live {
                            t.text
                        } else {
                            t.muted
                        });
                    }
                    if let Some(badge) = &item.badge {
                        kit::badge(ui, t, badge, picked);
                    }
                    let label = ui.text(&item.label).w_fill().truncate().text_size(FS_BODY);
                    let label = if item.mono {
                        label.font(CHROME_MONO)
                    } else {
                        label.font_weight(WEIGHT_UI)
                    };
                    label.text_color(if live { t.text } else { t.muted });
                    if let Some(kbd) = &item.kbd {
                        kit::kbd(ui, t, kbd, picked);
                    }
                    if !item.meta.is_empty() {
                        ui.text(&item.meta)
                            .font(CHROME_MONO)
                            .text_size(FS_CAPTION)
                            .w(Sizing::Percent(0.5))
                            .truncate()
                            .text_color(if picked { white(0.72) } else { t.muted });
                    }
                });
        });
        hit
    }

    fn list(&mut self, ui: &mut Ui<'_>, t: &Tokens, page: Page) -> Option<Action> {
        let mut action = None;
        let composing = !ui.input().preedit.is_empty();
        let down = !composing && ui.take_key(Key::Down);
        let up = !composing && ui.take_key(Key::Up);
        // `.pal-input-wrap`: an inset row closed by a hairline; the ">" prefix
        // belongs to the command root only.
        ui.row()
            .w_fill()
            .items_center()
            .bg(t.inset)
            .px(12.)
            .py(11.)
            .rounded_t(t.radius_sm)
            .children(|ui| {
                if page == Page::Commands {
                    ui.text(">")
                        .font(CHROME_MONO)
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .mr(8.)
                        .text_color(t.accent);
                }
                let theme = Theme {
                    muted_foreground: t.faint,
                    font_size: FS_MD,
                    ..ui.theme()
                };
                ui.with_theme(theme, |ui| {
                    let search = ui
                        .text_input(&mut self.query)
                        .unframed()
                        .placeholder(page.placeholder())
                        .autofocus()
                        .w_fill()
                        .response();
                    if search.changed() {
                        self.selected = 0;
                    }
                    if search.submitted() && !composing {
                        self.submitted = true;
                    }
                });
            });
        kit::hairline(ui, t);
        let query = self.query.trim().to_lowercase();
        let visible: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                query
                    .split_whitespace()
                    .all(|term| item.search.contains(term))
            })
            .map(|(index, _)| index)
            .collect();
        let count = visible.len();
        if count != 0 {
            self.selected = if up {
                (self.selected + count - 1) % count
            } else {
                (self.selected + usize::from(down)) % count
            };
        }
        let submitted = std::mem::take(&mut self.submitted);
        let height = (ui.window_size().1 * 0.52)
            .min(420.)
            .min((count.max(1) as f32 * 30. + 8.).max(44.));
        ui.scroll().w_fill().h(height).py(4.).children(|ui| {
            if count == 0 {
                ui.column().w_fill().py(16.).center().children(|ui| {
                    ui.text(tr("没有匹配项"))
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                });
                return;
            }
            let mut group: Option<&str> = None;
            for (row, index) in visible.iter().enumerate() {
                let item = &self.items[*index];
                if item.group.is_some() && item.group != group {
                    group = item.group;
                    ui.column().px(12.).pt(8.).pb(4.).children(|ui| {
                        kit::group_title(ui, group.unwrap_or_default(), t.faint);
                    });
                }
                let picked = self.selected == row;
                let hit = Self::row(ui, t, item, picked, &index.to_string());
                if picked && (down || up) {
                    ui.scroll_into_view(&hit);
                }
                if hit.clicked() || (picked && submitted) {
                    action = item.action.clone();
                }
            }
        });
        if page == Page::Local {
            kit::hairline(ui, t);
            ui.row()
                .w_fill()
                .items_center()
                .gap(6.)
                .px(12.)
                .py(8.)
                .children(|ui| {
                    if kit::button(
                        ui,
                        t,
                        "SSH",
                        ButtonKind::Ghost,
                        0.,
                        Some(Icon::Globe),
                        false,
                    ) {
                        action = Some(Action::Show(Page::Ssh));
                    }
                    if kit::button(
                        ui,
                        t,
                        tr("串口"),
                        ButtonKind::Ghost,
                        0.,
                        Some(Icon::Usb),
                        false,
                    ) {
                        action = Some(Action::Show(Page::Serial));
                    }
                    if let Some([path]) = ui.file_dialog_result("local-dir") {
                        self.cwd = path.display().to_string();
                    }
                    ui.text(&self.cwd)
                        .font(CHROME_MONO)
                        .text_size(FS_CAPTION)
                        .w_fill()
                        .truncate()
                        .text_color(t.muted);
                    if kit::button(
                        ui,
                        t,
                        tr("工作目录"),
                        ButtonKind::Ghost,
                        0.,
                        Some(Icon::FolderOpen),
                        false,
                    ) {
                        ui.show_file_dialog("local-dir", FileDialog::open_folder());
                    }
                });
            if let Some(Action::Start(profile)) = &mut action
                && !self.cwd.is_empty()
            {
                profile.cwd = Some(self.cwd.as_str().into());
            }
        } else if page == Page::Sessions {
            kit::hairline(ui, t);
            ui.row()
                .w_fill()
                .items_center()
                .px(12.)
                .py(8.)
                .children(|ui| {
                    if kit::button(
                        ui,
                        t,
                        tr("刷新"),
                        ButtonKind::Ghost,
                        0.,
                        Some(Icon::Refresh),
                        false,
                    ) {
                        action = Some(Action::Show(page));
                    }
                });
        }
        action
    }

    fn serial(&mut self, ui: &mut Ui<'_>, t: &Tokens) {
        let s = &mut self.serial;
        field(ui, t, tr("设备"), |ui| {
            ui.text_input(&mut s.port).w_fill().placeholder("COM1");
            if !self.ports.is_empty() {
                let options: Vec<(String, String)> = self
                    .ports
                    .iter()
                    .map(|port| (port.clone(), port.clone()))
                    .collect();
                ui.combobox(&mut s.port, &options)
                    .placeholder(tr("选择设备"))
                    .w(138.);
            }
        });
        field(ui, t, tr("模式"), |ui| {
            ui.select(
                &mut s.mode,
                &[
                    (Mode::Terminal, "Terminal"),
                    (Mode::Log, tr("Log · 安全日志")),
                    (Mode::At, tr("AT · 指令")),
                ],
            )
            .w_fill();
        });
        field(ui, t, tr("波特率"), |ui| {
            ui.number_input(&mut s.baud, 1..=u32::MAX).no_steppers();
        });
        field(ui, t, tr("数据 / 校验 / 停止"), |ui| {
            ui.select(&mut s.bits, &[(5, "5"), (6, "6"), (7, "7"), (8, "8")])
                .w(73.);
            ui.select(
                &mut s.parity,
                &[
                    (Parity::None, tr("无")),
                    (Parity::Odd, tr("奇")),
                    (Parity::Even, tr("偶")),
                ],
            )
            .w_fill();
            ui.select(&mut s.stops, &[(1, "1"), (2, "2")]).w(73.);
        });
        field(ui, t, tr("流控"), |ui| {
            ui.select(
                &mut s.flow,
                &[
                    (Flow::None, tr("无")),
                    (Flow::Hardware, "RTS / CTS"),
                    (Flow::Software, "XON / XOFF"),
                ],
            )
            .w_fill();
        });
        ui.text(tr("Ctrl+A 后按 R 重连、B 切速率、N 切换 AT 行尾、Q 退出"))
            .text_size(FS_CAPTION)
            .text_color(t.muted);
    }

    fn dialog(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        page: Page,
        current: Option<&Tab>,
    ) -> io::Result<Option<Action>> {
        let mut action = None;
        let (mut primary, mut secondary, mut danger, mut cancel) = (false, false, false, false);
        ui.column()
            .w_fill()
            .px(20.)
            .py(16.)
            .gap(12.)
            .children(|ui| match page {
                Page::Temporary => {
                    ui.text(tr("由 Windows OpenSSH 处理主机密钥验证和登录。"))
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    primary = ui
                        .text_input(&mut self.query)
                        .placeholder("user@host:2222")
                        .autofocus()
                        .w_fill()
                        .submitted();
                }
                Page::Custom => {
                    ui.text_input(&mut self.name)
                        .placeholder(tr("配置名称"))
                        .autofocus()
                        .w_fill();
                    ui.text_input(&mut self.command)
                        .placeholder(tr(r#"命令行，例如 cmd.exe /d"#))
                        .w_fill();
                    ui.row().w_fill().items_center().gap(6.).children(|ui| {
                        ui.text_input(&mut self.cwd)
                            .placeholder(tr("工作目录（可选）"))
                            .w_fill();
                        if kit::square_button(ui, t, Icon::FolderOpen, 28., tr("选择目录"), false)
                        {
                            ui.show_file_dialog("cwd", FileDialog::open_folder());
                        }
                    });
                    if let Some([path]) = ui.file_dialog_result("cwd") {
                        self.cwd = path.display().to_string();
                    }
                    ui.text(tr("参数将写入本机注册记录，请勿填写密码或令牌。"))
                        .text_size(FS_CAPTION)
                        .text_color(t.muted);
                }
                Page::Serial => self.serial(ui, t),
                Page::Details | Page::Terminate => {
                    let Some(tab) = current else {
                        ui.text(tr("会话已断开")).text_color(t.muted);
                        return;
                    };
                    let mark = &tab.mark;
                    ui.text(&mark.label)
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .truncate()
                        .text_color(t.text);
                    ui.text(format_args!("{}   /   PID {}", mark.name, mark.pid))
                        .font(CHROME_MONO)
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    if tab.temporary() {
                        ui.text(tr("临时会话 · 不自动恢复"))
                            .text_size(FS_LABEL)
                            .text_color(t.warn);
                    }
                    if page == Page::Terminate {
                        ui.text(tr("分离会保留后台进程，可从会话列表手动重连。"))
                            .w_fill()
                            .text_size(FS_BODY)
                            .line_height(20.)
                            .text_color(t.text);
                        ui.text(tr("终止会结束进程，未保存的工作将丢失。"))
                            .w_fill()
                            .text_size(FS_BODY)
                            .line_height(20.)
                            .text_color(t.text);
                    }
                }
                Page::CloseWindow => {
                    ui.text(tr("普通会话将分离。临时会话不会自动恢复，是否终止？"))
                        .w_fill()
                        .text_size(FS_BODY)
                        .line_height(20.)
                        .text_color(t.text);
                    ui.text(tr("终止会结束进程，未保存的工作将丢失。"))
                        .w_fill()
                        .text_size(FS_BODY)
                        .line_height(20.)
                        .text_color(t.muted);
                }
                Page::Forget => {
                    ui.text(&self.target).font(CHROME_MONO).text_color(t.text);
                    ui.text(tr("删除注册记录和对应凭据。仅能移除已确认退出的会话。"))
                        .text_size(FS_BODY)
                        .w_fill()
                        .line_height(20.)
                        .text_color(t.text);
                }
                _ => {}
            });
        if !self.error.is_empty() {
            ui.column().w_fill().px(20.).pb(12.).children(|ui| {
                ui.text(&self.error).text_size(FS_LABEL).text_color(t.bad);
            });
        }
        kit::dialog_footer(ui, t, |ui| match page {
            Page::Temporary => {
                primary |= kit::button(ui, t, tr("连接"), ButtonKind::Primary, 88., None, false);
            }
            Page::Custom => {
                secondary = kit::button(ui, t, tr("仅本次"), ButtonKind::Ghost, 88., None, false);
                primary = kit::button(
                    ui,
                    t,
                    tr("保存并启动"),
                    ButtonKind::Primary,
                    88.,
                    None,
                    false,
                );
            }
            Page::Serial => {
                primary = kit::button(ui, t, tr("连接串口"), ButtonKind::Primary, 88., None, false);
            }
            Page::Details | Page::Terminate if current.is_none() => {
                cancel = kit::button(ui, t, tr("取消"), ButtonKind::Ghost, 88., None, false);
            }
            Page::Details => {
                if kit::button(
                    ui,
                    t,
                    tr("复制名称"),
                    ButtonKind::Ghost,
                    0.,
                    Some(Icon::Copy),
                    false,
                ) && let Some(tab) = current
                {
                    ui.copy_text(&tab.mark.name);
                }
                ui.spacer();
                secondary = kit::button(ui, t, tr("关闭…"), ButtonKind::Danger, 0., None, false);
                primary = kit::button(ui, t, tr("分离"), ButtonKind::Primary, 88., None, false);
            }
            Page::Terminate | Page::CloseWindow => {
                let window = page == Page::CloseWindow;
                cancel = kit::button(ui, t, tr("取消"), ButtonKind::Ghost, 0., None, false);
                primary = kit::button(
                    ui,
                    t,
                    if window {
                        tr("全部分离")
                    } else {
                        tr("分离到后台")
                    },
                    ButtonKind::Ghost,
                    0.,
                    None,
                    false,
                );
                danger = kit::button(
                    ui,
                    t,
                    if window {
                        tr("终止临时会话")
                    } else {
                        tr("关闭并终止")
                    },
                    ButtonKind::DangerFill,
                    0.,
                    None,
                    false,
                );
            }
            Page::Forget => {
                cancel = kit::button(ui, t, tr("取消"), ButtonKind::Ghost, 88., None, false);
                danger = kit::button(
                    ui,
                    t,
                    tr("确认移除"),
                    ButtonKind::DangerFill,
                    88.,
                    None,
                    false,
                );
            }
            _ => {}
        });
        match page {
            Page::Temporary if primary => {
                action = Some(Action::StartOnce(profiles::ssh(&self.query)?));
            }
            Page::Custom if primary || secondary => {
                let mut p = profiles::custom(&self.name, &self.command, &self.cwd)?;
                if let Some(path) = &p.cwd {
                    p.cwd = Some(std::path::absolute(path)?);
                }
                action = Some(if primary {
                    Action::SaveProfile(p)
                } else {
                    Action::StartOnce(p)
                });
            }
            Page::Serial if primary => {
                let command = serial::command(&self.serial)?;
                action = Some(Action::ConnectSerial(Profile {
                    name: format!("{} · {:?}", self.serial.port, self.serial.mode),
                    command,
                    cwd: None,
                }));
            }
            Page::Details if secondary => action = Some(Action::Show(Page::Terminate)),
            Page::Details | Page::Terminate if primary => {
                action = current.map(|tab| Action::Detach(tab.mark.name.clone()));
            }
            Page::Terminate if danger => {
                action = current.map(|tab| Action::Stop(tab.mark.clone()));
            }
            Page::CloseWindow if primary => action = Some(Action::DetachAll),
            Page::CloseWindow if danger => action = Some(Action::EndTemporary),
            Page::Forget if danger => action = Some(Action::Forget(self.target.clone())),
            _ => {}
        }
        if cancel {
            self.close();
        }
        Ok(action)
    }

    pub fn target(&mut self, name: String) {
        self.target = name;
    }

    pub fn ui(&mut self, ui: &mut Ui<'_>, tabs: &[Tab], skin: Skin) -> Option<Action> {
        let page = self.page?;
        let t = skin.tokens();
        let (w, h) = ui.window_size();
        let dialog = page.dialog();
        let panel_w = if dialog {
            (w - 48.).min(460.)
        } else {
            (w - 32.).min(560.)
        };
        let place = if dialog {
            Place::Center
        } else {
            Place::At(((w - panel_w) / 2.).max(0.), (h * 0.10).round())
        };
        let mut action = None;
        let mut dismiss = ui.take_key(Key::Escape);
        // `.pal-overlay` / `.cf-overlay`: the scrim; a press outside dismisses.
        // A float layer is a widget of its own, so it needs no hit area inside.
        let (_, scrim) = ui
            .overlay(Place::Fill)
            .bg(t.scrim)
            .children_with_response(|_| {});
        if scrim.clicked() {
            dismiss = true;
        }
        ui.overlay(place)
            .w(panel_w)
            .bg(t.well)
            .border(
                1.,
                if matches!(page, Page::Terminate | Page::CloseWindow) {
                    t.warn.alpha(0.55)
                } else if dialog {
                    t.line
                } else {
                    t.line_strong
                },
            )
            .rounded(t.radius_sm)
            .shadow(20., 8., t.shadow)
            .children(|ui| {
                if dialog {
                    kit::dialog_header(ui, &t, page.title(), None);
                    let target = tabs.iter().find(|tab| tab.mark.name == self.target);
                    match self.dialog(ui, &t, page, target) {
                        Ok(Some(a)) => action = Some(a),
                        Ok(None) => {}
                        Err(e) => {
                            self.error = e.to_string();
                            ui.request_repaint();
                        }
                    }
                } else {
                    action = self.list(ui, &t, page);
                    let footer = page.footer();
                    if !footer.is_empty() {
                        kit::hairline(ui, &t);
                        ui.row()
                            .w_fill()
                            .items_center()
                            .gap(18.)
                            .px(12.)
                            .pt(6.)
                            .pb(7.)
                            .rounded_b(t.radius_sm)
                            .children(|ui| {
                                for (key, label) in footer {
                                    ui.row().items_center().gap(5.).children(|ui| {
                                        ui.text(key).text_size(FS_LABEL).text_color(t.muted);
                                        ui.text(label).text_size(FS_CAPTION).text_color(t.muted);
                                    });
                                }
                            });
                    }
                }
            });
        if dismiss {
            self.close();
            return None;
        }
        action
    }
}

fn field(ui: &mut Ui<'_>, t: &Tokens, label: &str, body: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().gap(8.).items_center().children(|ui| {
        ui.text(label)
            .w(120.)
            .text_size(FS_CTRL)
            .text_color(t.muted);
        body(ui);
    });
}
