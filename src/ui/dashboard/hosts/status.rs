// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use cpui::{ColorStop, FillRule, GradientShape, Path, Sizing};
use reconsole_protocol::status::HostStatus;
use std::{collections::VecDeque, fmt};

const WINDOW_MS: u64 = 60_000;
// Samples arrive once a second. Never draw through a missing interval.
const GAP_MS: u64 = 1_750;

pub(super) struct Form {
    pub(super) pin: Pin,
    pub(super) target: remote::Target,
    stream: Option<remote::status::Subscription>,
    protocol: Option<hello::Version>,
    error: Option<String>,
    samples: History,
}

#[derive(Default)]
struct History(VecDeque<HostStatus>);

impl History {
    fn push(&mut self, sample: HostStatus) {
        let now = sample.sampled_at_ms;
        if self
            .0
            .back()
            .is_some_and(|s| s.sampled_at_ms > now || s.manager.pid != sample.manager.pid)
        {
            self.0.clear();
        }
        if self.0.back().is_some_and(|s| s.sampled_at_ms == now) {
            self.0.pop_back();
        }
        while self.0.len() >= 60
            || self
                .0
                .front()
                .is_some_and(|s| now - s.sampled_at_ms >= WINDOW_MS)
        {
            self.0.pop_front();
        }
        self.0.push_back(sample);
    }
}

impl Form {
    pub(super) fn new(pin: Pin, target: remote::Target) -> Self {
        Self {
            pin,
            target,
            stream: None,
            protocol: None,
            error: None,
            samples: History::default(),
        }
    }

    pub(super) fn suspend(&mut self) {
        self.stream = None;
        self.samples.0.clear();
        self.protocol = None;
    }

    fn update(&mut self, client: &remote::Client) -> io::Result<()> {
        if self.stream.is_none() {
            self.stream = Some(remote::status::Subscription::open(&self.target, client)?);
        }
        if let Some(update) = self
            .stream
            .as_ref()
            .and_then(remote::status::Subscription::take)
        {
            let (protocol, sample) = update?;
            self.protocol = Some(protocol);
            self.samples.push(sample);
        }
        Ok(())
    }

    pub(super) fn draw(
        &mut self,
        ui: &mut Ui<'_>,
        t: &Tokens,
        client: &remote::Client,
        peer: &Negotiated,
    ) {
        if ui.is_dialog_open(DIALOG)
            && peer.capabilities.status
            && self.error.is_none()
            && let Err(e) = self.update(client)
        {
            self.suspend();
            self.error = Some(e.to_string());
        }
        ui.dialog(DIALOG).title(tr("Host status")).children(|ui| {
            let latest = self.samples.0.back();
            ui.column().w_fill().gap(10.).children(|ui| {
                let name = latest.and_then(|s| s.hostname.as_deref()).unwrap_or(&self.pin.source.alias);
                ui.row().w_fill().gap(10.).items_center().children(|ui| {
                    let color=teal(ui);
                    ui.icon(if peer.platform == "windows" {Icon::Monitor} else {Icon::Server}).size(22.).text_color(color);
                    ui.column().w_fill().gap(2.).children(|ui| {
                        caption(ui,t,name);
                        let os = latest.and_then(|s|s.os.as_deref()).unwrap_or(&peer.platform);
                        let arch = latest.and_then(|s|s.arch.as_deref());
                        subtitle(ui,t,format_args!("{} · {os}{}{}",self.pin.source.endpoint,if arch.is_some(){" · "}else{""},arch.unwrap_or_default()));
                    });
                    if let Some(up)=latest.and_then(|s|s.uptime_seconds) {
                        let hit=ui.text(Age(up)).mono().text_size(FS_LABEL).text_color(t.muted).response();
                        ui.tooltip(&hit,tr("Host uptime"));
                    }
                });
                if !peer.capabilities.status {
                    kit::notice(ui,tr("This service does not report host metrics. Update ReConsole on the host to enable live charts."),t.muted);
                } else if let Some(error)=&self.error {
                    kit::notice(ui,error,t.bad);
                } else if let Some(sample)=latest {
                    charts(ui,t,&self.samples,sample);
                } else {
                    kit::notice(ui,tr("Waiting for host metrics…"),t.muted);
                }
                ui.column().w_fill().p(12.).gap(5.).rounded(t.radius_ctrl).bg(t.well).children(|ui| {
                    let manager=latest.map(|s| &s.manager);
                    let version=manager.map_or(peer.version.as_str(),|m|m.version.as_str());
                    let protocol=self.protocol.unwrap_or(peer.protocol);
                    ui.row().w_fill().gap(8.).items_center().children(|ui| {
                        caption(ui,t,format_args!("ReConsole {version} · {}",self.pin.service));
                        ui.text(format_args!("{} {protocol}",tr("Protocol"))).text_size(FS_LABEL).text_color(t.muted);
                    });
                    if let Some(m)=manager {
                        subtitle(ui,t,format_args!("PID {}   ·   {} {}",m.pid,tr("Uptime"),Age(m.uptime_seconds)));
                        if let (Some(n),Some(a),Some(d))=(m.sessions,m.attached,m.detached) {
                            subtitle(ui,t,format_args!("{}: {n}   ·   {}: {a}   ·   {}: {d}",tr("Running sessions"),tr("In use"),tr("Detached")));
                        }
                    }
                });
                ui.row().w_fill().items_center().gap(8.).children(|ui| {
                    if latest.is_some() {
                        ui.text(tr("Last 60 seconds · 0–100%")).text_size(FS_CAPTION).text_color(t.muted);
                    }
                    ui.spacer();
                    if self.error.is_some() && kit::button(ui,t,tr("Retry"),kit::ButtonKind::Ghost,72.,None,false) {
                        self.error=None;
                        ui.request_repaint();
                    }
                    if kit::button(ui,t,tr("Done"),kit::ButtonKind::Primary,76.,None,false) {
                        ui.close_dialog(DIALOG);
                    }
                });
            });
        });
    }
}

fn caption(ui: &mut Ui<'_>, t: &Tokens, label: impl fmt::Display) {
    let hit = ui
        .text(&label)
        .w_fill()
        .truncate()
        .font_weight(WEIGHT_TITLE)
        .text_size(FS_BODY)
        .text_color(t.text)
        .response();
    if hit.hovered() {
        ui.tooltip(&hit, label);
    }
}

fn subtitle(ui: &mut Ui<'_>, t: &Tokens, label: impl fmt::Display) {
    let hit = ui
        .text(&label)
        .w_fill()
        .truncate()
        .text_size(FS_CAPTION)
        .text_color(t.muted)
        .response();
    if hit.hovered() {
        ui.tooltip(&hit, label);
    }
}

#[derive(Clone, Copy)]
struct Bytes(Option<u64>, Option<u64>);
impl Bytes {
    fn percent(self) -> Option<f64> {
        let total = self.1.filter(|n| *n != 0)?;
        Some(self.0? as f64 * 100. / total as f64)
    }
}
impl fmt::Display for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let divisor = if self.1.or(self.0).unwrap_or_default() >= 1 << 30 {
            1 << 30
        } else {
            1 << 20
        };
        let unit = if divisor == 1 << 30 { "GiB" } else { "MiB" };
        for (i, n) in [self.0, self.1].into_iter().enumerate() {
            if i == 1 {
                f.write_str(" / ")?;
            }
            if let Some(bytes) = n {
                write!(f, "{:.1}", bytes as f64 / divisor as f64)?;
            } else {
                f.write_str("—")?;
            }
        }
        write!(f, " {unit}")
    }
}

struct Cpu<'a>(&'a reconsole_protocol::status::CpuStatus);
impl fmt::Display for Cpu<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cpu = self.0;
        if let Some(model) = &cpu.model {
            f.write_str(model)?;
        }
        if let Some(n) = cpu.physical_cores {
            write!(f, "  {n} {}", tr("cores"))?;
        }
        if let Some(n) = cpu.logical_cores {
            write!(f, "  {n} {}", tr("threads"))?;
        }
        Ok(())
    }
}

fn charts(ui: &mut Ui<'_>, t: &Tokens, history: &History, latest: &HostStatus) {
    let cpu = &latest.cpu;
    card(ui, t, "CPU", Cpu(cpu), history, |s| s.cpu.usage_percent);
    let memory = |s: &HostStatus| Bytes(s.memory.used_bytes, s.memory.total_bytes);
    card(ui, t, tr("Memory"), memory(latest), history, |s| {
        memory(s).percent()
    });
    for (i, gpu) in latest.gpus.iter().enumerate() {
        // Index distinguishes physically separate GPUs with identical model names.
        // Check the name too so a changed adapter is not joined to its predecessor.
        ui.key(i, |ui| {
            let usage =
                |s: &HostStatus| s.gpus.get(i).filter(|g| g.name == gpu.name)?.usage_percent;
            let vram = |s: &HostStatus| {
                let g = s.gpus.get(i).filter(|g| g.name == gpu.name)?;
                Bytes(g.used_bytes, g.total_bytes).percent()
            };
            let has_usage = history.0.iter().rev().any(|s| usage(s).is_some());
            let has_memory = gpu.total_bytes.is_some_and(|b| b > 0)
                || gpu.used_bytes.is_some()
                || history.0.iter().rev().any(|s| vram(s).is_some());
            if !has_usage && !has_memory {
                ui.column()
                    .w_fill()
                    .gap(4.)
                    .p(10.)
                    .rounded(t.radius_ctrl)
                    .bg(t.well)
                    .children(|ui| {
                        caption(ui, t, format_args!("GPU {} · {}", i + 1, gpu.name));
                        subtitle(ui, t, tr("GPU usage and video memory unavailable"));
                    });
                return;
            }
            if has_usage {
                card(
                    ui,
                    t,
                    format_args!("GPU {}", i + 1),
                    &gpu.name,
                    history,
                    usage,
                );
            }
            if has_memory {
                card(
                    ui,
                    t,
                    format_args!("GPU {} · {}", i + 1, tr("Video memory")),
                    format_args!("{} · {}", Bytes(gpu.used_bytes, gpu.total_bytes), gpu.name),
                    history,
                    vram,
                );
            }
        });
    }
}

fn card(
    ui: &mut Ui<'_>,
    t: &Tokens,
    title: impl fmt::Display,
    detail: impl fmt::Display,
    history: &History,
    read: impl Fn(&HostStatus) -> Option<f64>,
) {
    let color = teal(ui);
    let latest = history.0.back().unwrap();
    ui.column()
        .w_fill()
        .p(10.)
        .gap(4.)
        .rounded(t.radius_ctrl)
        .bg(t.well)
        .border(1., t.line)
        .children(|ui| {
            ui.row().w_fill().items_center().gap(9.).children(|ui| {
                ui.text(title)
                    .font_weight(WEIGHT_TITLE)
                    .text_size(FS_BODY)
                    .text_color(t.text);
                subtitle(ui, t, detail);
                if let Some(percent) = read(latest) {
                    ui.text(format_args!("{percent:.1}%"))
                        .mono()
                        .text_size(FS_BODY)
                        .text_color(color);
                } else {
                    ui.text("—").text_color(t.muted);
                }
            });
            ui.canvas(Sizing::FILL, 52.)
                .pointer_events_none()
                .paint(|p| {
                    let width = (p.response().rect().w - 6.).max(1.);
                    let top = 4.;
                    let h = 44.;
                    let bottom = top + h;
                    for y in [top, top + h / 2., bottom] {
                        p.line((3., y), (3. + width, y), 1., t.line);
                    }
                    let mut area = Path::new();
                    let mut previous: Option<(u64, (f32, f32))> = None;
                    for sample in &history.0 {
                        let at = sample.sampled_at_ms;
                        let value = read(sample);
                        if let Some((prev, (x, _))) = previous
                            && (value.is_none() || at - prev > GAP_MS)
                        {
                            area.line_to(x, bottom).close();
                            previous = None;
                        }
                        let Some(percent) = value else { continue };
                        let x = 3.
                            + width * (1. - (latest.sampled_at_ms - at) as f32 / WINDOW_MS as f32);
                        let y = bottom - h * percent as f32 / 100.;
                        if let Some((_, from)) = previous {
                            p.line(from, (x, y), 1.6, color);
                        } else {
                            area.move_to(x, bottom);
                            p.rounded(Rect::new(x - 1.5, y - 1.5, 3., 3.), 1.5, color);
                        }
                        area.line_to(x, y);
                        previous = Some((at, (x, y)));
                    }
                    if let Some((_, (x, y))) = previous {
                        area.line_to(x, bottom).close();
                        p.rounded(Rect::new(x - 2.5, y - 2.5, 5., 5.), 2.5, color);
                    }
                    let stops = [
                        ColorStop::new(color.alpha(0.26), 0.),
                        ColorStop::new(color.alpha(0.02), 1.),
                    ];
                    p.fill_path_gradient(
                        &area,
                        FillRule::NonZero,
                        GradientShape::Linear(180.),
                        &stops,
                        Rect::new(3., top, width, h),
                    );
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_expires_by_timestamp_and_does_not_merge_manager_lifetimes() {
        let mut history = History::default();
        let sample = |ms, pid| HostStatus {
            sampled_at_ms: ms,
            manager: reconsole_protocol::status::ManagerStatus {
                pid,
                ..Default::default()
            },
            ..Default::default()
        };
        for ts in [1_000, 2_000, 60_999, 61_000, 61_000] {
            history.push(sample(ts, 9));
        }
        assert_eq!(
            history
                .0
                .iter()
                .map(|s| s.sampled_at_ms)
                .collect::<Vec<_>>(),
            [2_000, 60_999, 61_000]
        );
        history.push(sample(62_000, 10));
        assert_eq!(history.0.front().unwrap().manager.pid, 10);
        history.push(sample(12, 10));
        assert_eq!(history.0.front().unwrap().sampled_at_ms, 12);
    }
    #[test]
    fn absent_memory_is_not_an_idle_measurement() {
        assert_eq!(Bytes(None, Some(100)).percent(), None);
        assert_eq!(Bytes(Some(0), Some(0)).percent(), None);
        assert_eq!(Bytes(Some(0), Some(200)).percent(), Some(0.));
        assert_eq!(Bytes(Some(1 << 30), Some(4 << 30)).percent(), Some(25.));
        assert_eq!(
            Bytes(Some(1 << 30), Some(4 << 30)).to_string(),
            "1.0 / 4.0 GiB"
        );
    }
}
