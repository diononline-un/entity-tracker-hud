//! Pure-Rust 2D vector & crisp text canvas built on `tiny-skia` + `cosmic-text`.
//!
//! Renders sharp 0 px Entity Tracker DESIGN.md v1.21 surfaces identically on Linux
//! (Wayland `wl_shm` / X11 ARGB) and Windows (`UpdateLayeredWindow`) with zero GPU
//! or ClearType subpixel halo artifacts.

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight};
use et_core::colors::{Rgba, ET_PANEL, ET_TEXT_BRIGHT};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PremultipliedColorU8,
    Rect as SkRect, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

pub struct TextEngine {
    pub font_system: FontSystem,
    pub swash_cache: SwashCache,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    pub fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
        }
    }

    fn resolve_family<'a>(font_family: &'a str) -> Family<'a> {
        let raw = font_family.trim();
        if raw.is_empty()
            || raw.eq_ignore_ascii_case("sans")
            || raw.eq_ignore_ascii_case("sans-serif")
            || raw.eq_ignore_ascii_case("system-ui")
        {
            if cfg!(windows) {
                Family::Name("Segoe UI")
            } else {
                Family::SansSerif
            }
        } else if raw.eq_ignore_ascii_case("monospace") || raw.eq_ignore_ascii_case("mono") {
            Family::Monospace
        } else {
            Family::Name(raw)
        }
    }

    pub fn measure(
        &mut self,
        text: &str,
        size_px: f32,
        font_family: &str,
        bold: bool,
    ) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, size_px);
        }
        let sz = (size_px * 1.08).max(4.0);
        let lh = (sz * 1.24).max(sz + 2.0);
        let mut buf = Buffer::new(&mut self.font_system, Metrics::new(sz, lh));
        buf.set_size(&mut self.font_system, None, None);
        let attrs = Attrs::new()
            .family(Self::resolve_family(font_family))
            .weight(if bold { Weight::BOLD } else { Weight::MEDIUM });
        buf.set_text(&mut self.font_system, text, attrs, Shaping::Advanced);
        buf.shape_until_scroll(&mut self.font_system, false);

        let mut max_w = 0.0_f32;
        for run in buf.layout_runs() {
            max_w = max_w.max(run.line_w);
        }
        (max_w, sz)
    }

    /// Render a single line of text directly onto `pixmap` in pixel coordinates with optional clip.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_px(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x_px: f32,
        center_y_px: f32,
        size_px: f32,
        color: Rgba,
        font_family: &str,
        bold: bool,
        align: TextAlign,
        drop_shadow: bool,
        max_width_px: Option<f32>,
        clip_px: Option<(f32, f32, f32, f32)>,
    ) -> f32 {
        if text.is_empty() || color.3 <= 0.001 {
            return 0.0;
        }

        let mut shown = text.to_string();
        if let Some(mw) = max_width_px {
            if mw > 12.0 {
                let (w0, _) = self.measure(&shown, size_px, font_family, bold);
                if w0 > mw && shown.chars().count() > 3 {
                    let mut chars: Vec<char> = shown.chars().collect();
                    while chars.len() > 2 {
                        chars.pop();
                        let trimmed: String = chars.iter().collect::<String>().trim_end().to_string();
                        let cand = format!("{trimmed}…");
                        let (wc, _) = self.measure(&cand, size_px, font_family, bold);
                        if wc <= mw {
                            shown = cand;
                            break;
                        }
                    }
                }
            }
        }

        let sz = (size_px * 1.08).max(4.0);
        let lh = (sz * 1.24).max(sz + 2.0);
        let mut buf = Buffer::new(&mut self.font_system, Metrics::new(sz, lh));
        buf.set_size(&mut self.font_system, None, None);
        let attrs = Attrs::new()
            .family(Self::resolve_family(font_family))
            .weight(if bold { Weight::BOLD } else { Weight::MEDIUM });
        buf.set_text(&mut self.font_system, &shown, attrs, Shaping::Advanced);
        buf.shape_until_scroll(&mut self.font_system, false);

        let mut line_w = 0.0_f32;
        let mut baseline_y = sz * 0.82;
        for run in buf.layout_runs() {
            line_w = line_w.max(run.line_w);
            baseline_y = run.line_y;
            break;
        }

        let draw_x = match align {
            TextAlign::Left => x_px,
            TextAlign::Center => x_px - line_w * 0.5,
            TextAlign::Right => x_px - line_w,
        };
        // Center cap-height visually around center_y_px
        let draw_y = center_y_px - baseline_y + sz * 0.36;

        if drop_shadow {
            self.blit_buffer(
                pixmap,
                &buf,
                draw_x,
                draw_y + 0.9,
                (0.0, 0.0, 0.0, 0.70),
                clip_px,
            );
        }
        self.blit_buffer(pixmap, &buf, draw_x, draw_y, color, clip_px);
        line_w
    }

    fn blit_buffer(
        &mut self,
        pixmap: &mut Pixmap,
        buf: &Buffer,
        origin_x: f32,
        origin_y: f32,
        color: Rgba,
        clip_px: Option<(f32, f32, f32, f32)>,
    ) {
        let pw = pixmap.width() as i32;
        let ph = pixmap.height() as i32;
        let (cx0, cy0, cx1, cy1) = match clip_px {
            Some((x, y, w, h)) => (
                (x.floor() as i32).max(0),
                (y.floor() as i32).max(0),
                ((x + w).ceil() as i32).min(pw),
                ((y + h).ceil() as i32).min(ph),
            ),
            None => (0, 0, pw, ph),
        };
        if cx1 <= cx0 || cy1 <= cy0 {
            return;
        }

        let src_r = (color.0.clamp(0.0, 1.0) * 255.0).round() as u32;
        let src_g = (color.1.clamp(0.0, 1.0) * 255.0).round() as u32;
        let src_b = (color.2.clamp(0.0, 1.0) * 255.0).round() as u32;
        let src_a = color.3.clamp(0.0, 1.0);
        let pixels = pixmap.pixels_mut();

        for run in buf.layout_runs() {
            for glyph in run.glyphs.iter() {
                let physical = glyph.physical((origin_x, origin_y + run.line_y), 1.0);
                let Some(img) = self
                    .swash_cache
                    .get_image(&mut self.font_system, physical.cache_key)
                else {
                    continue;
                };
                let gx = physical.x + img.placement.left;
                let gy = physical.y - img.placement.top;
                let gw = img.placement.width as i32;
                let gh = img.placement.height as i32;
                if gw <= 0 || gh <= 0 {
                    continue;
                }

                match img.content {
                    SwashContent::Mask => {
                        for row in 0..gh {
                            let dy = gy + row;
                            if dy < cy0 || dy >= cy1 {
                                continue;
                            }
                            let row_off = (dy * pw) as usize;
                            let src_row = (row * gw) as usize;
                            for col in 0..gw {
                                let dx = gx + col;
                                if dx < cx0 || dx >= cx1 {
                                    continue;
                                }
                                let cov = img.data[src_row + col as usize];
                                if cov == 0 {
                                    continue;
                                }
                                let a = ((cov as f32 * src_a).round() as u32).min(255);
                                if a == 0 {
                                    continue;
                                }
                                blend_pixel(&mut pixels[row_off + dx as usize], src_r, src_g, src_b, a);
                            }
                        }
                    }
                    SwashContent::Color => {
                        for row in 0..gh {
                            let dy = gy + row;
                            if dy < cy0 || dy >= cy1 {
                                continue;
                            }
                            let row_off = (dy * pw) as usize;
                            let src_row = (row * gw * 4) as usize;
                            for col in 0..gw {
                                let dx = gx + col;
                                if dx < cx0 || dx >= cx1 {
                                    continue;
                                }
                                let si = src_row + (col as usize) * 4;
                                let a = ((img.data[si + 3] as f32 * src_a).round() as u32).min(255);
                                if a == 0 {
                                    continue;
                                }
                                blend_pixel(
                                    &mut pixels[row_off + dx as usize],
                                    img.data[si] as u32,
                                    img.data[si + 1] as u32,
                                    img.data[si + 2] as u32,
                                    a,
                                );
                            }
                        }
                    }
                    SwashContent::SubpixelMask => {
                        for row in 0..gh {
                            let dy = gy + row;
                            if dy < cy0 || dy >= cy1 {
                                continue;
                            }
                            let row_off = (dy * pw) as usize;
                            let src_row = (row * gw * 3) as usize;
                            for col in 0..gw {
                                let dx = gx + col;
                                if dx < cx0 || dx >= cx1 {
                                    continue;
                                }
                                let si = src_row + (col as usize) * 3;
                                let cov = ((img.data[si] as u32
                                    + img.data[si + 1] as u32
                                    + img.data[si + 2] as u32)
                                    / 3) as f32;
                                let a = ((cov * src_a).round() as u32).min(255);
                                if a == 0 {
                                    continue;
                                }
                                blend_pixel(&mut pixels[row_off + dx as usize], src_r, src_g, src_b, a);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[inline]
fn blend_pixel(dst: &mut PremultipliedColorU8, sr: u32, sg: u32, sb: u32, sa: u32) {
    let sp_r = (sr * sa + 127) / 255;
    let sp_g = (sg * sa + 127) / 255;
    let sp_b = (sb * sa + 127) / 255;
    let inv = 255 - sa;
    let out_r = (sp_r + (dst.red() as u32 * inv + 127) / 255).min(255) as u8;
    let out_g = (sp_g + (dst.green() as u32 * inv + 127) / 255).min(255) as u8;
    let out_b = (sp_b + (dst.blue() as u32 * inv + 127) / 255).min(255) as u8;
    let out_a = (sa + (dst.alpha() as u32 * inv + 127) / 255).min(255) as u8;
    let clamped_r = out_r.min(out_a);
    let clamped_g = out_g.min(out_a);
    let clamped_b = out_b.min(out_a);
    if let Some(c) = PremultipliedColorU8::from_rgba(clamped_r, clamped_g, clamped_b, out_a) {
        *dst = c;
    }
}

/// Immediate-mode 2D drawing context wrapping `Pixmap` + `TextEngine` with logical scaling & translation.
pub struct Canvas<'a> {
    pub pixmap: &'a mut Pixmap,
    pub text: &'a mut TextEngine,
    pub scale: f32,
    pub tx: f32,
    pub ty: f32,
    clip_px: Option<(f32, f32, f32, f32)>,
}

impl<'a> Canvas<'a> {
    pub fn new(pixmap: &'a mut Pixmap, text: &'a mut TextEngine, scale: f32, tx: f32, ty: f32) -> Self {
        Self {
            pixmap,
            text,
            scale,
            tx,
            ty,
            clip_px: None,
        }
    }

    pub fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale).pre_translate(self.tx, self.ty)
    }

    fn to_px(&self, x: f32, y: f32) -> (f32, f32) {
        ((x + self.tx) * self.scale, (y + self.ty) * self.scale)
    }

    pub fn with_clip<F: FnOnce(&mut Self)>(&mut self, x: f32, y: f32, w: f32, h: f32, f: F) {
        let prev = self.clip_px;
        let (px, py) = self.to_px(x, y);
        let new_clip = (px, py, w * self.scale, h * self.scale);
        self.clip_px = match prev {
            Some((ax, ay, aw, ah)) => {
                let x0 = ax.max(new_clip.0);
                let y0 = ay.max(new_clip.1);
                let x1 = (ax + aw).min(new_clip.0 + new_clip.2);
                let y1 = (ay + ah).min(new_clip.1 + new_clip.3);
                Some((x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)))
            }
            None => Some(new_clip),
        };
        f(self);
        self.clip_px = prev;
    }

    fn build_clip_mask(&self) -> Option<tiny_skia::Mask> {
        let (x, y, w, h) = self.clip_px?;
        let mut mask = tiny_skia::Mask::new(self.pixmap.width(), self.pixmap.height())?;
        if w > 0.0 && h > 0.0 {
            if let Some(r) = SkRect::from_xywh(x, y, w, h) {
                let path = PathBuilder::from_rect(r);
                mask.fill_path(&path, FillRule::Winding, false, Transform::identity());
            }
        }
        Some(mask)
    }

    fn paint(rgba: Rgba) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba(
            rgba.0.clamp(0.0, 1.0),
            rgba.1.clamp(0.0, 1.0),
            rgba.2.clamp(0.0, 1.0),
            rgba.3.clamp(0.0, 1.0),
        ).unwrap_or(Color::TRANSPARENT));
        p.anti_alias = true;
        p
    }

    pub fn fill_path(&mut self, path: &Path, rgba: Rgba, rule: FillRule) {
        if rgba.3 <= 0.001 {
            return;
        }
        let paint = Self::paint(rgba);
        let mask = self.build_clip_mask();
        self.pixmap
            .fill_path(path, &paint, rule, self.transform(), mask.as_ref());
    }

    pub fn stroke_path(&mut self, path: &Path, rgba: Rgba, stroke: &Stroke) {
        if rgba.3 <= 0.001 {
            return;
        }
        let paint = Self::paint(rgba);
        let mask = self.build_clip_mask();
        self.pixmap
            .stroke_path(path, &paint, stroke, self.transform(), mask.as_ref());
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgba: Rgba) {
        if w <= 0.0 || h <= 0.0 || rgba.3 <= 0.001 {
            return;
        }
        if let Some(r) = SkRect::from_xywh(x, y, w, h) {
            let path = PathBuilder::from_rect(r);
            self.fill_path(&path, rgba, FillRule::Winding);
        }
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgba: Rgba, line_width: f32) {
        if w <= 0.0 || h <= 0.0 || rgba.3 <= 0.001 {
            return;
        }
        if let Some(r) = SkRect::from_xywh(x, y, w, h) {
            let path = PathBuilder::from_rect(r);
            let stroke = Stroke {
                width: line_width,
                line_join: LineJoin::Miter,
                ..Default::default()
            };
            self.stroke_path(&path, rgba, &stroke);
        }
    }

    pub fn stroke_rect_dashed(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgba: Rgba,
        line_width: f32,
        dash: &[f32],
    ) {
        if w <= 0.0 || h <= 0.0 || rgba.3 <= 0.001 {
            return;
        }
        if let Some(r) = SkRect::from_xywh(x, y, w, h) {
            let path = PathBuilder::from_rect(r);
            let stroke = Stroke {
                width: line_width,
                line_join: LineJoin::Miter,
                dash: StrokeDash::new(dash.to_vec(), 0.0),
                ..Default::default()
            };
            self.stroke_path(&path, rgba, &stroke);
        }
    }

    pub fn fill_and_stroke_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Rgba,
        border: Rgba,
        line_width: f32,
    ) {
        self.fill_rect(x, y, w, h, fill);
        self.stroke_rect(x, y, w, h, border, line_width);
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, rgba: Rgba) {
        if radius <= 0.0 || rgba.3 <= 0.001 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            self.fill_path(&path, rgba, FillRule::Winding);
        }
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, rgba: Rgba, line_width: f32) {
        if radius <= 0.0 || rgba.3 <= 0.001 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            let stroke = Stroke {
                width: line_width,
                ..Default::default()
            };
            self.stroke_path(&path, rgba, &stroke);
        }
    }

    pub fn stroke_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        rgba: Rgba,
        line_width: f32,
        cap: LineCap,
    ) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: line_width,
                line_cap: cap,
                line_join: LineJoin::Miter,
                ..Default::default()
            };
            self.stroke_path(&path, rgba, &stroke);
        }
    }

    pub fn stroke_line_dashed(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        rgba: Rgba,
        line_width: f32,
        dash: &[f32],
    ) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: line_width,
                dash: StrokeDash::new(dash.to_vec(), 0.0),
                ..Default::default()
            };
            self.stroke_path(&path, rgba, &stroke);
        }
    }

    pub fn fill_polygon(&mut self, pts: &[(f32, f32)], rgba: Rgba) {
        if pts.len() < 3 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            pb.line_to(x, y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.fill_path(&path, rgba, FillRule::Winding);
        }
    }

    pub fn stroke_polygon(
        &mut self,
        pts: &[(f32, f32)],
        rgba: Rgba,
        line_width: f32,
        join: LineJoin,
    ) {
        if pts.len() < 3 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            pb.line_to(x, y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: line_width,
                line_join: join,
                ..Default::default()
            };
            self.stroke_path(&path, rgba, &stroke);
        }
    }

    pub fn fill_radial_glow(
        &mut self,
        rect_w: f32,
        rect_h: f32,
        cx: f32,
        cy: f32,
        radius: f32,
        inner_rgba: Rgba,
    ) {
        let stops = vec![
            tiny_skia::GradientStop::new(
                0.0,
                Color::from_rgba(inner_rgba.0, inner_rgba.1, inner_rgba.2, inner_rgba.3)
                    .unwrap_or(Color::TRANSPARENT),
            ),
            tiny_skia::GradientStop::new(1.0, Color::TRANSPARENT),
        ];
        if let Some(shader) = tiny_skia::RadialGradient::new(
            tiny_skia::Point::from_xy(cx, cy),
            tiny_skia::Point::from_xy(cx, cy),
            radius.max(1.0),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            if let Some(r) = SkRect::from_xywh(0.0, 0.0, rect_w, rect_h) {
                let path = PathBuilder::from_rect(r);
                let paint = Paint {
                    shader: Shader::from(shader),
                    anti_alias: true,
                    ..Default::default()
                };
                let mask = self.build_clip_mask();
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, self.transform(), mask.as_ref());
            }
        }
    }

    pub fn draw_cut_corner_cell(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cut_corner: bool,
        fill: Rgba,
        border: Option<Rgba>,
        line_width: f32,
    ) {
        if !cut_corner {
            self.fill_rect(x, y, w, h, fill);
            if let Some(b) = border {
                self.stroke_rect(x, y, w, h, b, line_width);
            }
            return;
        }
        let cut = w.min(h) * 0.30;
        let pts = [
            (x, y),
            (x + w, y),
            (x + w, y + h - cut),
            (x + w - cut, y + h),
            (x, y + h),
        ];
        self.fill_polygon(&pts, fill);
        if let Some(b) = border {
            self.stroke_polygon(&pts, b, line_width, LineJoin::Miter);
        }
    }

    pub fn draw_glass_panel(&mut self, w: f32, h: f32, alpha: f32) {
        if alpha <= 0.001 {
            return;
        }
        self.fill_rect(0.0, 0.0, w, h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, alpha));
        let border_a = if alpha < 0.7 { 0.12 } else { 0.15 };
        self.stroke_rect(
            0.5,
            0.5,
            (w - 1.0).max(1.0),
            (h - 1.0).max(1.0),
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, border_a),
            1.0,
        );
    }

    pub fn measure_text(&mut self, text: &str, size: f32, font_family: &str, bold: bool) -> (f32, f32) {
        let (w_px, h_px) = self.text.measure(text, size * self.scale, font_family, bold);
        (w_px / self.scale, h_px / self.scale)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        center_y: f32,
        size: f32,
        color: Rgba,
        font_family: &str,
        bold: bool,
        align: TextAlign,
        drop_shadow: bool,
        max_width: Option<f32>,
    ) -> f32 {
        let (px, py) = self.to_px(x, center_y);
        let w_px = self.text.draw_text_px(
            self.pixmap,
            text,
            px,
            py,
            size * self.scale,
            color,
            font_family,
            bold,
            align,
            drop_shadow,
            max_width.map(|m| m * self.scale),
            self.clip_px,
        );
        w_px / self.scale
    }
}

/// Convert `tiny_skia::Pixmap` (premultiplied RGBA) to premultiplied BGRA bytes
/// (native layout for Win32 `UpdateLayeredWindow`, Linux Wayland `wl_shm` ARGB8888, and X11 32-bit TrueColor).
pub fn pixmap_to_bgra_premul(pixmap: &Pixmap) -> Vec<u8> {
    let src = pixmap.data();
    let mut dst = vec![0u8; src.len()];
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2]; // B
        d[1] = s[1]; // G
        d[2] = s[0]; // R
        d[3] = s[3]; // A
    }
    dst
}

/// Encode `tiny_skia::Pixmap` as crisp straight-alpha RGBA PNG bytes (for parity tests & previews).
pub fn pixmap_to_png_bytes(pixmap: &Pixmap) -> Vec<u8> {
    pixmap.encode_png().unwrap_or_default()
}
