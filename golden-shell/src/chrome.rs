use crate::glass::rounded_rect_path;
use crate::sysinfo::RunningWindow;
use crate::text::TextRenderer;
use crate::win::{
    create_chrome_overlay_window, destroy_layered_window, hide_window, move_chrome_window,
    present_chrome_pixmap,
};
use std::collections::{HashMap, HashSet};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode,
    Stroke, Transform,
};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetTitleBarInfo, GetWindow, GetWindowLongPtrW, GetWindowRect, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, PostMessageW, SetForegroundWindow, SetWindowPos,
    GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, HWND_TOP, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE,
    SM_CYCAPTION, SM_CYFIXEDFRAME, SM_CYSIZEFRAME, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, TITLEBARINFO, WM_CLOSE, WM_SYSCOMMAND, WS_CAPTION, WS_CHILD, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME,
};

const CORNER_R: i32 = 11;

struct InspectedWindow {
    rc: RECT,
    cap_h: i32,
    zoomed: bool,
    can_min: bool,
    can_max: bool,
}

pub struct ChromeOverlay {
    pub overlay_hwnd: HWND,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub active: bool,
    pub zoomed: bool,
    pub can_minimize: bool,
    pub can_maximize: bool,
    pub hover_tl: bool,
    pub title: String,
    pub last_rgn: Option<(i32, i32, bool)>,
    pub last_render_w: i32,
    pub last_render_h: i32,
    pub last_render_active: bool,
    pub last_render_zoomed: bool,
    pub last_render_hover: bool,
    pub last_render_title: String,
    pub rendered_once: bool,
}

pub struct ChromeManager {
    pub enabled: bool,
    pub overlays: HashMap<isize, ChromeOverlay>,
    pub overlay_to_target: HashMap<isize, isize>,
    pub dragging_target: Option<(isize, i32, i32)>,
}

impl ChromeManager {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            overlays: HashMap::new(),
            overlay_to_target: HashMap::new(),
            dragging_target: None,
        }
    }

    pub fn sync_all(
        &mut self,
        running: &[RunningWindow],
        screen_w: i32,
        screen_h: i32,
        text: &mut TextRenderer,
    ) {
        if !self.enabled {
            if !self.overlays.is_empty() {
                self.restore_all();
            }
            return;
        }

        let mut seen = HashSet::new();
        for rw in running.iter().take(10) {
            if is_excluded_exe(&rw.exe_name_lower) {
                continue;
            }
            let Some(info) = inspect_target_window(rw.hwnd as HWND, screen_w, screen_h) else {
                continue;
            };
            seen.insert(rw.hwnd);
            self.sync_one_inspected(rw.hwnd, &rw.title, rw.is_foreground, info, text);
        }

        let stale: Vec<isize> = self
            .overlays
            .keys()
            .copied()
            .filter(|h| !seen.contains(h))
            .collect();
        for h in stale {
            self.detach_one(h);
        }
    }

    pub fn sync_single_hwnd(
        &mut self,
        target_raw: isize,
        screen_w: i32,
        screen_h: i32,
        text: &mut TextRenderer,
    ) {
        if !self.enabled {
            return;
        }
        let Some(ov) = self.overlays.get(&target_raw) else {
            return;
        };
        let active = ov.active;
        let hwnd = target_raw as HWND;
        let Some(info) = inspect_target_window(hwnd, screen_w, screen_h) else {
            if let Some(o) = self.overlays.get(&target_raw) {
                hide_window(o.overlay_hwnd);
            }
            return;
        };
        let title = self
            .overlays
            .get(&target_raw)
            .map(|o| o.title.clone())
            .unwrap_or_default();
        self.sync_one_inspected(target_raw, &title, active, info, text);
    }

    fn sync_one_inspected(
        &mut self,
        target_raw: isize,
        title: &str,
        active: bool,
        info: InspectedWindow,
        text: &mut TextRenderer,
    ) {
        let target = target_raw as HWND;
        let rc = info.rc;
        let cap_h = info.cap_h;
        let zoomed = info.zoomed;
        let can_min = info.can_min;
        let can_max = info.can_max;
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;

        if !self.overlays.contains_key(&target_raw) {
            let ov_hwnd = create_chrome_overlay_window(
                "GoldenShellChrome",
                "GoldenChrome",
                rc.left,
                rc.top,
                w,
                cap_h,
            );
            if ov_hwnd.is_null() {
                return;
            }
            self.overlay_to_target.insert(ov_hwnd as isize, target_raw);
            self.overlays.insert(
                target_raw,
                ChromeOverlay {
                    overlay_hwnd: ov_hwnd,
                    x: rc.left,
                    y: rc.top,
                    w,
                    h: cap_h,
                    active,
                    zoomed,
                    can_minimize: can_min,
                    can_maximize: can_max,
                    hover_tl: false,
                    title: title.to_string(),
                    last_rgn: None,
                    last_render_w: 0,
                    last_render_h: 0,
                    last_render_active: false,
                    last_render_zoomed: false,
                    last_render_hover: false,
                    last_render_title: String::new(),
                    rendered_once: false,
                },
            );
        }

        let ov = self.overlays.get_mut(&target_raw).unwrap();
        let rgn_state = (w, h, zoomed);
        if ov.last_rgn != Some(rgn_state) {
            apply_rounded_rgn(target, w, h, zoomed);
            ov.last_rgn = Some(rgn_state);
        }

        let pos_changed = ov.x != rc.left || ov.y != rc.top;
        ov.x = rc.left;
        ov.y = rc.top;
        ov.w = w;
        ov.h = cap_h;
        ov.active = active;
        ov.zoomed = zoomed;
        ov.can_minimize = can_min;
        ov.can_maximize = can_max;
        if ov.title != title {
            ov.title.clear();
            ov.title.push_str(title);
        }

        let visual_changed = !ov.rendered_once
            || ov.last_render_w != w
            || ov.last_render_h != cap_h
            || ov.last_render_active != active
            || ov.last_render_zoomed != zoomed
            || ov.last_render_hover != ov.hover_tl
            || ov.last_render_title != ov.title;
        let insert_after = compute_insert_after(target, ov.overlay_hwnd);

        if visual_changed {
            ov.rendered_once = true;
            ov.last_render_w = w;
            ov.last_render_h = cap_h;
            ov.last_render_active = active;
            ov.last_render_zoomed = zoomed;
            ov.last_render_hover = ov.hover_tl;
            if ov.last_render_title != ov.title {
                ov.last_render_title.clear();
                ov.last_render_title.push_str(&ov.title);
            }
            let pm = render_chrome_bar(
                w,
                cap_h,
                &ov.title,
                active,
                zoomed,
                ov.can_minimize,
                ov.can_maximize,
                ov.hover_tl,
                text,
            );
            let z = insert_after.unwrap_or(HWND_TOP);
            present_chrome_pixmap(ov.overlay_hwnd, z, rc.left, rc.top, &pm);
        } else if pos_changed {
            move_chrome_window(ov.overlay_hwnd, insert_after, rc.left, rc.top);
        } else if let Some(z) = insert_after {
            unsafe {
                SetWindowPos(
                    ov.overlay_hwnd,
                    z,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn set_hover(&mut self, overlay_hwnd: HWND, local_x: Option<f32>, local_y: Option<f32>, text: &mut TextRenderer) {
        let Some(&target_raw) = self.overlay_to_target.get(&(overlay_hwnd as isize)) else {
            return;
        };
        let Some(ov) = self.overlays.get_mut(&target_raw) else {
            return;
        };
        let in_tl = match (local_x, local_y) {
            (Some(x), Some(y)) => x >= 6.0 && x <= 74.0 && y >= 2.0 && y <= (ov.h as f32 - 2.0),
            _ => false,
        };
        if in_tl != ov.hover_tl {
            ov.hover_tl = in_tl;
            ov.last_render_hover = in_tl;
            ov.rendered_once = true;
            let pm = render_chrome_bar(
                ov.w,
                ov.h,
                &ov.title,
                ov.active,
                ov.zoomed,
                ov.can_minimize,
                ov.can_maximize,
                ov.hover_tl,
                text,
            );
            let z = compute_insert_after(target_raw as HWND, ov.overlay_hwnd).unwrap_or(HWND_TOP);
            present_chrome_pixmap(ov.overlay_hwnd, z, ov.x, ov.y, &pm);
        }
    }

    pub fn handle_click(&mut self, overlay_hwnd: HWND, x: f32, y: f32) -> Option<isize> {
        let &target_raw = self.overlay_to_target.get(&(overlay_hwnd as isize))?;
        let ov = self.overlays.get(&target_raw)?;
        let target = target_raw as HWND;
        let cy = ov.h as f32 * 0.5;

        if (y - cy).abs() <= 11.0 {
            if (x - 18.0).abs() <= 8.5 {
                unsafe {
                    PostMessageW(target, WM_CLOSE, 0, 0);
                }
                return None;
            }
            if ov.can_minimize && (x - 38.0).abs() <= 8.5 {
                unsafe {
                    PostMessageW(target, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
                }
                return None;
            }
            if ov.can_maximize && (x - 58.0).abs() <= 8.5 {
                unsafe {
                    let cmd = if IsZoomed(target) != 0 {
                        SC_RESTORE
                    } else {
                        SC_MAXIMIZE
                    };
                    PostMessageW(target, WM_SYSCOMMAND, cmd as usize, 0);
                }
                return None;
            }
        }

        unsafe {
            SetForegroundWindow(target);
        }
        Some(target_raw)
    }

    pub fn handle_double_click(&self, overlay_hwnd: HWND) {
        let Some(&target_raw) = self.overlay_to_target.get(&(overlay_hwnd as isize)) else {
            return;
        };
        let Some(ov) = self.overlays.get(&target_raw) else {
            return;
        };
        if !ov.can_maximize {
            return;
        }
        let target = target_raw as HWND;
        unsafe {
            let cmd = if IsZoomed(target) != 0 {
                SC_RESTORE
            } else {
                SC_MAXIMIZE
            };
            PostMessageW(target, WM_SYSCOMMAND, cmd as usize, 0);
        }
    }

    pub fn drag_move(
        &mut self,
        cursor_x: i32,
        cursor_y: i32,
        work_area: RECT,
        screen_w: i32,
    ) {
        let Some((target_raw, off_x, off_y)) = self.dragging_target else {
            return;
        };
        let Some(ov) = self.overlays.get_mut(&target_raw) else {
            return;
        };
        let target = target_raw as HWND;
        unsafe {
            if IsWindow(target) == 0 || IsZoomed(target) != 0 {
                return;
            }
            let nx = (cursor_x - off_x).clamp(-ov.w + 140, screen_w - 140);
            let ny = (cursor_y - off_y).clamp(work_area.top, (work_area.bottom - 48).max(work_area.top));
            if nx != ov.x || ny != ov.y {
                ov.x = nx;
                ov.y = ny;
                SetWindowPos(
                    target,
                    std::ptr::null_mut(),
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                SetWindowPos(
                    ov.overlay_hwnd,
                    std::ptr::null_mut(),
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn detach_one(&mut self, target_raw: isize) {
        if let Some(ov) = self.overlays.remove(&target_raw) {
            self.overlay_to_target.remove(&(ov.overlay_hwnd as isize));
            destroy_layered_window(ov.overlay_hwnd);
            let target = target_raw as HWND;
            unsafe {
                if IsWindow(target) != 0 {
                    SetWindowRgn(target, std::ptr::null_mut(), 1);
                }
            }
        }
    }

    pub fn restore_all(&mut self) {
        let keys: Vec<isize> = self.overlays.keys().copied().collect();
        for k in keys {
            self.detach_one(k);
        }
        self.dragging_target = None;
    }
}

fn is_excluded_exe(exe_name_lower: &str) -> bool {
    exe_name_lower == "gonavo.exe"
        || exe_name_lower == "gonavo-launcher.exe"
        || exe_name_lower == "winxshell.exe"
        || exe_name_lower == "golden-shell.exe"
}

fn inspect_target_window(
    hwnd: HWND,
    screen_w: i32,
    screen_h: i32,
) -> Option<InspectedWindow> {
    unsafe {
        if hwnd.is_null() || IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (style & WS_CHILD) != 0
            || (style & WS_CAPTION) != WS_CAPTION
            || (ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)) != 0
        {
            return None;
        }
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rc) == 0 {
            return None;
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w < 240 || h < 120 || (w >= screen_w && h >= screen_h) || rc.left <= -20000 {
            return None;
        }

        let mut tbi: TITLEBARINFO = std::mem::zeroed();
        tbi.cbSize = std::mem::size_of::<TITLEBARINFO>() as u32;
        let cap_h = if GetTitleBarInfo(hwnd, &mut tbi) != 0 && tbi.rcTitleBar.bottom > rc.top + 12 {
            (tbi.rcTitleBar.bottom - rc.top).clamp(26, 38)
        } else {
            let frame = if (style & WS_THICKFRAME) != 0 {
                GetSystemMetrics(SM_CYSIZEFRAME)
            } else {
                GetSystemMetrics(SM_CYFIXEDFRAME)
            };
            (GetSystemMetrics(SM_CYCAPTION) + frame + 2).clamp(26, 36)
        };

        let zoomed = IsZoomed(hwnd) != 0;
        let can_min = (style & WS_MINIMIZEBOX) != 0;
        let can_max = (style & WS_MAXIMIZEBOX) != 0;
        Some(InspectedWindow {
            rc,
            cap_h,
            zoomed,
            can_min,
            can_max,
        })
    }
}

fn apply_rounded_rgn(hwnd: HWND, w: i32, h: i32, zoomed: bool) {
    unsafe {
        if zoomed {
            SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
            return;
        }
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, CORNER_R * 2, CORNER_R * 2);
        if !rgn.is_null() {
            if SetWindowRgn(hwnd, rgn, 1) == 0 {
                DeleteObject(rgn);
            }
        }
    }
}

fn compute_insert_after(target: HWND, overlay: HWND) -> Option<HWND> {
    unsafe {
        let prev = GetWindow(target, GW_HWNDPREV);
        if prev == overlay {
            return None;
        }
        if prev.is_null() {
            return Some(HWND_TOP);
        }
        let ex = GetWindowLongPtrW(prev, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOPMOST) != 0 {
            Some(HWND_TOP)
        } else {
            Some(prev)
        }
    }
}

pub fn render_chrome_bar(
    w: i32,
    h: i32,
    title: &str,
    active: bool,
    zoomed: bool,
    can_minimize: bool,
    can_maximize: bool,
    hover_tl: bool,
    text: &mut TextRenderer,
) -> Pixmap {
    let fw = w.max(64) as f32;
    let fh = h.max(24) as f32;
    let mut pm = Pixmap::new(fw as u32, fh as u32).expect("chrome pixmap");
    let r = if zoomed { 0.0 } else { CORNER_R as f32 };

    if let Some(bg) = top_rounded_rect(0.0, 0.0, fw, fh, r) {
        let mut bp = Paint::default();
        bp.anti_alias = true;
        let (c0, c1) = if active {
            (Color::from_rgba8(42, 45, 52, 255), Color::from_rgba8(32, 34, 40, 255))
        } else {
            (Color::from_rgba8(33, 35, 41, 255), Color::from_rgba8(27, 29, 34, 255))
        };
        if let Some(grad) = LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(0.0, fh),
            vec![GradientStop::new(0.0, c0), GradientStop::new(1.0, c1)],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            bp.shader = grad;
        }
        pm.fill_path(&bg, &bp, FillRule::Winding, Transform::identity(), None);
    }

    if let Some(rim) = top_rounded_rect(0.5, 0.5, fw - 1.0, fh - 0.5, (r - 0.5).max(0.0)) {
        let mut rp = Paint::default();
        rp.anti_alias = true;
        rp.set_color(Color::from_rgba(1.0, 1.0, 1.0, if active { 0.16 } else { 0.09 }).unwrap());
        let mut st = Stroke::default();
        st.width = 1.0;
        pm.stroke_path(&rim, &rp, &st, Transform::identity(), None);
    }
    if let Some(line) = rounded_rect_path(0.0, fh - 1.0, fw, 1.0, 0.0) {
        let mut lp = Paint::default();
        lp.set_color(Color::from_rgba(0.0, 0.0, 0.0, 0.45).unwrap());
        pm.fill_path(&line, &lp, FillRule::Winding, Transform::identity(), None);
    }

    let cy = fh * 0.5;
    let muted_dot = Color::from_rgba8(82, 86, 96, 230);
    let dots = [
        (18.0f32, true, Color::from_rgba8(255, 95, 87, 255), 0u8),
        (38.0, can_minimize, Color::from_rgba8(254, 188, 46, 255), 1u8),
        (58.0, can_maximize, Color::from_rgba8(40, 200, 64, 255), 2u8),
    ];
    for (cx, enabled, col, sym) in dots {
        let fill = if !enabled {
            Color::from_rgba8(64, 67, 75, 190)
        } else if active || hover_tl {
            col
        } else {
            muted_dot
        };
        if let Some(c) = PathBuilder::from_circle(cx, cy, 5.8) {
            let mut cp = Paint::default();
            cp.anti_alias = true;
            cp.set_color(fill);
            pm.fill_path(&c, &cp, FillRule::Winding, Transform::identity(), None);
        }
        if hover_tl && enabled {
            let mut gp = Paint::default();
            gp.anti_alias = true;
            gp.set_color(Color::from_rgba8(32, 16, 16, 215));
            let mut gst = Stroke::default();
            gst.width = 1.35;
            gst.line_cap = tiny_skia::LineCap::Round;
            let mut pb = PathBuilder::new();
            match sym {
                0 => {
                    pb.move_to(cx - 2.4, cy - 2.4);
                    pb.line_to(cx + 2.4, cy + 2.4);
                    pb.move_to(cx + 2.4, cy - 2.4);
                    pb.line_to(cx - 2.4, cy + 2.4);
                }
                1 => {
                    pb.move_to(cx - 2.8, cy);
                    pb.line_to(cx + 2.8, cy);
                }
                _ => {
                    pb.move_to(cx - 2.5, cy);
                    pb.line_to(cx + 2.5, cy);
                    pb.move_to(cx, cy - 2.5);
                    pb.line_to(cx, cy + 2.5);
                }
            }
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &gp, &gst, Transform::identity(), None);
            }
        }
    }

    let max_title_w = (fw - 160.0).max(60.0);
    let tw = text.measure_width(title, 12.4, true).min(max_title_w);
    let tx = ((fw - tw) * 0.5).max(80.0);
    let tc = if active {
        [244, 247, 252, 248]
    } else {
        [158, 165, 178, 224]
    };
    text.draw_truncated(&mut pm, title, tx, cy + 4.2, max_title_w, 12.4, true, tc, false);

    pm
}

fn top_rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w * 0.5).min(h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    if r > 0.0 {
        pb.quad_to(x + w, y, x + w, y + r);
    }
    pb.line_to(x + w, y + h);
    pb.line_to(x, y + h);
    pb.line_to(x, y + r);
    if r > 0.0 {
        pb.quad_to(x, y, x + r, y);
    }
    pb.close();
    pb.finish()
}
