//! Entity Tracker DESIGN.md v1.21 color tokens & WCAG contrast helpers.

pub type Rgb = (f32, f32, f32);
pub type Rgba = (f32, f32, f32, f32);

pub const ET_BG: Rgb = (0.035, 0.035, 0.043); // #09090b
pub const ET_TOPBAR: Rgb = (0.039, 0.039, 0.047); // #0a0a0c
pub const ET_PANEL: Rgb = (0.067, 0.067, 0.078); // #111114
pub const ET_PANEL_2: Rgb = (0.094, 0.094, 0.110); // #18181c
pub const ET_PANEL_HI: Rgb = (0.137, 0.137, 0.157); // #232328
pub const ET_BORDER: Rgb = (0.149, 0.149, 0.173); // #26262c
pub const ET_BORDER_STRONG: Rgb = (0.400, 0.400, 0.439); // #666670
pub const ET_TEXT_BRIGHT: Rgb = (0.969, 0.969, 0.976); // #f7f7f9
pub const ET_TEXT: Rgb = (0.871, 0.871, 0.890); // #dedee3
pub const ET_TEXT_DIM: Rgb = (0.616, 0.616, 0.663); // #9d9da9
pub const ET_BLOOD: Rgb = (1.000, 0.200, 0.294); // #ff334b
pub const ET_BLOOD_DEEP: Rgb = (0.545, 0.039, 0.102); // #8b0a1a
pub const ET_BLOOD_ACTIVE_BG: Rgb = (0.239, 0.063, 0.094); // #3d1018
pub const ET_DANGER_HOVER_BG: Rgb = (0.169, 0.051, 0.075); // #2b0d13
pub const ET_ON_SIGNAL: Rgb = (0.043, 0.043, 0.051); // #0b0b0d (5.46:1 on --blood)
pub const ET_GOOD: Rgb = (0.310, 0.816, 0.541); // #4fd08a
pub const ET_LOSS: Rgb = (1.000, 0.420, 0.463); // #ff6b76
pub const ET_SURVIVOR: Rgb = (0.498, 0.698, 1.000); // #7fb2ff
pub const ET_AMBER: Rgb = (0.941, 0.698, 0.263); // #f0b243
pub const ET_LEARN: Rgb = (0.173, 0.812, 0.722); // #2ccfb8
pub const ET_TRACKER: Rgb = (0.710, 0.549, 1.000); // #b58cff

pub const DEFAULT_FALLBACK_ACCENT: Rgb = (0.76, 0.25, 0.29);

pub fn parse_hex_color(value: &str, fallback: Rgb) -> Rgb {
    let raw = value.trim().trim_start_matches('#');
    if raw.len() != 6 {
        return fallback;
    }
    let r = u8::from_str_radix(&raw[0..2], 16);
    let g = u8::from_str_radix(&raw[2..4], 16);
    let b = u8::from_str_radix(&raw[4..6], 16);
    match (r, g, b) {
        (Ok(r), Ok(g), Ok(b)) => (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0),
        _ => fallback,
    }
}

pub fn parse_hex_default(value: &str) -> Rgb {
    parse_hex_color(value, DEFAULT_FALLBACK_ACCENT)
}

pub fn is_valid_hex(value: &str) -> bool {
    let s = value.trim();
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn mix_rgba(base: Rgba, accent: Rgba, amount: f32) -> Rgba {
    let t = amount.clamp(0.0, 1.0);
    (
        base.0 + (accent.0 - base.0) * t,
        base.1 + (accent.1 - base.1) * t,
        base.2 + (accent.2 - base.2) * t,
        base.3 + (accent.3 - base.3) * t,
    )
}

pub fn with_alpha(color: Rgb, alpha: f32) -> Rgba {
    (color.0, color.1, color.2, alpha.clamp(0.0, 1.0))
}

/// WCAG 2.1 relative luminance and foreground ink selector.
/// Enforces `#0b0b0d` (`--on-signal`) on `--blood` (`#ff334b`) and bright accents (`>= 4.5:1`).
pub fn on_accent_fg(rgb: Rgb) -> Rgb {
    fn lin(c: f32) -> f32 {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    let lum = 0.2126 * lin(rgb.0) + 0.7152 * lin(rgb.1) + 0.0722 * lin(rgb.2);
    if lum >= 0.20 {
        ET_ON_SIGNAL
    } else {
        ET_TEXT_BRIGHT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_and_contrast_match_python() {
        let blood = parse_hex_default("#ff334b");
        assert!((blood.0 - 1.0).abs() < 0.01);
        assert!((blood.1 - 0.20).abs() < 0.01);
        assert_eq!(parse_hex_default("bad"), DEFAULT_FALLBACK_ACCENT);

        // Brand --blood MUST get dark --on-signal ink (#0b0b0d), never white
        let fg_blood = on_accent_fg(ET_BLOOD);
        assert!(fg_blood.0 < 0.1);
        // Dark --blood-deep gets bright #f7f7f9
        let fg_deep = on_accent_fg(ET_BLOOD_DEEP);
        assert!(fg_deep.0 > 0.9);
    }
}
