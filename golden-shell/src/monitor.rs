use crate::glass::{draw_search_glyph, rounded_rect_path};
use crate::sysinfo::{DriveInfo, MemoryInfo, ProcessSample, SystemSnapshot};
use crate::text::TextRenderer;
use crate::ui::HitRect;
use std::cell::RefCell;
use std::collections::VecDeque;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode,
    Stroke, Transform,
};

pub const MONITOR_PAD: i32 = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorTab {
    Cpu,
    Memory,
    Drives,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortCol {
    Name,
    Cpu,
    Memory,
    Threads,
    Pid,
}

#[derive(Debug, Clone)]
pub enum MonitorAction {
    Close,
    Minimize,
    ToggleExpand,
    SelectTab(MonitorTab),
    SortBy(SortCol),
    SelectProcess(u32),
    EndSelected,
    OpenSystemInformer,
    FocusSearch,
    OpenDrive(String),
    DragTitleBar,
}

#[derive(Debug, Clone)]
pub struct MonitorHit {
    pub rect: HitRect,
    pub action: MonitorAction,
}

pub struct MonitorRenderOutput {
    pub pixmap: Pixmap,
    pub hits: Vec<MonitorHit>,
}

pub struct MonitorState {
    pub visible: bool,
    pub expanded: bool,
    pub x: i32,
    pub y: i32,
    pub body_w: i32,
    pub body_h: i32,
    pub tab: MonitorTab,
    pub sort_col: SortCol,
    pub sort_desc: bool,
    pub selected_pid: Option<u32>,
    pub scroll_row: usize,
    pub search: String,
    pub search_focused: bool,
    pub hover: Option<(f32, f32)>,
    pub dragging: bool,
    pub drag_offset_x: i32,
    pub drag_offset_y: i32,
    pub snapshot: SystemSnapshot,
    pub cpu_history: VecDeque<f32>,
    pub ram_history: VecDeque<f32>,
    pub status_notice: Option<String>,
    pub hits: Vec<MonitorHit>,
}

impl MonitorState {
    pub fn new(screen_w: i32, screen_h: i32) -> Self {
        let bw = (screen_w - 84).clamp(680, 840);
        let bh = (screen_h - 140).clamp(430, 540);
        let x = ((screen_w - (bw + MONITOR_PAD * 2)) / 2).max(0);
        let y = (((screen_h - (bh + MONITOR_PAD * 2)) / 2) - 10).max(34);
        let mut cpu_history = VecDeque::with_capacity(60);
        let mut ram_history = VecDeque::with_capacity(60);
        for _ in 0..60 {
            cpu_history.push_back(0.0);
            ram_history.push_back(0.0);
        }
        Self {
            visible: false,
            expanded: false,
            x,
            y,
            body_w: bw,
            body_h: bh,
            tab: MonitorTab::Cpu,
            sort_col: SortCol::Cpu,
            sort_desc: true,
            selected_pid: None,
            scroll_row: 0,
            search: String::new(),
            search_focused: false,
            hover: None,
            dragging: false,
            drag_offset_x: 0,
            drag_offset_y: 0,
            snapshot: SystemSnapshot {
                total_cpu_pct: 0.0,
                total_threads: 0,
                processes: Vec::new(),
            },
            cpu_history,
            ram_history,
            status_notice: None,
            hits: Vec::new(),
        }
    }

    pub fn push_sample(&mut self, snap: SystemSnapshot, mem: &MemoryInfo) {
        if self.cpu_history.len() >= 60 {
            self.cpu_history.pop_front();
        }
        self.cpu_history.push_back(snap.total_cpu_pct.clamp(0.0, 100.0));
        let ram_pct = if mem.total_gb > 0.05 {
            (mem.used_gb / mem.total_gb * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        if self.ram_history.len() >= 60 {
            self.ram_history.pop_front();
        }
        self.ram_history.push_back(ram_pct);
        self.snapshot = snap;
    }

    pub fn toggle_expand(&mut self, screen_w: i32, screen_h: i32) {
        self.expanded = !self.expanded;
        if self.expanded {
            self.body_w = (screen_w - 64).clamp(720, 1040);
            self.body_h = (screen_h - 128).clamp(460, 640);
        } else {
            self.body_w = (screen_w - 84).clamp(680, 840);
            self.body_h = (screen_h - 140).clamp(430, 540);
        }
        self.x = ((screen_w - (self.body_w + MONITOR_PAD * 2)) / 2).max(0);
        self.y = (((screen_h - (self.body_h + MONITOR_PAD * 2)) / 2) - 8).max(34);
    }

    pub fn hover_sig(&self, x: f32, y: f32) -> (bool, Option<usize>) {
        let pad = MONITOR_PAD as f32;
        let in_tl = x >= pad + 10.0 && x <= pad + 72.0 && y >= pad + 14.0 && y <= pad + 38.0;
        let hit_idx = self.hits.iter().position(|h| {
            !matches!(h.action, MonitorAction::DragTitleBar) && h.rect.contains(x, y)
        });
        (in_tl, hit_idx)
    }

    pub fn filtered_processes(&self) -> Vec<&ProcessSample> {
        let q = self.search.trim().to_ascii_lowercase();
        let q_pid = q.parse::<u32>().ok();
        let mut list: Vec<&ProcessSample> = self
            .snapshot
            .processes
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.name_lower.contains(&q)
                    || q_pid.is_some_and(|n| p.pid == n)
                    || (q.bytes().all(|b| b.is_ascii_digit()) && p.pid.to_string().contains(&q))
            })
            .collect();
        list.sort_by(|a, b| {
            let ord = match self.sort_col {
                SortCol::Name => a.name_lower.cmp(&b.name_lower),
                SortCol::Cpu => a
                    .cpu_pct
                    .partial_cmp(&b.cpu_pct)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        a.mem_mb
                            .partial_cmp(&b.mem_mb)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    }),
                SortCol::Memory => a
                    .mem_mb
                    .partial_cmp(&b.mem_mb)
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortCol::Threads => a.threads.cmp(&b.threads),
                SortCol::Pid => a.pid.cmp(&b.pid),
            };
            if self.sort_desc {
                ord.reverse()
            } else {
                ord
            }
        });
        list
    }

    pub fn scroll_by(&mut self, delta_rows: i32) {
        let q = self.search.trim().to_ascii_lowercase();
        let total = if q.is_empty() {
            self.snapshot.processes.len()
        } else {
            self.snapshot
                .processes
                .iter()
                .filter(|p| p.name_lower.contains(&q) || p.pid.to_string().contains(&q))
                .count()
        };
        let visible_rows = ((self.body_h - 52 - 28 - 104).max(80) / 28) as usize;
        let max_scroll = total.saturating_sub(visible_rows);
        if delta_rows < 0 {
            self.scroll_row = self.scroll_row.saturating_sub((-delta_rows) as usize);
        } else {
            self.scroll_row = (self.scroll_row + delta_rows as usize).min(max_scroll);
        }
    }
}

thread_local! {
    static MONITOR_BACKDROP: RefCell<Option<(i32, i32, Pixmap)>> = const { RefCell::new(None) };
}

fn clone_monitor_backdrop(body_w: i32, body_h: i32) -> Pixmap {
    MONITOR_BACKDROP.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some((cw, ch, pm)) = slot.as_ref() {
            if *cw == body_w && *ch == body_h {
                return pm.clone();
            }
        }
        let bw = body_w as f32;
        let bh = body_h as f32;
        let pad = MONITOR_PAD as f32;
        let win_w = (body_w + MONITOR_PAD * 2) as u32;
        let win_h = (body_h + MONITOR_PAD * 2) as u32;
        let mut pm = Pixmap::new(win_w, win_h).expect("monitor pixmap");

        for (spread, dy, alpha) in [
            (28.0f32, 12.0f32, 0.055f32),
            (22.0, 9.5, 0.065),
            (16.0, 7.0, 0.080),
            (11.0, 5.0, 0.095),
            (6.0, 3.0, 0.115),
            (2.5, 1.5, 0.120),
        ] {
            if let Some(p) = rounded_rect_path(
                pad - spread * 0.5,
                pad + dy,
                bw + spread,
                bh + spread * 0.25,
                16.0 + spread * 0.32,
            ) {
                let mut sp = Paint::default();
                sp.anti_alias = true;
                sp.set_color(Color::from_rgba(0.0, 0.0, 0.0, alpha).unwrap());
                pm.fill_path(&p, &sp, FillRule::Winding, Transform::identity(), None);
            }
        }

        if let Some(bg) = rounded_rect_path(pad, pad, bw, bh, 16.0) {
            let mut bp = Paint::default();
            bp.anti_alias = true;
            if let Some(grad) = LinearGradient::new(
                Point::from_xy(pad, pad),
                Point::from_xy(pad, pad + bh),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(32, 34, 40, 250)),
                    GradientStop::new(0.14, Color::from_rgba8(25, 27, 32, 250)),
                    GradientStop::new(1.0, Color::from_rgba8(21, 22, 27, 252)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                bp.shader = grad;
            }
            pm.fill_path(&bg, &bp, FillRule::Winding, Transform::identity(), None);
        }

        if let Some(rim) = rounded_rect_path(pad + 0.5, pad + 0.5, bw - 1.0, bh - 1.0, 15.5) {
            let mut rp = Paint::default();
            rp.anti_alias = true;
            rp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.16).unwrap());
            let mut st = Stroke::default();
            st.width = 1.0;
            pm.stroke_path(&rim, &rp, &st, Transform::identity(), None);
        }

        let footer_h = 94.0f32;
        let footer_y = pad + bh - footer_h;
        draw_line(&mut pm, pad + 1.0, pad + 54.0, bw - 2.0, 0.08);
        draw_line(&mut pm, pad + 1.0, footer_y, bw - 2.0, 0.08);
        let card_gap = 10.0f32;
        let card_h = footer_h - 20.0;
        let card_y = footer_y + 10.0;
        let total_inner = bw - 28.0;
        let left_w = (total_inner * 0.28).floor();
        let right_w = (total_inner * 0.30).floor();
        let mid_w = total_inner - left_w - right_w - card_gap * 2.0;
        let c1_x = pad + 14.0;
        let c2_x = c1_x + left_w + card_gap;
        let c3_x = c2_x + mid_w + card_gap;
        for (cx, cw) in [(c1_x, left_w), (c2_x, mid_w), (c3_x, right_w)] {
            if let Some(p) = rounded_rect_path(cx, card_y, cw, card_h, 11.0) {
                let mut cp = Paint::default();
                cp.anti_alias = true;
                cp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.04).unwrap());
                pm.fill_path(&p, &cp, FillRule::Winding, Transform::identity(), None);
                let mut rp = Paint::default();
                rp.anti_alias = true;
                rp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.09).unwrap());
                let mut st = Stroke::default();
                st.width = 1.0;
                pm.stroke_path(&p, &rp, &st, Transform::identity(), None);
            }
        }
        let cloned = pm.clone();
        *slot = Some((body_w, body_h, pm));
        cloned
    })
}

pub fn render_monitor(
    state: &MonitorState,
    mem: &MemoryInfo,
    drives: &[DriveInfo],
    text: &mut TextRenderer,
) -> MonitorRenderOutput {
    let bw = state.body_w as f32;
    let bh = state.body_h as f32;
    let pad = MONITOR_PAD as f32;
    let mut pm = clone_monitor_backdrop(state.body_w, state.body_h);

    let mut hits = Vec::new();
    let hover = state.hover;
    let white = [250, 252, 255, 255];
    let muted = [166, 174, 188, 235];
    let dim = [122, 130, 144, 220];

    let title_h = 54.0f32;
    let tl_zone = HitRect {
        x: pad + 10.0,
        y: pad + 14.0,
        w: 62.0,
        h: 24.0,
    };
    let tl_hovered = hover.is_some_and(|(hx, hy)| tl_zone.contains(hx, hy));
    let tl_items = [
        (pad + 22.0, Color::from_rgba8(255, 95, 87, 255), MonitorAction::Close, 0u8),
        (pad + 42.0, Color::from_rgba8(254, 188, 46, 255), MonitorAction::Minimize, 1u8),
        (pad + 62.0, Color::from_rgba8(40, 200, 64, 255), MonitorAction::ToggleExpand, 2u8),
    ];
    for (cx, col, act, sym) in tl_items {
        let cy = pad + 27.0;
        if let Some(c) = PathBuilder::from_circle(cx, cy, 6.2) {
            let mut cp = Paint::default();
            cp.anti_alias = true;
            cp.set_color(col);
            pm.fill_path(&c, &cp, FillRule::Winding, Transform::identity(), None);
        }
        if tl_hovered {
            let mut gp = Paint::default();
            gp.anti_alias = true;
            gp.set_color(Color::from_rgba8(32, 16, 16, 210));
            let mut gst = Stroke::default();
            gst.width = 1.4;
            gst.line_cap = tiny_skia::LineCap::Round;
            let mut pb = PathBuilder::new();
            match sym {
                0 => {
                    pb.move_to(cx - 2.6, cy - 2.6);
                    pb.line_to(cx + 2.6, cy + 2.6);
                    pb.move_to(cx + 2.6, cy - 2.6);
                    pb.line_to(cx - 2.6, cy + 2.6);
                }
                1 => {
                    pb.move_to(cx - 3.0, cy);
                    pb.line_to(cx + 3.0, cy);
                }
                _ => {
                    pb.move_to(cx - 2.8, cy);
                    pb.line_to(cx + 2.8, cy);
                    pb.move_to(cx, cy - 2.8);
                    pb.line_to(cx, cy + 2.8);
                }
            }
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &gp, &gst, Transform::identity(), None);
            }
        }
        hits.push(MonitorHit {
            rect: HitRect {
                x: cx - 8.5,
                y: cy - 8.5,
                w: 17.0,
                h: 17.0,
            },
            action: act,
        });
    }

    text.draw(&mut pm, "Activity Monitor", pad + 82.0, pad + 25.0, 13.5, true, white, false);
    let sub = if let Some(msg) = &state.status_notice {
        msg.as_str()
    } else if state.tab == MonitorTab::Drives {
        "Mounted Volumes"
    } else {
        "All Processes"
    };
    text.draw(&mut pm, sub, pad + 82.0, pad + 40.5, 10.6, false, muted, false);

    let end_enabled = state.selected_pid.is_some_and(|p| p > 4) && state.tab != MonitorTab::Drives;
    let end_rect = HitRect {
        x: pad + 206.0,
        y: pad + 14.0,
        w: 68.0,
        h: 26.0,
    };
    let end_hov = end_enabled && hover.is_some_and(|(hx, hy)| end_rect.contains(hx, hy));
    if let Some(p) = rounded_rect_path(end_rect.x, end_rect.y, end_rect.w, end_rect.h, 13.0) {
        let mut ep = Paint::default();
        ep.anti_alias = true;
        ep.set_color(if end_hov {
            Color::from_rgba8(235, 72, 68, 220)
        } else if end_enabled {
            Color::from_rgba8(220, 66, 62, 145)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.06).unwrap()
        });
        pm.fill_path(&p, &ep, FillRule::Winding, Transform::identity(), None);
    }
    let end_c = if end_enabled { white } else { dim };
    let end_w = text.measure_width("End Task", 11.4, true);
    text.draw(
        &mut pm,
        "End Task",
        end_rect.x + (end_rect.w - end_w) * 0.5,
        end_rect.y + 17.0,
        11.4,
        true,
        end_c,
        false,
    );
    if end_enabled {
        hits.push(MonitorHit {
            rect: end_rect,
            action: MonitorAction::EndSelected,
        });
    }

    let adv_rect = HitRect {
        x: end_rect.x + end_rect.w + 8.0,
        y: pad + 14.0,
        w: 76.0,
        h: 26.0,
    };
    let adv_hov = hover.is_some_and(|(hx, hy)| adv_rect.contains(hx, hy));
    if let Some(p) = rounded_rect_path(adv_rect.x, adv_rect.y, adv_rect.w, adv_rect.h, 13.0) {
        let mut ap = Paint::default();
        ap.anti_alias = true;
        ap.set_color(if adv_hov {
            Color::from_rgba(1.0, 1.0, 1.0, 0.16).unwrap()
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.08).unwrap()
        });
        pm.fill_path(&p, &ap, FillRule::Winding, Transform::identity(), None);
    }
    let adv_w = text.measure_width("Informer", 11.4, false);
    text.draw(
        &mut pm,
        "Informer",
        adv_rect.x + (adv_rect.w - adv_w) * 0.5,
        adv_rect.y + 17.0,
        11.4,
        false,
        white,
        false,
    );
    hits.push(MonitorHit {
        rect: adv_rect,
        action: MonitorAction::OpenSystemInformer,
    });

    let seg_w = 216.0f32;
    let seg_h = 28.0f32;
    let seg_x = (pad + bw * 0.5 - seg_w * 0.5).max(adv_rect.x + adv_rect.w + 12.0);
    let seg_y = pad + 13.0;
    if let Some(bg) = rounded_rect_path(seg_x, seg_y, seg_w, seg_h, 14.0) {
        let mut sp = Paint::default();
        sp.anti_alias = true;
        sp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.07).unwrap());
        pm.fill_path(&bg, &sp, FillRule::Winding, Transform::identity(), None);
    }
    let tab_w = (seg_w - 6.0) / 3.0;
    for (idx, (label, tab_k)) in [
        ("CPU", MonitorTab::Cpu),
        ("Memory", MonitorTab::Memory),
        ("Drives", MonitorTab::Drives),
    ]
    .into_iter()
    .enumerate()
    {
        let tr = HitRect {
            x: seg_x + 3.0 + idx as f32 * tab_w,
            y: seg_y + 3.0,
            w: tab_w,
            h: seg_h - 6.0,
        };
        let is_sel = state.tab == tab_k;
        let is_hov = hover.is_some_and(|(hx, hy)| tr.contains(hx, hy));
        if is_sel || is_hov {
            if let Some(tp) = rounded_rect_path(tr.x, tr.y, tr.w, tr.h, 11.0) {
                let mut paint = Paint::default();
                paint.anti_alias = true;
                paint.set_color(Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    if is_sel { 0.20 } else { 0.08 },
                ).unwrap());
                pm.fill_path(&tp, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        let lw = text.measure_width(label, 11.8, is_sel);
        text.draw(
            &mut pm,
            label,
            tr.x + (tr.w - lw) * 0.5,
            tr.y + 15.0,
            11.8,
            is_sel,
            if is_sel { white } else { muted },
            false,
        );
        hits.push(MonitorHit {
            rect: tr,
            action: MonitorAction::SelectTab(tab_k),
        });
    }

    let srch_w = (pad + bw - 14.0 - (seg_x + seg_w + 12.0)).clamp(116.0, 178.0);
    let srch_rect = HitRect {
        x: pad + bw - 14.0 - srch_w,
        y: pad + 13.0,
        w: srch_w,
        h: 28.0,
    };
    if let Some(sp) = rounded_rect_path(srch_rect.x, srch_rect.y, srch_rect.w, srch_rect.h, 14.0) {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.set_color(Color::from_rgba(1.0, 1.0, 1.0, if state.search_focused { 0.12 } else { 0.07 }).unwrap());
        pm.fill_path(&sp, &paint, FillRule::Winding, Transform::identity(), None);
        if state.search_focused {
            let mut rp = Paint::default();
            rp.anti_alias = true;
            rp.set_color(Color::from_rgba8(10, 132, 255, 220));
            let mut st = Stroke::default();
            st.width = 1.5;
            pm.stroke_path(&sp, &rp, &st, Transform::identity(), None);
        }
    }
    draw_search_glyph(
        &mut pm,
        srch_rect.x + 9.0,
        srch_rect.y + 7.5,
        12.5,
        Color::from_rgba8(166, 174, 188, 220),
    );
    if state.search.is_empty() {
        let ph = if state.search_focused { "|" } else { "Search" };
        text.draw(&mut pm, ph, srch_rect.x + 26.0, srch_rect.y + 18.0, 11.8, false, dim, false);
    } else {
        let shown = if state.search_focused {
            format!("{}|", state.search)
        } else {
            state.search.clone()
        };
        text.draw_truncated(
            &mut pm,
            &shown,
            srch_rect.x + 26.0,
            srch_rect.y + 18.0,
            srch_rect.w - 34.0,
            11.8,
            false,
            white,
            false,
        );
    }
    hits.push(MonitorHit {
        rect: srch_rect,
        action: MonitorAction::FocusSearch,
    });

    hits.push(MonitorHit {
        rect: HitRect {
            x: pad,
            y: pad,
            w: bw,
            h: title_h,
        },
        action: MonitorAction::DragTitleBar,
    });

    let footer_h = 94.0f32;
    let footer_y = pad + bh - footer_h;

    if state.tab == MonitorTab::Drives {
        let mut dy = pad + title_h + 12.0;
        if drives.is_empty() {
            text.draw(&mut pm, "No storage volumes detected.", pad + 22.0, dy + 24.0, 13.0, false, muted, false);
        } else {
            for d in drives {
                if dy + 56.0 > footer_y - 8.0 {
                    break;
                }
                let card = HitRect {
                    x: pad + 16.0,
                    y: dy,
                    w: bw - 32.0,
                    h: 54.0,
                };
                let hov = hover.is_some_and(|(hx, hy)| card.contains(hx, hy));
                if let Some(p) = rounded_rect_path(card.x, card.y, card.w, card.h, 11.0) {
                    let mut cp = Paint::default();
                    cp.anti_alias = true;
                    cp.set_color(Color::from_rgba(1.0, 1.0, 1.0, if hov { 0.10 } else { 0.045 }).unwrap());
                    pm.fill_path(&p, &cp, FillRule::Winding, Transform::identity(), None);
                }
                if let Some(b) = rounded_rect_path(card.x + 12.0, card.y + 11.0, 34.0, 32.0, 8.0) {
                    let mut bp = Paint::default();
                    bp.anti_alias = true;
                    bp.set_color(Color::from_rgba8(10, 132, 255, 210));
                    pm.fill_path(&b, &bp, FillRule::Winding, Transform::identity(), None);
                }
                let letter = d.root.trim_end_matches('\\');
                let lw = text.measure_width(letter, 12.6, true);
                text.draw(
                    &mut pm,
                    letter,
                    card.x + 12.0 + (34.0 - lw) * 0.5,
                    card.y + 31.5,
                    12.6,
                    true,
                    white,
                    false,
                );
                let title = if d.label.is_empty() {
                    format!("Local Volume ({})", d.kind_label)
                } else {
                    format!("{} ({})", d.label, d.kind_label)
                };
                text.draw(&mut pm, &title, card.x + 58.0, card.y + 23.0, 13.0, true, white, false);
                let used_gb = (d.total_gb - d.free_gb).max(0.0);
                let ratio = if d.total_gb > 0.01 {
                    (used_gb / d.total_gb).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let bar_x = card.x + 58.0;
                let bar_y = card.y + 34.0;
                let bar_w = (card.w - 250.0).max(120.0);
                if let Some(tr) = rounded_rect_path(bar_x, bar_y, bar_w, 6.0, 3.0) {
                    let mut tp = Paint::default();
                    tp.anti_alias = true;
                    tp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.12).unwrap());
                    pm.fill_path(&tr, &tp, FillRule::Winding, Transform::identity(), None);
                }
                if let Some(fl) = rounded_rect_path(bar_x, bar_y, (bar_w * ratio).max(6.0), 6.0, 3.0) {
                    let mut fp = Paint::default();
                    fp.anti_alias = true;
                    fp.set_color(if ratio > 0.88 {
                        Color::from_rgba8(255, 95, 87, 240)
                    } else if ratio > 0.72 {
                        Color::from_rgba8(254, 188, 46, 240)
                    } else {
                        Color::from_rgba8(10, 132, 255, 245)
                    });
                    pm.fill_path(&fl, &fp, FillRule::Winding, Transform::identity(), None);
                }
                let info = format!("{:.1} GB free / {:.1} GB", d.free_gb, d.total_gb);
                let iw = text.measure_width(&info, 11.6, false);
                text.draw(&mut pm, &info, card.x + card.w - 14.0 - iw, card.y + 31.0, 11.6, false, muted, false);
                hits.push(MonitorHit {
                    rect: card,
                    action: MonitorAction::OpenDrive(d.root.clone()),
                });
                dy += 62.0;
            }
        }
    } else {
        let hdr_y = pad + title_h;
        let hdr_h = 28.0f32;
        let col_name_x = pad + 22.0;
        let col_pid_r = pad + bw - 26.0;
        let col_thr_r = col_pid_r - 78.0;
        let col_mem_r = col_thr_r - 86.0;
        let col_cpu_r = col_mem_r - 102.0;

        let cols = [
            ("Process Name", SortCol::Name, col_name_x, col_cpu_r - 70.0, false),
            ("% CPU", SortCol::Cpu, col_cpu_r - 68.0, col_cpu_r, true),
            ("Memory", SortCol::Memory, col_mem_r - 92.0, col_mem_r, true),
            ("Threads", SortCol::Threads, col_thr_r - 74.0, col_thr_r, true),
            ("PID", SortCol::Pid, col_pid_r - 66.0, col_pid_r, true),
        ];
        for (lbl, sc, x0, x1, right_align) in cols {
            let active = state.sort_col == sc;
            let w_t = text.measure_width(lbl, 11.4, active);
            let chevron_space = if active { 11.0 } else { 0.0 };
            let tx = if right_align { x1 - w_t - chevron_space } else { x0 };
            text.draw(
                &mut pm,
                lbl,
                tx,
                hdr_y + 18.5,
                11.4,
                active,
                if active { white } else { muted },
                false,
            );
            if active {
                let cx = tx + w_t + 6.5;
                let cy = hdr_y + 14.5;
                let mut pb = PathBuilder::new();
                if state.sort_desc {
                    pb.move_to(cx - 3.0, cy - 1.4);
                    pb.line_to(cx, cy + 1.8);
                    pb.line_to(cx + 3.0, cy - 1.4);
                } else {
                    pb.move_to(cx - 3.0, cy + 1.6);
                    pb.line_to(cx, cy - 1.6);
                    pb.line_to(cx + 3.0, cy + 1.6);
                }
                if let Some(p) = pb.finish() {
                    let mut cp = Paint::default();
                    cp.anti_alias = true;
                    cp.set_color(Color::from_rgba8(220, 228, 240, 235));
                    let mut st = Stroke::default();
                    st.width = 1.4;
                    st.line_cap = tiny_skia::LineCap::Round;
                    st.line_join = tiny_skia::LineJoin::Round;
                    pm.stroke_path(&p, &cp, &st, Transform::identity(), None);
                }
            }
            hits.push(MonitorHit {
                rect: HitRect {
                    x: x0,
                    y: hdr_y,
                    w: (x1 - x0).max(40.0),
                    h: hdr_h,
                },
                action: MonitorAction::SortBy(sc),
            });
        }
        draw_line(&mut pm, pad + 12.0, hdr_y + hdr_h, bw - 24.0, 0.08);

        let list_y = hdr_y + hdr_h + 4.0;
        let list_h = (footer_y - 8.0 - list_y).max(56.0);
        let row_h = 28.0f32;
        let vis_rows = (list_h / row_h).floor() as usize;
        let procs = state.filtered_processes();
        let max_scroll = procs.len().saturating_sub(vis_rows);
        let start = state.scroll_row.min(max_scroll);

        for (slot, proc_item) in procs.iter().skip(start).take(vis_rows).enumerate() {
            let ry = list_y + slot as f32 * row_h;
            let row_rect = HitRect {
                x: pad + 10.0,
                y: ry,
                w: bw - 26.0,
                h: row_h - 1.0,
            };
            let is_sel = state.selected_pid == Some(proc_item.pid);
            let is_hov = hover.is_some_and(|(hx, hy)| row_rect.contains(hx, hy));
            if is_sel {
                if let Some(p) = rounded_rect_path(row_rect.x, row_rect.y, row_rect.w, row_rect.h, 7.0) {
                    let mut sp = Paint::default();
                    sp.anti_alias = true;
                    sp.set_color(Color::from_rgba8(10, 132, 255, 232));
                    pm.fill_path(&p, &sp, FillRule::Winding, Transform::identity(), None);
                }
            } else if is_hov {
                if let Some(p) = rounded_rect_path(row_rect.x, row_rect.y, row_rect.w, row_rect.h, 7.0) {
                    let mut sp = Paint::default();
                    sp.anti_alias = true;
                    sp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.06).unwrap());
                    pm.fill_path(&p, &sp, FillRule::Winding, Transform::identity(), None);
                }
            } else if slot % 2 == 1 {
                if let Some(p) = rounded_rect_path(row_rect.x, row_rect.y, row_rect.w, row_rect.h, 6.0) {
                    let mut sp = Paint::default();
                    sp.anti_alias = true;
                    sp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.025).unwrap());
                    pm.fill_path(&p, &sp, FillRule::Winding, Transform::identity(), None);
                }
            }

            let dot_col = if is_sel {
                Color::from_rgba8(255, 255, 255, 235)
            } else if proc_item.cpu_pct >= 25.0 {
                Color::from_rgba8(255, 95, 87, 235)
            } else if proc_item.cpu_pct >= 5.0 || proc_item.mem_mb >= 180.0 {
                Color::from_rgba8(254, 188, 46, 235)
            } else {
                Color::from_rgba8(64, 218, 152, 200)
            };
            if let Some(dot) = PathBuilder::from_circle(col_name_x + 4.0, ry + 13.5, 3.2) {
                let mut dp = Paint::default();
                dp.anti_alias = true;
                dp.set_color(dot_col);
                pm.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
            }

            let fg = if is_sel { white } else { [238, 242, 248, 245] };
            let sub_fg = if is_sel { [236, 244, 255, 245] } else { muted };
            let by = ry + 18.0;
            text.draw_truncated(
                &mut pm,
                &proc_item.name,
                col_name_x + 16.0,
                by,
                (col_cpu_r - 78.0 - (col_name_x + 16.0)).max(110.0),
                12.2,
                is_sel,
                fg,
                false,
            );

            let cpu_s = format!("{:.1}", proc_item.cpu_pct);
            let cw = text.measure_width(&cpu_s, 12.0, false);
            text.draw(&mut pm, &cpu_s, col_cpu_r - cw, by, 12.0, false, fg, false);

            let mem_s = format!("{:.1} MB", proc_item.mem_mb);
            let mw = text.measure_width(&mem_s, 12.0, false);
            text.draw(&mut pm, &mem_s, col_mem_r - mw, by, 12.0, false, sub_fg, false);

            let thr_s = proc_item.threads.to_string();
            let tw = text.measure_width(&thr_s, 12.0, false);
            text.draw(&mut pm, &thr_s, col_thr_r - tw, by, 12.0, false, sub_fg, false);

            let pid_s = proc_item.pid.to_string();
            let pw = text.measure_width(&pid_s, 12.0, false);
            text.draw(&mut pm, &pid_s, col_pid_r - pw, by, 12.0, false, sub_fg, false);

            hits.push(MonitorHit {
                rect: row_rect,
                action: MonitorAction::SelectProcess(proc_item.pid),
            });
        }

        if procs.len() > vis_rows && vis_rows > 0 {
            let track_x = pad + bw - 10.0;
            let track_h = list_h;
            let thumb_h = ((vis_rows as f32 / procs.len() as f32) * track_h).clamp(24.0, track_h);
            let t = start as f32 / max_scroll.max(1) as f32;
            let thumb_y = list_y + t * (track_h - thumb_h);
            if let Some(th) = rounded_rect_path(track_x, thumb_y, 4.0, thumb_h, 2.0) {
                let mut tp = Paint::default();
                tp.anti_alias = true;
                tp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.28).unwrap());
                pm.fill_path(&th, &tp, FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    let card_gap = 10.0f32;
    let card_h = footer_h - 20.0;
    let card_y = footer_y + 10.0;
    let total_inner = bw - 28.0;
    let left_w = (total_inner * 0.28).floor();
    let right_w = (total_inner * 0.30).floor();
    let mid_w = total_inner - left_w - right_w - card_gap * 2.0;

    let c1_x = pad + 14.0;
    let c2_x = c1_x + left_w + card_gap;
    let c3_x = c2_x + mid_w + card_gap;

    let cpu_str = format!("{:.1}%", state.snapshot.total_cpu_pct);
    draw_kv(&mut pm, text, c1_x, card_y + 22.0, left_w, "CPU Load:", &cpu_str, [82, 236, 184, 255]);
    draw_kv(
        &mut pm,
        text,
        c1_x,
        card_y + 42.0,
        left_w,
        "Processes:",
        &state.snapshot.processes.len().to_string(),
        white,
    );
    draw_kv(
        &mut pm,
        text,
        c1_x,
        card_y + 62.0,
        left_w,
        "Threads:",
        &state.snapshot.total_threads.to_string(),
        muted,
    );

    let g_lbl = "CPU / MEMORY LOAD";
    let glw = text.measure_width(g_lbl, 9.8, true);
    text.draw(&mut pm, g_lbl, c2_x + (mid_w - glw) * 0.5, card_y + 15.0, 9.8, true, dim, false);
    draw_sparkline(
        &mut pm,
        c2_x + 8.0,
        card_y + 20.0,
        mid_w - 16.0,
        card_h - 26.0,
        &state.ram_history,
        Color::from_rgba8(10, 132, 255, 165),
        Color::from_rgba8(10, 132, 255, 36),
    );
    draw_sparkline(
        &mut pm,
        c2_x + 8.0,
        card_y + 20.0,
        mid_w - 16.0,
        card_h - 26.0,
        &state.cpu_history,
        Color::from_rgba8(72, 240, 178, 245),
        Color::from_rgba8(72, 240, 178, 72),
    );

    let mem_used_s = format!("{:.2} / {:.1} GB", mem.used_gb, mem.total_gb);
    let mem_avail = (mem.total_gb - mem.used_gb).max(0.0);
    let mem_avail_s = format!("{:.2} GB", mem_avail);
    let mem_ratio = if mem.total_gb > 0.05 {
        (mem.used_gb / mem.total_gb).clamp(0.0, 1.0)
    } else {
        0.0
    };
    draw_kv(&mut pm, text, c3_x, card_y + 22.0, right_w, "Memory:", &mem_used_s, white);
    draw_kv(&mut pm, text, c3_x, card_y + 42.0, right_w, "Available:", &mem_avail_s, muted);

    let bar_x = c3_x + 12.0;
    let bar_y = card_y + 55.0;
    let bar_w = right_w - 24.0;
    if let Some(tr) = rounded_rect_path(bar_x, bar_y, bar_w, 7.0, 3.5) {
        let mut tp = Paint::default();
        tp.anti_alias = true;
        tp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.12).unwrap());
        pm.fill_path(&tr, &tp, FillRule::Winding, Transform::identity(), None);
    }
    if let Some(fl) = rounded_rect_path(bar_x, bar_y, (bar_w * mem_ratio).max(6.0), 7.0, 3.5) {
        let mut fp = Paint::default();
        fp.anti_alias = true;
        fp.set_color(if mem_ratio > 0.85 {
            Color::from_rgba8(255, 95, 87, 240)
        } else if mem_ratio > 0.65 {
            Color::from_rgba8(254, 188, 46, 240)
        } else {
            Color::from_rgba8(64, 218, 152, 240)
        });
        pm.fill_path(&fl, &fp, FillRule::Winding, Transform::identity(), None);
    }

    MonitorRenderOutput { pixmap: pm, hits }
}

fn draw_line(pm: &mut Pixmap, x: f32, y: f32, w: f32, alpha: f32) {
    if let Some(p) = rounded_rect_path(x, y, w, 1.0, 0.0) {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba(1.0, 1.0, 1.0, alpha).unwrap());
        pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_kv(
    pm: &mut Pixmap,
    text: &mut TextRenderer,
    card_x: f32,
    y: f32,
    card_w: f32,
    key: &str,
    val: &str,
    val_col: [u8; 4],
) {
    text.draw(pm, key, card_x + 12.0, y, 11.4, false, [166, 174, 188, 228], false);
    let vw = text.measure_width(val, 11.6, true);
    text.draw(pm, val, card_x + card_w - 12.0 - vw, y, 11.6, true, val_col, false);
}

fn draw_sparkline(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    values: &VecDeque<f32>,
    stroke_col: Color,
    fill_col: Color,
) {
    if values.len() < 2 || w <= 4.0 || h <= 4.0 {
        return;
    }
    let n = values.len();
    let step = w / (n - 1) as f32;
    let mut line_pb = PathBuilder::new();
    let mut area_pb = PathBuilder::new();
    for (i, &v) in values.iter().enumerate() {
        let px = x + i as f32 * step;
        let py = y + h - (v.clamp(0.0, 100.0) / 100.0) * (h - 2.0) - 1.0;
        if i == 0 {
            line_pb.move_to(px, py);
            area_pb.move_to(px, y + h);
            area_pb.line_to(px, py);
        } else {
            line_pb.line_to(px, py);
            area_pb.line_to(px, py);
        }
    }
    area_pb.line_to(x + w, y + h);
    area_pb.close();

    if let Some(area) = area_pb.finish() {
        let mut fp = Paint::default();
        fp.anti_alias = true;
        fp.set_color(fill_col);
        pm.fill_path(&area, &fp, FillRule::Winding, Transform::identity(), None);
    }
    if let Some(line) = line_pb.finish() {
        let mut sp = Paint::default();
        sp.anti_alias = true;
        sp.set_color(stroke_col);
        let mut st = Stroke::default();
        st.width = 1.6;
        st.line_join = tiny_skia::LineJoin::Round;
        pm.stroke_path(&line, &sp, &st, Transform::identity(), None);
    }
}
