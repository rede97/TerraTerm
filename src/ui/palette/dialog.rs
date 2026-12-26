// SPDX-License-Identifier: GPL-3.0-or-later
//! Forms and close confirmations use the same centered dialog shell.
use super::*;

impl Palette {
    pub(super) fn dialog(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        page: Page,
        tabs: &[Tab],
        settings: &Settings,
        catalog: &Catalog,
    ) -> io::Result<Option<Action>> {
        let current = self.current(tabs);
        let has_embedded = page == Page::CloseWindow && tabs.iter().any(Tab::embedded);
        let mut action = None;
        let (mut primary, mut secondary, mut danger, mut cancel) = (false, false, false, false);
        ui.column()
            .w_fill()
            .px(20.)
            .py(16.)
            .gap(12.)
            .children(|ui| match &mut self.surface {
                Surface::QuickSsh(embedded) => {
                    kit::select(ui,embedded,&[(false,tr("Local OpenSSH")),(true,tr("Temporary · russh"))],Sizing::FILL);
                    kit::notice(ui,if *embedded {tr("Built-in SSH is temporary and cannot detach.")} else {tr("ReConsole runs OpenSSH on this PC. The remote host only needs an SSH server.")}, t.muted);
                    primary = kit::editors(ui, |ui| {
                        ui.text_input(&mut self.query)
                            .placeholder("user@host:2222")
                            .autofocus()
                            .w_fill()
                            .submitted()
                    });
                }
                Surface::Serial(editor) => editor.ui(ui,t,&settings.serials,&catalog.ports),
                Surface::Page(Page::Details | Page::Terminate) => {
                    let Some(tab) = current else {
                        ui.text(tr("The session was disconnected")).text_color(t.muted);
                        return;
                    };
                    let mark = &tab.mark;
                    ui.text(tab.label())
                        .font(TAB_FONT)
                        .text_size(FS_BODY)
                        .font_weight(WEIGHT_TITLE)
                        .truncate()
                        .text_color(t.text);
                    if let Some(peer)=tab.pane.shared(){
                        ui.text(peer.status()).text_size(FS_LABEL).text_color(t.warn);
                        if let Some((target,name,pid))=peer.session(){
                            if let Some(target)=target{ui.text(format_args!("{} · {}",target.host.endpoint(),target.service)).w_fill().truncate().text_color(t.muted);}
                            ui.text(format_args!("{name} · PID {pid}")).w_fill().truncate().mono().text_size(FS_LABEL).text_color(t.muted);
                        }
                        ui.text(tr("Closing this view never stops the host. Input is exclusive; ask the active client to detach first.")).w_fill().text_size(FS_LABEL).text_color(t.muted);
                        return;
                    }
                    if let Some(client) = tab.pane.ssh() {
                        ui.text(&client.endpoint).w_fill().truncate().mono().text_color(t.muted);
                        ui.text(tr("Built-in SSH is temporary and cannot detach.")).w_fill().text_size(FS_LABEL).text_color(t.warn);
                        if page==Page::Details && kit::button(ui,t,tr("Port forwarding"),ButtonKind::Link,0.,Some(Icon::ArrowLeftRight),false){
                            action=Some(Action::Forwards(mark.name.clone()));
                        }
                        if page==Page::Terminate {ui.text(tr("Disconnecting closes all forwards.")).text_color(t.muted);}
                        return;
                    }
                    ui.text(format_args!("{}   /   PID {}", mark.name, mark.pid))
                        .font(CHROME_MONO)
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    ui.text(if tab.resident { tr("Persistent session") } else { tr("Unmarked session") })
                        .text_size(FS_LABEL)
                        .text_color(t.muted);
                    if page == Page::Terminate {
                        ui.text(tr("Detach keeps the process running. Reconnect from Sessions."))
                            .w_fill()
                            .text_size(FS_BODY)
                            .line_height(20.)
                            .text_color(t.text);
                        ui.text(tr("Ending the process discards unsaved work."))
                            .w_fill()
                            .text_size(FS_BODY)
                            .line_height(20.)
                            .text_color(t.text);
                    }
                }
                Surface::Page(Page::CloseWindow) => {
                    if has_embedded {
                        ui.text(tr("Built-in SSH connections and their forwards will close. Only ReConsole sessions can stay in the background.")).w_fill().text_size(FS_BODY).text_color(t.warn);
                    }
                    ui.text(if has_embedded {tr("End unmarked ReConsole sessions or keep them running?")}else{tr("Persistent sessions will keep running. End unmarked sessions or keep them all in the background?")})
                        .w_fill()
                        .text_size(FS_BODY)
                        .line_height(20.)
                        .text_color(t.text);
                    ui.text(tr("Ending the process discards unsaved work."))
                        .w_fill()
                        .text_size(FS_BODY)
                        .line_height(20.)
                        .text_color(t.muted);
                }
                _ => {}
            });
        if !self.error.is_empty() {
            ui.column().w_fill().px(20.).pb(12.).children(|ui| {
                kit::notice(ui, &self.error, t.bad);
            });
        }
        kit::dialog_footer(ui, t, |ui| match page {
            Page::QuickSsh => {
                primary |= kit::button(ui, t, tr("Connect"), ButtonKind::Primary, 88., None, false);
            }
            Page::Serial => {
                primary = kit::button(
                    ui,
                    t,
                    if matches!(&self.surface, Surface::Serial(editor) if editor.live.is_some()) {
                        tr("Apply")
                    } else {
                        tr("Connect the port")
                    },
                    ButtonKind::Primary,
                    88.,
                    None,
                    false,
                );
            }
            Page::Details | Page::Terminate if current.is_none() => {
                cancel = kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 88., None, false);
            }
            Page::Details | Page::Terminate if current.is_some_and(Tab::shared) => {
                if let Some(tab) = current
                    && tab.kind() == Kind::Viewer
                    && kit::button(
                        ui,
                        t,
                        tr("Connect when free"),
                        ButtonKind::Link,
                        0.,
                        Some(Icon::Keyboard),
                        false,
                    )
                {
                    action = Some(Action::Claim(tab.mark.name.clone()));
                }
                cancel = kit::button(ui, t, tr("Done"), ButtonKind::Ghost, 0., None, false);
                primary = kit::button(
                    ui,
                    t,
                    tr("Close connection"),
                    ButtonKind::Primary,
                    0.,
                    None,
                    false,
                );
            }
            Page::Details if current.is_some_and(Tab::embedded) => {
                secondary = kit::button(
                    ui,
                    t,
                    tr("Disconnect…"),
                    ButtonKind::Danger,
                    0.,
                    None,
                    false,
                );
                cancel = kit::button(ui, t, tr("Done"), ButtonKind::Primary, 80., None, false);
            }
            Page::Terminate if current.is_some_and(Tab::embedded) => {
                (cancel, danger) = kit::confirm_actions(
                    ui,
                    t,
                    tr("Cancel"),
                    tr("Disconnect"),
                    ButtonKind::DangerFill,
                    88.,
                    false,
                );
            }
            Page::Details => {
                if kit::button(
                    ui,
                    t,
                    tr("Copy name"),
                    ButtonKind::Ghost,
                    0.,
                    Some(Icon::Copy),
                    false,
                ) && let Some(tab) = current
                {
                    ui.copy_text(&tab.mark.name);
                }
                ui.spacer();
                secondary = kit::button(ui, t, tr("Close…"), ButtonKind::Danger, 0., None, false);
                primary = kit::button(ui, t, tr("Detach"), ButtonKind::Primary, 88., None, false);
            }
            Page::Terminate | Page::CloseWindow => {
                let window = page == Page::CloseWindow;
                cancel = kit::button(ui, t, tr("Cancel"), ButtonKind::Ghost, 0., None, false);
                primary = kit::button(
                    ui,
                    t,
                    if window && has_embedded {
                        tr("Keep hosted sessions")
                    } else if window {
                        tr("Detach all")
                    } else {
                        tr("Detach")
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
                        tr("End unmarked")
                    } else {
                        tr("Abort")
                    },
                    ButtonKind::DangerFill,
                    0.,
                    None,
                    false,
                );
            }
            _ => {}
        });
        match &mut self.surface {
            Surface::QuickSsh(embedded) if primary => {
                action =
                    Some(if *embedded {
                        Action::Embedded(Box::new(profiles::embedded_host(
                            &self.query,
                            &catalog.hosts,
                        )?))
                    } else if let Some(host) = catalog.hosts.iter().find(|h| {
                        !h.imported && h.spec.alias.eq_ignore_ascii_case(self.query.trim())
                    }) {
                        Action::OpenSsh(host.openssh()?)
                    } else {
                        Action::OpenSsh(profiles::ssh(&self.query)?)
                    });
            }
            Surface::Serial(editor) if primary => {
                editor.draft.link.port.make_ascii_uppercase();
                editor.draft.link.validate()?;
                action = Some(Action::ConnectSerial(
                    editor.live.take(),
                    Box::new(std::mem::take(&mut editor.draft)),
                ));
            }
            Surface::Page(Page::Details) if secondary => {
                action = Some(Action::Show(Page::Terminate))
            }
            Surface::Page(Page::Details | Page::Terminate) if primary => {
                action = current.map(|tab| Action::Detach(tab.mark.name.clone()));
            }
            Surface::Page(Page::Terminate) if danger => {
                action = current.map(|tab| Action::Stop(StopTarget::Tab(tab.mark.clone())));
            }
            Surface::Page(Page::CloseWindow) if primary => action = Some(Action::DetachAll),
            Surface::Page(Page::CloseWindow) if danger => action = Some(Action::EndUnmarked),
            _ => {}
        }
        if cancel {
            self.close();
        }
        Ok(action)
    }
}
