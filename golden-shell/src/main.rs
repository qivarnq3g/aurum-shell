#![cfg_attr(not(test), windows_subsystem = "windows")]

mod chrome;
mod config;
mod finder;
mod glass;
mod monitor;
mod sysinfo;
mod text;
mod ui;
mod win;

use chrome::ChromeManager;
use config::{resolve_executable, resolve_files_manager, IconStyle, ShellConfig};
use finder::{render_finder, FinderAction, FinderSort, FinderState, FINDER_PAD};
use glass::{extract_exe_icon_pixmap, WallpaperBackdrop};
use monitor::{render_monitor, MonitorAction, MonitorState, MonitorTab, SortCol, MONITOR_PAD};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;
use sysinfo::{
    clamp_single_window, clamp_windows_to_work_area, current_wallpaper_from_registry,
    find_running_shell_bar, focus_or_toggle_window, foreground_app_label, formatted_clock,
    get_work_area, install_window_bounds_hooks, launch_program, list_drives, list_running_windows,
    memory_info, minimize_all_windows, screen_size, set_classic_taskbar_visible,
    set_desktop_icons_visible, set_work_area, terminate_process_by_pid, trigger_power,
    uninstall_window_bounds_hooks, DriveInfo, MemoryInfo, ProcessSampler, RunningWindow,
};
use text::TextRenderer;
use tiny_skia::{BlendMode, FilterQuality, Pixmap, PixmapPaint, Transform};
use ui::{
    build_dock_items, compute_resting_centers_screen, compute_target_scales,
    compute_target_scales_into, render_dock, render_popover, render_top_bar, BarAction, BarHit,
    DockHit, DockItem, DockItemAction, HitRect, PopoverAction, PopoverHit, PopoverKind, BAR_H,
};
use win::{
    create_app_layered_window, create_layered_window, hide_window, minimize_window,
    move_layered_window, present_app_pixmap, present_pixmap, register_class, swizzle_rgba_to_bgra,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_BACK, VK_DOWN, VK_ESCAPE, VK_F5, VK_LBUTTON, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW, PostMessageW,
    PostQuitMessage, SetTimer, TranslateMessage, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, MSG, OBJID_WINDOW, WM_APP, WM_CHAR, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONUP, WM_TIMER,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_APP_OPEN_MONITOR: u32 = WM_APP + 1;
const WM_APP_OPEN_FINDER: u32 = WM_APP + 2;

const TIMER_ANIM: usize = 1;
const TIMER_STATE: usize = 2;

struct AppState {
    preview_mode: bool,
    screen_w: i32,
    screen_h: i32,
    orig_work_area: RECT,
    cfg: ShellConfig,
    backdrop: WallpaperBackdrop,
    text: TextRenderer,
    bar_hwnd: HWND,
    dock_hwnd: HWND,
    pop_hwnd: HWND,
    finder_hwnd: HWND,
    mon_hwnd: HWND,
    bar_hits: Vec<BarHit>,
    bar_hover_x: Option<f32>,
    bar_hover_idx: Option<usize>,
    dock_items: Vec<DockItem>,
    dock_scales: Vec<f32>,
    dock_target_scales: Vec<f32>,
    dock_vels: Vec<f32>,
    dock_bounces: Vec<f32>,
    dock_resting_centers: Vec<f32>,
    dock_hits: Vec<DockHit>,
    dock_win_x: i32,
    dock_win_y: i32,
    dock_win_w: i32,
    dock_win_h: i32,
    dock_hover_idx: Option<usize>,
    dock_pressed_idx: Option<usize>,
    dock_mouse_screen_x: Option<f32>,
    dock_revealed: bool,
    dock_slide_t: f32,
    anim_fast: bool,
    active_popover: Option<(PopoverKind, i32)>,
    pop_hits: Vec<PopoverHit>,
    pop_win_x: i32,
    pop_win_y: i32,
    pop_win_w: i32,
    pop_win_h: i32,
    pop_hover: Option<(f32, f32)>,
    pop_hover_idx: Option<usize>,
    pop_slider: Option<HitRect>,
    dragging_slider: bool,
    prev_lbutton_down: bool,
    running: Vec<RunningWindow>,
    active_app: String,
    drives: Vec<DriveInfo>,
    mem: MemoryInfo,
    clock: String,
    exe_icons: HashMap<String, Pixmap>,
    sampler: ProcessSampler,
    finder: FinderState,
    finder_hover_sig: Option<(bool, Option<usize>)>,
    monitor: MonitorState,
    monitor_hover_sig: Option<(bool, Option<usize>)>,
    chrome: ChromeManager,
    last_bar_sig: (String, String),
    last_dock_sig: Vec<(isize, bool)>,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

impl AppState {
    fn resolve_wallpaper_path(cfg: &ShellConfig, cli_wall: Option<&str>) -> Option<String> {
        if let Some(p) = cli_wall {
            if !p.is_empty() && Path::new(p).exists() {
                return Some(p.to_string());
            }
        }
        if !cfg.wallpaper_path.is_empty() && Path::new(&cfg.wallpaper_path).exists() {
            return Some(cfg.wallpaper_path.clone());
        }
        if let Some(reg) = current_wallpaper_from_registry() {
            return Some(reg);
        }
        let candidates = [
            r"X:\Windows\Web\Wallpaper\Windows\golden-gate-wallpaper.jpg",
            r"X:\Windows\Web\Wallpaper\Windows\img0.jpg",
            r"assets\golden-gate-wallpaper.jpg",
        ];
        for c in candidates {
            if Path::new(c).exists() {
                return Some(c.to_string());
            }
        }
        if let Ok(exe_dir) = std::env::current_exe().and_then(|p| {
            p.parent()
                .map(|d| d.to_path_buf())
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no parent"))
        }) {
            let local = exe_dir.join("golden-gate-wallpaper.jpg");
            if local.exists() {
                return Some(local.to_string_lossy().into_owned());
            }
        }
        None
    }

    fn dock_bottom_reserve(&self) -> i32 {
        if self.cfg.auto_hide_dock {
            4
        } else {
            80
        }
    }

    fn target_work_area(&self) -> RECT {
        RECT {
            left: 0,
            top: BAR_H,
            right: self.screen_w,
            bottom: (self.screen_h - self.dock_bottom_reserve()).max(BAR_H + 220),
        }
    }

    fn apply_shell_integration(&self) {
        if self.preview_mode {
            return;
        }
        set_classic_taskbar_visible(!self.cfg.hide_classic_taskbar);
        set_desktop_icons_visible(!self.cfg.hide_desktop_icons);
        set_work_area(self.target_work_area());
    }

    fn restore_shell_integration(&self) {
        if self.preview_mode {
            return;
        }
        set_classic_taskbar_visible(true);
        set_desktop_icons_visible(true);
        if self.orig_work_area.right > 0 && self.orig_work_area.bottom > 0 {
            set_work_area(self.orig_work_area);
        }
    }

    fn is_finder_foreground(&self) -> bool {
        self.finder.visible && unsafe { GetForegroundWindow() == self.finder_hwnd }
    }

    fn is_monitor_foreground(&self) -> bool {
        self.monitor.visible && unsafe { GetForegroundWindow() == self.mon_hwnd }
    }

    fn finder_avoid_rect(&self) -> Option<RECT> {
        if !self.finder.visible {
            return None;
        }
        let (l, t, r, b) = self.finder.window_rect();
        Some(RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        })
    }

    fn set_anim_rate(&mut self, fast: bool) {
        if fast != self.anim_fast {
            self.anim_fast = fast;
            unsafe {
                SetTimer(self.bar_hwnd, TIMER_ANIM, if fast { 16 } else { 64 }, None);
            }
        }
    }

    fn redraw_if_dirty(&mut self) {
        if self.last_bar_sig.0 != self.active_app || self.last_bar_sig.1 != self.clock {
            self.last_bar_sig.0.clear();
            self.last_bar_sig.0.push_str(&self.active_app);
            self.last_bar_sig.1.clear();
            self.last_bar_sig.1.push_str(&self.clock);
            self.redraw_bar();
        }
        let dock_changed = self.running.len() != self.last_dock_sig.len()
            || self
                .running
                .iter()
                .zip(self.last_dock_sig.iter())
                .any(|(w, &(h, fg))| w.hwnd != h || w.is_foreground != fg);
        if dock_changed {
            self.last_dock_sig.clear();
            self.last_dock_sig
                .extend(self.running.iter().map(|w| (w.hwnd, w.is_foreground)));
            self.redraw_dock();
        }
    }

    fn refresh_system_state(&mut self, periodic_tick: bool) {
        let target_wa = self.target_work_area();
        if !self.preview_mode {
            let wa = get_work_area();
            if wa.top < BAR_H || wa.bottom > target_wa.bottom + 4 {
                self.apply_shell_integration();
            } else if periodic_tick && self.cfg.hide_desktop_icons {
                set_desktop_icons_visible(false);
            }
        }
        self.running = list_running_windows();
        if !self.preview_mode {
            clamp_windows_to_work_area(&self.running, target_wa, self.screen_w, self.screen_h);
        }
        let fin_fg = self.is_finder_foreground();
        let mon_fg = self.is_monitor_foreground();
        self.active_app = foreground_app_label(&self.running, fin_fg, mon_fg);
        self.clock = formatted_clock();
        if periodic_tick {
            self.mem = memory_info();
            if self.active_popover.map(|p| p.0) == Some(PopoverKind::Drives)
                || self.finder.visible
                || (self.monitor.visible && self.monitor.tab == MonitorTab::Drives)
            {
                self.drives = list_drives();
            }
            if self.monitor.visible {
                let snap = self.sampler.sample();
                self.monitor.push_sample(snap, &self.mem);
                self.redraw_monitor(false);
            }
        }
        for rw in &self.running {
            if !rw.exe_path.is_empty() && !self.exe_icons.contains_key(&rw.exe_path) {
                if let Some(pm) = extract_exe_icon_pixmap(&rw.exe_path) {
                    self.exe_icons.insert(rw.exe_path.clone(), pm);
                }
            }
        }
        let new_items = build_dock_items(
            &self.cfg,
            &self.running,
            fin_fg,
            self.monitor.visible,
            mon_fg,
        );
        if new_items.len() != self.dock_scales.len() {
            self.dock_scales = vec![1.0; new_items.len()];
            self.dock_vels = vec![0.0; new_items.len()];
            self.dock_bounces = vec![0.0; new_items.len()];
        }
        self.dock_resting_centers = compute_resting_centers_screen(self.screen_w, &new_items);
        self.dock_items = new_items;
        if !self.preview_mode {
            self.chrome
                .sync_all(&self.running, self.screen_w, self.screen_h, &mut self.text);
        }
    }

    fn redraw_bar(&mut self) {
        let out = render_top_bar(
            self.screen_w,
            &self.backdrop,
            &mut self.text,
            &self.cfg,
            &self.active_app,
            &self.clock,
            self.active_popover.map(|p| p.0),
            self.bar_hover_x,
        );
        self.bar_hits = out.hits;
        present_pixmap(self.bar_hwnd, 0, 0, &out.pixmap);
    }

    fn redraw_dock(&mut self) {
        if self.cfg.auto_hide_dock && self.dock_slide_t >= 0.995 {
            hide_window(self.dock_hwnd);
            return;
        }
        let slide_px = self.dock_slide_t * 92.0;
        let out = render_dock(
            self.screen_w,
            self.screen_h,
            &self.backdrop,
            &mut self.text,
            &self.cfg,
            &self.dock_items,
            &self.dock_scales,
            &self.dock_bounces,
            slide_px,
            self.dock_hover_idx,
            self.dock_mouse_screen_x,
            &self.exe_icons,
        );
        self.dock_win_x = out.win_x;
        self.dock_win_y = out.win_y;
        self.dock_win_w = out.pixmap.width() as i32;
        self.dock_win_h = out.pixmap.height() as i32;
        self.dock_hits = out.hits;
        present_pixmap(self.dock_hwnd, out.win_x, out.win_y, &out.pixmap);
    }

    fn redraw_popover(&mut self) {
        let Some((kind, anchor_x)) = self.active_popover else {
            hide_window(self.pop_hwnd);
            self.pop_hits.clear();
            self.pop_slider = None;
            self.pop_win_w = 0;
            self.pop_win_h = 0;
            return;
        };
        let out = render_popover(
            kind,
            anchor_x,
            self.screen_w,
            self.screen_h,
            &self.backdrop,
            &mut self.text,
            &self.cfg,
            &self.mem,
            &self.drives,
            &self.running,
            self.pop_hover,
            self.dragging_slider,
            self.preview_mode,
        );
        self.pop_win_x = out.win_x;
        self.pop_win_y = out.win_y;
        self.pop_win_w = out.pixmap.width() as i32;
        self.pop_win_h = out.pixmap.height() as i32;
        self.pop_hits = out.hits;
        self.pop_slider = out.slider_rect;
        present_pixmap(self.pop_hwnd, out.win_x, out.win_y, &out.pixmap);
    }

    fn redraw_finder(&mut self, activate: bool) {
        if !self.finder.visible {
            hide_window(self.finder_hwnd);
            return;
        }
        let out = render_finder(&self.finder, &self.drives, &mut self.text);
        self.finder.hits = out.hits;
        present_app_pixmap(
            self.finder_hwnd,
            self.finder.x,
            self.finder.y,
            &out.pixmap,
            activate,
        );
    }

    fn open_finder(&mut self, path: Option<String>) {
        self.close_popover();
        self.drives = list_drives();
        self.finder.refresh_quick_locations();
        self.finder_hover_sig = None;
        self.finder.visible = true;
        if let Some(p) = path {
            self.finder.navigate_to(p, true);
        } else if self.finder.entries.is_empty() && !self.finder.current_path.is_empty() {
            self.finder.reload();
        }
        let wa = self.target_work_area();
        let max_y = (wa.bottom - self.finder.body_h - FINDER_PAD).max(wa.top - FINDER_PAD);
        self.finder.y = self.finder.y.clamp(wa.top - FINDER_PAD, max_y);
        self.redraw_finder(true);
        self.refresh_system_state(false);
        self.redraw_bar();
        self.redraw_dock();
    }

    fn close_finder(&mut self) {
        self.finder.visible = false;
        self.finder.search_focused = false;
        self.finder.dragging = false;
        self.finder_hover_sig = None;
        hide_window(self.finder_hwnd);
        self.refresh_system_state(false);
        self.redraw_bar();
        self.redraw_dock();
    }

    fn redraw_monitor(&mut self, activate: bool) {
        if !self.monitor.visible {
            hide_window(self.mon_hwnd);
            return;
        }
        let out = render_monitor(&self.monitor, &self.mem, &self.drives, &mut self.text);
        self.monitor.hits = out.hits;
        present_app_pixmap(
            self.mon_hwnd,
            self.monitor.x,
            self.monitor.y,
            &out.pixmap,
            activate,
        );
    }

    fn open_activity_monitor(&mut self) {
        self.close_popover();
        self.monitor.visible = true;
        self.monitor.status_notice = None;
        self.monitor_hover_sig = None;
        if self.finder.visible {
            let wa = self.target_work_area();
            let offset_x = (self.finder.x + 42).min((self.screen_w - self.monitor.body_w - MONITOR_PAD * 2).max(0));
            let offset_y = (self.finder.y + 34).min((wa.bottom - self.monitor.body_h - MONITOR_PAD).max(wa.top - MONITOR_PAD));
            self.monitor.x = offset_x;
            self.monitor.y = offset_y;
        }
        self.drives = list_drives();
        let snap = self.sampler.sample();
        self.monitor.push_sample(snap, &self.mem);
        self.redraw_monitor(true);
        self.refresh_system_state(false);
        self.redraw_bar();
        self.redraw_dock();
    }

    fn close_activity_monitor(&mut self) {
        self.monitor.visible = false;
        self.monitor.search_focused = false;
        self.monitor.dragging = false;
        self.monitor_hover_sig = None;
        hide_window(self.mon_hwnd);
        self.refresh_system_state(false);
        self.redraw_bar();
        self.redraw_dock();
    }

    fn close_popover(&mut self) {
        if self.active_popover.is_some() {
            self.active_popover = None;
            self.pop_hover = None;
            self.pop_hover_idx = None;
            self.dragging_slider = false;
            self.redraw_popover();
            self.redraw_bar();
        }
    }

    fn toggle_popover(&mut self, kind: PopoverKind, anchor_x: i32) {
        if self.active_popover.map(|p| p.0) == Some(kind) {
            self.close_popover();
            return;
        }
        if kind == PopoverKind::Drives {
            self.drives = list_drives();
        }
        if kind == PopoverKind::Window {
            self.running = list_running_windows();
        }
        self.active_popover = Some((kind, anchor_x));
        self.pop_hover = None;
        self.pop_hover_idx = None;
        self.set_anim_rate(true);
        self.redraw_bar();
        self.redraw_popover();
    }

    fn step_dock_animation(&mut self) {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
        }

        let lbtn_down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };
        if lbtn_down && !self.prev_lbutton_down && self.active_popover.is_some() && !self.dragging_slider {
            let in_bar = pt.y >= 0 && pt.y < BAR_H;
            let in_pop = pt.x >= self.pop_win_x
                && pt.x < self.pop_win_x + self.pop_win_w
                && pt.y >= self.pop_win_y
                && pt.y < self.pop_win_y + self.pop_win_h;
            let in_dock = pt.x >= self.dock_win_x
                && pt.x < self.dock_win_x + self.dock_win_w
                && pt.y >= self.dock_win_y
                && pt.y < self.dock_win_y + self.dock_win_h;
            if !in_bar && !in_pop && !in_dock {
                self.close_popover();
            }
        }
        self.prev_lbutton_down = lbtn_down;

        let mut changed = false;

        if self.cfg.auto_hide_dock {
            let near_bottom = pt.y >= self.screen_h - 6;
            let inside_dock = pt.y >= self.screen_h - 94
                && pt.x >= self.dock_win_x
                && pt.x <= self.dock_win_x + self.dock_win_w;
            let should_show = near_bottom || (self.dock_revealed && inside_dock);
            self.dock_revealed = should_show;
            let tgt_slide = if should_show { 0.0f32 } else { 1.0f32 };
            let diff = tgt_slide - self.dock_slide_t;
            if diff.abs() > 0.004 {
                self.dock_slide_t += diff * 0.24;
                changed = true;
            } else if (self.dock_slide_t - tgt_slide).abs() > 0.0 {
                self.dock_slide_t = tgt_slide;
                changed = true;
            }
        } else if self.dock_slide_t > 0.0 {
            self.dock_slide_t = 0.0;
            changed = true;
        }

        let in_dock_band = self.dock_slide_t < 0.35
            && pt.x >= self.dock_win_x
            && pt.x <= self.dock_win_x + self.dock_win_w
            && pt.y >= self.dock_win_y + 38
            && pt.y <= self.screen_h;
        let new_mouse_x = if in_dock_band { Some(pt.x as f32) } else { None };
        if new_mouse_x != self.dock_mouse_screen_x {
            self.dock_mouse_screen_x = new_mouse_x;
            if new_mouse_x.is_none() && self.dock_hover_idx.is_some() {
                self.dock_hover_idx = None;
                changed = true;
            }
        }

        compute_target_scales_into(
            self.dock_items.len(),
            &self.dock_resting_centers,
            self.dock_mouse_screen_x,
            self.dock_pressed_idx,
            &mut self.dock_target_scales,
        );
        let dt = 1.0f32 / 60.0;
        let stiffness = 340.0f32;
        let damping = 28.0f32;
        for i in 0..self.dock_scales.len() {
            let tgt = self.dock_target_scales.get(i).copied().unwrap_or(1.0);
            let disp = tgt - self.dock_scales[i];
            let acc = disp * stiffness - self.dock_vels[i] * damping;
            self.dock_vels[i] += acc * dt;
            self.dock_scales[i] += self.dock_vels[i] * dt;
            if disp.abs() > 0.0015 || self.dock_vels[i].abs() > 0.005 {
                changed = true;
            } else if (self.dock_scales[i] - tgt).abs() > 0.0 {
                self.dock_scales[i] = tgt;
                self.dock_vels[i] = 0.0;
                changed = true;
            }
        }

        for b in &mut self.dock_bounces {
            if *b > 0.0 {
                *b += dt * 0.88;
                if *b >= 1.0 {
                    *b = 0.0;
                }
                changed = true;
            }
        }

        if changed {
            self.redraw_dock();
        }

        let want_fast = changed
            || self.dock_mouse_screen_x.is_some()
            || self.active_popover.is_some()
            || (self.cfg.auto_hide_dock && pt.y >= self.screen_h - 108);
        self.set_anim_rate(want_fast);
    }

    fn update_slider_from_x(&mut self, local_x: f32) {
        let Some(track) = self.pop_slider else {
            return;
        };
        let t = ((local_x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0);
        if (t - self.cfg.glass_intensity).abs() > 0.005 {
            self.cfg.glass_intensity = t;
            self.redraw_bar();
            self.redraw_dock();
            self.redraw_popover();
        }
    }

    fn trigger_dock_bounce(&mut self, idx: usize) {
        if let Some(slot) = self.dock_bounces.get_mut(idx) {
            *slot = 0.002;
        }
        self.set_anim_rate(true);
    }

    fn handle_dock_click(&mut self, x: f32, y: f32) {
        let hit = self
            .dock_hits
            .iter()
            .enumerate()
            .find(|(_, h)| h.rect.contains(x, y))
            .map(|(i, h)| (i, h.action.clone(), h.center_x_screen));
        let Some((item_idx, action, cx)) = hit else {
            return;
        };
        match action {
            DockItemAction::PinIndex(idx) => {
                self.close_popover();
                if let Some(pin) = self.cfg.pins.get(idx).cloned() {
                    if pin.exe == "builtin:finder" {
                        if self.finder.visible && self.is_finder_foreground() {
                            minimize_window(self.finder_hwnd);
                        } else {
                            self.trigger_dock_bounce(item_idx);
                            self.open_finder(None);
                        }
                        return;
                    }
                    if pin.exe == "builtin:activity-monitor" {
                        if self.monitor.visible && self.is_monitor_foreground() {
                            minimize_window(self.mon_hwnd);
                        } else {
                            self.trigger_dock_bounce(item_idx);
                            self.open_activity_monitor();
                        }
                        return;
                    }
                    if let Some(rw) = self
                        .running
                        .iter()
                        .find(|w| pin.match_names.iter().any(|m| m == &w.exe_name_lower))
                    {
                        focus_or_toggle_window(rw.hwnd);
                    } else {
                        self.trigger_dock_bounce(item_idx);
                        let resolved = resolve_executable(&pin.exe);
                        launch_program(&resolved, &pin.args);
                    }
                }
            }
            DockItemAction::WindowHwnd(hwnd) => {
                self.close_popover();
                focus_or_toggle_window(hwnd);
            }
            DockItemAction::PowerMenu => {
                self.toggle_popover(PopoverKind::Power, cx);
            }
        }
    }

    fn handle_popover_action(&mut self, action: PopoverAction, local_x: f32) {
        match action {
            PopoverAction::Launch { exe, args } => {
                self.close_popover();
                if exe == "builtin:finder" {
                    self.open_finder(None);
                    return;
                }
                if exe == "builtin:activity-monitor" {
                    self.open_activity_monitor();
                    return;
                }
                let resolved = resolve_executable(&exe);
                launch_program(&resolved, &args);
            }
            PopoverAction::OpenFinder(path) => {
                self.open_finder(path);
            }
            PopoverAction::OpenActivityMonitor => {
                self.open_activity_monitor();
            }
            PopoverAction::OpenDrive(root) => {
                self.open_finder(Some(root));
            }
            PopoverAction::FocusWindow(hwnd) => {
                self.close_popover();
                focus_or_toggle_window(hwnd);
            }
            PopoverAction::ShowDesktop => {
                self.close_popover();
                if self.finder.visible {
                    minimize_window(self.finder_hwnd);
                }
                if self.monitor.visible {
                    minimize_window(self.mon_hwnd);
                }
                minimize_all_windows(&self.running);
            }
            PopoverAction::SwitchPopover(kind) => {
                let ax = self.screen_w - 160;
                self.toggle_popover(kind, ax);
            }
            PopoverAction::ToggleDarkGlass => {
                self.cfg.dark_glass = !self.cfg.dark_glass;
                self.cfg.save();
                self.redraw_bar();
                self.redraw_dock();
                self.redraw_popover();
            }
            PopoverAction::CycleIconStyle => {
                self.cfg.icon_style = self.cfg.icon_style.next();
                self.cfg.save();
                self.redraw_dock();
                self.redraw_popover();
            }
            PopoverAction::ToggleAutoHide => {
                self.cfg.auto_hide_dock = !self.cfg.auto_hide_dock;
                self.dock_revealed = !self.cfg.auto_hide_dock;
                self.cfg.save();
                self.apply_shell_integration();
                self.redraw_dock();
                self.redraw_popover();
            }
            PopoverAction::ToggleDesktopIcons => {
                self.cfg.hide_desktop_icons = !self.cfg.hide_desktop_icons;
                self.cfg.save();
                set_desktop_icons_visible(!self.cfg.hide_desktop_icons);
                self.redraw_popover();
            }
            PopoverAction::ToggleMacChrome => {
                self.cfg.mac_window_chrome = !self.cfg.mac_window_chrome;
                self.chrome.enabled = self.cfg.mac_window_chrome;
                self.cfg.save();
                if self.chrome.enabled {
                    self.chrome
                        .sync_all(&self.running, self.screen_w, self.screen_h, &mut self.text);
                } else {
                    self.chrome.restore_all();
                }
                self.redraw_popover();
            }
            PopoverAction::ToggleClassicTaskbar => {
                self.cfg.hide_classic_taskbar = !self.cfg.hide_classic_taskbar;
                self.cfg.save();
                self.apply_shell_integration();
                self.redraw_popover();
            }
            PopoverAction::SetGlassSlider => {
                self.dragging_slider = true;
                self.update_slider_from_x(local_x);
            }
            PopoverAction::Reboot => {
                self.close_popover();
                if !self.preview_mode {
                    trigger_power(true);
                }
            }
            PopoverAction::Shutdown => {
                self.close_popover();
                if !self.preview_mode {
                    trigger_power(false);
                }
            }
            PopoverAction::QuitPreview => {
                unsafe {
                    PostQuitMessage(0);
                }
            }
        }
    }

    fn activate_finder_entry(&mut self, idx: usize) {
        let Some(entry) = self.finder.entries.get(idx).cloned() else {
            return;
        };
        if entry.is_dir {
            self.finder.navigate_to(entry.path, true);
            self.redraw_finder(false);
        } else {
            launch_program(&entry.path, "");
        }
    }

    fn handle_finder_click(&mut self, x: f32, y: f32) {
        let hit = self
            .finder
            .hits
            .iter()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.action.clone());
        let Some(action) = hit else {
            self.finder.search_focused = false;
            self.redraw_finder(false);
            return;
        };
        if !matches!(action, FinderAction::FocusSearch) {
            self.finder.search_focused = false;
        }
        if !matches!(action, FinderAction::DeleteSelected) {
            self.finder.delete_armed_path = None;
        }
        match action {
            FinderAction::Close => self.close_finder(),
            FinderAction::Minimize => minimize_window(self.finder_hwnd),
            FinderAction::ToggleExpand => {
                let br = self.dock_bottom_reserve();
                self.finder.toggle_expand(self.screen_w, self.screen_h, br);
                self.redraw_finder(false);
            }
            FinderAction::GoBack => {
                self.finder.go_back();
                self.redraw_finder(false);
            }
            FinderAction::GoForward => {
                self.finder.go_forward();
                self.redraw_finder(false);
            }
            FinderAction::GoUp => {
                self.finder.go_up();
                self.redraw_finder(false);
            }
            FinderAction::Navigate(dest) => {
                self.drives = list_drives();
                self.finder.navigate_to(dest, true);
                self.redraw_finder(false);
            }
            FinderAction::SelectDrive(root) => {
                self.finder.navigate_to(root, true);
                self.redraw_finder(false);
            }
            FinderAction::SelectItem(idx) => {
                let now = Instant::now();
                let is_dbl = self
                    .finder
                    .last_click
                    .is_some_and(|(prev, t)| prev == idx && now.duration_since(t).as_millis() <= 460);
                self.finder.selected_idx = Some(idx);
                self.finder.last_click = Some((idx, now));
                if is_dbl {
                    self.activate_finder_entry(idx);
                } else {
                    self.redraw_finder(false);
                }
            }
            FinderAction::NewFolder => {
                self.finder.create_new_folder();
                self.redraw_finder(false);
            }
            FinderAction::DeleteSelected => {
                self.finder.delete_selected();
                self.redraw_finder(false);
            }
            FinderAction::OpenTerminalHere => {
                let dir = if self.finder.current_path.is_empty() {
                    r"X:\".to_string()
                } else {
                    self.finder.current_path.clone()
                };
                launch_program("cmd.exe", &format!("/k cd /d \"{dir}\""));
            }
            FinderAction::OpenExplorerPP => {
                let fm = resolve_files_manager(&self.cfg);
                let arg = if self.finder.current_path.is_empty() {
                    String::new()
                } else {
                    format!("\"{}\"", self.finder.current_path)
                };
                launch_program(&fm, &arg);
            }
            FinderAction::FocusSearch => {
                self.finder.search_focused = true;
                self.redraw_finder(true);
            }
            FinderAction::SortBy(col) => {
                if self.finder.sort_col == col {
                    self.finder.sort_desc = !self.finder.sort_desc;
                } else {
                    self.finder.sort_col = col;
                    self.finder.sort_desc = matches!(col, FinderSort::Size | FinderSort::Modified);
                }
                self.finder.sort_entries();
                self.finder.scroll_row = 0;
                self.redraw_finder(false);
            }
            FinderAction::DragTitleBar => {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut pt);
                    SetCapture(self.finder_hwnd);
                }
                self.finder.dragging = true;
                self.finder.drag_offset_x = pt.x - self.finder.x;
                self.finder.drag_offset_y = pt.y - self.finder.y;
            }
        }
    }

    fn handle_monitor_click(&mut self, x: f32, y: f32) {
        let hit = self
            .monitor
            .hits
            .iter()
            .find(|h| h.rect.contains(x, y))
            .map(|h| h.action.clone());
        let Some(action) = hit else {
            self.monitor.search_focused = false;
            self.redraw_monitor(false);
            return;
        };
        if !matches!(action, MonitorAction::FocusSearch) {
            self.monitor.search_focused = false;
        }
        match action {
            MonitorAction::Close => self.close_activity_monitor(),
            MonitorAction::Minimize => minimize_window(self.mon_hwnd),
            MonitorAction::ToggleExpand => {
                self.monitor.toggle_expand(self.screen_w, self.screen_h);
                self.redraw_monitor(false);
            }
            MonitorAction::SelectTab(t) => {
                self.monitor.tab = t;
                self.monitor.scroll_row = 0;
                self.monitor.status_notice = None;
                match t {
                    MonitorTab::Cpu => {
                        self.monitor.sort_col = SortCol::Cpu;
                        self.monitor.sort_desc = true;
                    }
                    MonitorTab::Memory => {
                        self.monitor.sort_col = SortCol::Memory;
                        self.monitor.sort_desc = true;
                    }
                    MonitorTab::Drives => {
                        self.drives = list_drives();
                    }
                }
                self.redraw_monitor(false);
            }
            MonitorAction::SortBy(col) => {
                if self.monitor.sort_col == col {
                    self.monitor.sort_desc = !self.monitor.sort_desc;
                } else {
                    self.monitor.sort_col = col;
                    self.monitor.sort_desc = !matches!(col, SortCol::Name);
                }
                self.monitor.scroll_row = 0;
                self.redraw_monitor(false);
            }
            MonitorAction::SelectProcess(pid) => {
                self.monitor.selected_pid = Some(pid);
                self.monitor.status_notice = None;
                self.redraw_monitor(false);
            }
            MonitorAction::EndSelected => {
                if let Some(pid) = self.monitor.selected_pid {
                    let ok = if self.preview_mode {
                        false
                    } else {
                        terminate_process_by_pid(pid)
                    };
                    self.monitor.status_notice = Some(if ok {
                        format!("Ended PID {pid}")
                    } else {
                        format!("Protected PID {pid}")
                    });
                    if ok {
                        self.monitor.selected_pid = None;
                        let snap = self.sampler.sample();
                        self.monitor.push_sample(snap, &self.mem);
                    }
                    self.redraw_monitor(false);
                }
            }
            MonitorAction::OpenSystemInformer => {
                let si = resolve_executable(r"X:\Program Files\SystemInformer\SystemInformer.exe");
                if Path::new(&si).exists() {
                    launch_program(&si, "");
                } else {
                    launch_program("taskmgr.exe", "");
                }
            }
            MonitorAction::FocusSearch => {
                self.monitor.search_focused = true;
                self.redraw_monitor(true);
            }
            MonitorAction::OpenDrive(root) => {
                self.open_finder(Some(root));
            }
            MonitorAction::DragTitleBar => {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe {
                    GetCursorPos(&mut pt);
                    SetCapture(self.mon_hwnd);
                }
                self.monitor.dragging = true;
                self.monitor.drag_offset_x = pt.x - self.monitor.x;
                self.monitor.drag_offset_y = pt.y - self.monitor.y;
            }
        }
    }
}

fn lparam_xy(lp: LPARAM) -> (f32, f32) {
    let x = (lp as i32 & 0xFFFF) as i16 as f32;
    let y = ((lp as i32 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

fn track_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe {
        TrackMouseEvent(&mut tme);
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != OBJID_WINDOW || id_child != 0 || hwnd.is_null() {
        return;
    }
    APP.with(|cell| {
        if let Ok(mut borrow) = cell.try_borrow_mut() {
            if let Some(app) = borrow.as_mut() {
                if app.preview_mode {
                    return;
                }
                if event == EVENT_OBJECT_LOCATIONCHANGE {
                    let raw = hwnd as isize;
                    if app.chrome.overlays.contains_key(&raw) {
                        app.chrome
                            .sync_single_hwnd(raw, app.screen_w, app.screen_h, &mut app.text);
                    }
                    return;
                }
                if event == EVENT_OBJECT_DESTROY {
                    let raw = hwnd as isize;
                    if !app.running.iter().any(|w| w.hwnd == raw)
                        && !app.chrome.overlays.contains_key(&raw)
                    {
                        return;
                    }
                    app.refresh_system_state(false);
                    app.redraw_if_dirty();
                    return;
                }
                if event == EVENT_SYSTEM_FOREGROUND {
                    app.refresh_system_state(false);
                    app.redraw_if_dirty();
                    return;
                }
                let avoid = if event == EVENT_OBJECT_SHOW {
                    app.finder_avoid_rect()
                } else {
                    None
                };
                clamp_single_window(
                    hwnd,
                    app.target_work_area(),
                    app.screen_w,
                    app.screen_h,
                    avoid,
                );
                if event == EVENT_OBJECT_SHOW {
                    app.refresh_system_state(false);
                    app.redraw_if_dirty();
                }
            }
        }
    });
}

unsafe extern "system" fn chrome_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.chrome.dragging_target.is_some() {
                        let mut pt = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut pt);
                        let wa = app.target_work_area();
                        app.chrome.drag_move(pt.x, pt.y, wa, app.screen_w);
                    } else {
                        app.chrome.set_hover(hwnd, Some(x), Some(y), &mut app.text);
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.chrome.dragging_target.is_none() {
                        app.chrome.set_hover(hwnd, None, None, &mut app.text);
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if let Some(target_raw) = app.chrome.handle_click(hwnd, x, y) {
                        if let Some(ov) = app.chrome.overlays.get(&target_raw) {
                            let mut pt = POINT { x: 0, y: 0 };
                            GetCursorPos(&mut pt);
                            app.chrome.dragging_target = Some((target_raw, pt.x - ov.x, pt.y - ov.y));
                            SetCapture(hwnd);
                        }
                    }
                }
            });
            0
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.chrome.dragging_target.take().is_some() {
                        ReleaseCapture();
                    }
                }
            });
            0
        }
        WM_LBUTTONDBLCLK => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.chrome.handle_double_click(hwnd);
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn bar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_OPEN_MONITOR => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.open_activity_monitor();
                }
            });
            0
        }
        WM_APP_OPEN_FINDER => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.open_finder(None);
                }
            });
            0
        }
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let new_idx = app.bar_hits.iter().position(|h| h.rect.contains(x, y));
                    if new_idx != app.bar_hover_idx {
                        app.bar_hover_idx = new_idx;
                        app.bar_hover_x = new_idx.map(|_| x);
                        app.redraw_bar();
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.bar_hover_idx.is_some() || app.bar_hover_x.is_some() {
                        app.bar_hover_idx = None;
                        app.bar_hover_x = None;
                        app.redraw_bar();
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let hit = app
                        .bar_hits
                        .iter()
                        .find(|h| h.rect.contains(x, y))
                        .map(|h| (h.action, h.rect.x.round() as i32));
                    if let Some((action, ax)) = hit {
                        match action {
                            BarAction::TogglePopover(kind) => app.toggle_popover(kind, ax),
                            BarAction::LaunchGonavo => {
                                app.close_popover();
                                let exe = resolve_executable(r"X:\Program Files\Gonavo\Gonavo.exe");
                                launch_program(&exe, "");
                            }
                            BarAction::LaunchNetwork => {
                                app.close_popover();
                                let exe = resolve_executable(r"X:\Program Files\PENetwork\PENetwork.exe");
                                launch_program(&exe, "");
                            }
                        }
                    } else {
                        app.close_popover();
                    }
                }
            });
            0
        }
        WM_TIMER => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if wparam == TIMER_ANIM {
                        app.step_dock_animation();
                    } else if wparam == TIMER_STATE {
                        if !app.preview_mode && app.cfg.hide_classic_taskbar {
                            set_classic_taskbar_visible(false);
                        }
                        app.refresh_system_state(true);
                        app.redraw_if_dirty();
                        if matches!(
                            app.active_popover.map(|p| p.0),
                            Some(PopoverKind::Drives | PopoverKind::Window | PopoverKind::ControlCenter)
                        ) {
                            app.redraw_popover();
                        }
                    }
                }
            });
            0
        }
        WM_DISPLAYCHANGE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let (sw, sh) = screen_size();
                    if sw > 0 && sh > 0 && (sw != app.screen_w || sh != app.screen_h) {
                        app.screen_w = sw;
                        app.screen_h = sh;
                        let wp = AppState::resolve_wallpaper_path(&app.cfg, None);
                        app.backdrop = WallpaperBackdrop::load(wp.as_deref(), sw as u32, sh as u32);
                        app.dock_resting_centers = compute_resting_centers_screen(sw, &app.dock_items);
                        app.apply_shell_integration();
                        app.redraw_bar();
                        app.redraw_dock();
                        app.redraw_popover();
                    }
                }
            });
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE as usize {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        if app.active_popover.is_some() {
                            app.close_popover();
                        } else if app.preview_mode {
                            PostQuitMessage(0);
                        }
                    }
                });
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn dock_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.set_anim_rate(true);
                    let new_hover = app.dock_hits.iter().position(|h| h.rect.contains(x, y));
                    if new_hover != app.dock_hover_idx {
                        app.dock_hover_idx = new_hover;
                        app.redraw_dock();
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.dock_hover_idx.is_some() || app.dock_pressed_idx.is_some() {
                        app.dock_hover_idx = None;
                        app.dock_pressed_idx = None;
                        app.redraw_dock();
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.set_anim_rate(true);
                    app.dock_pressed_idx = app.dock_hits.iter().position(|h| h.rect.contains(x, y));
                    app.redraw_dock();
                }
            });
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.dock_pressed_idx = None;
                    app.handle_dock_click(x, y);
                    app.redraw_dock();
                }
            });
            0
        }
        WM_RBUTTONUP => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let cx = app.screen_w / 2;
                    app.toggle_popover(PopoverKind::ControlCenter, cx);
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn pop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.dragging_slider {
                        app.update_slider_from_x(x);
                    } else {
                        let new_idx = app.pop_hits.iter().position(|h| h.rect.contains(x, y));
                        let is_cc = app.active_popover.map(|p| p.0) == Some(PopoverKind::ControlCenter);
                        let moved_enough = app.pop_hover.map_or(true, |(px, py)| {
                            let dx = x - px;
                            let dy = y - py;
                            dx * dx + dy * dy >= 16.0
                        });
                        if new_idx != app.pop_hover_idx || (is_cc && moved_enough) {
                            app.pop_hover_idx = new_idx;
                            app.pop_hover = Some((x, y));
                            app.redraw_popover();
                        }
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.pop_hover.is_some() || app.pop_hover_idx.is_some() {
                        app.pop_hover = None;
                        app.pop_hover_idx = None;
                        if !app.dragging_slider {
                            app.redraw_popover();
                        }
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let hit = app
                        .pop_hits
                        .iter()
                        .find(|h| h.rect.contains(x, y))
                        .map(|h| h.action.clone());
                    if let Some(action) = hit {
                        app.handle_popover_action(action, x);
                    } else {
                        app.close_popover();
                    }
                }
            });
            0
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.dragging_slider {
                        app.dragging_slider = false;
                        app.cfg.save();
                        app.redraw_popover();
                    }
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn finder_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.finder.dragging {
                        let mut pt = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut pt);
                        let wa = app.target_work_area();
                        let min_y = wa.top - FINDER_PAD;
                        let max_y = (wa.bottom - app.finder.body_h - FINDER_PAD).max(min_y);
                        let nx = (pt.x - app.finder.drag_offset_x)
                            .clamp(-app.finder.body_w + 180, app.screen_w - 180);
                        let ny = (pt.y - app.finder.drag_offset_y).clamp(min_y, max_y);
                        if nx != app.finder.x || ny != app.finder.y {
                            app.finder.x = nx;
                            app.finder.y = ny;
                            move_layered_window(hwnd, nx, ny);
                        }
                    } else {
                        let sig = app.finder.hover_sig(x, y);
                        if Some(sig) != app.finder_hover_sig {
                            app.finder_hover_sig = Some(sig);
                            app.finder.hover = Some((x, y));
                            app.redraw_finder(false);
                        }
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if !app.finder.dragging && (app.finder.hover.is_some() || app.finder_hover_sig.is_some()) {
                        app.finder.hover = None;
                        app.finder_hover_sig = None;
                        app.redraw_finder(false);
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_finder_click(x, y);
                }
            });
            0
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.finder.dragging {
                        app.finder.dragging = false;
                        ReleaseCapture();
                    }
                }
            });
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as u16) as i16;
            let step = if delta > 0 { -3 } else { 3 };
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.finder.scroll_by(step);
                    app.redraw_finder(false);
                }
            });
            0
        }
        WM_KEYDOWN => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if wparam == VK_ESCAPE as usize {
                        if !app.finder.search.is_empty() {
                            app.finder.search.clear();
                            app.finder.scroll_row = 0;
                            app.redraw_finder(false);
                        } else {
                            app.close_finder();
                        }
                    } else if wparam == VK_BACK as usize {
                        if app.finder.search_focused {
                            app.finder.search.pop();
                            app.finder.scroll_row = 0;
                            app.redraw_finder(false);
                        } else {
                            app.finder.go_up();
                            app.redraw_finder(false);
                        }
                    } else if wparam == VK_F5 as usize {
                        app.drives = list_drives();
                        app.finder.refresh_quick_locations();
                        app.finder.reload();
                        app.redraw_finder(false);
                    } else if wparam == VK_RETURN as usize && !app.finder.search_focused {
                        if let Some(idx) = app.finder.selected_idx {
                            app.activate_finder_entry(idx);
                        }
                    } else if wparam == VK_UP as usize && !app.finder.search_focused {
                        let next_sel = {
                            let vis = app.finder.visible_entries();
                            if vis.is_empty() {
                                None
                            } else {
                                let cur_pos = app
                                    .finder
                                    .selected_idx
                                    .and_then(|si| vis.iter().position(|(oi, _)| *oi == si))
                                    .unwrap_or(0);
                                let next_pos = cur_pos.saturating_sub(1);
                                Some((vis[next_pos].0, next_pos))
                            }
                        };
                        if let Some((orig, pos)) = next_sel {
                            app.finder.selected_idx = Some(orig);
                            app.finder.ensure_selection_visible(pos);
                            app.redraw_finder(false);
                        }
                    } else if wparam == VK_DOWN as usize && !app.finder.search_focused {
                        let next_sel = {
                            let vis = app.finder.visible_entries();
                            if vis.is_empty() {
                                None
                            } else {
                                let next_pos = app
                                    .finder
                                    .selected_idx
                                    .and_then(|si| vis.iter().position(|(oi, _)| *oi == si))
                                    .map(|p| (p + 1).min(vis.len() - 1))
                                    .unwrap_or(0);
                                Some((vis[next_pos].0, next_pos))
                            }
                        };
                        if let Some((orig, pos)) = next_sel {
                            app.finder.selected_idx = Some(orig);
                            app.finder.ensure_selection_visible(pos);
                            app.redraw_finder(false);
                        }
                    }
                }
            });
            0
        }
        WM_CHAR => {
            let code = wparam as u32;
            if let Some(ch) = char::from_u32(code) {
                if !ch.is_control() {
                    APP.with(|cell| {
                        if let Some(app) = cell.borrow_mut().as_mut() {
                            if app.finder.search_focused && app.finder.search.len() < 40 {
                                app.finder.search.push(ch);
                                app.finder.scroll_row = 0;
                                app.redraw_finder(false);
                            }
                        }
                    });
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn monitor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.monitor.dragging {
                        let mut pt = POINT { x: 0, y: 0 };
                        GetCursorPos(&mut pt);
                        let wa = app.target_work_area();
                        let min_y = wa.top - MONITOR_PAD;
                        let max_y = (wa.bottom - app.monitor.body_h - MONITOR_PAD).max(min_y);
                        let nx = (pt.x - app.monitor.drag_offset_x)
                            .clamp(-app.monitor.body_w + 160, app.screen_w - 160);
                        let ny = (pt.y - app.monitor.drag_offset_y).clamp(min_y, max_y);
                        if nx != app.monitor.x || ny != app.monitor.y {
                            app.monitor.x = nx;
                            app.monitor.y = ny;
                            move_layered_window(hwnd, nx, ny);
                        }
                    } else {
                        let sig = app.monitor.hover_sig(x, y);
                        if Some(sig) != app.monitor_hover_sig {
                            app.monitor_hover_sig = Some(sig);
                            app.monitor.hover = Some((x, y));
                            app.redraw_monitor(false);
                        }
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if !app.monitor.dragging && (app.monitor.hover.is_some() || app.monitor_hover_sig.is_some()) {
                        app.monitor.hover = None;
                        app.monitor_hover_sig = None;
                        app.redraw_monitor(false);
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_monitor_click(x, y);
                }
            });
            0
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.monitor.dragging {
                        app.monitor.dragging = false;
                        ReleaseCapture();
                    }
                }
            });
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as u16) as i16;
            let step = if delta > 0 { -3 } else { 3 };
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.monitor.scroll_by(step);
                    app.redraw_monitor(false);
                }
            });
            0
        }
        WM_KEYDOWN => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if wparam == VK_ESCAPE as usize {
                        if !app.monitor.search.is_empty() {
                            app.monitor.search.clear();
                            app.monitor.scroll_row = 0;
                            app.redraw_monitor(false);
                        } else {
                            app.close_activity_monitor();
                        }
                    } else if wparam == VK_BACK as usize && app.monitor.search_focused {
                        app.monitor.search.pop();
                        app.monitor.scroll_row = 0;
                        app.redraw_monitor(false);
                    }
                }
            });
            0
        }
        WM_CHAR => {
            let code = wparam as u32;
            if let Some(ch) = char::from_u32(code) {
                if !ch.is_control() {
                    APP.with(|cell| {
                        if let Some(app) = cell.borrow_mut().as_mut() {
                            if app.monitor.search_focused && app.monitor.search.len() < 40 {
                                app.monitor.search.push(ch);
                                app.monitor.scroll_row = 0;
                                app.redraw_monitor(false);
                            }
                        }
                    });
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreviewKind {
    Desktop,
    Monitor,
    Finder,
}

fn render_preview_png(
    out_path: &str,
    wallpaper_arg: Option<&str>,
    icon_style_override: Option<IconStyle>,
    kind: PreviewKind,
) {
    let sw = 1280i32;
    let sh = 800i32;
    let mut cfg = ShellConfig::load();
    if let Some(st) = icon_style_override {
        cfg.icon_style = st;
    }
    let wp = AppState::resolve_wallpaper_path(&cfg, wallpaper_arg);
    let backdrop = WallpaperBackdrop::load(wp.as_deref(), sw as u32, sh as u32);
    let mut text = TextRenderer::load_system();
    let mut canvas = backdrop.render_full_wallpaper_pixmap();

    let mem = memory_info();
    let clock = formatted_clock();
    let bar = render_top_bar(
        sw,
        &backdrop,
        &mut text,
        &cfg,
        match kind {
            PreviewKind::Finder => "Finder",
            PreviewKind::Monitor => "Activity Monitor",
            PreviewKind::Desktop => "Finder",
        },
        &clock,
        if kind == PreviewKind::Desktop {
            Some(PopoverKind::ControlCenter)
        } else {
            None
        },
        None,
    );

    let items = build_dock_items(
        &cfg,
        &[],
        kind == PreviewKind::Finder,
        kind == PreviewKind::Monitor,
        kind == PreviewKind::Monitor,
    );
    let centers = compute_resting_centers_screen(sw, &items);
    let hover_idx = match kind {
        PreviewKind::Finder => 0,
        PreviewKind::Monitor => items.len().saturating_sub(2),
        PreviewKind::Desktop => 2,
    };
    let scales = compute_target_scales(items.len(), &centers, centers.get(hover_idx).copied(), None);
    let bounces = vec![0.0f32; items.len()];
    let dock = render_dock(
        sw,
        sh,
        &backdrop,
        &mut text,
        &cfg,
        &items,
        &scales,
        &bounces,
        0.0,
        Some(hover_idx),
        centers.get(hover_idx).copied(),
        &HashMap::new(),
    );

    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Nearest,
    };

    let drives = list_drives();
    match kind {
        PreviewKind::Finder => {
            let mut fin = FinderState::new(sw, sh);
            fin.visible = true;
            let sample_dir = std::env::current_dir()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| r"C:\".into());
            fin.navigate_to(sample_dir, false);
            if !fin.entries.is_empty() {
                fin.selected_idx = Some(0);
            }
            let out = render_finder(&fin, &drives, &mut text);
            canvas.draw_pixmap(fin.x, fin.y, out.pixmap.as_ref(), &paint, Transform::identity(), None);
        }
        PreviewKind::Monitor => {
            let mut sampler = ProcessSampler::new();
            let _ = sampler.sample();
            std::thread::sleep(std::time::Duration::from_millis(120));
            let snap = sampler.sample();
            let mut mon = MonitorState::new(sw, sh);
            mon.visible = true;
            mon.sort_col = SortCol::Memory;
            mon.sort_desc = true;
            for i in 0..60 {
                let wave = ((i as f32 * 0.22).sin() * 14.0 + 22.0 + (i % 7) as f32 * 1.4).clamp(4.0, 88.0);
                mon.cpu_history.pop_front();
                mon.cpu_history.push_back(wave);
                mon.ram_history.pop_front();
                mon.ram_history.push_back(46.0 + (i as f32 * 0.08).cos() * 4.0);
            }
            mon.push_sample(snap, &mem);
            if let Some(first) = mon.filtered_processes().first() {
                mon.selected_pid = Some(first.pid);
            }
            let out = render_monitor(&mon, &mem, &drives, &mut text);
            canvas.draw_pixmap(mon.x, mon.y, out.pixmap.as_ref(), &paint, Transform::identity(), None);
        }
        PreviewKind::Desktop => {
            let cc = render_popover(
                PopoverKind::ControlCenter,
                sw - 120,
                sw,
                sh,
                &backdrop,
                &mut text,
                &cfg,
                &mem,
                &drives,
                &[],
                None,
                false,
                false,
            );
            canvas.draw_pixmap(cc.win_x, cc.win_y, cc.pixmap.as_ref(), &paint, Transform::identity(), None);
        }
    }

    canvas.draw_pixmap(0, 0, bar.pixmap.as_ref(), &paint, Transform::identity(), None);
    canvas.draw_pixmap(
        dock.win_x,
        dock.win_y,
        dock.pixmap.as_ref(),
        &paint,
        Transform::identity(),
        None,
    );

    let _ = image::save_buffer(
        out_path,
        canvas.data(),
        canvas.width(),
        canvas.height(),
        image::ColorType::Rgba8,
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut preview_mode = false;
    let mut open_monitor_flag = false;
    let mut open_finder_flag = false;
    let mut render_out: Option<(PreviewKind, String)> = None;
    let mut cli_wall: Option<String> = None;
    let mut cli_icon_style: Option<IconStyle> = None;

    let mut i = 1;
    let mut bench_out: Option<String> = None;
    while i < args.len() {
        match args[i].as_str() {
            "--preview" => preview_mode = true,
            "--bench" => {
                if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    bench_out = Some(args[i + 1].clone());
                    i += 1;
                } else {
                    bench_out = Some("golden-shell-bench.txt".into());
                }
            }
            "--activity-monitor" => open_monitor_flag = true,
            "--finder" => open_finder_flag = true,
            "--render-preview" if i + 1 < args.len() => {
                render_out = Some((PreviewKind::Desktop, args[i + 1].clone()));
                i += 1;
            }
            "--render-monitor" if i + 1 < args.len() => {
                render_out = Some((PreviewKind::Monitor, args[i + 1].clone()));
                i += 1;
            }
            "--render-finder" if i + 1 < args.len() => {
                render_out = Some((PreviewKind::Finder, args[i + 1].clone()));
                i += 1;
            }
            "--wallpaper" if i + 1 < args.len() => {
                cli_wall = Some(args[i + 1].clone());
                i += 1;
            }
            "--icon-style" if i + 1 < args.len() => {
                cli_icon_style = match args[i + 1].to_ascii_lowercase().as_str() {
                    "default" => Some(IconStyle::Default),
                    "dark" => Some(IconStyle::Dark),
                    "clear" => Some(IconStyle::Clear),
                    _ => None,
                };
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }

    if let Some(bench_path) = bench_out {
        let cfg = ShellConfig::load();
        let wp = AppState::resolve_wallpaper_path(&cfg, cli_wall.as_deref());
        let t_wall = Instant::now();
        let backdrop = WallpaperBackdrop::load(wp.as_deref(), 1280, 800);
        let wall_ms = t_wall.elapsed().as_secs_f64() * 1000.0;

        let mut text = TextRenderer::load_system();
        let items = build_dock_items(&cfg, &[], false, false, false);
        let centers = compute_resting_centers_screen(1280, &items);
        let bounces = vec![0.0f32; items.len()];
        let icons = HashMap::new();
        let mut scales = Vec::with_capacity(items.len());
        let t_dock = Instant::now();
        for f in 0..60 {
            let mx = 360.0 + f as f32 * 9.0;
            compute_target_scales_into(items.len(), &centers, Some(mx), None, &mut scales);
            let _ = std::hint::black_box(render_dock(1280, 800, &backdrop, &mut text, &cfg, &items, &scales, &bounces, 0.0, Some(f % items.len()), Some(mx), &icons));
        }
        let dock_ms = t_dock.elapsed().as_secs_f64() * 1000.0;

        let drives = list_drives();
        let mut fin = FinderState::new(1280, 800);
        fin.visible = true;
        let sample_dir = std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| r"C:\".into());
        fin.navigate_to(sample_dir, false);
        let _ = render_finder(&fin, &drives, &mut text);
        let t_fin = Instant::now();
        for _ in 0..60 {
            let _ = std::hint::black_box(render_finder(&fin, &drives, &mut text));
        }
        let fin_ms = t_fin.elapsed().as_secs_f64() * 1000.0;

        let mem = memory_info();
        let mut sampler = ProcessSampler::new();
        let t_proc = Instant::now();
        let mut snap = sampler.sample();
        for _ in 0..9 {
            snap = sampler.sample();
        }
        let proc_ms = t_proc.elapsed().as_secs_f64() * 1000.0;

        let mut mon = MonitorState::new(1280, 800);
        mon.visible = true;
        mon.push_sample(snap, &mem);
        let _ = render_monitor(&mon, &mem, &drives, &mut text);
        let t_mon = Instant::now();
        for _ in 0..60 {
            let _ = std::hint::black_box(render_monitor(&mon, &mem, &drives, &mut text));
        }
        let mon_ms = t_mon.elapsed().as_secs_f64() * 1000.0;

        let src_buf = vec![0x5Au8; 1280 * 800 * 4];
        let mut dst_buf = vec![0u8; 1280 * 800 * 4];
        let t_swz = Instant::now();
        for _ in 0..100 {
            swizzle_rgba_to_bgra(std::hint::black_box(&src_buf), std::hint::black_box(&mut dst_buf));
        }
        let swz_ms = t_swz.elapsed().as_secs_f64() * 1000.0;

        let report = format!(
            "Wallpaper load+blur (1280x800): {:.2} ms\n\
             60 Dock frames: {:.2} ms ({:.2} ms/frame, {:.1} FPS max)\n\
             60 Finder frames: {:.2} ms ({:.2} ms/frame, {:.1} FPS max)\n\
             60 Monitor frames: {:.2} ms ({:.2} ms/frame, {:.1} FPS max)\n\
             100x RGBA->BGRA swizzle (1280x800): {:.2} ms ({:.2} ms/frame)\n\
             10x NtQuery ProcessSampler: {:.2} ms ({:.2} ms/sample, {} procs)\n",
            wall_ms,
            dock_ms, dock_ms / 60.0, 60000.0 / dock_ms.max(0.001),
            fin_ms, fin_ms / 60.0, 60000.0 / fin_ms.max(0.001),
            mon_ms, mon_ms / 60.0, 60000.0 / mon_ms.max(0.001),
            swz_ms, swz_ms / 100.0,
            proc_ms, proc_ms / 10.0, mon.snapshot.processes.len(),
        );
        let _ = std::fs::write(&bench_path, report);
        return;
    }

    if let Some((kind, out)) = render_out {
        render_preview_png(&out, cli_wall.as_deref(), cli_icon_style, kind);
        return;
    }

    if open_monitor_flag || open_finder_flag {
        let existing = find_running_shell_bar();
        if !existing.is_null() {
            unsafe {
                if open_finder_flag {
                    PostMessageW(existing, WM_APP_OPEN_FINDER, 0, 0);
                }
                if open_monitor_flag {
                    PostMessageW(existing, WM_APP_OPEN_MONITOR, 0, 0);
                }
            }
            return;
        }
    }

    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    register_class("GoldenShellBar", bar_wnd_proc);
    register_class("GoldenShellDock", dock_wnd_proc);
    register_class("GoldenShellPop", pop_wnd_proc);
    register_class("GoldenShellFinder", finder_wnd_proc);
    register_class("GoldenShellMonitor", monitor_wnd_proc);
    register_class("GoldenShellChrome", chrome_wnd_proc);

    let (sw, sh) = screen_size();
    let orig_work_area = get_work_area();
    let cfg = ShellConfig::load();
    let wp = AppState::resolve_wallpaper_path(&cfg, cli_wall.as_deref());
    let backdrop = WallpaperBackdrop::load(wp.as_deref(), sw as u32, sh as u32);
    let text = TextRenderer::load_system();

    let bar_hwnd = create_layered_window("GoldenShellBar", "GoldenBar", 0, 0, sw, BAR_H);
    let dock_hwnd = create_layered_window("GoldenShellDock", "GoldenDock", 0, sh - 132, 700, 132);
    let pop_hwnd = create_layered_window("GoldenShellPop", "GoldenPop", 0, BAR_H, 320, 320);
    let finder = FinderState::new(sw, sh);
    let finder_hwnd = create_app_layered_window(
        "GoldenShellFinder",
        "Finder",
        finder.x,
        finder.y,
        finder.body_w + FINDER_PAD * 2,
        finder.body_h + FINDER_PAD * 2,
    );
    let monitor = MonitorState::new(sw, sh);
    let mon_hwnd = create_app_layered_window(
        "GoldenShellMonitor",
        "Activity Monitor",
        monitor.x,
        monitor.y,
        monitor.body_w + MONITOR_PAD * 2,
        monitor.body_h + MONITOR_PAD * 2,
    );

    let mac_chrome = cfg.mac_window_chrome;
    let mut app = AppState {
        preview_mode,
        screen_w: sw,
        screen_h: sh,
        orig_work_area,
        cfg,
        backdrop,
        text,
        bar_hwnd,
        dock_hwnd,
        pop_hwnd,
        finder_hwnd,
        mon_hwnd,
        bar_hits: Vec::new(),
        bar_hover_x: None,
        bar_hover_idx: None,
        dock_items: Vec::new(),
        dock_scales: Vec::new(),
        dock_target_scales: Vec::with_capacity(18),
        dock_vels: Vec::new(),
        dock_bounces: Vec::new(),
        dock_resting_centers: Vec::new(),
        dock_hits: Vec::new(),
        dock_win_x: 0,
        dock_win_y: 0,
        dock_win_w: 0,
        dock_win_h: 0,
        dock_hover_idx: None,
        dock_pressed_idx: None,
        dock_mouse_screen_x: None,
        dock_revealed: true,
        dock_slide_t: 0.0,
        anim_fast: false,
        active_popover: None,
        pop_hits: Vec::new(),
        pop_win_x: 0,
        pop_win_y: 0,
        pop_win_w: 0,
        pop_win_h: 0,
        pop_hover: None,
        pop_hover_idx: None,
        pop_slider: None,
        dragging_slider: false,
        prev_lbutton_down: false,
        running: Vec::new(),
        active_app: "Finder".into(),
        drives: Vec::new(),
        mem: MemoryInfo {
            used_gb: 0.0,
            total_gb: 0.0,
        },
        clock: formatted_clock(),
        exe_icons: HashMap::new(),
        sampler: ProcessSampler::new(),
        finder,
        finder_hover_sig: None,
        monitor,
        monitor_hover_sig: None,
        chrome: ChromeManager::new(mac_chrome),
        last_bar_sig: (String::new(), String::new()),
        last_dock_sig: Vec::new(),
    };

    app.apply_shell_integration();
    app.refresh_system_state(true);
    app.redraw_bar();
    app.redraw_dock();
    hide_window(pop_hwnd);
    hide_window(finder_hwnd);
    hide_window(mon_hwnd);
    if open_finder_flag {
        app.open_finder(None);
    }
    if open_monitor_flag {
        app.open_activity_monitor();
    }

    APP.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });

    let hooks = if !preview_mode {
        Some(install_window_bounds_hooks(win_event_proc))
    } else {
        None
    };

    unsafe {
        SetTimer(bar_hwnd, TIMER_ANIM, 64, None);
        SetTimer(bar_hwnd, TIMER_STATE, 1000, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    if let Some(h) = hooks {
        uninstall_window_bounds_hooks(h);
    }

    APP.with(|cell| {
        if let Some(app) = cell.borrow_mut().as_mut() {
            app.chrome.restore_all();
            app.restore_shell_integration();
        }
    });
}
