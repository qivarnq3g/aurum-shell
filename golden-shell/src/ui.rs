use crate::config::{IconKind, ShellConfig};
use crate::glass::{
    draw_activity_glyph, draw_circle_badge, draw_contrast_moon, draw_control_center_glyph,
    draw_dock_glyph, draw_drive_glyph, draw_folder_glyph, draw_golden_gate_mark,
    draw_install_glyph, draw_layers_glyph, draw_liquid_glass_panel, draw_menu_accent_pill,
    draw_menubar_backdrop, draw_pill_highlight, draw_pill_outline, draw_search_glyph,
    draw_squircle_icon, draw_sun_glyph, draw_wifi_glyph, rounded_rect_path, WallpaperBackdrop,
};
use crate::sysinfo::{DriveInfo, MemoryInfo, RunningWindow};
use crate::text::TextRenderer;
use std::collections::HashMap;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

pub const BAR_H: i32 = 30;
pub const DOCK_BASE_ICON: f32 = 46.0;
pub const DOCK_MAX_SCALE: f32 = 1.48;
pub const DOCK_GAP: f32 = 6.0;
pub const DOCK_PAD_X: f32 = 11.0;
pub const DOCK_PAD_TOP: f32 = 6.5;
pub const DOCK_PAD_BOTTOM: f32 = 10.0;
pub const DOCK_BOTTOM_MARGIN: i32 = 8;
pub const DOCK_TOP_HEADROOM: i32 = 72;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverKind {
    Rescue,
    File,
    Tools,
    Drives,
    Window,
    ControlCenter,
    Power,
}

#[derive(Debug, Clone, Copy)]
pub struct HitRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl HitRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn local_norm(&self, pos: Option<(f32, f32)>) -> Option<(f32, f32)> {
        let (px, py) = pos?;
        if self.contains(px, py) {
            Some((
                ((px - self.x) / self.w.max(1.0)).clamp(0.0, 1.0),
                ((py - self.y) / self.h.max(1.0)).clamp(0.0, 1.0),
            ))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarAction {
    TogglePopover(PopoverKind),
    LaunchGonavo,
    LaunchNetwork,
}

#[derive(Debug, Clone)]
pub struct BarHit {
    pub rect: HitRect,
    pub action: BarAction,
}

pub struct BarRenderOutput {
    pub pixmap: Pixmap,
    pub hits: Vec<BarHit>,
}

pub fn render_top_bar(
    screen_w: i32,
    backdrop: &WallpaperBackdrop,
    text: &mut TextRenderer,
    cfg: &ShellConfig,
    active_app: &str,
    clock: &str,
    active_popover: Option<PopoverKind>,
    hover_x: Option<f32>,
) -> BarRenderOutput {
    let w = screen_w.max(320) as u32;
    let h = BAR_H as u32;
    let mut pm = Pixmap::new(w, h).expect("bar pixmap");

    draw_menubar_backdrop(&mut pm, backdrop, cfg.glass_intensity, cfg.dark_glass);

    let use_light_ink = cfg.dark_glass || cfg.glass_intensity >= 0.28;
    let fg = if use_light_ink {
        [255, 255, 255, 248]
    } else {
        [20, 24, 34, 242]
    };
    let fg_color = Color::from_rgba8(fg[0], fg[1], fg[2], fg[3]);
    let shadow = use_light_ink;
    let base_y = 19.6;
    let mut hits = Vec::new();

    let rescue_rect = HitRect {
        x: 6.0,
        y: 3.0,
        w: 32.0,
        h: 24.0,
    };
    let rescue_active = active_popover == Some(PopoverKind::Rescue);
    if rescue_active || hover_x.is_some_and(|hx| rescue_rect.contains(hx, 15.0)) {
        draw_pill_highlight(
            &mut pm,
            rescue_rect.x,
            rescue_rect.y,
            rescue_rect.w,
            rescue_rect.h,
            12.0,
            use_light_ink,
            if rescue_active { 0.28 } else { 0.16 },
        );
        if rescue_active {
            draw_pill_outline(
                &mut pm,
                rescue_rect.x,
                rescue_rect.y,
                rescue_rect.w,
                rescue_rect.h,
                12.0,
                0.38,
            );
        }
    }
    draw_golden_gate_mark(&mut pm, 14.0, 7.0, 16.0, fg_color);
    hits.push(BarHit {
        rect: rescue_rect,
        action: BarAction::TogglePopover(PopoverKind::Rescue),
    });

    let mut cur_x = 44.0;
    let app_w = text.measure_width(active_app, 13.4, true).min(180.0);
    text.draw_truncated(&mut pm, active_app, cur_x, base_y, 180.0, 13.4, true, fg, shadow);
    cur_x += app_w + 16.0;

    for (label, pop) in [
        ("File", PopoverKind::File),
        ("Tools", PopoverKind::Tools),
        ("Drives", PopoverKind::Drives),
        ("Window", PopoverKind::Window),
    ] {
        let lw = text.measure_width(label, 13.2, false);
        let rect = HitRect {
            x: cur_x - 8.0,
            y: 3.0,
            w: lw + 16.0,
            h: 24.0,
        };
        let is_act = active_popover == Some(pop);
        if is_act || hover_x.is_some_and(|hx| rect.contains(hx, 15.0)) {
            draw_pill_highlight(
                &mut pm,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                12.0,
                use_light_ink,
                if is_act { 0.28 } else { 0.16 },
            );
            if is_act {
                draw_pill_outline(&mut pm, rect.x, rect.y, rect.w, rect.h, 12.0, 0.36);
            }
        }
        text.draw(&mut pm, label, cur_x, base_y, 13.2, false, fg, shadow);
        hits.push(BarHit {
            rect,
            action: BarAction::TogglePopover(pop),
        });
        cur_x += lw + 16.0;
    }

    let clock_w = text.measure_width(clock, 13.0, false);
    let mut right_x = w as f32 - 14.0 - clock_w;
    text.draw(&mut pm, clock, right_x, base_y, 13.0, false, fg, shadow);

    right_x -= 35.0;
    let cc_rect = HitRect {
        x: right_x,
        y: 3.0,
        w: 28.0,
        h: 24.0,
    };
    let cc_active = active_popover == Some(PopoverKind::ControlCenter);
    if cc_active || hover_x.is_some_and(|hx| cc_rect.contains(hx, 15.0)) {
        draw_pill_highlight(
            &mut pm,
            cc_rect.x,
            cc_rect.y,
            cc_rect.w,
            cc_rect.h,
            12.0,
            use_light_ink,
            if cc_active { 0.30 } else { 0.16 },
        );
        if cc_active {
            draw_pill_outline(&mut pm, cc_rect.x, cc_rect.y, cc_rect.w, cc_rect.h, 12.0, 0.45);
        }
    }
    draw_control_center_glyph(&mut pm, cc_rect.x + 6.5, cc_rect.y + 5.0, 14.5, fg_color);
    hits.push(BarHit {
        rect: cc_rect,
        action: BarAction::TogglePopover(PopoverKind::ControlCenter),
    });

    right_x -= 28.0;
    let search_rect = HitRect {
        x: right_x,
        y: 3.0,
        w: 24.0,
        h: 24.0,
    };
    if hover_x.is_some_and(|hx| search_rect.contains(hx, 15.0)) {
        draw_pill_highlight(
            &mut pm,
            search_rect.x,
            search_rect.y,
            search_rect.w,
            search_rect.h,
            12.0,
            use_light_ink,
            0.16,
        );
    }
    draw_search_glyph(&mut pm, search_rect.x + 5.0, search_rect.y + 5.0, 14.0, fg_color);
    hits.push(BarHit {
        rect: search_rect,
        action: BarAction::LaunchGonavo,
    });

    right_x -= 28.0;
    let wifi_rect = HitRect {
        x: right_x,
        y: 3.0,
        w: 24.0,
        h: 24.0,
    };
    if hover_x.is_some_and(|hx| wifi_rect.contains(hx, 15.0)) {
        draw_pill_highlight(
            &mut pm,
            wifi_rect.x,
            wifi_rect.y,
            wifi_rect.w,
            wifi_rect.h,
            12.0,
            use_light_ink,
            0.16,
        );
    }
    draw_wifi_glyph(&mut pm, wifi_rect.x + 4.5, wifi_rect.y + 5.5, 14.5, fg_color);
    hits.push(BarHit {
        rect: wifi_rect,
        action: BarAction::LaunchNetwork,
    });

    BarRenderOutput { pixmap: pm, hits }
}

#[derive(Debug, Clone)]
pub enum DockItemAction {
    PinIndex(usize),
    WindowHwnd(isize),
    PowerMenu,
}

#[derive(Debug, Clone)]
pub struct DockItem {
    pub label: String,
    pub kind: IconKind,
    pub accent: [u8; 3],
    pub running: bool,
    pub active: bool,
    pub divider_before: bool,
    pub exe_icon_key: Option<String>,
    pub action: DockItemAction,
}

pub struct DockHit {
    pub rect: HitRect,
    pub action: DockItemAction,
    pub center_x_screen: i32,
}

pub struct DockRenderOutput {
    pub pixmap: Pixmap,
    pub win_x: i32,
    pub win_y: i32,
    pub hits: Vec<DockHit>,
}

pub fn build_dock_items(
    cfg: &ShellConfig,
    running: &[RunningWindow],
    finder_active: bool,
    monitor_open: bool,
    monitor_active: bool,
) -> Vec<DockItem> {
    let mut items = Vec::with_capacity(cfg.pins.len() + 6);
    let mut matched_hwnds = Vec::new();

    for (idx, pin) in cfg.pins.iter().enumerate() {
        let mut is_run = false;
        let mut is_fg = false;
        if pin.exe == "builtin:finder" {
            is_run = true;
            is_fg = finder_active;
        } else if pin.exe == "builtin:activity-monitor" {
            is_run = monitor_open;
            is_fg = monitor_active;
        }
        for rw in running {
            if pin.match_names.iter().any(|m| m == &rw.exe_name_lower) {
                is_run = true;
                if rw.is_foreground {
                    is_fg = true;
                }
                matched_hwnds.push(rw.hwnd);
            }
        }
        items.push(DockItem {
            label: pin.name.clone(),
            kind: pin.kind,
            accent: pin.accent,
            running: is_run,
            active: is_fg,
            divider_before: idx == 1 && cfg.pins[0].exe == "builtin:finder",
            exe_icon_key: None,
            action: DockItemAction::PinIndex(idx),
        });
    }

    let mut extra_count = 0usize;
    for rw in running {
        if matched_hwnds.contains(&rw.hwnd) {
            continue;
        }
        if extra_count >= 5 {
            break;
        }
        let (kind, accent, use_custom_ico) = match rw.exe_name_lower.as_str() {
            "penetwork.exe" => (IconKind::Network, [48, 152, 246], false),
            "nt6repair.exe" => (IconKind::Boot, [236, 134, 52], false),
            "wlu_x64.exe" | "wlu.exe" => (IconKind::Unlock, [118, 92, 232], false),
            "taskmgr.exe" | "systeminformer.exe" => (IconKind::Monitor, [34, 194, 142], false),
            "regedit.exe" => (IconKind::Repair, [94, 132, 240], false),
            _ => (IconKind::App, [90, 108, 134], true),
        };
        items.push(DockItem {
            label: rw.title.clone(),
            kind,
            accent,
            running: true,
            active: rw.is_foreground,
            divider_before: extra_count == 0,
            exe_icon_key: if !use_custom_ico || rw.exe_path.is_empty() {
                None
            } else {
                Some(rw.exe_path.clone())
            },
            action: DockItemAction::WindowHwnd(rw.hwnd),
        });
        extra_count += 1;
    }

    items.push(DockItem {
        label: "Power".into(),
        kind: IconKind::Power,
        accent: [212, 68, 66],
        running: false,
        active: false,
        divider_before: true,
        exe_icon_key: None,
        action: DockItemAction::PowerMenu,
    });

    items
}

pub fn compute_resting_centers_screen(screen_w: i32, items: &[DockItem]) -> Vec<f32> {
    let divider_w = 16.0f32;
    let mut total_w = 0.0f32;
    for (i, item) in items.iter().enumerate() {
        if item.divider_before {
            total_w += divider_w;
        }
        total_w += DOCK_BASE_ICON;
        if i + 1 < items.len() {
            total_w += DOCK_GAP;
        }
    }
    let pill_w = (total_w + DOCK_PAD_X * 2.0).min((screen_w - 24).max(160) as f32);
    let content_scale = if total_w + DOCK_PAD_X * 2.0 > pill_w {
        (pill_w - DOCK_PAD_X * 2.0) / total_w.max(1.0)
    } else {
        1.0
    };
    let pill_left = (screen_w as f32 - pill_w) * 0.5;
    let mut cur_x = pill_left + DOCK_PAD_X;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if item.divider_before {
            cur_x += divider_w * content_scale;
        }
        let icon_s = DOCK_BASE_ICON * content_scale;
        out.push(cur_x + icon_s * 0.5);
        cur_x += icon_s + DOCK_GAP * content_scale;
    }
    out
}

pub fn compute_target_scales_into(
    count: usize,
    item_centers_x: &[f32],
    mouse_x: Option<f32>,
    pressed_idx: Option<usize>,
    out: &mut Vec<f32>,
) {
    out.clear();
    out.resize(count, 1.0f32);
    if let Some(mx) = mouse_x {
        let radius = DOCK_BASE_ICON * 2.75;
        let inv_radius = 1.0 / radius;
        for i in 0..count {
            let cx = item_centers_x.get(i).copied().unwrap_or(0.0);
            let d = (mx - cx).abs();
            if d < radius {
                let u = (d * inv_radius).clamp(0.0, 1.0);
                let wave = 0.5 * (1.0 + (std::f32::consts::PI * u).cos());
                let smooth = wave * wave * (3.0 - 2.0 * wave);
                out[i] = 1.0 + (DOCK_MAX_SCALE - 1.0) * smooth;
            }
        }
    }
    if let Some(pi) = pressed_idx {
        if let Some(v) = out.get_mut(pi) {
            *v = (*v * 0.90).max(0.88);
        }
    }
}

pub fn compute_target_scales(
    count: usize,
    item_centers_x: &[f32],
    mouse_x: Option<f32>,
    pressed_idx: Option<usize>,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(count);
    compute_target_scales_into(count, item_centers_x, mouse_x, pressed_idx, &mut out);
    out
}

pub fn render_dock(
    screen_w: i32,
    screen_h: i32,
    backdrop: &WallpaperBackdrop,
    text: &mut TextRenderer,
    cfg: &ShellConfig,
    items: &[DockItem],
    scales: &[f32],
    bounces: &[f32],
    slide_offset_y: f32,
    hovered_index: Option<usize>,
    mouse_screen_x: Option<f32>,
    exe_icons: &HashMap<String, Pixmap>,
) -> DockRenderOutput {
    let divider_w = 16.0f32;
    let mut total_icons_w = 0.0f32;
    for (i, item) in items.iter().enumerate() {
        let sc = scales.get(i).copied().unwrap_or(1.0);
        if item.divider_before {
            total_icons_w += divider_w;
        }
        total_icons_w += DOCK_BASE_ICON * sc;
        if i + 1 < items.len() {
            total_icons_w += DOCK_GAP;
        }
    }

    let pill_w = (total_icons_w + DOCK_PAD_X * 2.0).min((screen_w - 24).max(160) as f32);
    let pill_h = DOCK_BASE_ICON + DOCK_PAD_TOP + DOCK_PAD_BOTTOM;

    let pad_side = 36i32;
    let win_w = (pill_w.ceil() as i32 + pad_side * 2).min(screen_w);
    let win_h = DOCK_TOP_HEADROOM + pill_h.ceil() as i32 + DOCK_BOTTOM_MARGIN + 12;
    let win_x = ((screen_w - win_w) / 2).max(0);
    let win_y = ((screen_h - win_h) + slide_offset_y.round() as i32).max(BAR_H + 4);

    let mut pm = Pixmap::new(win_w as u32, win_h as u32).expect("dock pixmap");
    let pill_x = ((win_w as f32 - pill_w) * 0.5).max(4.0);
    let pill_y = DOCK_TOP_HEADROOM as f32;

    let dock_light = mouse_screen_x.map(|msx| {
        let lx = msx - win_x as f32;
        (((lx - pill_x) / pill_w.max(1.0)).clamp(0.0, 1.0), 0.14)
    });
    let dock_intensity = (cfg.glass_intensity * 1.05).clamp(0.14, 0.96);
    draw_liquid_glass_panel(
        &mut pm,
        backdrop,
        win_x,
        win_y,
        pill_x,
        pill_y,
        pill_w,
        pill_h,
        pill_h * 0.34,
        dock_intensity,
        cfg.dark_glass,
        true,
        0.0,
        dock_light,
    );

    let content_scale = if total_icons_w + DOCK_PAD_X * 2.0 > pill_w {
        (pill_w - DOCK_PAD_X * 2.0) / total_icons_w.max(1.0)
    } else {
        1.0
    };

    let mut cur_x = pill_x + DOCK_PAD_X;
    let baseline_bottom = pill_y + pill_h - DOCK_PAD_BOTTOM;
    let mut hits = Vec::with_capacity(items.len());
    let mut tooltip_info: Option<(f32, f32, &str)> = None;

    for (i, item) in items.iter().enumerate() {
        if item.divider_before {
            let dx = cur_x + (divider_w * content_scale) * 0.5 - 2.0;
            if let Some(div_p) = rounded_rect_path(dx, pill_y + 9.0, 1.0, pill_h - 18.0, 0.5) {
                let mut dp = Paint::default();
                dp.anti_alias = true;
                dp.set_color(if cfg.dark_glass {
                    Color::from_rgba(1.0, 1.0, 1.0, 0.32).unwrap()
                } else {
                    Color::from_rgba(0.0, 0.0, 0.0, 0.22).unwrap()
                });
                pm.fill_path(&div_p, &dp, FillRule::Winding, Transform::identity(), None);
            }
            cur_x += divider_w * content_scale;
        }

        let sc = scales.get(i).copied().unwrap_or(1.0);
        let bt = bounces.get(i).copied().unwrap_or(0.0);
        let bounce_px = if bt > 0.001 && bt < 1.0 {
            (bt * std::f32::consts::PI * 3.0).sin().abs() * (-bt * 1.45).exp() * 22.0
        } else {
            0.0
        };
        let icon_s = DOCK_BASE_ICON * sc * content_scale;
        let lift = (sc - 1.0).max(0.0) * 14.0 + bounce_px;
        let ix = cur_x;
        let iy = baseline_bottom - icon_s - lift;

        if let Some(sh) = rounded_rect_path(
            ix + icon_s * 0.14,
            baseline_bottom - 3.0,
            icon_s * 0.72,
            4.5,
            2.2,
        ) {
            let mut shp = Paint::default();
            shp.anti_alias = true;
            let sh_a = (0.28 - (lift / 55.0).clamp(0.0, 0.18)).max(0.08);
            shp.set_color(Color::from_rgba(0.0, 0.0, 0.0, sh_a).unwrap());
            pm.fill_path(&sh, &shp, FillRule::Winding, Transform::identity(), None);
        }

        let custom_key = item.exe_icon_key.as_deref();
        let custom_ico = custom_key.and_then(|k| exe_icons.get(k));
        draw_squircle_icon(
            &mut pm,
            backdrop,
            win_x,
            win_y,
            ix,
            iy,
            icon_s,
            item.kind,
            item.accent,
            cfg.icon_style,
            custom_key,
            custom_ico,
        );

        let cx = ix + icon_s * 0.5;
        if item.running {
            let dot_r = if item.active { 2.2 } else { 1.75 };
            let dot_y = pill_y + pill_h - 4.2;
            if let Some(dot) = PathBuilder::from_circle(cx, dot_y, dot_r) {
                let mut dp = Paint::default();
                dp.anti_alias = true;
                dp.set_color(if cfg.dark_glass {
                    Color::from_rgba(1.0, 1.0, 1.0, if item.active { 0.98 } else { 0.76 }).unwrap()
                } else {
                    Color::from_rgba(0.08, 0.10, 0.16, if item.active { 0.90 } else { 0.62 }).unwrap()
                });
                pm.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
            }
        }

        if hovered_index == Some(i) {
            tooltip_info = Some((cx, iy, item.label.as_str()));
        }

        hits.push(DockHit {
            rect: HitRect {
                x: ix - 3.0,
                y: iy - 6.0,
                w: icon_s + 6.0,
                h: (pill_y + pill_h) - (iy - 6.0),
            },
            action: item.action.clone(),
            center_x_screen: win_x + cx.round() as i32,
        });

        cur_x += icon_s + DOCK_GAP * content_scale;
    }

    if let Some((cx, iy, label)) = tooltip_info {
        let tw = text.measure_width(label, 12.2, true).min(190.0);
        let tip_w = tw + 22.0;
        let tip_h = 25.0;
        let tip_x = (cx - tip_w * 0.5).clamp(6.0, (win_w as f32 - tip_w - 6.0).max(6.0));
        let tip_y = (iy - tip_h - 8.0).max(3.0);
        draw_liquid_glass_panel(
            &mut pm,
            backdrop,
            win_x,
            win_y,
            tip_x,
            tip_y,
            tip_w,
            tip_h,
            12.5,
            (cfg.glass_intensity * 0.92).clamp(0.24, 0.92),
            cfg.dark_glass,
            true,
            0.0,
            None,
        );
        let fg = if cfg.dark_glass {
            [255, 255, 255, 252]
        } else {
            [18, 22, 32, 246]
        };
        text.draw_truncated(
            &mut pm,
            label,
            tip_x + 11.0,
            tip_y + 17.0,
            190.0,
            12.2,
            true,
            fg,
            cfg.dark_glass,
        );
    }

    DockRenderOutput {
        pixmap: pm,
        win_x,
        win_y,
        hits,
    }
}

#[derive(Debug, Clone)]
pub enum PopoverAction {
    Launch { exe: String, args: String },
    OpenFinder(Option<String>),
    OpenActivityMonitor,
    OpenDrive(String),
    FocusWindow(isize),
    ShowDesktop,
    SwitchPopover(PopoverKind),
    ToggleDarkGlass,
    CycleIconStyle,
    ToggleAutoHide,
    ToggleDesktopIcons,
    ToggleMacChrome,
    ToggleClassicTaskbar,
    SetGlassSlider,
    Reboot,
    Shutdown,
    QuitPreview,
}

#[derive(Debug, Clone)]
pub struct PopoverHit {
    pub rect: HitRect,
    pub action: PopoverAction,
}

pub struct PopoverRenderOutput {
    pub pixmap: Pixmap,
    pub win_x: i32,
    pub win_y: i32,
    pub hits: Vec<PopoverHit>,
    pub slider_rect: Option<HitRect>,
}

pub fn render_popover(
    kind: PopoverKind,
    anchor_x: i32,
    screen_w: i32,
    screen_h: i32,
    backdrop: &WallpaperBackdrop,
    text: &mut TextRenderer,
    cfg: &ShellConfig,
    mem: &MemoryInfo,
    drives: &[DriveInfo],
    running: &[RunningWindow],
    hover_pos: Option<(f32, f32)>,
    dragging_slider: bool,
    preview_mode: bool,
) -> PopoverRenderOutput {
    let fg = if cfg.dark_glass {
        [255, 255, 255, 250]
    } else {
        [18, 22, 32, 245]
    };
    let muted = if cfg.dark_glass {
        [234, 240, 250, 206]
    } else {
        [62, 72, 88, 215]
    };
    let shadow = cfg.dark_glass;

    if kind == PopoverKind::ControlCenter {
        return render_floating_control_center(
            screen_w,
            backdrop,
            text,
            cfg,
            mem,
            hover_pos,
            dragging_slider,
            fg,
            muted,
            shadow,
        );
    }

    let win_list_len = running.len().min(8);
    let (panel_w, panel_h, from_bottom) = match kind {
        PopoverKind::Rescue => (238.0f32, if preview_mode { 342.0 } else { 312.0 }, false),
        PopoverKind::File => (246.0, 174.0, false),
        PopoverKind::Tools => (292.0, 30.0 + cfg.tools.len() as f32 * 35.0 + 10.0, false),
        PopoverKind::Drives => (
            286.0,
            40.0 + (drives.len().max(1) as f32) * 44.0 + 10.0,
            false,
        ),
        PopoverKind::Window => (
            258.0,
            42.0 + (win_list_len.max(1) as f32) * 28.0 + 74.0,
            false,
        ),
        PopoverKind::Power => (208.0, 132.0, true),
        PopoverKind::ControlCenter => unreachable!(),
    };

    let pad = 16i32;
    let win_w = panel_w.ceil() as i32 + pad * 2;
    let win_h = panel_h.ceil() as i32 + pad * 2;
    let win_x = match kind {
        PopoverKind::Power => (anchor_x - win_w / 2).clamp(4, (screen_w - win_w - 4).max(4)),
        _ => (anchor_x - pad).clamp(4, (screen_w - win_w - 4).max(4)),
    };
    let win_y = if from_bottom {
        (screen_h - 86 - win_h).max(BAR_H + 4)
    } else {
        BAR_H - pad + 10
    };

    let mut pm = Pixmap::new(win_w as u32, win_h as u32).expect("popover pixmap");
    let px = pad as f32;
    let py = pad as f32;

    let panel_rect = HitRect { x: px, y: py, w: panel_w, h: panel_h };
    draw_liquid_glass_panel(
        &mut pm,
        backdrop,
        win_x,
        win_y,
        px,
        py,
        panel_w,
        panel_h,
        16.0,
        (cfg.glass_intensity * 0.92).clamp(0.18, 0.92),
        cfg.dark_glass,
        true,
        0.0,
        panel_rect.local_norm(hover_pos),
    );

    let mut hits = Vec::new();
    let white_fg = [255, 255, 255, 255];

    match kind {
        PopoverKind::Rescue => {
            text.draw(&mut pm, "Win11 GoldenPE", px + 16.0, py + 24.0, 13.0, true, fg, shadow);
            draw_separator(&mut pm, px + 14.0, py + 33.0, panel_w - 28.0, cfg.dark_glass);

            let mut rows: Vec<(&str, PopoverAction)> = vec![
                ("New Finder Window", PopoverAction::OpenFinder(None)),
                (
                    "Search with Gonavo",
                    PopoverAction::Launch {
                        exe: r"X:\Program Files\Gonavo\Gonavo.exe".into(),
                        args: String::new(),
                    },
                ),
                (
                    "Command Prompt",
                    PopoverAction::Launch {
                        exe: "cmd.exe".into(),
                        args: String::new(),
                    },
                ),
                ("Activity Monitor", PopoverAction::OpenActivityMonitor),
                (
                    if cfg.hide_desktop_icons {
                        "Show Desktop Icons"
                    } else {
                        "Hide Desktop Icons"
                    },
                    PopoverAction::ToggleDesktopIcons,
                ),
                (
                    if cfg.mac_window_chrome {
                        "Mac Title Bars: On"
                    } else {
                        "Mac Title Bars: Off"
                    },
                    PopoverAction::ToggleMacChrome,
                ),
                (
                    if cfg.hide_classic_taskbar {
                        "Show Classic Taskbar"
                    } else {
                        "Hide Classic Taskbar"
                    },
                    PopoverAction::ToggleClassicTaskbar,
                ),
                ("Restart...", PopoverAction::Reboot),
                ("Shut Down...", PopoverAction::Shutdown),
            ];
            if preview_mode {
                rows.push(("Quit Preview", PopoverAction::QuitPreview));
            }

            let mut ry = py + 41.0;
            for (idx, (label, action)) in rows.into_iter().enumerate() {
                if idx == 7 {
                    draw_separator(&mut pm, px + 14.0, ry + 2.0, panel_w - 28.0, cfg.dark_glass);
                    ry += 11.0;
                }
                let rect = HitRect {
                    x: px + 6.0,
                    y: ry,
                    w: panel_w - 12.0,
                    h: 26.0,
                };
                let hovered = hover_pos.is_some_and(|(hx, hy)| rect.contains(hx, hy));
                if hovered {
                    draw_menu_accent_pill(&mut pm, rect.x, rect.y, rect.w, rect.h, 8.0);
                }
                let col = if hovered {
                    white_fg
                } else if matches!(action, PopoverAction::Shutdown) {
                    [255, 168, 162, 255]
                } else {
                    fg
                };
                text.draw(&mut pm, label, rect.x + 10.0, rect.y + 17.5, 12.8, false, col, shadow || hovered);
                hits.push(PopoverHit { rect, action });
                ry += 28.0;
            }
        }
        PopoverKind::File => {
            let rows = [
                ("New Finder Window", PopoverAction::OpenFinder(None)),
                (
                    "Search Files (Gonavo)",
                    PopoverAction::Launch {
                        exe: r"X:\Program Files\Gonavo\Gonavo.exe".into(),
                        args: String::new(),
                    },
                ),
                (
                    "Command Prompt",
                    PopoverAction::Launch {
                        exe: "cmd.exe".into(),
                        args: String::new(),
                    },
                ),
                (
                    "PowerShell",
                    PopoverAction::Launch {
                        exe: "powershell.exe".into(),
                        args: String::new(),
                    },
                ),
                (
                    "Activity Monitor",
                    PopoverAction::OpenActivityMonitor,
                ),
            ];
            let mut ry = py + 10.0;
            for (idx, (label, action)) in rows.into_iter().enumerate() {
                if idx == 2 {
                    draw_separator(&mut pm, px + 14.0, ry + 2.0, panel_w - 28.0, cfg.dark_glass);
                    ry += 11.0;
                }
                let rect = HitRect {
                    x: px + 6.0,
                    y: ry,
                    w: panel_w - 12.0,
                    h: 27.0,
                };
                let hovered = hover_pos.is_some_and(|(hx, hy)| rect.contains(hx, hy));
                if hovered {
                    draw_menu_accent_pill(&mut pm, rect.x, rect.y, rect.w, rect.h, 8.0);
                }
                let col = if hovered { white_fg } else { fg };
                text.draw(&mut pm, label, rect.x + 10.0, rect.y + 18.0, 12.8, false, col, shadow || hovered);
                hits.push(PopoverHit { rect, action });
                ry += 29.0;
            }
        }
        PopoverKind::Tools => {
            text.draw(&mut pm, "Rescue Tools", px + 16.0, py + 22.0, 12.0, true, muted, shadow);
            let mut ry = py + 30.0;
            for tool in &cfg.tools {
                let rect = HitRect {
                    x: px + 6.0,
                    y: ry,
                    w: panel_w - 12.0,
                    h: 33.0,
                };
                let hovered = hover_pos.is_some_and(|(hx, hy)| rect.contains(hx, hy));
                if hovered {
                    draw_menu_accent_pill(&mut pm, rect.x, rect.y, rect.w, rect.h, 9.0);
                }
                let title_c = if hovered { white_fg } else { fg };
                let sub_c = if hovered { [240, 246, 255, 232] } else { muted };
                text.draw(&mut pm, &tool.name, rect.x + 10.0, rect.y + 14.0, 12.8, true, title_c, shadow || hovered);
                text.draw_truncated(
                    &mut pm,
                    &tool.subtitle,
                    rect.x + 10.0,
                    rect.y + 27.5,
                    rect.w - 20.0,
                    10.8,
                    false,
                    sub_c,
                    false,
                );
                hits.push(PopoverHit {
                    rect,
                    action: PopoverAction::Launch {
                        exe: tool.exe.clone(),
                        args: tool.args.clone(),
                    },
                });
                ry += 35.0;
            }
        }
        PopoverKind::Drives => {
            text.draw(&mut pm, "Mounted Volumes", px + 16.0, py + 24.0, 12.0, true, muted, shadow);
            let mut ry = py + 34.0;
            if drives.is_empty() {
                text.draw(&mut pm, "No volumes detected", px + 16.0, ry + 20.0, 12.8, false, fg, shadow);
            } else {
                for d in drives {
                    let rect = HitRect {
                        x: px + 6.0,
                        y: ry,
                        w: panel_w - 12.0,
                        h: 40.0,
                    };
                    let hovered = hover_pos.is_some_and(|(hx, hy)| rect.contains(hx, hy));
                    if hovered {
                        draw_menu_accent_pill(&mut pm, rect.x, rect.y, rect.w, rect.h, 9.0);
                    }
                    let title = if d.label.is_empty() {
                        format!("{}  ({})", d.root, d.kind_label)
                    } else {
                        format!("{}  {}", d.root, d.label)
                    };
                    let space = format!("{:.1} GB free / {:.0} GB", d.free_gb, d.total_gb);
                    let tcol = if hovered { white_fg } else { fg };
                    let scol = if hovered { [240, 246, 255, 232] } else { muted };
                    text.draw_truncated(&mut pm, &title, rect.x + 10.0, rect.y + 15.0, rect.w - 122.0, 12.8, true, tcol, shadow || hovered);
                    let sw = text.measure_width(&space, 11.0, false);
                    text.draw(&mut pm, &space, rect.x + rect.w - sw - 10.0, rect.y + 15.0, 11.0, false, scol, false);

                    let bar_x = rect.x + 10.0;
                    let bar_y = rect.y + 26.0;
                    let bar_w = rect.w - 20.0;
                    let used_ratio = ((d.total_gb - d.free_gb) / d.total_gb.max(0.01)).clamp(0.0, 1.0) as f32;
                    draw_pill_highlight(&mut pm, bar_x, bar_y, bar_w, 4.0, 2.0, cfg.dark_glass || hovered, 0.24);
                    if let Some(fill_p) = rounded_rect_path(bar_x, bar_y, (bar_w * used_ratio).max(5.0), 4.0, 2.0) {
                        let mut fp = Paint::default();
                        fp.anti_alias = true;
                        fp.set_color(if used_ratio > 0.88 && !hovered {
                            Color::from_rgba8(248, 118, 92, 245)
                        } else {
                            Color::from_rgba8(255, 255, 255, 242)
                        });
                        pm.fill_path(&fill_p, &fp, FillRule::Winding, Transform::identity(), None);
                    }

                    hits.push(PopoverHit {
                        rect,
                        action: PopoverAction::OpenDrive(d.root.clone()),
                    });
                    ry += 44.0;
                }
            }
        }
        PopoverKind::Window => {
            text.draw(&mut pm, "Open Windows", px + 16.0, py + 23.0, 12.0, true, muted, shadow);
            let mut ry = py + 32.0;
            if running.is_empty() {
                text.draw(&mut pm, "No open windows", px + 16.0, ry + 17.0, 12.6, false, muted, false);
                ry += 28.0;
            } else {
                for rw in running.iter().take(8) {
                    let rect = HitRect {
                        x: px + 6.0,
                        y: ry,
                        w: panel_w - 12.0,
                        h: 26.0,
                    };
                    let hovered = hover_pos.is_some_and(|(hx, hy)| rect.contains(hx, hy));
                    if hovered {
                        draw_menu_accent_pill(&mut pm, rect.x, rect.y, rect.w, rect.h, 8.0);
                    }
                    if rw.is_foreground {
                        if let Some(dot) = PathBuilder::from_circle(rect.x + 11.0, rect.y + 13.0, 2.5) {
                            let mut dp = Paint::default();
                            dp.anti_alias = true;
                            dp.set_color(Color::from_rgba8(255, 255, 255, 245));
                            pm.fill_path(&dot, &dp, FillRule::Winding, Transform::identity(), None);
                        }
                    }
                    let col = if hovered { white_fg } else { fg };
                    text.draw_truncated(
                        &mut pm,
                        &rw.title,
                        rect.x + 20.0,
                        rect.y + 17.5,
                        rect.w - 28.0,
                        12.6,
                        rw.is_foreground,
                        col,
                        shadow || hovered,
                    );
                    hits.push(PopoverHit {
                        rect,
                        action: PopoverAction::FocusWindow(rw.hwnd),
                    });
                    ry += 28.0;
                }
            }
            draw_separator(&mut pm, px + 14.0, ry + 4.0, panel_w - 28.0, cfg.dark_glass);
            ry += 12.0;
            for (label, action) in [
                ("Show Desktop", PopoverAction::ShowDesktop),
                (
                    if cfg.hide_classic_taskbar {
                        "Show Classic Taskbar"
                    } else {
                        "Hide Classic Taskbar"
                    },
                    PopoverAction::ToggleClassicTaskbar,
                ),
            ] {
                let rect = HitRect {
                    x: px + 6.0,
                    y: ry,
                    w: panel_w - 12.0,
                    h: 26.0,
                };
                let hovered = hover_pos.is_some_and(|(hx, hy)| rect.contains(hx, hy));
                if hovered {
                    draw_menu_accent_pill(&mut pm, rect.x, rect.y, rect.w, rect.h, 8.0);
                }
                let col = if hovered { white_fg } else { fg };
                text.draw(&mut pm, label, rect.x + 10.0, rect.y + 17.5, 12.8, false, col, shadow || hovered);
                hits.push(PopoverHit { rect, action });
                ry += 28.0;
            }
        }
        PopoverKind::Power => {
            text.draw(&mut pm, "Power", px + 14.0, py + 23.0, 12.0, true, muted, shadow);
            draw_separator(&mut pm, px + 12.0, py + 32.0, panel_w - 24.0, cfg.dark_glass);
            let rows = [
                ("Restart...", PopoverAction::Reboot, fg),
                ("Shut Down...", PopoverAction::Shutdown, [255, 168, 162, 255]),
                ("Show Classic Taskbar", PopoverAction::ToggleClassicTaskbar, fg),
            ];
            let mut ry = py + 39.0;
            for (label, action, base_col) in rows {
                let rect = HitRect {
                    x: px + 6.0,
                    y: ry,
                    w: panel_w - 12.0,
                    h: 27.0,
                };
                let hovered = hover_pos.is_some_and(|(hx, hy)| rect.contains(hx, hy));
                if hovered {
                    draw_menu_accent_pill(&mut pm, rect.x, rect.y, rect.w, rect.h, 8.0);
                }
                let col = if hovered { white_fg } else { base_col };
                text.draw(&mut pm, label, rect.x + 10.0, rect.y + 18.0, 12.8, false, col, shadow || hovered);
                hits.push(PopoverHit { rect, action });
                ry += 29.0;
            }
        }
        PopoverKind::ControlCenter => unreachable!(),
    }

    PopoverRenderOutput {
        pixmap: pm,
        win_x,
        win_y,
        hits,
        slider_rect: None,
    }
}

fn render_floating_control_center(
    screen_w: i32,
    backdrop: &WallpaperBackdrop,
    text: &mut TextRenderer,
    cfg: &ShellConfig,
    mem: &MemoryInfo,
    hover_pos: Option<(f32, f32)>,
    dragging_slider: bool,
    fg: [u8; 4],
    muted: [u8; 4],
    shadow: bool,
) -> PopoverRenderOutput {
    let pad = 18.0f32;
    let cell = 64.0f32;
    let g = 12.0f32;
    let col2 = cell * 2.0 + g;
    let total_w = cell * 4.0 + g * 3.0;
    let total_h = cell * 5.0 + g * 5.0 + 28.0;

    let win_w = (total_w + pad * 2.0).ceil() as i32;
    let win_h = (total_h + pad * 2.0).ceil() as i32;
    let win_x = (screen_w - win_w - 2).max(4);
    let win_y = BAR_H - pad as i32 + 10;

    let mut pm = Pixmap::new(win_w as u32, win_h as u32).expect("cc pixmap");
    let ox = pad;
    let oy = pad;
    let gi = (cfg.glass_intensity * 1.05).clamp(0.14, 0.96);
    let mut hits = Vec::new();
    let fg_c = Color::from_rgba8(fg[0], fg[1], fg[2], fg[3]);

    let left_pills = [
        (
            HitRect { x: ox, y: oy, w: col2, h: cell },
            "Network",
            "PENetwork",
            true,
            0u8,
            PopoverAction::Launch {
                exe: r"X:\Program Files\PENetwork\PENetwork.exe".into(),
                args: String::new(),
            },
        ),
        (
            HitRect { x: ox, y: oy + cell + g, w: col2, h: cell },
            "Icons",
            cfg.icon_style.label(),
            true,
            1u8,
            PopoverAction::CycleIconStyle,
        ),
        (
            HitRect { x: ox, y: oy + (cell + g) * 2.0, w: col2, h: cell },
            "Auto-Hide",
            if cfg.auto_hide_dock { "On" } else { "Off" },
            cfg.auto_hide_dock,
            2u8,
            PopoverAction::ToggleAutoHide,
        ),
    ];

    for (rect, title, sub, active, glyph_kind, action) in left_pills {
        let light = rect.local_norm(hover_pos);
        draw_liquid_glass_panel(
            &mut pm,
            backdrop,
            win_x,
            win_y,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            cell * 0.5,
            gi,
            cfg.dark_glass,
            true,
            if light.is_some() { 0.40 } else { 0.0 },
            light,
        );
        let cx = rect.x + 30.0;
        let cy = rect.y + cell * 0.5;
        if active {
            draw_circle_badge(&mut pm, cx, cy, 19.0, [255, 255, 255, 250]);
        }
        let icon_c = if active {
            Color::from_rgba8(14, 118, 255, 255)
        } else {
            fg_c
        };
        match glyph_kind {
            0 => draw_wifi_glyph(&mut pm, cx - 8.5, cy - 8.0, 17.0, icon_c),
            1 => draw_layers_glyph(&mut pm, cx - 8.5, cy - 8.5, 17.0, icon_c),
            _ => draw_dock_glyph(&mut pm, cx - 9.5, cy - 9.0, 19.0, icon_c),
        }
        text.draw(&mut pm, title, rect.x + 56.0, rect.y + 29.0, 13.2, true, fg, shadow);
        text.draw(&mut pm, sub, rect.x + 56.0, rect.y + 46.0, 11.4, false, muted, false);
        hits.push(PopoverHit { rect, action });
    }

    let rx = ox + col2 + g;
    let sys_card = HitRect {
        x: rx,
        y: oy,
        w: col2,
        h: col2,
    };
    let sys_light = sys_card.local_norm(hover_pos);
    draw_liquid_glass_panel(
        &mut pm,
        backdrop,
        win_x,
        win_y,
        sys_card.x,
        sys_card.y,
        sys_card.w,
        sys_card.h,
        28.0,
        gi,
        cfg.dark_glass,
        true,
        0.0,
        sys_light,
    );
    draw_pill_highlight(&mut pm, sys_card.x + 15.0, sys_card.y + 14.0, 42.0, 42.0, 12.0, true, 0.16);
    draw_golden_gate_mark(&mut pm, sys_card.x + 23.0, sys_card.y + 22.0, 26.0, fg_c);
    text.draw(&mut pm, "GoldenPE", sys_card.x + 15.0, sys_card.y + 76.0, 13.5, true, fg, shadow);
    let ram_lbl = if mem.total_gb > 0.1 {
        format!("RAM {:.1} / {:.0} GB", mem.used_gb, mem.total_gb)
    } else {
        "Win11 Rescue".into()
    };
    text.draw(&mut pm, &ram_lbl, sys_card.x + 15.0, sys_card.y + 92.0, 11.2, false, muted, false);
    let used_r = if mem.total_gb > 0.1 {
        (mem.used_gb / mem.total_gb).clamp(0.06, 1.0)
    } else {
        0.16
    };
    draw_pill_highlight(&mut pm, sys_card.x + 15.0, sys_card.y + 100.0, col2 - 30.0, 3.0, 1.5, true, 0.22);
    if let Some(mf) = rounded_rect_path(
        sys_card.x + 15.0,
        sys_card.y + 100.0,
        ((col2 - 30.0) * used_r).max(6.0),
        3.0,
        1.5,
    ) {
        let mut mp = Paint::default();
        mp.anti_alias = true;
        mp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.94).unwrap());
        pm.fill_path(&mf, &mp, FillRule::Winding, Transform::identity(), None);
    }

    let btn_y = sys_card.y + 108.0;
    let btn_w = 34.0;
    let btn_h = 26.0;
    let btn_gap = 6.0;
    let btn_start = sys_card.x + (col2 - (btn_w * 3.0 + btn_gap * 2.0)) * 0.5;
    for (idx, action) in [
        PopoverAction::OpenFinder(None),
        PopoverAction::Launch {
            exe: r"X:\Program Files\WinNTSetup\WinNTSetup_x64.exe".into(),
            args: String::new(),
        },
        PopoverAction::OpenActivityMonitor,
    ]
    .into_iter()
    .enumerate()
    {
        let br = HitRect {
            x: btn_start + idx as f32 * (btn_w + btn_gap),
            y: btn_y,
            w: btn_w,
            h: btn_h,
        };
        if hover_pos.is_some_and(|(hx, hy)| br.contains(hx, hy)) {
            draw_pill_highlight(&mut pm, br.x, br.y, br.w, br.h, 13.0, true, 0.22);
        }
        let gx = br.x + (btn_w - 17.0) * 0.5;
        let gy = br.y + (btn_h - 17.0) * 0.5;
        match idx {
            0 => draw_folder_glyph(&mut pm, gx, gy, 17.0, fg_c),
            1 => draw_install_glyph(&mut pm, gx, gy, 17.0, fg_c),
            _ => draw_activity_glyph(&mut pm, gx, gy, 17.0, fg_c),
        }
        hits.push(PopoverHit { rect: br, action });
    }

    let r3_y = oy + (cell + g) * 2.0;
    let c_search = HitRect { x: rx, y: r3_y, w: cell, h: cell };
    let c_classic = HitRect { x: rx + cell + g, y: r3_y, w: cell, h: cell };
    for (rect, is_search, active, action) in [
        (
            c_search,
            true,
            false,
            PopoverAction::Launch {
                exe: r"X:\Program Files\Gonavo\Gonavo.exe".into(),
                args: String::new(),
            },
        ),
        (
            c_classic,
            false,
            !cfg.hide_classic_taskbar,
            PopoverAction::ToggleClassicTaskbar,
        ),
    ] {
        let light = rect.local_norm(hover_pos);
        draw_liquid_glass_panel(
            &mut pm,
            backdrop,
            win_x,
            win_y,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            cell * 0.5,
            gi,
            cfg.dark_glass,
            true,
            if light.is_some() { 0.42 } else if active { 0.35 } else { 0.0 },
            light,
        );
        if is_search {
            draw_search_glyph(&mut pm, rect.x + 22.0, rect.y + 22.0, 20.0, fg_c);
        } else {
            draw_layers_glyph(&mut pm, rect.x + 22.0, rect.y + 22.0, 20.0, fg_c);
        }
        hits.push(PopoverHit { rect, action });
    }

    let r4_y = oy + (cell + g) * 3.0;
    let r4_theme = HitRect { x: ox, y: r4_y, w: cell, h: cell };
    let r4_drives = HitRect { x: ox + cell + g, y: r4_y, w: cell, h: cell };
    let r4_term = HitRect { x: rx, y: r4_y, w: col2, h: cell };

    draw_contrast_moon(&mut pm, r4_theme.x + cell * 0.5, r4_theme.y + cell * 0.5, cell * 0.5, cfg.dark_glass);
    hits.push(PopoverHit {
        rect: r4_theme,
        action: PopoverAction::ToggleDarkGlass,
    });

    let drv_light = r4_drives.local_norm(hover_pos);
    draw_liquid_glass_panel(
        &mut pm,
        backdrop,
        win_x,
        win_y,
        r4_drives.x,
        r4_drives.y,
        r4_drives.w,
        r4_drives.h,
        cell * 0.5,
        gi,
        cfg.dark_glass,
        true,
        if drv_light.is_some() { 0.42 } else { 0.0 },
        drv_light,
    );
    draw_drive_glyph(&mut pm, r4_drives.x + 21.0, r4_drives.y + 21.0, 22.0, fg_c);
    hits.push(PopoverHit {
        rect: r4_drives,
        action: PopoverAction::SwitchPopover(PopoverKind::Drives),
    });

    let term_light = r4_term.local_norm(hover_pos);
    draw_liquid_glass_panel(
        &mut pm,
        backdrop,
        win_x,
        win_y,
        r4_term.x,
        r4_term.y,
        r4_term.w,
        r4_term.h,
        cell * 0.5,
        gi,
        cfg.dark_glass,
        true,
        if term_light.is_some() { 0.42 } else { 0.0 },
        term_light,
    );
    text.draw(&mut pm, ">_", r4_term.x + 24.0, r4_term.y + 37.0, 16.0, true, fg, shadow);
    text.draw(&mut pm, "Terminal", r4_term.x + 56.0, r4_term.y + 37.0, 13.5, true, fg, shadow);
    hits.push(PopoverHit {
        rect: r4_term,
        action: PopoverAction::Launch {
            exe: "cmd.exe".into(),
            args: String::new(),
        },
    });

    let r5_y = oy + (cell + g) * 4.0;
    let slider_pill = HitRect {
        x: ox,
        y: r5_y,
        w: total_w,
        h: cell,
    };
    let sl_light = slider_pill.local_norm(hover_pos);
    draw_liquid_glass_panel(
        &mut pm,
        backdrop,
        win_x,
        win_y,
        slider_pill.x,
        slider_pill.y,
        slider_pill.w,
        slider_pill.h,
        cell * 0.5,
        gi,
        cfg.dark_glass,
        true,
        0.0,
        sl_light,
    );
    text.draw(&mut pm, "Liquid Glass", slider_pill.x + 20.0, slider_pill.y + 24.0, 12.6, true, fg, shadow);
    let pct_s = format!("{}%", (cfg.glass_intensity * 100.0).round() as i32);
    let pw = text.measure_width(&pct_s, 11.5, false);
    text.draw(&mut pm, &pct_s, slider_pill.x + slider_pill.w - pw - 20.0, slider_pill.y + 24.0, 11.5, false, muted, false);

    let rail_y = slider_pill.y + 43.0;
    let rail_x = slider_pill.x + 38.0;
    let rail_w = slider_pill.w - 76.0;
    draw_sun_glyph(&mut pm, slider_pill.x + 22.0, rail_y, 5.5, Color::from_rgba(1.0, 1.0, 1.0, 0.76).unwrap());
    draw_sun_glyph(&mut pm, slider_pill.x + slider_pill.w - 22.0, rail_y, 7.2, Color::from_rgba(1.0, 1.0, 1.0, 0.98).unwrap());

    if let Some(bg_rail) = rounded_rect_path(rail_x, rail_y - 2.0, rail_w, 4.0, 2.0) {
        let mut bp = Paint::default();
        bp.anti_alias = true;
        bp.set_color(Color::from_rgba(0.0, 0.0, 0.0, 0.34).unwrap());
        pm.fill_path(&bg_rail, &bp, FillRule::Winding, Transform::identity(), None);
    }
    let fill_w = (rail_w * cfg.glass_intensity).clamp(4.0, rail_w);
    if let Some(fg_rail) = rounded_rect_path(rail_x, rail_y - 2.0, fill_w, 4.0, 2.0) {
        let mut fp = Paint::default();
        fp.anti_alias = true;
        fp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.98).unwrap());
        pm.fill_path(&fg_rail, &fp, FillRule::Winding, Transform::identity(), None);
    }
    let knob_cx = rail_x + fill_w;
    let (kw, kh) = if dragging_slider { (25.0f32, 20.0f32) } else { (20.0f32, 16.0f32) };
    if dragging_slider {
        draw_liquid_glass_panel(
            &mut pm,
            backdrop,
            win_x,
            win_y,
            knob_cx - kw * 0.5,
            rail_y - kh * 0.5,
            kw,
            kh,
            kh * 0.5,
            0.92,
            false,
            true,
            0.25,
            None,
        );
    } else {
        if let Some(ksh) = rounded_rect_path(knob_cx - kw * 0.5, rail_y - kh * 0.5 + 1.5, kw, kh, kh * 0.5) {
            let mut sp = Paint::default();
            sp.anti_alias = true;
            sp.set_color(Color::from_rgba(0.0, 0.0, 0.0, 0.24).unwrap());
            pm.fill_path(&ksh, &sp, FillRule::Winding, Transform::identity(), None);
        }
        if let Some(knob) = rounded_rect_path(knob_cx - kw * 0.5, rail_y - kh * 0.5, kw, kh, kh * 0.5) {
            let mut kp = Paint::default();
            kp.anti_alias = true;
            kp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.99).unwrap());
            pm.fill_path(&knob, &kp, FillRule::Winding, Transform::identity(), None);
        }
    }

    let slider_hit = HitRect {
        x: rail_x - 10.0,
        y: rail_y - 14.0,
        w: rail_w + 20.0,
        h: 28.0,
    };
    hits.push(PopoverHit {
        rect: slider_hit,
        action: PopoverAction::SetGlassSlider,
    });

    let pwr_y = r5_y + cell + g;
    let pwr_w = 108.0f32;
    let pwr_gap = 10.0f32;
    let pwr_start = ox + (total_w - (pwr_w * 2.0 + pwr_gap)) * 0.5;
    for (rect, label, col, action) in [
        (
            HitRect { x: pwr_start, y: pwr_y, w: pwr_w, h: 26.0 },
            "Restart",
            fg,
            PopoverAction::Reboot,
        ),
        (
            HitRect { x: pwr_start + pwr_w + pwr_gap, y: pwr_y, w: pwr_w, h: 26.0 },
            "Shut Down",
            fg,
            PopoverAction::Shutdown,
        ),
    ] {
        let light = rect.local_norm(hover_pos);
        draw_liquid_glass_panel(
            &mut pm,
            backdrop,
            win_x,
            win_y,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            13.0,
            gi,
            cfg.dark_glass,
            true,
            if light.is_some() { 0.42 } else { 0.0 },
            light,
        );
        let lw = text.measure_width(label, 11.8, true);
        text.draw(
            &mut pm,
            label,
            rect.x + ((rect.w - lw) * 0.5).max(4.0),
            rect.y + 17.2,
            11.8,
            true,
            col,
            shadow,
        );
        hits.push(PopoverHit { rect, action });
    }

    PopoverRenderOutput {
        pixmap: pm,
        win_x,
        win_y,
        hits,
        slider_rect: Some(HitRect {
            x: rail_x,
            y: rail_y - 12.0,
            w: rail_w,
            h: 24.0,
        }),
    }
}

fn draw_separator(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, dark_glass: bool) {
    if let Some(p) = rounded_rect_path(x, y, w, 1.0, 0.5) {
        let mut paint = Paint::default();
        paint.set_color(if dark_glass {
            Color::from_rgba(1.0, 1.0, 1.0, 0.18).unwrap()
        } else {
            Color::from_rgba(0.0, 0.0, 0.0, 0.14).unwrap()
        });
        pixmap.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}
