use crate::config::{IconKind, IconStyle};
use crate::sysinfo::to_wide;
use image::imageops::FilterType;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, LinearGradient, Mask, Paint,
    PathBuilder, Pixmap, PixmapPaint, Point, Rect, SpreadMode, Stroke, Transform,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::Shell::ExtractIconExW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

pub struct WallpaperBackdrop {
    pub screen_w: u32,
    pub screen_h: u32,
    pub raw_rgb: Vec<u8>,
    half_w: u32,
    half_h: u32,
    soft_rgbx: Vec<u8>,
    deep_rgbx: Vec<u8>,
    mixed_cache: RefCell<Vec<(u8, Vec<u8>)>>,
}

impl WallpaperBackdrop {
    pub fn load(path: Option<&str>, screen_w: u32, screen_h: u32) -> Self {
        let w = screen_w.max(64);
        let h = screen_h.max(64);
        let raw_rgb = path
            .and_then(|p| {
                if !p.is_empty() && Path::new(p).exists() {
                    image::open(p).ok()
                } else {
                    None
                }
            })
            .map(|img| {
                let cropped = img.resize_to_fill(w, h, FilterType::Triangle);
                cropped.to_rgb8().into_raw()
            })
            .unwrap_or_else(|| fallback_golden_gate_gradient(w, h));

        let half_w = (w / 2).max(32);
        let half_h = (h / 2).max(32);
        let mut soft = downsample_rgb(&raw_rgb, w, h, half_w, half_h);
        let mut scratch = vec![0u8; soft.len()];
        let mut col_sum = vec![0u32; half_w as usize * 3];
        box_blur_rgb(&mut soft, &mut scratch, &mut col_sum, half_w as usize, half_h as usize, 5);
        box_blur_rgb(&mut soft, &mut scratch, &mut col_sum, half_w as usize, half_h as usize, 5);
        box_blur_rgb(&mut soft, &mut scratch, &mut col_sum, half_w as usize, half_h as usize, 4);

        let mut deep = soft.clone();
        box_blur_rgb(&mut deep, &mut scratch, &mut col_sum, half_w as usize, half_h as usize, 10);
        box_blur_rgb(&mut deep, &mut scratch, &mut col_sum, half_w as usize, half_h as usize, 9);

        let soft_rgbx = rgb_to_rgbx(&soft);
        let deep_rgbx = rgb_to_rgbx(&deep);

        Self {
            screen_w: w,
            screen_h: h,
            raw_rgb,
            half_w,
            half_h,
            soft_rgbx,
            deep_rgbx,
            mixed_cache: RefCell::new(Vec::with_capacity(4)),
        }
    }

    fn ensure_mixed_index(&self, mix_key: u8) -> usize {
        let mut cache = self.mixed_cache.borrow_mut();
        if let Some(pos) = cache.iter().position(|(k, _)| *k == mix_key) {
            return pos;
        }
        let m = ((mix_key as u32) * 256 + 50) / 100;
        let inv = 256 - m;
        let mut out = vec![0u8; self.soft_rgbx.len()];
        for ((d, s), o) in self
            .deep_rgbx
            .chunks_exact(4)
            .zip(self.soft_rgbx.chunks_exact(4))
            .zip(out.chunks_exact_mut(4))
        {
            o[0] = ((s[0] as u32 * inv + d[0] as u32 * m + 128) >> 8) as u8;
            o[1] = ((s[1] as u32 * inv + d[1] as u32 * m + 128) >> 8) as u8;
            o[2] = ((s[2] as u32 * inv + d[2] as u32 * m + 128) >> 8) as u8;
            o[3] = 0;
        }
        if cache.len() >= 4 {
            cache.remove(0);
        }
        cache.push((mix_key, out));
        cache.len() - 1
    }

    fn with_mixed_pair<F: FnOnce(&[u8], &[u8])>(&self, deep_mix: f32, bevel_mix: f32, f: F) {
        let k_int = (deep_mix.clamp(0.0, 1.0) * 100.0).round() as u8;
        let k_bev = (bevel_mix.clamp(0.0, 1.0) * 100.0).round() as u8;
        if k_int <= 1 && k_bev <= 1 {
            f(&self.soft_rgbx, &self.soft_rgbx);
            return;
        }
        if k_int > 1 {
            let _ = self.ensure_mixed_index(k_int);
        }
        if k_bev > 1 {
            let _ = self.ensure_mixed_index(k_bev);
        }
        let cache = self.mixed_cache.borrow();
        let int_buf = if k_int <= 1 {
            self.soft_rgbx.as_slice()
        } else {
            cache
                .iter()
                .find(|(k, _)| *k == k_int)
                .map(|(_, v)| v.as_slice())
                .unwrap_or(self.soft_rgbx.as_slice())
        };
        let bev_buf = if k_bev <= 1 {
            self.soft_rgbx.as_slice()
        } else {
            cache
                .iter()
                .find(|(k, _)| *k == k_bev)
                .map(|(_, v)| v.as_slice())
                .unwrap_or(self.soft_rgbx.as_slice())
        };
        f(int_buf, bev_buf);
    }

    pub fn render_full_wallpaper_pixmap(&self) -> Pixmap {
        let mut pm = Pixmap::new(self.screen_w, self.screen_h).expect("wallpaper pixmap");
        let dst = pm.data_mut();
        for (d, s) in dst.chunks_exact_mut(4).zip(self.raw_rgb.chunks_exact(3)) {
            d[0] = s[0];
            d[1] = s[1];
            d[2] = s[2];
            d[3] = 255;
        }
        pm
    }
}

fn rgb_to_rgbx(rgb: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; (rgb.len() / 3) * 4];
    for (s, d) in rgb.chunks_exact(3).zip(out.chunks_exact_mut(4)) {
        d[0] = s[0];
        d[1] = s[1];
        d[2] = s[2];
        d[3] = 0;
    }
    out
}

#[inline(always)]
fn sample_rgbx_bilinear(buf: &[u8], w: usize, max_x: f32, max_y: f32, sx: f32, sy: f32) -> [f32; 3] {
    let fx = (sx * 0.5).clamp(0.0, max_x);
    let fy = (sy * 0.5).clamp(0.0, max_y);
    let x0 = fx as usize;
    let y0 = fy as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(max_y as usize);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let itx = 1.0 - tx;
    let ity = 1.0 - ty;

    let r0 = y0 * w;
    let r1 = y1 * w;
    let i00 = (r0 + x0) << 2;
    let i10 = (r0 + x1) << 2;
    let i01 = (r1 + x0) << 2;
    let i11 = (r1 + x1) << 2;

    let w00 = itx * ity;
    let w10 = tx * ity;
    let w01 = itx * ty;
    let w11 = tx * ty;

    unsafe {
        let r = *buf.get_unchecked(i00) as f32 * w00
            + *buf.get_unchecked(i10) as f32 * w10
            + *buf.get_unchecked(i01) as f32 * w01
            + *buf.get_unchecked(i11) as f32 * w11;
        let g = *buf.get_unchecked(i00 + 1) as f32 * w00
            + *buf.get_unchecked(i10 + 1) as f32 * w10
            + *buf.get_unchecked(i01 + 1) as f32 * w01
            + *buf.get_unchecked(i11 + 1) as f32 * w11;
        let b = *buf.get_unchecked(i00 + 2) as f32 * w00
            + *buf.get_unchecked(i10 + 2) as f32 * w10
            + *buf.get_unchecked(i01 + 2) as f32 * w01
            + *buf.get_unchecked(i11 + 2) as f32 * w11;
        [r, g, b]
    }
}

#[inline(always)]
fn sample_rgbx_channel(
    buf: &[u8],
    w: usize,
    max_x: f32,
    max_y: f32,
    sx: f32,
    sy: f32,
    ch: usize,
) -> f32 {
    let fx = (sx * 0.5).clamp(0.0, max_x);
    let fy = (sy * 0.5).clamp(0.0, max_y);
    let x0 = fx as usize;
    let y0 = fy as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(max_y as usize);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let itx = 1.0 - tx;
    let ity = 1.0 - ty;

    let r0 = y0 * w;
    let r1 = y1 * w;
    let i00 = ((r0 + x0) << 2) + ch;
    let i10 = ((r0 + x1) << 2) + ch;
    let i01 = ((r1 + x0) << 2) + ch;
    let i11 = ((r1 + x1) << 2) + ch;

    unsafe {
        (*buf.get_unchecked(i00) as f32 * itx + *buf.get_unchecked(i10) as f32 * tx) * ity
            + (*buf.get_unchecked(i01) as f32 * itx + *buf.get_unchecked(i11) as f32 * tx) * ty
    }
}

fn fallback_golden_gate_gradient(w: u32, h: u32) -> Vec<u8> {
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    for y in 0..h {
        let t = y as f32 / (h.max(1) - 1).max(1) as f32;
        let (r, g, b) = if t < 0.55 {
            let k = t / 0.55;
            (lerp(96.0, 224.0, k), lerp(132.0, 178.0, k), lerp(176.0, 146.0, k))
        } else {
            let k = (t - 0.55) / 0.45;
            (lerp(224.0, 74.0, k), lerp(178.0, 88.0, k), lerp(146.0, 108.0, k))
        };
        for x in 0..w {
            let idx = ((y * w + x) * 3) as usize;
            rgb[idx] = r as u8;
            rgb[idx + 1] = g as u8;
            rgb[idx + 2] = b as u8;
        }
    }
    rgb
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn grain_noise(x: i32, y: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393).wrapping_add((y as u32).wrapping_mul(668_265_263));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    n ^= n >> 16;
    ((n & 0xFF) as f32 / 255.0) - 0.5
}

fn downsample_rgb(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 3) as usize];
    for y in 0..dh {
        let sy = ((y as u64 * sh as u64) / dh as u64).min(sh as u64 - 1) as usize;
        for x in 0..dw {
            let sx = ((x as u64 * sw as u64) / dw as u64).min(sw as u64 - 1) as usize;
            let si = (sy * sw as usize + sx) * 3;
            let di = (y as usize * dw as usize + x as usize) * 3;
            out[di] = src[si];
            out[di + 1] = src[si + 1];
            out[di + 2] = src[si + 2];
        }
    }
    out
}

fn box_blur_rgb(
    buf: &mut [u8],
    tmp: &mut [u8],
    col_sum: &mut [u32],
    w: usize,
    h: usize,
    radius: usize,
) {
    if w == 0 || h == 0 || radius == 0 {
        return;
    }
    let span = (2 * radius + 1) as u32;
    let inv_span = ((1u32 << 16) + span / 2) / span;
    let row_bytes = w * 3;
    let w_last = w - 1;
    let h_last = h - 1;

    for y in 0..h {
        let row = y * row_bytes;
        let first_r = buf[row] as u32;
        let first_g = buf[row + 1] as u32;
        let first_b = buf[row + 2] as u32;
        let mut sr = first_r * (radius as u32 + 1);
        let mut sg = first_g * (radius as u32 + 1);
        let mut sb = first_b * (radius as u32 + 1);
        for k in 1..=radius {
            let x = k.min(w_last);
            let idx = row + x * 3;
            sr += buf[idx] as u32;
            sg += buf[idx + 1] as u32;
            sb += buf[idx + 2] as u32;
        }
        for x in 0..w {
            let di = row + x * 3;
            tmp[di] = ((sr * inv_span + 32768) >> 16) as u8;
            tmp[di + 1] = ((sg * inv_span + 32768) >> 16) as u8;
            tmp[di + 2] = ((sb * inv_span + 32768) >> 16) as u8;
            let ox = x.saturating_sub(radius);
            let ix = (x + radius + 1).min(w_last);
            let oi = row + ox * 3;
            let ii = row + ix * 3;
            sr = sr + buf[ii] as u32 - buf[oi] as u32;
            sg = sg + buf[ii + 1] as u32 - buf[oi + 1] as u32;
            sb = sb + buf[ii + 2] as u32 - buf[oi + 2] as u32;
        }
    }

    let r_plus_1 = radius as u32 + 1;
    for i in 0..row_bytes {
        col_sum[i] = tmp[i] as u32 * r_plus_1;
    }
    for k in 1..=radius {
        let y = k.min(h_last);
        let src = &tmp[y * row_bytes..(y + 1) * row_bytes];
        for (acc, &v) in col_sum.iter_mut().zip(src.iter()) {
            *acc += v as u32;
        }
    }

    for y in 0..h {
        let dst = &mut buf[y * row_bytes..(y + 1) * row_bytes];
        for (d, &acc) in dst.iter_mut().zip(col_sum.iter()) {
            *d = ((acc * inv_span + 32768) >> 16) as u8;
        }
        let oy = y.saturating_sub(radius);
        let iy = (y + radius + 1).min(h_last);
        let out_row = &tmp[oy * row_bytes..(oy + 1) * row_bytes];
        let in_row = &tmp[iy * row_bytes..(iy + 1) * row_bytes];
        for ((acc, &inv_v), &out_v) in col_sum
            .iter_mut()
            .zip(in_row.iter())
            .zip(out_row.iter())
        {
            *acc = *acc + inv_v as u32 - out_v as u32;
        }
    }
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let mut pb = PathBuilder::new();
    if r <= 0.01 {
        pb.push_rect(Rect::from_xywh(x, y, w, h)?);
        return pb.finish();
    }
    let k = r * 0.55228475;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn squircle_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let min_side = w.min(h);
    if min_side <= 0.0 {
        return None;
    }
    let r = r.min(min_side * 0.5).max(0.0);
    if r >= min_side * 0.46 || r <= 1.0 {
        return rounded_rect_path(x, y, w, h, r);
    }
    let p = (r * 1.48).min(min_side * 0.5);
    let c1 = p * 0.46;
    let c2 = r * 0.14;
    let mut pb = PathBuilder::new();
    pb.move_to(x + p, y);
    pb.line_to(x + w - p, y);
    pb.cubic_to(x + w - c1, y, x + w - c2, y + c2, x + w, y + p);
    pb.line_to(x + w, y + h - p);
    pb.cubic_to(x + w, y + h - c1, x + w - c2, y + h - c2, x + w - p, y + h);
    pb.line_to(x + p, y + h);
    pb.cubic_to(x + c1, y + h, x + c2, y + h - c2, x, y + h - p);
    pb.line_to(x, y + p);
    pb.cubic_to(x, y + c1, x + c2, y + c2, x + p, y);
    pb.close();
    pb.finish()
}

#[inline(always)]
fn sdf_and_normal(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    inner_w: f32,
    inner_h: f32,
    r: f32,
) -> (f32, f32, f32) {
    let dx = px - cx;
    let dy = py - cy;
    let qx = dx.abs() - inner_w;
    let qy = dy.abs() - inner_h;
    if qx > 0.0 && qy > 0.0 {
        let len = (qx * qx + qy * qy).sqrt();
        let inv = 1.0 / len.max(0.0001);
        let nx = if dx >= 0.0 { qx * inv } else { -qx * inv };
        let ny = if dy >= 0.0 { qy * inv } else { -qy * inv };
        (len - r, nx, ny)
    } else if qx > qy {
        (qx - r, if dx >= 0.0 { 1.0 } else { -1.0 }, 0.0)
    } else {
        (qy - r, 0.0, if dy >= 0.0 { 1.0 } else { -1.0 })
    }
}

#[inline(always)]
fn boost_vibrance(rgb: [f32; 3], sat: f32) -> [f32; 3] {
    let luma = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
    [
        (luma + (rgb[0] - luma) * sat).clamp(0.0, 255.0),
        (luma + (rgb[1] - luma) * sat).clamp(0.0, 255.0),
        (luma + (rgb[2] - luma) * sat).clamp(0.0, 255.0),
    ]
}

pub fn draw_menubar_backdrop(
    pixmap: &mut Pixmap,
    backdrop: &WallpaperBackdrop,
    intensity: f32,
    dark_glass: bool,
) {
    let w = pixmap.width() as f32;
    let h = pixmap.height() as f32;
    let intensity = intensity.clamp(0.0, 1.0);

    if intensity < 0.25 {
        let solid_t = ((0.25 - intensity) / 0.25).clamp(0.0, 1.0);
        draw_liquid_glass_panel(
            pixmap,
            backdrop,
            0,
            0,
            0.0,
            0.0,
            w,
            h,
            0.0,
            lerp(0.55, 0.05, solid_t),
            dark_glass,
            false,
            0.0,
            None,
        );
        return;
    }

    if let Some(rect_p) = rounded_rect_path(0.0, 0.0, w, h, 0.0) {
        let mut paint = Paint::default();
        let top_a = if dark_glass { 0.16 } else { 0.10 };
        let c = if dark_glass { (6, 8, 14) } else { (255, 255, 255) };
        if let Some(grad) = LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(0.0, h),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(c.0, c.1, c.2, (top_a * 255.0) as u8)),
                GradientStop::new(1.0, Color::from_rgba8(c.0, c.1, c.2, 0)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            paint.shader = grad;
            pixmap.fill_path(&rect_p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

pub fn draw_liquid_glass_panel(
    pixmap: &mut Pixmap,
    backdrop: &WallpaperBackdrop,
    screen_origin_x: i32,
    screen_origin_y: i32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    intensity: f32,
    dark_glass: bool,
    shadow: bool,
    hover_boost: f32,
    light_norm: Option<(f32, f32)>,
) {
    let intensity = intensity.clamp(0.0, 1.0);
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);

    if shadow {
        for layer in [
            (20.0f32, 10.0f32, 0.024f32),
            (10.0, 5.0, 0.044),
            (4.0, 2.0, 0.064),
        ] {
            if let Some(p) = rounded_rect_path(
                x - layer.0 * 0.5,
                y + layer.1,
                w + layer.0,
                h + layer.0 * 0.24,
                r + layer.0 * 0.35,
            ) {
                let mut paint = Paint::default();
                paint.anti_alias = true;
                paint.set_color(Color::from_rgba(0.0, 0.0, 0.0, layer.2).unwrap());
                pixmap.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let x0 = (x.floor() as i32 - 1).max(0);
    let y0 = (y.floor() as i32 - 1).max(0);
    let x1 = ((x + w).ceil() as i32 + 1).min(pw);
    let y1 = ((y + h).ceil() as i32 + 1).min(ph);
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let inner_w = w * 0.5 - r;
    let inner_h = h * 0.5 - r;

    let tint_rgb: [f32; 3] = if dark_glass {
        [22.0, 26.0, 34.0]
    } else {
        [236.0, 240.0, 248.0]
    };
    let tint_alpha = if dark_glass {
        lerp(0.82, 0.34, intensity)
    } else {
        lerp(0.80, 0.22, intensity)
    };
    let deep_mix = (1.0 - intensity).powf(0.85) * 0.78;
    let sat = lerp(1.08, 1.36, intensity);
    let veil = (if dark_glass { 0.072 } else { 0.16 }) * intensity + hover_boost * 0.09;
    let bevel_w = (w.min(h) * 0.24).clamp(8.0, 18.0);
    let inv_bevel_w = 1.0 / bevel_w;
    let panel_alpha = lerp(0.96, 0.90, intensity);
    let do_bevel = intensity > 0.12;
    let disp_scale = 13.0 * intensity;
    let chroma_scale = 2.4 * intensity;
    let grain_scale = 5.8 * intensity;
    let one_minus_tint = 1.0 - tint_alpha;
    let one_minus_veil = 1.0 - veil;
    let veil_255 = 255.0 * veil;
    let tint_r = tint_rgb[0] * tint_alpha;
    let tint_g = tint_rgb[1] * tint_alpha;
    let tint_b = tint_rgb[2] * tint_alpha;
    let base_line = if dark_glass { 0.30 } else { 0.46 };

    let (dir_x, dir_y) = match light_norm {
        Some((lx, ly)) => {
            let vx = (lx - 0.5) * w;
            let vy = (ly - 0.5) * h;
            let len = (vx * vx + vy * vy).sqrt().max(1.0);
            (vx / len, vy / len)
        }
        None => (-0.7071, -0.7071),
    };

    let hw_u = backdrop.half_w as usize;
    let max_x = (backdrop.half_w - 1) as f32;
    let max_y = (backdrop.half_h - 1) as f32;
    let pw_usize = pw as usize;
    let data = pixmap.data_mut();

    backdrop.with_mixed_pair(deep_mix, deep_mix * 0.65, |int_buf, bev_buf| {
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            let sy = screen_origin_y as f32 + fy;
            let row_off = (py as usize) * pw_usize;
            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let (dist, nx, ny) = sdf_and_normal(fx, fy, cx, cy, inner_w, inner_h, r);
                if dist > 0.75 {
                    continue;
                }
                let sx = screen_origin_x as f32 + fx;
                let d_in = -dist;

                let [br, bg_g, bb] = if do_bevel && d_in < bevel_w {
                    let u = 1.0 - d_in.max(0.0) * inv_bevel_w;
                    let slope = u * u * (3.0 - 2.0 * u);
                    let disp = slope * disp_scale;
                    let chroma = slope * chroma_scale;
                    let dp = disp + chroma;
                    let dm = disp - chroma;
                    [
                        sample_rgbx_channel(bev_buf, hw_u, max_x, max_y, sx - nx * dp, sy - ny * dp, 0),
                        sample_rgbx_channel(bev_buf, hw_u, max_x, max_y, sx - nx * disp, sy - ny * disp, 1),
                        sample_rgbx_channel(bev_buf, hw_u, max_x, max_y, sx - nx * dm, sy - ny * dm, 2),
                    ]
                } else {
                    sample_rgbx_bilinear(int_buf, hw_u, max_x, max_y, sx, sy)
                };

                let vib = boost_vibrance([br, bg_g, bb], sat);
                let tr = vib[0] * one_minus_tint + tint_r;
                let tg = vib[1] * one_minus_tint + tint_g;
                let tb = vib[2] * one_minus_tint + tint_b;

                let grain = grain_noise(px + screen_origin_x, py + screen_origin_y) * grain_scale;
                let mut cr = (tr * one_minus_veil + veil_255 + grain).clamp(0.0, 255.0);
                let mut cg = (tg * one_minus_veil + veil_255 + grain).clamp(0.0, 255.0);
                let mut cb = (tb * one_minus_veil + veil_255 + grain).clamp(0.0, 255.0);

                if dist > -2.2 && dist <= 0.3 {
                    let rim_sharp = (1.0 - ((dist + 0.65).abs() * 1.086_956_5).clamp(0.0, 1.0)).max(0.0);
                    let rim_soft = (1.0 - ((dist + 1.45).abs() * 0.909_090_9).clamp(0.0, 1.0)).max(0.0) * 0.15;
                    let dot = nx * dir_x + ny * dir_y;
                    let d_pos = dot.max(0.0);
                    let d_neg = (-dot).max(0.0);
                    let spec = (d_pos * d_pos * 0.64 + d_neg * d_neg * 0.38) * intensity;
                    let rim_str = ((base_line + spec) * (rim_sharp + rim_soft)).clamp(0.0, 0.94);
                    cr += (255.0 - cr) * rim_str;
                    cg += (255.0 - cg) * rim_str;
                    cb += (255.0 - cb) * rim_str;
                }

                let edge_cov = (0.75 - dist).clamp(0.0, 1.0);
                let sa = panel_alpha * edge_cov;
                let idx = (row_off + px as usize) << 2;
                let inv = 1.0 - sa;
                data[idx] = (cr * sa + data[idx] as f32 * inv).min(255.0) as u8;
                data[idx + 1] = (cg * sa + data[idx + 1] as f32 * inv).min(255.0) as u8;
                data[idx + 2] = (cb * sa + data[idx + 2] as f32 * inv).min(255.0) as u8;
                data[idx + 3] = (sa * 255.0 + data[idx + 3] as f32 * inv).min(255.0) as u8;
            }
        }
    });
}

pub fn draw_pill_highlight(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    light_ink: bool,
    alpha: f32,
) {
    if let Some(p) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        let c = if light_ink {
            Color::from_rgba(1.0, 1.0, 1.0, alpha).unwrap()
        } else {
            Color::from_rgba(0.0, 0.0, 0.0, alpha * 0.55).unwrap()
        };
        paint.set_color(c);
        pixmap.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn draw_pill_outline(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    alpha: f32,
) {
    if let Some(p) = rounded_rect_path(x + 0.5, y + 0.5, w - 1.0, h - 1.0, (r - 0.5).max(0.0)) {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        paint.set_color(Color::from_rgba(1.0, 1.0, 1.0, alpha).unwrap());
        let mut st = Stroke::default();
        st.width = 1.0;
        pixmap.stroke_path(&p, &paint, &st, Transform::identity(), None);
    }
}

pub fn draw_menu_accent_pill(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32) {
    if let Some(p) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        if let Some(grad) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(24, 142, 255, 224)),
                GradientStop::new(1.0, Color::from_rgba8(8, 120, 246, 228)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            paint.shader = grad;
        }
        pixmap.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn draw_folder_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut st = Stroke::default();
    st.width = 1.45;
    st.line_join = tiny_skia::LineJoin::Round;
    let mut pb = PathBuilder::new();
    pb.move_to(x + size * 0.12, y + size * 0.24);
    pb.line_to(x + size * 0.42, y + size * 0.24);
    pb.line_to(x + size * 0.50, y + size * 0.34);
    pb.line_to(x + size * 0.88, y + size * 0.34);
    pb.line_to(x + size * 0.88, y + size * 0.80);
    pb.line_to(x + size * 0.12, y + size * 0.80);
    pb.close();
    if let Some(p) = pb.finish() {
        pixmap.stroke_path(&p, &paint, &st, Transform::identity(), None);
    }
}

pub fn draw_install_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut st = Stroke::default();
    st.width = 1.5;
    st.line_cap = tiny_skia::LineCap::Round;
    st.line_join = tiny_skia::LineJoin::Round;
    let mut pb = PathBuilder::new();
    pb.move_to(x + size * 0.50, y + size * 0.14);
    pb.line_to(x + size * 0.50, y + size * 0.64);
    pb.move_to(x + size * 0.31, y + size * 0.47);
    pb.line_to(x + size * 0.50, y + size * 0.66);
    pb.line_to(x + size * 0.69, y + size * 0.47);
    pb.move_to(x + size * 0.18, y + size * 0.78);
    pb.line_to(x + size * 0.82, y + size * 0.78);
    if let Some(p) = pb.finish() {
        pixmap.stroke_path(&p, &paint, &st, Transform::identity(), None);
    }
}

pub fn draw_activity_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut st = Stroke::default();
    st.width = 1.5;
    st.line_cap = tiny_skia::LineCap::Round;
    st.line_join = tiny_skia::LineJoin::Round;
    let mut pb = PathBuilder::new();
    pb.move_to(x + size * 0.10, y + size * 0.54);
    pb.line_to(x + size * 0.28, y + size * 0.54);
    pb.line_to(x + size * 0.40, y + size * 0.24);
    pb.line_to(x + size * 0.56, y + size * 0.78);
    pb.line_to(x + size * 0.70, y + size * 0.44);
    pb.line_to(x + size * 0.90, y + size * 0.44);
    if let Some(p) = pb.finish() {
        pixmap.stroke_path(&p, &paint, &st, Transform::identity(), None);
    }
}

pub fn draw_dock_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut st = Stroke::default();
    st.width = 1.45;
    if let Some(frame) = rounded_rect_path(x + size * 0.08, y + size * 0.14, size * 0.84, size * 0.72, size * 0.16) {
        pixmap.stroke_path(&frame, &paint, &st, Transform::identity(), None);
    }
    if let Some(bar) = rounded_rect_path(x + size * 0.22, y + size * 0.64, size * 0.56, size * 0.13, size * 0.065) {
        pixmap.fill_path(&bar, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn draw_circle_badge(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32, rgba: [u8; 4]) {
    if let Some(c) = PathBuilder::from_circle(cx, cy, radius) {
        let mut p = Paint::default();
        p.anti_alias = true;
        p.set_color(Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]));
        pixmap.fill_path(&c, &p, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn draw_contrast_moon(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32, inverted: bool) {
    let (bg, fg) = if inverted {
        ([255, 255, 255, 252], [20, 24, 34, 248])
    } else {
        ([255, 255, 255, 56], [255, 255, 255, 248])
    };
    draw_circle_badge(pixmap, cx, cy, radius, bg);
    let inner_r = radius * 0.50;
    if let Some(ring) = PathBuilder::from_circle(cx, cy, inner_r) {
        let mut rp = Paint::default();
        rp.anti_alias = true;
        rp.set_color(Color::from_rgba8(fg[0], fg[1], fg[2], fg[3]));
        let mut st = Stroke::default();
        st.width = 2.0;
        pixmap.stroke_path(&ring, &rp, &st, Transform::identity(), None);
    }
    let mut pb = PathBuilder::new();
    let k = inner_r * 0.55228475;
    pb.move_to(cx, cy - inner_r);
    pb.cubic_to(cx - k, cy - inner_r, cx - inner_r, cy - k, cx - inner_r, cy);
    pb.cubic_to(cx - inner_r, cy + k, cx - k, cy + inner_r, cx, cy + inner_r);
    pb.close();
    if let Some(half) = pb.finish() {
        let mut hp = Paint::default();
        hp.anti_alias = true;
        hp.set_color(Color::from_rgba8(fg[0], fg[1], fg[2], fg[3]));
        pixmap.fill_path(&half, &hp, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn draw_sun_glyph(pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Color) {
    let mut p = Paint::default();
    p.anti_alias = true;
    p.set_color(color);
    let mut st = Stroke::default();
    st.width = 1.25;
    st.line_cap = tiny_skia::LineCap::Round;
    if let Some(core) = PathBuilder::from_circle(cx, cy, r * 0.45) {
        pixmap.stroke_path(&core, &p, &st, Transform::identity(), None);
    }
    for i in 0..8 {
        let a = (i as f32 * 45.0).to_radians();
        let mut pb = PathBuilder::new();
        pb.move_to(cx + a.cos() * r * 0.72, cy + a.sin() * r * 0.72);
        pb.line_to(cx + a.cos() * r, cy + a.sin() * r);
        if let Some(ray) = pb.finish() {
            pixmap.stroke_path(&ray, &p, &st, Transform::identity(), None);
        }
    }
}

pub fn draw_golden_gate_mark(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut stroke = Stroke::default();
    stroke.width = (size * 0.13).max(1.3);
    stroke.line_cap = tiny_skia::LineCap::Round;

    let left_x = x + size * 0.27;
    let right_x = x + size * 0.73;
    let deck_y = y + size * 0.69;
    let top_y = y + size * 0.15;
    let bot_y = y + size * 0.88;

    let mut pb = PathBuilder::new();
    pb.move_to(left_x, top_y);
    pb.line_to(left_x, bot_y);
    pb.move_to(right_x, top_y);
    pb.line_to(right_x, bot_y);
    pb.move_to(x + size * 0.06, deck_y);
    pb.line_to(x + size * 0.94, deck_y);
    pb.move_to(x + size * 0.08, y + size * 0.55);
    pb.quad_to(left_x, y + size * 0.22, left_x, top_y + size * 0.04);
    pb.quad_to(x + size * 0.50, y + size * 0.62, right_x, top_y + size * 0.04);
    pb.quad_to(right_x, y + size * 0.22, x + size * 0.92, y + size * 0.55);
    if let Some(path) = pb.finish() {
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

pub fn draw_search_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut stroke = Stroke::default();
    stroke.width = (size * 0.105).max(1.5);
    stroke.line_cap = tiny_skia::LineCap::Round;

    if let Some(c) = PathBuilder::from_circle(x + size * 0.42, y + size * 0.42, size * 0.29) {
        pixmap.stroke_path(&c, &paint, &stroke, Transform::identity(), None);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(x + size * 0.63, y + size * 0.63);
    pb.line_to(x + size * 0.88, y + size * 0.88);
    if let Some(p) = pb.finish() {
        pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
    }
}

pub fn draw_wifi_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut stroke = Stroke::default();
    stroke.width = (size * 0.10).max(1.45);
    stroke.line_cap = tiny_skia::LineCap::Round;

    let cx = x + size * 0.5;
    for (dy, span) in [(0.26f32, 0.43f32), (0.46, 0.29), (0.65, 0.15)] {
        let mut pb = PathBuilder::new();
        pb.move_to(cx - size * span, y + size * (dy + 0.12));
        pb.quad_to(cx, y + size * (dy - 0.10), cx + size * span, y + size * (dy + 0.12));
        if let Some(p) = pb.finish() {
            pixmap.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    }
    if let Some(dot) = PathBuilder::from_circle(cx, y + size * 0.84, size * 0.08) {
        pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn draw_drive_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut st = Stroke::default();
    st.width = 1.5;
    if let Some(r) = rounded_rect_path(x + size * 0.10, y + size * 0.22, size * 0.80, size * 0.56, size * 0.14) {
        pixmap.stroke_path(&r, &paint, &st, Transform::identity(), None);
    }
    if let Some(dot) = PathBuilder::from_circle(x + size * 0.72, y + size * 0.58, size * 0.065) {
        pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn draw_layers_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut st = Stroke::default();
    st.width = 1.45;
    if let Some(r1) = rounded_rect_path(x + size * 0.10, y + size * 0.12, size * 0.56, size * 0.52, size * 0.12) {
        pixmap.stroke_path(&r1, &paint, &st, Transform::identity(), None);
    }
    if let Some(r2) = rounded_rect_path(x + size * 0.34, y + size * 0.36, size * 0.56, size * 0.52, size * 0.12) {
        pixmap.stroke_path(&r2, &paint, &st, Transform::identity(), None);
    }
}

pub fn draw_control_center_glyph(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, color: Color) {
    let mut paint = Paint::default();
    paint.anti_alias = true;
    paint.set_color(color);
    let mut stroke = Stroke::default();
    stroke.width = 1.3;

    let h = size * 0.37;
    let r = h * 0.5;
    if let Some(p1) = rounded_rect_path(x, y + size * 0.06, size, h, r) {
        pixmap.stroke_path(&p1, &paint, &stroke, Transform::identity(), None);
    }
    if let Some(p2) = rounded_rect_path(x, y + size * 0.55, size, h, r) {
        pixmap.stroke_path(&p2, &paint, &stroke, Transform::identity(), None);
    }
    let knob_r = h * 0.35;
    if let Some(k1) = PathBuilder::from_circle(x + size - r, y + size * 0.06 + r, knob_r) {
        pixmap.fill_path(&k1, &paint, FillRule::Winding, Transform::identity(), None);
    }
    if let Some(k2) = PathBuilder::from_circle(x + r, y + size * 0.55 + r, knob_r) {
        pixmap.fill_path(&k2, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

#[derive(Hash, Eq, PartialEq, Clone, Copy)]
struct IconCacheKey {
    kind: IconKind,
    style: IconStyle,
    accent: [u8; 3],
}

thread_local! {
    static ICON_CACHE: RefCell<HashMap<IconCacheKey, Pixmap>> = RefCell::new(HashMap::new());
    static SYMBOL_CACHE: RefCell<HashMap<IconKind, Pixmap>> = RefCell::new(HashMap::new());
    static CUSTOM_ICON_CACHE: RefCell<HashMap<(String, IconStyle), Pixmap>> = RefCell::new(HashMap::new());
}

pub fn draw_squircle_icon(
    pixmap: &mut Pixmap,
    backdrop: &WallpaperBackdrop,
    win_x: i32,
    win_y: i32,
    x: f32,
    y: f32,
    size: f32,
    kind: IconKind,
    accent: [u8; 3],
    style: IconStyle,
    custom_key: Option<&str>,
    custom_rgba: Option<&Pixmap>,
) {
    let r = size * 0.225;

    for (oy, alpha) in [(3.6f32, 0.22f32), (1.4, 0.13)] {
        if let Some(sh) = squircle_path(x + 1.0, y + oy, size - 2.0, size - 1.0, r) {
            let mut sp = Paint::default();
            sp.anti_alias = true;
            sp.set_color(Color::from_rgba(0.0, 0.0, 0.0, alpha).unwrap());
            pixmap.fill_path(&sh, &sp, FillRule::Winding, Transform::identity(), None);
        }
    }

    if style == IconStyle::Clear {
        draw_liquid_glass_panel(
            pixmap,
            backdrop,
            win_x,
            win_y,
            x,
            y,
            size,
            size,
            r,
            0.88,
            true,
            false,
            0.12,
            None,
        );
        if let Some(ico) = custom_rgba {
            draw_embedded_ico(pixmap, ico, x, y, size, 0.88);
        } else {
            draw_supersampled_symbol(pixmap, x, y, size, kind);
        }
        return;
    }

    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };

    if let Some(ico) = custom_rgba {
        if let Some(ck) = custom_key {
            CUSTOM_ICON_CACHE.with(|cell| {
                let mut cache = cell.borrow_mut();
                let entry = cache
                    .entry((ck.to_string(), style))
                    .or_insert_with(|| build_custom_squircle_hi(ico, style));
                let scale = size / entry.width() as f32;
                pixmap.draw_pixmap(
                    0,
                    0,
                    entry.as_ref(),
                    &paint,
                    Transform::from_scale(scale, scale).post_translate(x, y),
                    None,
                );
            });
        } else {
            let hi = build_custom_squircle_hi(ico, style);
            let scale = size / hi.width() as f32;
            pixmap.draw_pixmap(
                0,
                0,
                hi.as_ref(),
                &paint,
                Transform::from_scale(scale, scale).post_translate(x, y),
                None,
            );
        }
        return;
    }

    let key = IconCacheKey { kind, style, accent };
    ICON_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let entry = cache.entry(key).or_insert_with(|| {
            let hi_px = 128u32;
            let mut hi = Pixmap::new(hi_px, hi_px).expect("icon pixmap");
            let s = hi_px as f32;
            let hr = s * 0.225;
            if style == IconStyle::Dark {
                fill_gradient_squircle(&mut hi, 0.0, 0.0, s, hr, [50, 54, 62], [22, 24, 30]);
                let col = Color::from_rgba8(
                    (accent[0] as u16 + 48).min(255) as u8,
                    (accent[1] as u16 + 48).min(255) as u8,
                    (accent[2] as u16 + 48).min(255) as u8,
                    248,
                );
                draw_monochrome_symbol(&mut hi, 0.0, 0.0, s, kind, col);
            } else {
                draw_default_icon_hi(&mut hi, s, hr, kind, accent);
            }
            draw_squircle_sheen_and_rim(&mut hi, 0.0, 0.0, s, hr);
            hi
        });
        let scale = size / entry.width() as f32;
        pixmap.draw_pixmap(
            0,
            0,
            entry.as_ref(),
            &paint,
            Transform::from_scale(scale, scale).post_translate(x, y),
            None,
        );
    });
}

fn build_custom_squircle_hi(ico: &Pixmap, style: IconStyle) -> Pixmap {
    let hi_px = 128u32;
    let mut hi = Pixmap::new(hi_px, hi_px).expect("custom icon pixmap");
    let s = hi_px as f32;
    let hr = s * 0.225;
    match style {
        IconStyle::Dark => fill_gradient_squircle(&mut hi, 0.0, 0.0, s, hr, [52, 56, 66], [24, 28, 36]),
        _ => fill_gradient_squircle(&mut hi, 0.0, 0.0, s, hr, [246, 248, 254], [210, 218, 230]),
    }
    draw_embedded_ico(&mut hi, ico, 0.0, 0.0, s, 1.0);
    draw_squircle_sheen_and_rim(&mut hi, 0.0, 0.0, s, hr);
    hi
}

fn draw_supersampled_symbol(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, kind: IconKind) {
    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };
    SYMBOL_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let entry = cache.entry(kind).or_insert_with(|| {
            let hi_px = 128u32;
            let mut hi = Pixmap::new(hi_px, hi_px).expect("sym pixmap");
            draw_monochrome_symbol(
                &mut hi,
                0.0,
                0.0,
                hi_px as f32,
                kind,
                Color::from_rgba(1.0, 1.0, 1.0, 0.92).unwrap(),
            );
            hi
        });
        let scale = size / entry.width() as f32;
        pixmap.draw_pixmap(
            0,
            0,
            entry.as_ref(),
            &paint,
            Transform::from_scale(scale, scale).post_translate(x, y),
            None,
        );
    });
}

fn draw_embedded_ico(pixmap: &mut Pixmap, ico: &Pixmap, x: f32, y: f32, size: f32, opacity: f32) {
    let pad = size * 0.14;
    let inner = size - pad * 2.0;
    let sx = inner / ico.width().max(1) as f32;
    let sy = inner / ico.height().max(1) as f32;
    let paint = PixmapPaint {
        opacity,
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Bilinear,
    };
    pixmap.draw_pixmap(
        0,
        0,
        ico.as_ref(),
        &paint,
        Transform::from_scale(sx, sy).post_translate(x + pad, y + pad),
        None,
    );
}

fn draw_default_icon_hi(hi: &mut Pixmap, s: f32, r: f32, kind: IconKind, accent: [u8; 3]) {
    match kind {
        IconKind::Files => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [70, 186, 255], [14, 108, 242]);
            if let Some(clip_path) = squircle_path(0.0, 0.0, s, s, r) {
                if let Some(mut mask) = Mask::new(hi.width(), hi.height()) {
                    mask.fill_path(&clip_path, FillRule::Winding, true, Transform::identity());
                    let mut pb = PathBuilder::new();
                    pb.move_to(s * 0.54, 0.0);
                    pb.line_to(s, 0.0);
                    pb.line_to(s, s);
                    pb.line_to(s * 0.53, s);
                    pb.cubic_to(s * 0.48, s * 0.80, s * 0.44, s * 0.64, s * 0.43, s * 0.56);
                    pb.line_to(s * 0.54, s * 0.56);
                    pb.cubic_to(s * 0.51, s * 0.36, s * 0.52, s * 0.18, s * 0.54, 0.0);
                    pb.close();
                    if let Some(right_face) = pb.finish() {
                        let mut rp = Paint::default();
                        rp.anti_alias = true;
                        if let Some(grad) = LinearGradient::new(
                            Point::from_xy(0.0, 0.0),
                            Point::from_xy(0.0, s),
                            vec![
                                GradientStop::new(0.0, Color::from_rgba8(250, 252, 255, 254)),
                                GradientStop::new(1.0, Color::from_rgba8(216, 228, 248, 254)),
                            ],
                            SpreadMode::Pad,
                            Transform::identity(),
                        ) {
                            rp.shader = grad;
                            hi.fill_path(&right_face, &rp, FillRule::Winding, Transform::identity(), Some(&mask));
                        }
                    }
                }
            }
            let mut face = Paint::default();
            face.anti_alias = true;
            face.set_color(Color::from_rgba8(24, 52, 108, 238));
            let mut st = Stroke::default();
            st.width = s * 0.052;
            st.line_cap = tiny_skia::LineCap::Round;
            for ex in [0.30f32, 0.70f32] {
                if let Some(eye) = rounded_rect_path(s * ex - s * 0.028, s * 0.28, s * 0.056, s * 0.145, s * 0.028) {
                    hi.fill_path(&eye, &face, FillRule::Winding, Transform::identity(), None);
                }
            }
            let mut pb = PathBuilder::new();
            pb.move_to(s * 0.26, s * 0.66);
            pb.quad_to(s * 0.50, s * 0.83, s * 0.74, s * 0.66);
            if let Some(smile) = pb.finish() {
                hi.stroke_path(&smile, &face, &st, Transform::identity(), None);
            }
        }
        IconKind::Install => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [246, 248, 252], [202, 210, 222]);
            if let Some(pkg) = PathBuilder::from_circle(s * 0.50, s * 0.50, s * 0.34) {
                let mut pp = Paint::default();
                pp.anti_alias = true;
                if let Some(grad) = LinearGradient::new(
                    Point::from_xy(0.0, s * 0.16),
                    Point::from_xy(0.0, s * 0.84),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(255, 134, 62, 255)),
                        GradientStop::new(1.0, Color::from_rgba8(216, 66, 36, 255)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    pp.shader = grad;
                }
                hi.fill_path(&pkg, &pp, FillRule::Winding, Transform::identity(), None);
            }
            draw_colored_stroke(hi, s, Color::from_rgba(1.0, 1.0, 1.0, 0.97).unwrap(), |pb| {
                pb.move_to(s * 0.50, s * 0.30);
                pb.line_to(s * 0.50, s * 0.64);
                pb.move_to(s * 0.36, s * 0.51);
                pb.line_to(s * 0.50, s * 0.66);
                pb.line_to(s * 0.64, s * 0.51);
            });
        }
        IconKind::Disk => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [238, 242, 248], [176, 184, 198]);
            if let Some(casing) = rounded_rect_path(s * 0.14, s * 0.14, s * 0.72, s * 0.72, s * 0.16) {
                let mut cp = Paint::default();
                cp.anti_alias = true;
                cp.set_color(Color::from_rgba8(42, 48, 58, 245));
                hi.fill_path(&casing, &cp, FillRule::Winding, Transform::identity(), None);
            }
            if let Some(platter) = PathBuilder::from_circle(s * 0.50, s * 0.48, s * 0.25) {
                let mut pp = Paint::default();
                pp.anti_alias = true;
                if let Some(grad) = LinearGradient::new(
                    Point::from_xy(s * 0.25, s * 0.23),
                    Point::from_xy(s * 0.75, s * 0.73),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(248, 250, 255, 255)),
                        GradientStop::new(0.5, Color::from_rgba8(184, 194, 210, 255)),
                        GradientStop::new(1.0, Color::from_rgba8(236, 242, 250, 255)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    pp.shader = grad;
                }
                hi.fill_path(&platter, &pp, FillRule::Winding, Transform::identity(), None);
            }
            if let Some(hub) = PathBuilder::from_circle(s * 0.50, s * 0.48, s * 0.08) {
                let mut hp = Paint::default();
                hp.anti_alias = true;
                hp.set_color(Color::from_rgba8(54, 198, 128, 255));
                hi.fill_path(&hub, &hp, FillRule::Winding, Transform::identity(), None);
            }
            if let Some(led) = rounded_rect_path(s * 0.26, s * 0.76, s * 0.48, s * 0.045, s * 0.022) {
                let mut lp = Paint::default();
                lp.anti_alias = true;
                lp.set_color(Color::from_rgba8(66, 214, 140, 245));
                hi.fill_path(&led, &lp, FillRule::Winding, Transform::identity(), None);
            }
        }
        IconKind::Search => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [64, 148, 255], [26, 74, 214]);
            if let Some(halo) = PathBuilder::from_circle(s * 0.44, s * 0.44, s * 0.20) {
                let mut hp = Paint::default();
                hp.anti_alias = true;
                hp.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.22).unwrap());
                hi.fill_path(&halo, &hp, FillRule::Winding, Transform::identity(), None);
            }
            draw_monochrome_symbol(hi, 0.0, 0.0, s, kind, Color::from_rgba(1.0, 1.0, 1.0, 0.98).unwrap());
        }
        IconKind::Archive => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [238, 240, 246], [194, 200, 212]);
            if let Some(body) = rounded_rect_path(s * 0.16, s * 0.20, s * 0.68, s * 0.64, s * 0.12) {
                let mut bp = Paint::default();
                bp.anti_alias = true;
                if let Some(grad) = LinearGradient::new(
                    Point::from_xy(0.0, s * 0.20),
                    Point::from_xy(0.0, s * 0.84),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(96, 108, 128, 255)),
                        GradientStop::new(1.0, Color::from_rgba8(54, 62, 78, 255)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    bp.shader = grad;
                }
                hi.fill_path(&body, &bp, FillRule::Winding, Transform::identity(), None);
            }
            let mut tp = Paint::default();
            tp.anti_alias = true;
            tp.set_color(Color::from_rgba8(244, 248, 255, 246));
            for step in 0..4 {
                let ry = s * (0.25 + step as f32 * 0.105);
                let rx = s * (if step % 2 == 0 { 0.43 } else { 0.50 });
                if let Some(t) = rounded_rect_path(rx, ry, s * 0.07, s * 0.048, s * 0.014) {
                    hi.fill_path(&t, &tp, FillRule::Winding, Transform::identity(), None);
                }
            }
            if let Some(pull) = rounded_rect_path(s * 0.42, s * 0.64, s * 0.16, s * 0.15, s * 0.045) {
                let mut pp = Paint::default();
                pp.anti_alias = true;
                pp.set_color(Color::from_rgba8(244, 194, 72, 255));
                hi.fill_path(&pull, &pp, FillRule::Winding, Transform::identity(), None);
            }
            if let Some(hole) = PathBuilder::from_circle(s * 0.50, s * 0.725, s * 0.026) {
                let mut hp = Paint::default();
                hp.anti_alias = true;
                hp.set_color(Color::from_rgba8(62, 70, 86, 255));
                hi.fill_path(&hole, &hp, FillRule::Winding, Transform::identity(), None);
            }
        }
        IconKind::Repair => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [176, 184, 198], [104, 112, 128]);
            draw_mac_gear_hi(hi, s, Color::from_rgba8(246, 248, 252, 248), Color::from_rgba8(74, 82, 96, 255));
        }
        IconKind::Boot => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [58, 64, 76], [28, 32, 42]);
            if let Some(ring) = PathBuilder::from_circle(s * 0.50, s * 0.50, s * 0.34) {
                let mut rp = Paint::default();
                rp.anti_alias = true;
                rp.set_color(Color::from_rgba8(244, 152, 66, 235));
                let mut st = Stroke::default();
                st.width = s * 0.045;
                hi.stroke_path(&ring, &rp, &st, Transform::identity(), None);
            }
            draw_monochrome_symbol(hi, 0.0, 0.0, s, kind, Color::from_rgba8(255, 206, 98, 254));
        }
        IconKind::Health => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [34, 176, 224], [18, 96, 178]);
            if let Some(dial) = PathBuilder::from_circle(s * 0.50, s * 0.50, s * 0.34) {
                let mut dp = Paint::default();
                dp.anti_alias = true;
                dp.set_color(Color::from_rgba8(16, 36, 62, 210));
                hi.fill_path(&dial, &dp, FillRule::Winding, Transform::identity(), None);
            }
            if let Some(ring) = PathBuilder::from_circle(s * 0.50, s * 0.50, s * 0.26) {
                let mut rp = Paint::default();
                rp.anti_alias = true;
                rp.set_color(Color::from_rgba8(96, 236, 255, 245));
                let mut st = Stroke::default();
                st.width = s * 0.068;
                hi.stroke_path(&ring, &rp, &st, Transform::identity(), None);
            }
            let mut np = Paint::default();
            np.anti_alias = true;
            np.set_color(Color::from_rgba8(255, 255, 255, 252));
            let mut nst = Stroke::default();
            nst.width = s * 0.062;
            nst.line_cap = tiny_skia::LineCap::Round;
            let mut pb = PathBuilder::new();
            pb.move_to(s * 0.50, s * 0.50);
            pb.line_to(s * 0.66, s * 0.34);
            if let Some(needle) = pb.finish() {
                hi.stroke_path(&needle, &np, &nst, Transform::identity(), None);
            }
            if let Some(hub) = PathBuilder::from_circle(s * 0.50, s * 0.50, s * 0.065) {
                hi.fill_path(&hub, &np, FillRule::Winding, Transform::identity(), None);
            }
        }
        IconKind::Editor => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [252, 252, 255], [228, 232, 240]);
            if let Some(clip_path) = squircle_path(0.0, 0.0, s, s, r) {
                if let Some(mut mask) = Mask::new(hi.width(), hi.height()) {
                    mask.fill_path(&clip_path, FillRule::Winding, true, Transform::identity());
                    if let Some(hdr) = rounded_rect_path(0.0, 0.0, s, s * 0.28, 0.0) {
                        let mut hp = Paint::default();
                        hp.set_color(Color::from_rgba8(248, 194, 46, 255));
                        hi.fill_path(&hdr, &hp, FillRule::Winding, Transform::identity(), Some(&mask));
                    }
                }
            }
            let mut lp = Paint::default();
            lp.anti_alias = true;
            lp.set_color(Color::from_rgba8(130, 140, 158, 175));
            let mut st = Stroke::default();
            st.width = s * 0.042;
            st.line_cap = tiny_skia::LineCap::Round;
            let mut pb = PathBuilder::new();
            for row in 0..3 {
                let ly = s * (0.46 + row as f32 * 0.16);
                let rw = if row == 2 { 0.34 } else { 0.54 };
                pb.move_to(s * 0.22, ly);
                pb.line_to(s * (0.22 + rw), ly);
            }
            if let Some(lines) = pb.finish() {
                hi.stroke_path(&lines, &lp, &st, Transform::identity(), None);
            }
        }
        IconKind::Terminal => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [44, 48, 56], [16, 18, 24]);
            draw_colored_stroke(hi, s, Color::from_rgba(1.0, 1.0, 1.0, 0.95).unwrap(), |pb| {
                pb.move_to(s * 0.22, s * 0.26);
                pb.line_to(s * 0.36, s * 0.37);
                pb.line_to(s * 0.22, s * 0.48);
                pb.move_to(s * 0.42, s * 0.48);
                pb.line_to(s * 0.60, s * 0.48);
            });
        }
        IconKind::Monitor => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [28, 34, 46], [12, 16, 24]);
            if let Some(screen) = rounded_rect_path(s * 0.13, s * 0.15, s * 0.74, s * 0.70, s * 0.14) {
                let mut sp = Paint::default();
                sp.anti_alias = true;
                sp.set_color(Color::from_rgba8(14, 24, 34, 245));
                hi.fill_path(&screen, &sp, FillRule::Winding, Transform::identity(), None);
            }
            let mut gp = Paint::default();
            gp.anti_alias = true;
            gp.set_color(Color::from_rgba8(56, 214, 168, 38));
            let mut gst = Stroke::default();
            gst.width = s * 0.016;
            let mut gpb = PathBuilder::new();
            for row in [0.33f32, 0.50, 0.67] {
                gpb.move_to(s * 0.16, s * row);
                gpb.line_to(s * 0.84, s * row);
            }
            for col in [0.34f32, 0.50, 0.66] {
                gpb.move_to(s * col, s * 0.18);
                gpb.line_to(s * col, s * 0.82);
            }
            if let Some(grid) = gpb.finish() {
                hi.stroke_path(&grid, &gp, &gst, Transform::identity(), None);
            }
            draw_colored_stroke(hi, s, Color::from_rgba8(56, 232, 178, 86), |pb| {
                pb.move_to(s * 0.16, s * 0.55);
                pb.line_to(s * 0.32, s * 0.55);
                pb.line_to(s * 0.41, s * 0.28);
                pb.line_to(s * 0.52, s * 0.72);
                pb.line_to(s * 0.62, s * 0.44);
                pb.line_to(s * 0.70, s * 0.55);
                pb.line_to(s * 0.84, s * 0.55);
            });
            let mut pulse = Paint::default();
            pulse.anti_alias = true;
            pulse.set_color(Color::from_rgba8(82, 248, 190, 255));
            let mut pst = Stroke::default();
            pst.width = s * 0.052;
            pst.line_cap = tiny_skia::LineCap::Round;
            pst.line_join = tiny_skia::LineJoin::Round;
            let mut ppb = PathBuilder::new();
            ppb.move_to(s * 0.16, s * 0.55);
            ppb.line_to(s * 0.32, s * 0.55);
            ppb.line_to(s * 0.41, s * 0.28);
            ppb.line_to(s * 0.52, s * 0.72);
            ppb.line_to(s * 0.62, s * 0.44);
            ppb.line_to(s * 0.70, s * 0.55);
            ppb.line_to(s * 0.84, s * 0.55);
            if let Some(path) = ppb.finish() {
                hi.stroke_path(&path, &pulse, &pst, Transform::identity(), None);
            }
        }
        IconKind::Power => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, [218, 224, 234], [136, 144, 158]);
            draw_monochrome_symbol(hi, 0.0, 0.0, s, kind, Color::from_rgba8(44, 50, 62, 242));
        }
        _ => {
            fill_gradient_squircle(hi, 0.0, 0.0, s, r, accent, [accent[0].saturating_sub(30), accent[1].saturating_sub(30), accent[2].saturating_sub(30)]);
            draw_monochrome_symbol(hi, 0.0, 0.0, s, kind, Color::from_rgba(1.0, 1.0, 1.0, 0.95).unwrap());
        }
    }
}

fn draw_mac_gear_hi(hi: &mut Pixmap, s: f32, fg: Color, hole: Color) {
    let mut wp = Paint::default();
    wp.anti_alias = true;
    wp.set_color(fg);
    let mut st = Stroke::default();
    st.width = s * 0.068;
    st.line_cap = tiny_skia::LineCap::Round;
    let cx = s * 0.50;
    let cy = s * 0.50;
    for i in 0..12 {
        let a = (i as f32 * 30.0).to_radians();
        let mut pb = PathBuilder::new();
        pb.move_to(cx + a.cos() * s * 0.22, cy + a.sin() * s * 0.22);
        pb.line_to(cx + a.cos() * s * 0.37, cy + a.sin() * s * 0.37);
        if let Some(p) = pb.finish() {
            hi.stroke_path(&p, &wp, &st, Transform::identity(), None);
        }
    }
    if let Some(outer) = PathBuilder::from_circle(cx, cy, s * 0.30) {
        hi.fill_path(&outer, &wp, FillRule::Winding, Transform::identity(), None);
    }
    if let Some(mid) = PathBuilder::from_circle(cx, cy, s * 0.21) {
        let mut mp = Paint::default();
        mp.anti_alias = true;
        mp.set_color(hole);
        hi.fill_path(&mid, &mp, FillRule::Winding, Transform::identity(), None);
    }
    for i in 0..3 {
        let a = (i as f32 * 120.0 - 90.0).to_radians();
        let mut pb = PathBuilder::new();
        pb.move_to(cx, cy);
        pb.line_to(cx + a.cos() * s * 0.22, cy + a.sin() * s * 0.22);
        if let Some(p) = pb.finish() {
            let mut sp = Stroke::default();
            sp.width = s * 0.055;
            hi.stroke_path(&p, &wp, &sp, Transform::identity(), None);
        }
    }
    if let Some(hub) = PathBuilder::from_circle(cx, cy, s * 0.085) {
        hi.fill_path(&hub, &wp, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_monochrome_symbol(pixmap: &mut Pixmap, x: f32, y: f32, s: f32, kind: IconKind, color: Color) {
    let mut fill = Paint::default();
    fill.anti_alias = true;
    fill.set_color(color);

    let mut sp = Paint::default();
    sp.anti_alias = true;
    sp.set_color(color);
    let mut st = Stroke::default();
    st.width = (s * 0.072).max(1.8);
    st.line_cap = tiny_skia::LineCap::Round;
    st.line_join = tiny_skia::LineJoin::Round;

    match kind {
        IconKind::Files => {
            let hr = s * 0.225;
            if let Some(clip_path) = squircle_path(x, y, s, s, hr) {
                if let Some(mut mask) = Mask::new(pixmap.width(), pixmap.height()) {
                    mask.fill_path(&clip_path, FillRule::Winding, true, Transform::identity());
                    let mut pb = PathBuilder::new();
                    pb.move_to(x + s * 0.54, y);
                    pb.line_to(x + s, y);
                    pb.line_to(x + s, y + s);
                    pb.line_to(x + s * 0.53, y + s);
                    pb.cubic_to(x + s * 0.48, y + s * 0.80, x + s * 0.44, y + s * 0.64, x + s * 0.43, y + s * 0.56);
                    pb.line_to(x + s * 0.54, y + s * 0.56);
                    pb.cubic_to(x + s * 0.51, y + s * 0.36, x + s * 0.52, y + s * 0.18, x + s * 0.54, y);
                    pb.close();
                    if let Some(right_face) = pb.finish() {
                        let mut rp = Paint::default();
                        rp.anti_alias = true;
                        rp.set_color(Color::from_rgba(color.red(), color.green(), color.blue(), color.alpha() * 0.30).unwrap());
                        pixmap.fill_path(&right_face, &rp, FillRule::Winding, Transform::identity(), Some(&mask));
                    }
                }
            }
            for ex in [0.31f32, 0.69f32] {
                if let Some(e) = rounded_rect_path(x + s * ex - s * 0.03, y + s * 0.29, s * 0.06, s * 0.145, s * 0.03) {
                    pixmap.fill_path(&e, &fill, FillRule::Winding, Transform::identity(), None);
                }
            }
            let mut pb = PathBuilder::new();
            pb.move_to(x + s * 0.26, y + s * 0.66);
            pb.quad_to(x + s * 0.50, y + s * 0.82, x + s * 0.74, y + s * 0.66);
            if let Some(sm) = pb.finish() {
                pixmap.stroke_path(&sm, &sp, &st, Transform::identity(), None);
            }
        }
        IconKind::Install => {
            draw_colored_stroke(pixmap, s, color, |pb| {
                pb.move_to(x + s * 0.50, y + s * 0.24);
                pb.line_to(x + s * 0.50, y + s * 0.60);
                pb.move_to(x + s * 0.34, y + s * 0.46);
                pb.line_to(x + s * 0.50, y + s * 0.62);
                pb.line_to(x + s * 0.66, y + s * 0.46);
                pb.move_to(x + s * 0.26, y + s * 0.74);
                pb.line_to(x + s * 0.74, y + s * 0.74);
            });
        }
        IconKind::Disk => {
            if let Some(o) = PathBuilder::from_circle(x + s * 0.50, y + s * 0.50, s * 0.27) {
                pixmap.stroke_path(&o, &sp, &st, Transform::identity(), None);
            }
            if let Some(i) = PathBuilder::from_circle(x + s * 0.50, y + s * 0.50, s * 0.08) {
                pixmap.fill_path(&i, &fill, FillRule::Winding, Transform::identity(), None);
            }
        }
        IconKind::Search => {
            if let Some(ring) = PathBuilder::from_circle(x + s * 0.44, y + s * 0.44, s * 0.20) {
                pixmap.stroke_path(&ring, &sp, &st, Transform::identity(), None);
            }
            draw_colored_stroke(pixmap, s, color, |pb| {
                pb.move_to(x + s * 0.59, y + s * 0.59);
                pb.line_to(x + s * 0.77, y + s * 0.77);
            });
        }
        IconKind::Archive => {
            if let Some(b) = rounded_rect_path(x + s * 0.24, y + s * 0.22, s * 0.52, s * 0.56, s * 0.08) {
                pixmap.stroke_path(&b, &sp, &st, Transform::identity(), None);
            }
            draw_colored_stroke(pixmap, s, color, |pb| {
                pb.move_to(x + s * 0.50, y + s * 0.24);
                pb.line_to(x + s * 0.50, y + s * 0.74);
            });
        }
        IconKind::Repair => {
            draw_mac_gear_hi(pixmap, s, color, Color::from_rgba(0.0, 0.0, 0.0, 0.35).unwrap());
        }
        IconKind::Boot => {
            let mut pb = PathBuilder::new();
            pb.move_to(x + s * 0.55, y + s * 0.24);
            pb.line_to(x + s * 0.34, y + s * 0.53);
            pb.line_to(x + s * 0.49, y + s * 0.53);
            pb.line_to(x + s * 0.45, y + s * 0.76);
            pb.line_to(x + s * 0.66, y + s * 0.47);
            pb.line_to(x + s * 0.51, y + s * 0.47);
            pb.close();
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &fill, FillRule::Winding, Transform::identity(), None);
            }
        }
        IconKind::Health | IconKind::Monitor => {
            draw_colored_stroke(pixmap, s, color, |pb| {
                pb.move_to(x + s * 0.18, y + s * 0.54);
                pb.line_to(x + s * 0.34, y + s * 0.54);
                pb.line_to(x + s * 0.43, y + s * 0.28);
                pb.line_to(x + s * 0.55, y + s * 0.73);
                pb.line_to(x + s * 0.65, y + s * 0.54);
                pb.line_to(x + s * 0.82, y + s * 0.54);
            });
        }
        IconKind::Editor => {
            if let Some(d) = rounded_rect_path(x + s * 0.25, y + s * 0.19, s * 0.50, s * 0.62, s * 0.08) {
                pixmap.stroke_path(&d, &sp, &st, Transform::identity(), None);
            }
            draw_colored_stroke(pixmap, s, color, |pb| {
                pb.move_to(x + s * 0.35, y + s * 0.40);
                pb.line_to(x + s * 0.65, y + s * 0.40);
                pb.move_to(x + s * 0.35, y + s * 0.56);
                pb.line_to(x + s * 0.58, y + s * 0.56);
            });
        }
        IconKind::Terminal => {
            draw_colored_stroke(pixmap, s, color, |pb| {
                pb.move_to(x + s * 0.22, y + s * 0.27);
                pb.line_to(x + s * 0.36, y + s * 0.38);
                pb.line_to(x + s * 0.22, y + s * 0.49);
                pb.move_to(x + s * 0.42, y + s * 0.49);
                pb.line_to(x + s * 0.60, y + s * 0.49);
            });
        }
        IconKind::Power => {
            if let Some(ring) = PathBuilder::from_circle(x + s * 0.50, y + s * 0.55, s * 0.22) {
                pixmap.stroke_path(&ring, &sp, &st, Transform::identity(), None);
            }
            draw_colored_stroke(pixmap, s, color, |pb| {
                pb.move_to(x + s * 0.50, y + s * 0.22);
                pb.line_to(x + s * 0.50, y + s * 0.48);
            });
        }
        _ => {
            if let Some(b) = rounded_rect_path(x + s * 0.26, y + s * 0.26, s * 0.48, s * 0.48, s * 0.12) {
                pixmap.stroke_path(&b, &sp, &st, Transform::identity(), None);
            }
        }
    }
}

fn fill_gradient_squircle(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    size: f32,
    r: f32,
    top: [u8; 3],
    bot: [u8; 3],
) {
    if let Some(p) = squircle_path(x, y, size, size, r) {
        let mut paint = Paint::default();
        paint.anti_alias = true;
        if let Some(grad) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + size),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(top[0], top[1], top[2], 255)),
                GradientStop::new(1.0, Color::from_rgba8(bot[0], bot[1], bot[2], 255)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            paint.shader = grad;
        }
        pixmap.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

fn draw_squircle_sheen_and_rim(pixmap: &mut Pixmap, x: f32, y: f32, size: f32, r: f32) {
    if let Some(gloss) = squircle_path(x + 1.5, y + 1.5, size - 3.0, size * 0.44, (r - 1.5).max(2.0)) {
        let mut gp = Paint::default();
        gp.anti_alias = true;
        if let Some(grad) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + size * 0.45),
            vec![
                GradientStop::new(0.0, Color::from_rgba(1.0, 1.0, 1.0, 0.22).unwrap()),
                GradientStop::new(1.0, Color::from_rgba(1.0, 1.0, 1.0, 0.0).unwrap()),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            gp.shader = grad;
            pixmap.fill_path(&gloss, &gp, FillRule::Winding, Transform::identity(), None);
        }
    }
    if let Some(rim) = squircle_path(x + 1.0, y + 1.0, size - 2.0, size - 2.0, (r - 1.0).max(1.0)) {
        let mut rp = Paint::default();
        rp.anti_alias = true;
        if let Some(grad) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x + size, y + size),
            vec![
                GradientStop::new(0.0, Color::from_rgba(1.0, 1.0, 1.0, 0.52).unwrap()),
                GradientStop::new(0.45, Color::from_rgba(1.0, 1.0, 1.0, 0.12).unwrap()),
                GradientStop::new(1.0, Color::from_rgba(1.0, 1.0, 1.0, 0.28).unwrap()),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            rp.shader = grad;
        }
        let mut stroke = Stroke::default();
        stroke.width = (size * 0.02).max(1.4);
        pixmap.stroke_path(&rim, &rp, &stroke, Transform::identity(), None);
    }
}

fn draw_colored_stroke<F: FnOnce(&mut PathBuilder)>(pixmap: &mut Pixmap, size: f32, color: Color, build: F) {
    let mut pb = PathBuilder::new();
    build(&mut pb);
    if let Some(path) = pb.finish() {
        let mut p = Paint::default();
        p.anti_alias = true;
        p.set_color(color);
        let mut st = Stroke::default();
        st.width = (size * 0.072).max(1.8);
        st.line_cap = tiny_skia::LineCap::Round;
        st.line_join = tiny_skia::LineJoin::Round;
        pixmap.stroke_path(&path, &p, &st, Transform::identity(), None);
    }
}

pub fn extract_exe_icon_pixmap(exe_path: &str) -> Option<Pixmap> {
    if exe_path.is_empty() || !Path::new(exe_path).exists() {
        return None;
    }
    let wide = to_wide(exe_path);
    let mut large: HICON = std::ptr::null_mut();
    let count = unsafe { ExtractIconExW(wide.as_ptr(), 0, &mut large, std::ptr::null_mut(), 1) };
    if count == 0 || large.is_null() {
        return None;
    }
    let res = hicon_to_pixmap(large);
    unsafe {
        DestroyIcon(large);
    }
    res
}

fn hicon_to_pixmap(hicon: HICON) -> Option<Pixmap> {
    unsafe {
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut info) == 0 {
            return None;
        }
        let hbm = if !info.hbmColor.is_null() {
            info.hbmColor
        } else {
            info.hbmMask
        };
        let mut bm: BITMAP = std::mem::zeroed();
        let got = GetObjectW(
            hbm,
            std::mem::size_of::<BITMAP>() as i32,
            (&mut bm as *mut BITMAP) as *mut _,
        );
        let w = bm.bmWidth.max(0) as u32;
        let h = bm.bmHeight.max(0) as u32;
        if got == 0 || w == 0 || h == 0 || w > 256 || h > 256 {
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor);
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask);
            }
            return None;
        }
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w as i32;
        bmi.bmiHeader.biHeight = -(h as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            hdc,
            hbm,
            0,
            h,
            bgra.as_mut_ptr() as *mut _,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        DeleteDC(hdc);
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
        if lines == 0 {
            return None;
        }

        let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
        let mut pm = Pixmap::new(w, h)?;
        let dst = pm.data_mut();
        for (i, px) in bgra.chunks_exact(4).enumerate() {
            let a = if has_alpha { px[3] } else { 255 };
            let af = a as f32 / 255.0;
            dst[i * 4] = (px[2] as f32 * af).round() as u8;
            dst[i * 4 + 1] = (px[1] as f32 * af).round() as u8;
            dst[i * 4 + 2] = (px[0] as f32 * af).round() as u8;
            dst[i * 4 + 3] = a;
        }
        Some(pm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_backdrop_blurs_and_draws_glass() {
        let bd = WallpaperBackdrop::load(None, 320, 180);
        let mut pm = Pixmap::new(320, 60).unwrap();
        draw_liquid_glass_panel(&mut pm, &bd, 0, 120, 20.0, 6.0, 280.0, 48.0, 24.0, 0.78, true, true, 0.0, None);
        let center = pm.pixel(160, 30).unwrap();
        assert!(center.alpha() > 180);
    }
}
