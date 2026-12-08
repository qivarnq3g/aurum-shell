use crate::glass::{draw_search_glyph, rounded_rect_path};
use crate::sysinfo::DriveInfo;
use crate::text::TextRenderer;
use crate::ui::{HitRect, BAR_H};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode,
    Stroke, Transform,
};

pub const FINDER_PAD: i32 = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinderSort {
    Name,
    Size,
    Kind,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    App,
    Archive,
    Text,
    Image,
    File,
}

#[derive(Debug, Clone)]
pub struct FinderEntry {
    pub name: String,
    pub name_lower: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub size_label: String,
    pub kind: EntryKind,
    pub kind_label: String,
    pub modified_epoch: u64,
    pub modified_label: String,
}

#[derive(Debug, Clone)]
pub enum FinderAction {
    Close,
    Minimize,
    ToggleExpand,
    GoBack,
    GoForward,
    GoUp,
    Navigate(String),
    SelectItem(usize),
    SelectDrive(String),
    NewFolder,
    DeleteSelected,
    OpenTerminalHere,
    OpenExplorerPP,
    FocusSearch,
    SortBy(FinderSort),
    DragTitleBar,
}

#[derive(Debug, Clone)]
pub struct FinderHit {
    pub rect: HitRect,
    pub action: FinderAction,
}

pub struct FinderRenderOutput {
    pub pixmap: Pixmap,
    pub hits: Vec<FinderHit>,
}

pub struct FinderState {
    pub visible: bool,
    pub expanded: bool,
    pub x: i32,
    pub y: i32,
    pub body_w: i32,
    pub body_h: i32,
    pub current_path: String,
    pub history_back: Vec<String>,
    pub history_fwd: Vec<String>,
    pub entries: Vec<FinderEntry>,
    pub sort_col: FinderSort,
    pub sort_desc: bool,
    pub selected_idx: Option<usize>,
    pub last_click: Option<(usize, Instant)>,
    pub scroll_row: usize,
    pub search: String,
    pub search_focused: bool,
    pub hover: Option<(f32, f32)>,
    pub dragging: bool,
    pub drag_offset_x: i32,
    pub drag_offset_y: i32,
    pub status_notice: Option<String>,
    pub delete_armed_path: Option<String>,
    pub quick_locs: Vec<(&'static str, String)>,
    pub hits: Vec<FinderHit>,
}

impl FinderState {
    pub fn new(screen_w: i32, screen_h: i32) -> Self {
        let bw = (screen_w - 92).clamp(700, 880);
        let bh = (screen_h - 146).clamp(430, 548);
        let x = (((screen_w - (bw + FINDER_PAD * 2)) / 2) - 18).max(4);
        let y = (BAR_H + 14 - FINDER_PAD).max(BAR_H - FINDER_PAD);
        Self {
            visible: false,
            expanded: false,
            x,
            y,
            body_w: bw,
            body_h: bh,
            current_path: String::new(),
            history_back: Vec::new(),
            history_fwd: Vec::new(),
            entries: Vec::new(),
            sort_col: FinderSort::Name,
            sort_desc: false,
            selected_idx: None,
            last_click: None,
            scroll_row: 0,
            search: String::new(),
            search_focused: false,
            hover: None,
            dragging: false,
            drag_offset_x: 0,
            drag_offset_y: 0,
            status_notice: None,
            delete_armed_path: None,
            quick_locs: quick_locations(),
            hits: Vec::new(),
        }
    }

    pub fn refresh_quick_locations(&mut self) {
        self.quick_locs = quick_locations();
    }

    pub fn visible_row_capacity(&self) -> usize {
        ((self.body_h - 52 - 28 - 30).max(80) / 28) as usize
    }

    pub fn ensure_selection_visible(&mut self, pos: usize) {
        let vis = self.visible_row_capacity().max(1);
        if pos < self.scroll_row {
            self.scroll_row = pos;
        } else if pos >= self.scroll_row + vis {
            self.scroll_row = pos + 1 - vis;
        }
    }

    pub fn hover_sig(&self, x: f32, y: f32) -> (bool, Option<usize>) {
        let pad = FINDER_PAD as f32;
        let in_tl = x >= pad + 10.0 && x <= pad + 72.0 && y >= pad + 14.0 && y <= pad + 38.0;
        let hit_idx = self.hits.iter().position(|h| {
            !matches!(h.action, FinderAction::DragTitleBar) && h.rect.contains(x, y)
        });
        (in_tl, hit_idx)
    }

    pub fn window_rect(&self) -> (i32, i32, i32, i32) {
        (
            self.x + FINDER_PAD,
            self.y + FINDER_PAD,
            self.x + FINDER_PAD + self.body_w,
            self.y + FINDER_PAD + self.body_h,
        )
    }

    pub fn toggle_expand(&mut self, screen_w: i32, screen_h: i32, bottom_reserve: i32) {
        self.expanded = !self.expanded;
        let max_h = (screen_h - BAR_H - bottom_reserve - 20).max(380);
        if self.expanded {
            self.body_w = (screen_w - 56).clamp(740, 1080);
            self.body_h = max_h.min(660);
        } else {
            self.body_w = (screen_w - 92).clamp(700, 880);
            self.body_h = (screen_h - 146).clamp(430, 548).min(max_h);
        }
        self.x = ((screen_w - (self.body_w + FINDER_PAD * 2)) / 2).max(4);
        self.y = (BAR_H + 10 - FINDER_PAD).max(BAR_H - FINDER_PAD);
    }

    pub fn navigate_to(&mut self, dest: String, push_history: bool) {
        if push_history && dest != self.current_path {
            self.history_back.push(self.current_path.clone());
            self.history_fwd.clear();
        }
        self.current_path = dest;
        self.selected_idx = None;
        self.scroll_row = 0;
        self.search.clear();
        self.delete_armed_path = None;
        self.status_notice = None;
        self.reload();
    }

    pub fn go_back(&mut self) {
        if let Some(prev) = self.history_back.pop() {
            self.history_fwd.push(self.current_path.clone());
            self.current_path = prev;
            self.selected_idx = None;
            self.scroll_row = 0;
            self.delete_armed_path = None;
            self.status_notice = None;
            self.reload();
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(next) = self.history_fwd.pop() {
            self.history_back.push(self.current_path.clone());
            self.current_path = next;
            self.selected_idx = None;
            self.scroll_row = 0;
            self.delete_armed_path = None;
            self.status_notice = None;
            self.reload();
        }
    }

    pub fn go_up(&mut self) {
        if self.current_path.is_empty() {
            return;
        }
        let p = Path::new(&self.current_path);
        match p.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                self.navigate_to(parent.to_string_lossy().into_owned(), true);
            }
            _ => {
                self.navigate_to(String::new(), true);
            }
        }
    }

    pub fn reload(&mut self) {
        self.entries.clear();
        if self.current_path.is_empty() {
            return;
        }
        let Ok(rd) = fs::read_dir(&self.current_path) else {
            self.status_notice = Some("Cannot read folder".into());
            return;
        };
        let today = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() / 86400)
            .unwrap_or(0);
        for item in rd.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name == "." || name == ".." {
                continue;
            }
            let path = item.path().to_string_lossy().into_owned();
            let meta = item.metadata().ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size_bytes = if is_dir {
                0
            } else {
                meta.as_ref().map(|m| m.len()).unwrap_or(0)
            };
            let size_label = if is_dir {
                "--".to_string()
            } else {
                format_size(size_bytes)
            };
            let modified_epoch = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let modified_label = format_epoch(modified_epoch, today);
            let (kind, kind_label) = classify_entry(&name, is_dir);
            let name_lower = name.to_ascii_lowercase();
            self.entries.push(FinderEntry {
                name,
                name_lower,
                path,
                is_dir,
                size_bytes,
                size_label,
                kind,
                kind_label,
                modified_epoch,
                modified_label,
            });
        }
        self.sort_entries();
    }

    pub fn sort_entries(&mut self) {
        let col = self.sort_col;
        let desc = self.sort_desc;
        self.entries.sort_by(|a, b| {
            let dir_ord = b.is_dir.cmp(&a.is_dir);
            if dir_ord != std::cmp::Ordering::Equal {
                return dir_ord;
            }
            let ord = match col {
                FinderSort::Name => a.name_lower.cmp(&b.name_lower),
                FinderSort::Size => a.size_bytes.cmp(&b.size_bytes),
                FinderSort::Kind => a.kind_label.cmp(&b.kind_label),
                FinderSort::Modified => a.modified_epoch.cmp(&b.modified_epoch),
            };
            if desc {
                ord.reverse()
            } else {
                ord
            }
        });
    }

    pub fn visible_entries(&self) -> Vec<(usize, &FinderEntry)> {
        let q = self.search.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| q.is_empty() || e.name_lower.contains(&q))
            .collect()
    }

    pub fn scroll_by(&mut self, delta: i32) {
        let q = self.search.trim().to_ascii_lowercase();
        let total = if q.is_empty() {
            self.entries.len()
        } else {
            self.entries.iter().filter(|e| e.name_lower.contains(&q)).count()
        };
        let vis = self.visible_row_capacity();
        let max_s = total.saturating_sub(vis);
        if delta < 0 {
            self.scroll_row = self.scroll_row.saturating_sub((-delta) as usize);
        } else {
            self.scroll_row = (self.scroll_row + delta as usize).min(max_s);
        }
    }

    pub fn create_new_folder(&mut self) {
        if self.current_path.is_empty() {
            self.status_notice = Some("Open a drive first".into());
            return;
        }
        let base = Path::new(&self.current_path);
        for n in 0..99 {
            let name = if n == 0 {
                "New Folder".to_string()
            } else {
                format!("New Folder {}", n + 1)
            };
            let target = base.join(&name);
            if !target.exists() {
                match fs::create_dir(&target) {
                    Ok(_) => {
                        self.reload();
                        self.status_notice = Some(format!("Created {name}"));
                    }
                    Err(_) => {
                        self.status_notice = Some("Folder create denied".into());
                    }
                }
                return;
            }
        }
    }

    pub fn delete_selected(&mut self) {
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(entry) = self.entries.get(idx).cloned() else {
            return;
        };
        if self.delete_armed_path.as_deref() != Some(entry.path.as_str()) {
            self.delete_armed_path = Some(entry.path.clone());
            self.status_notice = Some(format!("Click Delete again to remove {}", entry.name));
            return;
        }
        let res = if entry.is_dir {
            fs::remove_dir_all(&entry.path)
        } else {
            fs::remove_file(&entry.path)
        };
        self.delete_armed_path = None;
        match res {
            Ok(_) => {
                self.selected_idx = None;
                self.reload();
                self.status_notice = Some(format!("Removed {}", entry.name));
            }
            Err(_) => {
                self.status_notice = Some(format!("Cannot delete {}", entry.name));
            }
        }
    }
}

fn classify_entry(name: &str, is_dir: bool) -> (EntryKind, String) {
    if is_dir {
        return (EntryKind::Folder, "Folder".into());
    }
    let ext = Path::new(name)
        .extension()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "exe" | "msi" | "bat" | "cmd" | "ps1" | "msc" => (EntryKind::App, "Application".into()),
        "zip" | "7z" | "rar" | "wim" | "esd" | "iso" | "cab" | "gz" | "tar" => {
            (EntryKind::Archive, "Archive / Image".into())
        }
        "txt" | "log" | "ini" | "cfg" | "xml" | "json" | "md" | "inf" | "reg" | "au3" | "lua" => {
            (EntryKind::Text, "Document".into())
        }
        "png" | "jpg" | "jpeg" | "bmp" | "ico" | "webp" | "gif" => {
            (EntryKind::Image, "Image".into())
        }
        "" => (EntryKind::File, "File".into()),
        other => (EntryKind::File, format!("{} File", other.to_ascii_uppercase())),
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn format_epoch(secs: u64, today: u64) -> String {
    if secs == 0 {
        return "--".into();
    }
    let days_since_epoch = secs / 86400;
    let hh = (secs % 86400) / 3600;
    let mm = (secs % 3600) / 60;
    if days_since_epoch == today {
        format!("Today {:02}:{:02}", hh, mm)
    } else if days_since_epoch + 1 == today {
        format!("Yesterday {:02}:{:02}", hh, mm)
    } else {
        let (y, m, d) = civil_from_days(days_since_epoch as i64);
        format!("{:04}-{:02}-{:02}", y, m, d)
    }
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + if m <= 2 { 1 } else { 0 }, m as u32, d as u32)
}

fn quick_locations() -> Vec<(&'static str, String)> {
    let mut out = vec![("This PC", String::new())];
    let candidates = [
        ("Users", &[r"C:\Users", r"X:\Users"][..]),
        ("Program Files", &[r"X:\Program Files", r"C:\Program Files"][..]),
        ("Windows", &[r"X:\Windows", r"C:\Windows"][..]),
    ];
    for (lbl, paths) in candidates {
        for p in paths {
            if Path::new(p).exists() {
                out.push((lbl, (*p).to_string()));
                break;
            }
        }
    }
    out
}

thread_local! {
    static FINDER_BACKDROP: RefCell<Option<(i32, i32, Pixmap)>> = const { RefCell::new(None) };
}

fn clone_finder_backdrop(body_w: i32, body_h: i32) -> Pixmap {
    FINDER_BACKDROP.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some((cw, ch, pm)) = slot.as_ref() {
            if *cw == body_w && *ch == body_h {
                return pm.clone();
            }
        }
        let bw = body_w as f32;
        let bh = body_h as f32;
        let pad = FINDER_PAD as f32;
        let win_w = (body_w + FINDER_PAD * 2) as u32;
        let win_h = (body_h + FINDER_PAD * 2) as u32;
        let mut pm = Pixmap::new(win_w, win_h).expect("finder pixmap");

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
                    GradientStop::new(0.0, Color::from_rgba8(31, 33, 39, 250)),
                    GradientStop::new(0.15, Color::from_rgba8(24, 26, 31, 252)),
                    GradientStop::new(1.0, Color::from_rgba8(21, 22, 27, 252)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                bp.shader = grad;
            }
            pm.fill_path(&bg, &bp, FillRule::Winding, Transform::identity(), None);
        }

        let side_w = 194.0f32;
        if let Some(sb) = rounded_rect_path(pad + 1.0, pad + 1.0, side_w - 1.0, bh - 2.0, 15.0) {
            let mut sbp = Paint::default();
            sbp.anti_alias = true;
            sbp.set_color(Color::from_rgba8(36, 39, 47, 232));
            pm.fill_path(&sb, &sbp, FillRule::Winding, Transform::identity(), None);
        }
        if let Some(sq) = rounded_rect_path(pad + side_w - 18.0, pad + 1.0, 18.0, bh - 2.0, 0.0) {
            let mut sqp = Paint::default();
            sqp.set_color(Color::from_rgba8(36, 39, 47, 232));
            pm.fill_path(&sq, &sqp, FillRule::Winding, Transform::identity(), None);
        }
        if let Some(div) = rounded_rect_path(pad + side_w, pad + 1.0, 1.0, bh - 2.0, 0.0) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.09).unwrap());
            pm.fill_path(&div, &dp, FillRule::Winding, Transform::identity(), None);
        }
        if let Some(rim) = rounded_rect_path(pad + 0.5, pad + 0.5, bw - 1.0, bh - 1.0, 15.5) {
            let mut rp = Paint::default();
            rp.anti_alias = true;
            rp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.16).unwrap());
            let mut st = Stroke::default();
            st.width = 1.0;
            pm.stroke_path(&rim, &rp, &st, Transform::identity(), None);
        }
        let cloned = pm.clone();
        *slot = Some((body_w, body_h, pm));
        cloned
    })
}

pub fn render_finder(
    state: &FinderState,
    drives: &[DriveInfo],
    text: &mut TextRenderer,
) -> FinderRenderOutput {
    let bw = state.body_w as f32;
    let bh = state.body_h as f32;
    let pad = FINDER_PAD as f32;
    let side_w = 194.0f32;
    let mut pm = clone_finder_backdrop(state.body_w, state.body_h);

    let mut hits = Vec::new();
    let hover = state.hover;
    let white = [250, 252, 255, 255];
    let muted = [166, 174, 188, 235];
    let dim = [122, 130, 144, 220];

    let tl_zone = HitRect {
        x: pad + 10.0,
        y: pad + 14.0,
        w: 62.0,
        h: 24.0,
    };
    let tl_hovered = hover.is_some_and(|(hx, hy)| tl_zone.contains(hx, hy));
    for (cx, col, act, sym) in [
        (pad + 22.0, Color::from_rgba8(255, 95, 87, 255), FinderAction::Close, 0u8),
        (pad + 42.0, Color::from_rgba8(254, 188, 46, 255), FinderAction::Minimize, 1u8),
        (pad + 62.0, Color::from_rgba8(40, 200, 64, 255), FinderAction::ToggleExpand, 2u8),
    ] {
        let cy = pad + 26.0;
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
        hits.push(FinderHit {
            rect: HitRect {
                x: cx - 8.5,
                y: cy - 8.5,
                w: 17.0,
                h: 17.0,
            },
            action: act,
        });
    }

    let mut sy = pad + 60.0;
    text.draw(&mut pm, "Favorites", pad + 16.0, sy, 10.8, true, dim, false);
    sy += 10.0;
    for (lbl, target_path) in &state.quick_locs {
        let rr = HitRect {
            x: pad + 10.0,
            y: sy,
            w: side_w - 20.0,
            h: 28.0,
        };
        let is_act = state.current_path.eq_ignore_ascii_case(target_path);
        let is_hov = hover.is_some_and(|(hx, hy)| rr.contains(hx, hy));
        if is_act || is_hov {
            if let Some(p) = rounded_rect_path(rr.x, rr.y, rr.w, rr.h, 8.0) {
                let mut cp = Paint::default();
                cp.anti_alias = true;
                cp.set_color(if is_act {
                    Color::from_rgba8(10, 132, 255, 224)
                } else {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.08).unwrap()
                });
                pm.fill_path(&p, &cp, FillRule::Winding, Transform::identity(), None);
            }
        }
        draw_mini_folder_icon(
            &mut pm,
            rr.x + 9.0,
            rr.y + 7.5,
            13.5,
            if is_act {
                Color::from_rgba8(255, 255, 255, 245)
            } else {
                Color::from_rgba8(64, 168, 255, 240)
            },
        );
        text.draw_truncated(
            &mut pm,
            lbl,
            rr.x + 28.0,
            rr.y + 18.0,
            rr.w - 34.0,
            12.2,
            is_act,
            if is_act { white } else { [232, 236, 244, 245] },
            false,
        );
        hits.push(FinderHit {
            rect: rr,
            action: FinderAction::Navigate(target_path.clone()),
        });
        sy += 30.0;
    }

    sy += 14.0;
    text.draw(&mut pm, "Locations", pad + 16.0, sy, 10.8, true, dim, false);
    sy += 10.0;
    for d in drives {
        if sy + 30.0 > pad + bh - 14.0 {
            break;
        }
        let rr = HitRect {
            x: pad + 10.0,
            y: sy,
            w: side_w - 20.0,
            h: 28.0,
        };
        let is_act = state.current_path.eq_ignore_ascii_case(&d.root);
        let is_hov = hover.is_some_and(|(hx, hy)| rr.contains(hx, hy));
        if is_act || is_hov {
            if let Some(p) = rounded_rect_path(rr.x, rr.y, rr.w, rr.h, 8.0) {
                let mut cp = Paint::default();
                cp.anti_alias = true;
                cp.set_color(if is_act {
                    Color::from_rgba8(10, 132, 255, 224)
                } else {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.08).unwrap()
                });
                pm.fill_path(&p, &cp, FillRule::Winding, Transform::identity(), None);
            }
        }
        draw_mini_drive_icon(
            &mut pm,
            rr.x + 9.0,
            rr.y + 8.5,
            13.5,
            if is_act {
                Color::from_rgba8(255, 255, 255, 245)
            } else {
                Color::from_rgba8(152, 168, 194, 235)
            },
        );
        let letter = d.root.trim_end_matches('\\');
        let label = if d.label.is_empty() {
            format!("{} ({})", d.kind_label, letter)
        } else {
            format!("{} ({})", d.label, letter)
        };
        text.draw_truncated(
            &mut pm,
            &label,
            rr.x + 28.0,
            rr.y + 18.0,
            rr.w - 34.0,
            12.0,
            is_act,
            if is_act { white } else { [228, 234, 244, 242] },
            false,
        );
        hits.push(FinderHit {
            rect: rr,
            action: FinderAction::Navigate(d.root.clone()),
        });
        sy += 30.0;
    }

    let main_x = pad + side_w + 1.0;
    let main_w = bw - side_w - 1.0;
    let title_h = 52.0f32;

    let nav_y = pad + 13.0;
    let can_back = !state.history_back.is_empty();
    let can_fwd = !state.history_fwd.is_empty();
    let can_up = !state.current_path.is_empty();
    for (idx, (sym, enabled, act)) in [
        ("<", can_back, FinderAction::GoBack),
        (">", can_fwd, FinderAction::GoForward),
        ("^", can_up, FinderAction::GoUp),
    ]
    .into_iter()
    .enumerate()
    {
        let r = HitRect {
            x: main_x + 12.0 + idx as f32 * 30.0,
            y: nav_y,
            w: 26.0,
            h: 26.0,
        };
        let hov = enabled && hover.is_some_and(|(hx, hy)| r.contains(hx, hy));
        if let Some(p) = rounded_rect_path(r.x, r.y, r.w, r.h, 13.0) {
            let mut paint = Paint::default();
            paint.anti_alias = true;
            paint.set_color(Color::from_rgba(
                1.0,
                1.0,
                1.0,
                if hov { 0.16 } else if enabled { 0.08 } else { 0.03 },
            ).unwrap());
            pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
        let sw_t = text.measure_width(sym, 12.6, true);
        text.draw(
            &mut pm,
            sym,
            r.x + (r.w - sw_t) * 0.5,
            r.y + 17.5,
            12.6,
            true,
            if enabled { white } else { dim },
            false,
        );
        if enabled {
            hits.push(FinderHit { rect: r, action: act });
        }
    }

    let title_str = folder_display_title(&state.current_path, drives);
    let title_x = main_x + 112.0;

    let srch_w = 150.0f32;
    let srch_rect = HitRect {
        x: main_x + main_w - 14.0 - srch_w,
        y: nav_y,
        w: srch_w,
        h: 26.0,
    };
    let epp_rect = HitRect {
        x: srch_rect.x - 46.0,
        y: nav_y,
        w: 38.0,
        h: 26.0,
    };
    let term_rect = HitRect {
        x: epp_rect.x - 42.0,
        y: nav_y,
        w: 36.0,
        h: 26.0,
    };
    let del_enabled = state.selected_idx.is_some() && !state.current_path.is_empty();
    let del_rect = HitRect {
        x: term_rect.x - 62.0,
        y: nav_y,
        w: 56.0,
        h: 26.0,
    };
    let newf_enabled = !state.current_path.is_empty();
    let newf_rect = HitRect {
        x: del_rect.x - 74.0,
        y: nav_y,
        w: 68.0,
        h: 26.0,
    };

    let title_max_w = (newf_rect.x - title_x - 10.0).max(80.0);
    text.draw_truncated(&mut pm, &title_str, title_x, pad + 30.5, title_max_w, 14.0, true, white, false);

    for (rect, lbl, enabled, red_tint, act) in [
        (newf_rect, "+ Folder", newf_enabled, false, FinderAction::NewFolder),
        (del_rect, "Delete", del_enabled, true, FinderAction::DeleteSelected),
        (term_rect, ">_", true, false, FinderAction::OpenTerminalHere),
        (epp_rect, "E++", true, false, FinderAction::OpenExplorerPP),
    ] {
        let hov = enabled && hover.is_some_and(|(hx, hy)| rect.contains(hx, hy));
        if let Some(p) = rounded_rect_path(rect.x, rect.y, rect.w, rect.h, 13.0) {
            let mut paint = Paint::default();
            paint.anti_alias = true;
            let col = if red_tint && enabled {
                if state.delete_armed_path.is_some() || hov {
                    Color::from_rgba8(236, 70, 66, 224)
                } else {
                    Color::from_rgba8(216, 66, 62, 138)
                }
            } else if hov {
                Color::from_rgba(1.0, 1.0, 1.0, 0.16).unwrap()
            } else if enabled {
                Color::from_rgba(1.0, 1.0, 1.0, 0.08).unwrap()
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, 0.03).unwrap()
            };
            paint.set_color(col);
            pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
        let lw = text.measure_width(lbl, 11.2, red_tint && enabled);
        text.draw(
            &mut pm,
            lbl,
            rect.x + (rect.w - lw) * 0.5,
            rect.y + 17.0,
            11.2,
            red_tint && enabled,
            if enabled { white } else { dim },
            false,
        );
        if enabled {
            hits.push(FinderHit { rect, action: act });
        }
    }

    if let Some(sp) = rounded_rect_path(srch_rect.x, srch_rect.y, srch_rect.w, srch_rect.h, 13.0) {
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
        srch_rect.x + 8.5,
        srch_rect.y + 6.8,
        12.0,
        Color::from_rgba8(166, 174, 188, 220),
    );
    if state.search.is_empty() {
        let ph = if state.search_focused { "|" } else { "Search" };
        text.draw(&mut pm, ph, srch_rect.x + 25.0, srch_rect.y + 17.0, 11.6, false, dim, false);
    } else {
        let shown = if state.search_focused {
            format!("{}|", state.search)
        } else {
            state.search.clone()
        };
        text.draw_truncated(
            &mut pm,
            &shown,
            srch_rect.x + 25.0,
            srch_rect.y + 17.0,
            srch_rect.w - 32.0,
            11.6,
            false,
            white,
            false,
        );
    }
    hits.push(FinderHit {
        rect: srch_rect,
        action: FinderAction::FocusSearch,
    });

    hits.push(FinderHit {
        rect: HitRect {
            x: pad,
            y: pad,
            w: bw,
            h: title_h,
        },
        action: FinderAction::DragTitleBar,
    });

    draw_h_line(&mut pm, main_x, pad + title_h, main_w, 0.08);

    let status_h = 28.0f32;
    let status_y = pad + bh - status_h;
    let mut visible_count = 0usize;

    if state.current_path.is_empty() {
        let mut cy = pad + title_h + 14.0;
        text.draw(&mut pm, "Drives & Volumes", main_x + 18.0, cy + 12.0, 11.6, true, muted, false);
        cy += 24.0;
        for d in drives {
            if cy + 60.0 > status_y - 6.0 {
                break;
            }
            let card = HitRect {
                x: main_x + 14.0,
                y: cy,
                w: main_w - 28.0,
                h: 56.0,
            };
            let hov = hover.is_some_and(|(hx, hy)| card.contains(hx, hy));
            if let Some(p) = rounded_rect_path(card.x, card.y, card.w, card.h, 11.0) {
                let mut cp = Paint::default();
                cp.anti_alias = true;
                cp.set_color(Color::from_rgba(1.0, 1.0, 1.0, if hov { 0.11 } else { 0.045 }).unwrap());
                pm.fill_path(&p, &cp, FillRule::Winding, Transform::identity(), None);
            }
            if let Some(b) = rounded_rect_path(card.x + 12.0, card.y + 12.0, 34.0, 32.0, 8.0) {
                let mut bp = Paint::default();
                bp.anti_alias = true;
                bp.set_color(Color::from_rgba8(10, 132, 255, 215));
                pm.fill_path(&b, &bp, FillRule::Winding, Transform::identity(), None);
            }
            let letter = d.root.trim_end_matches('\\');
            let lw = text.measure_width(letter, 12.4, true);
            text.draw(
                &mut pm,
                letter,
                card.x + 12.0 + (34.0 - lw) * 0.5,
                card.y + 32.5,
                12.4,
                true,
                white,
                false,
            );
            let title = if d.label.is_empty() {
                format!("Local Volume ({})", d.kind_label)
            } else {
                format!("{} ({})", d.label, d.kind_label)
            };
            text.draw(&mut pm, &title, card.x + 58.0, card.y + 24.0, 13.0, true, white, false);
            let used = (d.total_gb - d.free_gb).max(0.0);
            let ratio = if d.total_gb > 0.01 {
                (used / d.total_gb).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let bar_x = card.x + 58.0;
            let bar_y = card.y + 35.0;
            let bar_w = (card.w - 236.0).max(100.0);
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
            let iw = text.measure_width(&info, 11.4, false);
            text.draw(&mut pm, &info, card.x + card.w - 14.0 - iw, card.y + 32.0, 11.4, false, muted, false);
            hits.push(FinderHit {
                rect: card,
                action: FinderAction::SelectDrive(d.root.clone()),
            });
            cy += 64.0;
        }
    } else {
        let hdr_y = pad + title_h;
        let hdr_h = 28.0f32;
        let col_name_x = main_x + 18.0;
        let col_mod_r = main_x + main_w - 20.0;
        let col_kind_x = col_mod_r - 216.0;
        let col_size_r = col_kind_x - 16.0;

        for (lbl, sc, x0, x1, right_align) in [
            ("Name", FinderSort::Name, col_name_x, col_size_r - 78.0, false),
            ("Size", FinderSort::Size, col_size_r - 76.0, col_size_r, true),
            ("Kind", FinderSort::Kind, col_kind_x, col_mod_r - 102.0, false),
            ("Date Modified", FinderSort::Modified, col_mod_r - 100.0, col_mod_r, true),
        ] {
            let active = state.sort_col == sc;
            let wt = text.measure_width(lbl, 11.2, active);
            let ch_sp = if active { 10.0 } else { 0.0 };
            let tx = if right_align { x1 - wt - ch_sp } else { x0 };
            text.draw(
                &mut pm,
                lbl,
                tx,
                hdr_y + 18.5,
                11.2,
                active,
                if active { white } else { muted },
                false,
            );
            if active {
                draw_chevron(&mut pm, tx + wt + 6.0, hdr_y + 14.5, state.sort_desc);
            }
            hits.push(FinderHit {
                rect: HitRect {
                    x: x0,
                    y: hdr_y,
                    w: (x1 - x0).max(40.0),
                    h: hdr_h,
                },
                action: FinderAction::SortBy(sc),
            });
        }
        draw_h_line(&mut pm, main_x + 10.0, hdr_y + hdr_h, main_w - 20.0, 0.08);

        let list_y = hdr_y + hdr_h + 4.0;
        let list_h = (status_y - 6.0 - list_y).max(56.0);
        let row_h = 28.0f32;
        let vis_rows = (list_h / row_h).floor() as usize;
        let vis = state.visible_entries();
        visible_count = vis.len();
        let max_scroll = vis.len().saturating_sub(vis_rows);
        let start = state.scroll_row.min(max_scroll);

        if vis.is_empty() {
            text.draw(&mut pm, "Empty folder", main_x + 22.0, list_y + 24.0, 12.4, false, dim, false);
        }

        for (slot, (orig_idx, entry)) in vis.iter().skip(start).take(vis_rows).enumerate() {
            let ry = list_y + slot as f32 * row_h;
            let rr = HitRect {
                x: main_x + 8.0,
                y: ry,
                w: main_w - 22.0,
                h: row_h - 1.0,
            };
            let is_sel = state.selected_idx == Some(*orig_idx);
            let is_hov = hover.is_some_and(|(hx, hy)| rr.contains(hx, hy));
            if is_sel {
                if let Some(p) = rounded_rect_path(rr.x, rr.y, rr.w, rr.h, 7.0) {
                    let mut sp = Paint::default();
                    sp.anti_alias = true;
                    sp.set_color(Color::from_rgba8(10, 132, 255, 232));
                    pm.fill_path(&p, &sp, FillRule::Winding, Transform::identity(), None);
                }
            } else if is_hov {
                if let Some(p) = rounded_rect_path(rr.x, rr.y, rr.w, rr.h, 7.0) {
                    let mut sp = Paint::default();
                    sp.anti_alias = true;
                    sp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.06).unwrap());
                    pm.fill_path(&p, &sp, FillRule::Winding, Transform::identity(), None);
                }
            } else if slot % 2 == 1 {
                if let Some(p) = rounded_rect_path(rr.x, rr.y, rr.w, rr.h, 6.0) {
                    let mut sp = Paint::default();
                    sp.anti_alias = true;
                    sp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.024).unwrap());
                    pm.fill_path(&p, &sp, FillRule::Winding, Transform::identity(), None);
                }
            }

            draw_entry_icon(&mut pm, col_name_x, ry + 6.5, 14.5, entry.kind, is_sel);

            let fg = if is_sel { white } else { [238, 242, 248, 245] };
            let sub_fg = if is_sel { [234, 244, 255, 240] } else { muted };
            let by = ry + 18.0;
            text.draw_truncated(
                &mut pm,
                &entry.name,
                col_name_x + 21.0,
                by,
                (col_size_r - 82.0 - (col_name_x + 21.0)).max(90.0),
                12.2,
                is_sel,
                fg,
                false,
            );

            let sw = text.measure_width(&entry.size_label, 11.6, false);
            text.draw(&mut pm, &entry.size_label, col_size_r - sw, by, 11.6, false, sub_fg, false);

            text.draw_truncated(
                &mut pm,
                &entry.kind_label,
                col_kind_x,
                by,
                (col_mod_r - 106.0 - col_kind_x).max(60.0),
                11.6,
                false,
                sub_fg,
                false,
            );

            let mw = text.measure_width(&entry.modified_label, 11.4, false);
            text.draw(&mut pm, &entry.modified_label, col_mod_r - mw, by, 11.4, false, sub_fg, false);

            hits.push(FinderHit {
                rect: rr,
                action: FinderAction::SelectItem(*orig_idx),
            });
        }

        if vis.len() > vis_rows && vis_rows > 0 {
            let track_x = main_x + main_w - 9.0;
            let thumb_h = ((vis_rows as f32 / vis.len() as f32) * list_h).clamp(24.0, list_h);
            let t = start as f32 / max_scroll.max(1) as f32;
            let thumb_y = list_y + t * (list_h - thumb_h);
            if let Some(th) = rounded_rect_path(track_x, thumb_y, 4.0, thumb_h, 2.0) {
                let mut tp = Paint::default();
                tp.anti_alias = true;
                tp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.28).unwrap());
                pm.fill_path(&th, &tp, FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    draw_h_line(&mut pm, main_x, status_y, main_w, 0.08);
    let left_status = if let Some(msg) = &state.status_notice {
        msg.clone()
    } else if state.current_path.is_empty() {
        "This PC".into()
    } else {
        state.current_path.clone()
    };
    text.draw_truncated(
        &mut pm,
        &left_status,
        main_x + 14.0,
        status_y + 18.0,
        main_w * 0.58,
        11.0,
        false,
        muted,
        false,
    );
    let right_status = if state.current_path.is_empty() {
        format!("{} volumes", drives.len())
    } else {
        let count = visible_count;
        let avail = drives
            .iter()
            .find(|d| state.current_path.to_ascii_uppercase().starts_with(&d.root.to_ascii_uppercase()))
            .map(|d| format!("{:.1} GB available", d.free_gb))
            .unwrap_or_default();
        if avail.is_empty() {
            format!("{count} items")
        } else {
            format!("{count} items, {avail}")
        }
    };
    let rw = text.measure_width(&right_status, 11.0, false);
    text.draw(
        &mut pm,
        &right_status,
        main_x + main_w - 14.0 - rw,
        status_y + 18.0,
        11.0,
        false,
        dim,
        false,
    );

    FinderRenderOutput { pixmap: pm, hits }
}

fn folder_display_title(path: &str, drives: &[DriveInfo]) -> String {
    if path.is_empty() {
        return "This PC".into();
    }
    if let Some(d) = drives.iter().find(|d| d.root.eq_ignore_ascii_case(path)) {
        let letter = d.root.trim_end_matches('\\');
        return if d.label.is_empty() {
            format!("Local Disk ({letter})")
        } else {
            format!("{} ({letter})", d.label)
        };
    }
    PathBuf::from(path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

fn draw_h_line(pm: &mut Pixmap, x: f32, y: f32, w: f32, alpha: f32) {
    if let Some(p) = rounded_rect_path(x, y, w, 1.0, 0.0) {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba(1.0, 1.0, 1.0, alpha).unwrap());
        pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_chevron(pm: &mut Pixmap, cx: f32, cy: f32, desc: bool) {
    let mut pb = PathBuilder::new();
    if desc {
        pb.move_to(cx - 2.8, cy - 1.3);
        pb.line_to(cx, cy + 1.6);
        pb.line_to(cx + 2.8, cy - 1.3);
    } else {
        pb.move_to(cx - 2.8, cy + 1.5);
        pb.line_to(cx, cy - 1.5);
        pb.line_to(cx + 2.8, cy + 1.5);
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

fn draw_mini_folder_icon(pm: &mut Pixmap, x: f32, y: f32, s: f32, col: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(col);
    if let Some(tab) = rounded_rect_path(x, y + s * 0.08, s * 0.45, s * 0.28, s * 0.10) {
        pm.fill_path(&tab, &paint, FillRule::Winding, Transform::identity(), None);
    }
    if let Some(body) = rounded_rect_path(x, y + s * 0.24, s, s * 0.68, s * 0.16) {
        pm.fill_path(&body, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_mini_drive_icon(pm: &mut Pixmap, x: f32, y: f32, s: f32, col: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(col);
    if let Some(body) = rounded_rect_path(x, y + s * 0.18, s, s * 0.62, s * 0.16) {
        pm.fill_path(&body, &paint, FillRule::Winding, Transform::identity(), None);
    }
    if let Some(dot) = PathBuilder::from_circle(x + s * 0.74, y + s * 0.56, s * 0.09) {
        let mut dp = Paint::default();
        dp.anti_alias = true;
        dp.set_color(Color::from_rgba8(24, 28, 36, 220));
        pm.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_entry_icon(pm: &mut Pixmap, x: f32, y: f32, s: f32, kind: EntryKind, selected: bool) {
    let col = if selected {
        Color::from_rgba8(255, 255, 255, 245)
    } else {
        match kind {
            EntryKind::Folder => Color::from_rgba8(68, 174, 255, 245),
            EntryKind::App => Color::from_rgba8(144, 126, 255, 245),
            EntryKind::Archive => Color::from_rgba8(248, 186, 62, 245),
            EntryKind::Text => Color::from_rgba8(120, 214, 168, 240),
            EntryKind::Image => Color::from_rgba8(248, 118, 152, 240),
            EntryKind::File => Color::from_rgba8(168, 178, 196, 225),
        }
    };
    if kind == EntryKind::Folder {
        draw_mini_folder_icon(pm, x, y, s, col);
        return;
    }
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(col);
    if let Some(doc) = rounded_rect_path(x + s * 0.12, y + s * 0.04, s * 0.76, s * 0.92, s * 0.16) {
        pm.fill_path(&doc, &paint, FillRule::Winding, Transform::identity(), None);
    }
}
