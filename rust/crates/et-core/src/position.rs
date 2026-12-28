//! Anchor positioning and normalized [0..1] free-drag coordinates (1:1 parity with position.py).

pub const ANCHORS: &[&str] = &[
    "top-left",
    "top-center",
    "top-right",
    "center-left",
    "center",
    "center-right",
    "bottom-left",
    "bottom-center",
    "bottom-right",
];

pub fn is_valid_anchor(anchor: &str) -> bool {
    ANCHORS.contains(&anchor)
}

pub fn snap_ratios(anchor: &str) -> (f64, f64) {
    match anchor {
        "top-left" => (0.0, 0.0),
        "top-center" => (0.5, 0.0),
        "top-right" => (1.0, 0.0),
        "center-left" => (0.0, 0.5),
        "center" => (0.5, 0.5),
        "center-right" => (1.0, 0.5),
        "bottom-left" => (0.0, 1.0),
        "bottom-center" => (0.5, 1.0),
        "bottom-right" => (1.0, 1.0),
        _ => (1.0, 0.0),
    }
}

/// Python-compatible bankers rounding (`round(x)` ties-to-even) for exact parity.
pub fn py_round(x: f64) -> i32 {
    x.round_ties_even() as i32
}

/// Return the top-left window offset for one of the nine anchors.
pub fn anchor_origin(
    anchor: &str,
    monitor_width: f64,
    monitor_height: f64,
    window_width: f64,
    window_height: f64,
    margin: i32,
) -> (i32, i32) {
    let a = if is_valid_anchor(anchor) {
        anchor
    } else {
        "top-right"
    };
    let m = margin.max(0) as f64;

    let x = if a.ends_with("left") {
        m
    } else if a.ends_with("right") {
        monitor_width - window_width - m
    } else {
        (monitor_width - window_width) / 2.0
    };

    let y = if a.starts_with("top") {
        m
    } else if a.starts_with("bottom") {
        monitor_height - window_height - m
    } else {
        (monitor_height - window_height) / 2.0
    };

    (py_round(x).max(0), py_round(y).max(0))
}

/// Return top-left offset using free ratios (0..1) when set, else anchor+margin.
pub fn resolve_origin(
    anchor: &str,
    monitor_width: f64,
    monitor_height: f64,
    window_width: f64,
    window_height: f64,
    margin: i32,
    pos_x: Option<f64>,
    pos_y: Option<f64>,
) -> (i32, i32) {
    if let (Some(px), Some(py)) = (pos_x, pos_y) {
        let avail_w = (monitor_width - window_width).max(0.0);
        let avail_h = (monitor_height - window_height).max(0.0);
        let rx = px.clamp(0.0, 1.0);
        let ry = py.clamp(0.0, 1.0);
        return (py_round(avail_w * rx), py_round(avail_h * ry));
    }
    anchor_origin(
        anchor,
        monitor_width,
        monitor_height,
        window_width,
        window_height,
        margin,
    )
}

/// Convert pixel offset back into normalized [0.0, 1.0] travel ratios (4 decimal places).
pub fn origin_to_ratios(
    x: f64,
    y: f64,
    monitor_width: f64,
    monitor_height: f64,
    window_width: f64,
    window_height: f64,
) -> (f64, f64) {
    let avail_w = (monitor_width - window_width).max(1.0);
    let avail_h = (monitor_height - window_height).max(1.0);
    let rx = (x / avail_w).clamp(0.0, 1.0);
    let ry = (y / avail_h).clamp(0.0, 1.0);
    (
        (rx * 10_000.0).round_ties_even() / 10_000.0,
        (ry * 10_000.0).round_ties_even() / 10_000.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_and_ratios_match_python() {
        assert_eq!(ANCHORS.len(), 9);
        assert_eq!(anchor_origin("top-left", 1920.0, 1080.0, 200.0, 100.0, 16), (16, 16));
        assert_eq!(anchor_origin("bottom-right", 1920.0, 1080.0, 200.0, 100.0, 16), (1704, 964));
        assert_eq!(anchor_origin("center", 1920.0, 1080.0, 200.0, 100.0, 16), (860, 490));
        assert_eq!(anchor_origin("unknown", 1920.0, 1080.0, 200.0, 100.0, 16), (1704, 16));
        assert_eq!(anchor_origin("bottom-right", 100.0, 100.0, 300.0, 200.0, 16), (0, 0));

        let (rx, ry) = origin_to_ratios(430.0, 490.0, 1920.0, 1080.0, 200.0, 100.0);
        assert_eq!((rx, ry), (0.25, 0.5));
        assert_eq!(
            resolve_origin("top-right", 1920.0, 1080.0, 200.0, 100.0, 16, Some(rx), Some(ry)),
            (430, 490)
        );
    }
}
