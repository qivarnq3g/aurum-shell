use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use std::path::PathBuf;
use tiny_skia::Pixmap;

#[derive(Hash, Eq, PartialEq, Clone, Copy)]
struct GlyphKey {
    bold: bool,
    size_tenths: u16,
    ch: char,
}

#[inline(always)]
fn div255(x: u32) -> u32 {
    let t = x + 128;
    (t + (t >> 8)) >> 8
}

pub struct TextRenderer {
    regular: Option<Font>,
    semibold: Option<Font>,
    cache: HashMap<GlyphKey, (Metrics, Vec<u8>)>,
}

impl TextRenderer {
    pub fn load_system() -> Self {
        let fonts_dir = std::env::var("SystemRoot")
            .map(|r| PathBuf::from(r).join("Fonts"))
            .unwrap_or_else(|_| PathBuf::from(r"X:\Windows\Fonts"));

        let regular = load_first_font(
            &fonts_dir,
            &["segoeui.ttf", "segoeuisl.ttf", "tahoma.ttf", "arial.ttf"],
        );
        let semibold = load_first_font(
            &fonts_dir,
            &["seguisb.ttf", "segoeuib.ttf", "tahomabd.ttf", "arialbd.ttf"],
        )
        .or_else(|| load_first_font(&fonts_dir, &["segoeui.ttf", "segoeuisl.ttf"]));

        Self {
            regular,
            semibold,
            cache: HashMap::with_capacity(512),
        }
    }

    fn glyph(&mut self, bold: bool, size: f32, ch: char) -> Option<&(Metrics, Vec<u8>)> {
        let size_tenths = (size * 10.0).round().clamp(60.0, 1200.0) as u16;
        let key = GlyphKey {
            bold,
            size_tenths,
            ch,
        };
        if !self.cache.contains_key(&key) {
            let font = if bold {
                self.semibold.as_ref().or(self.regular.as_ref())
            } else {
                self.regular.as_ref().or(self.semibold.as_ref())
            }?;
            let (metrics, bitmap) = font.rasterize(ch, size);
            self.cache.insert(key, (metrics, bitmap));
        }
        self.cache.get(&key)
    }

    pub fn measure_width(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        let mut width = 0.0f32;
        for ch in text.chars() {
            if let Some((m, _)) = self.glyph(bold, size, ch) {
                width += m.advance_width;
            }
        }
        width
    }

    pub fn draw(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        baseline_y: f32,
        size: f32,
        bold: bool,
        color: [u8; 4],
        shadow: bool,
    ) {
        if shadow {
            self.draw_inner(
                pixmap,
                text,
                x,
                baseline_y + 1.0,
                size,
                bold,
                [0, 0, 0, div255(color[3] as u32 * 130) as u8],
            );
        }
        self.draw_inner(pixmap, text, x, baseline_y, size, bold, color);
    }

    fn draw_inner(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        baseline_y: f32,
        size: f32,
        bold: bool,
        color: [u8; 4],
    ) {
        let pw = pixmap.width() as i32;
        let ph = pixmap.height() as i32;
        let pw_usize = pw as usize;
        let cr = color[0] as u32;
        let cg = color[1] as u32;
        let cb = color[2] as u32;
        let ca = color[3] as u32;
        if ca == 0 {
            return;
        }
        let mut pen_x = x;

        for ch in text.chars() {
            let Some((m, bmp)) = self.glyph(bold, size, ch) else {
                continue;
            };
            let adv = m.advance_width;
            let gw = m.width;
            let gh = m.height;
            if gw > 0 && gh > 0 {
                let gx0 = (pen_x + m.xmin as f32).round() as i32;
                let gy0 = (baseline_y - gh as f32 - m.ymin as f32).round() as i32;
                let r0 = (-gy0).max(0) as usize;
                let r1 = (ph - gy0).min(gh as i32).max(0) as usize;
                let c0 = (-gx0).max(0) as usize;
                let c1 = (pw - gx0).min(gw as i32).max(0) as usize;
                if r0 < r1 && c0 < c1 {
                    let data = pixmap.data_mut();
                    for row in r0..r1 {
                        let dy = (gy0 + row as i32) as usize;
                        let src_row = &bmp[row * gw + c0..row * gw + c1];
                        let dst_start = (dy * pw_usize + (gx0 + c0 as i32) as usize) * 4;
                        let dst_row = &mut data[dst_start..dst_start + (c1 - c0) * 4];
                        for (&cov, px) in src_row.iter().zip(dst_row.chunks_exact_mut(4)) {
                            if cov == 0 {
                                continue;
                            }
                            let sa = if ca == 255 {
                                cov as u32
                            } else {
                                div255(cov as u32 * ca)
                            };
                            if sa == 0 {
                                continue;
                            }
                            let sr = div255(cr * sa);
                            let sg = div255(cg * sa);
                            let sb = div255(cb * sa);
                            let inv = 255 - sa;
                            px[0] = (sr + div255(px[0] as u32 * inv)).min(255) as u8;
                            px[1] = (sg + div255(px[1] as u32 * inv)).min(255) as u8;
                            px[2] = (sb + div255(px[2] as u32 * inv)).min(255) as u8;
                            px[3] = (sa + div255(px[3] as u32 * inv)).min(255) as u8;
                        }
                    }
                }
            }
            pen_x += adv;
        }
    }

    pub fn draw_truncated(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        baseline_y: f32,
        max_w: f32,
        size: f32,
        bold: bool,
        color: [u8; 4],
        shadow: bool,
    ) {
        let ell = "...";
        let ell_w = self.measure_width(ell, size, bold);
        let limit_w = (max_w - ell_w).max(0.0);
        let mut total_w = 0.0f32;
        let mut cut_byte = 0usize;
        let mut cut_w = 0.0f32;
        let mut cut_done = false;
        let mut overflow = false;

        for (byte_idx, ch) in text.char_indices() {
            let adv = self.glyph(bold, size, ch).map(|(m, _)| m.advance_width).unwrap_or(0.0);
            let next_w = total_w + adv;
            if !cut_done {
                if next_w <= limit_w {
                    cut_byte = byte_idx + ch.len_utf8();
                    cut_w = next_w;
                } else {
                    cut_done = true;
                }
            }
            total_w = next_w;
            if total_w > max_w {
                overflow = true;
                break;
            }
        }

        if !overflow {
            self.draw(pixmap, text, x, baseline_y, size, bold, color, shadow);
            return;
        }
        let prefix = &text[..cut_byte];
        if !prefix.is_empty() {
            self.draw(pixmap, prefix, x, baseline_y, size, bold, color, shadow);
        }
        self.draw(pixmap, ell, x + cut_w, baseline_y, size, bold, color, shadow);
    }
}

fn load_first_font(dir: &PathBuf, names: &[&str]) -> Option<Font> {
    for name in names {
        let p = dir.join(name);
        if let Ok(bytes) = std::fs::read(&p) {
            if let Ok(font) = Font::from_bytes(bytes, FontSettings::default()) {
                return Some(font);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn div255_matches_rounded_division_for_all_8bit_products() {
        for x in 0u32..=65025 {
            assert_eq!(div255(x), (x + 127) / 255);
        }
    }
}
