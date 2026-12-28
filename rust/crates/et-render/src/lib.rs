//! Shared pure-Rust 2D vector HUD renderer (`tiny-skia` + `cosmic-text`) for Linux & Windows.

pub mod canvas;
pub mod chase_record;
pub mod history;
pub mod input;
pub mod map_callout;
pub mod moonwalk;
pub mod settings_canvas;
pub mod sigil;

use tiny_skia::Pixmap;

pub use canvas::{pixmap_to_bgra_premul, pixmap_to_png_bytes, Canvas, TextAlign, TextEngine};
pub use chase_record::{render_chase_overlay, render_record_overlay};
pub use history::{render_history_overlay, render_stats_overlay, render_stats_overlay_with_matchups};
pub use input::{render_input_overlay, InputAnimator};
pub use map_callout::{render_map_callout_overlay, render_map_callout_overlay_with_stats};
pub use moonwalk::render_moonwalk_overlay;

pub fn new_pixmap(width: f64, height: f64) -> Pixmap {
    let w = (width.round_ties_even() as u32).max(4);
    let h = (height.round_ties_even() as u32).max(4);
    Pixmap::new(w, h).expect("valid pixmap dimensions")
}

#[cfg(test)]
mod tests {
    use super::*;
    use et_core::chase::ChaseState;
    use et_core::config::Config;
    use et_core::history::{demo_cells, demo_home_stats, demo_platform_insights, HistorySnapshot};
    use et_core::layout::{
        build_chase_layout, build_gamepad_layout, build_history_layout, build_layout,
        build_map_layout, build_moonwalk_layout, build_record_layout, build_stats_layout_ext,
        InputLayout,
    };
    use et_core::map_callout::{load_embedded_catalog, MapCalloutState};
    use et_core::moonwalk::MoonwalkCoach;
    use et_core::recorder::RecordState;
    use et_core::state::OverlayState;

    fn nonzero_alpha_pixels(pm: &Pixmap) -> usize {
        pm.data().chunks_exact(4).filter(|px| px[3] > 0).count()
    }

    #[test]
    fn renders_all_seven_overlays_and_both_controllers_cleanly() {
        let mut te = TextEngine::new();
        let cfg = Config {
            history_header: true,
            show_map: true,
            show_stats: true,
            stats_show_session: true,
            stats_show_matchups: true,
            show_moonwalk: true,
            ..Default::default()
        };

        // 1. KBM Input
        let mut in_st = OverlayState::default();
        in_st.press_key("W", "t");
        in_st.press_button("M1", "t");
        let kbm_lay = InputLayout::Kbm(build_layout(1.0, true, true, true, true, true));
        let mut anim = InputAnimator::new();
        let snap = in_st.snapshot();
        anim.tick(0.2, &snap, &cfg, &kbm_lay);
        let mut pm = new_pixmap(kbm_lay.window_width(), kbm_lay.window_height());
        render_input_overlay(&mut pm, &mut te, &snap, &cfg, &kbm_lay, &anim);
        assert!(nonzero_alpha_pixels(&pm) > 500);

        // 2. Xbox & PlayStation Controllers
        for style in ["xbox", "playstation"] {
            let mut gp_st = OverlayState::default();
            gp_st.set_gamepad_stick("L", 0.65, -0.5);
            gp_st.set_gamepad_axis("RT", 0.55);
            gp_st.press_gamepad_button("SOUTH", "t");
            let gp_lay = InputLayout::Gamepad(build_gamepad_layout(style, 1.0));
            let mut gp_anim = InputAnimator::new();
            let gp_snap = gp_st.snapshot();
            gp_anim.tick(0.2, &gp_snap, &cfg, &gp_lay);
            let mut gp_pm = new_pixmap(gp_lay.window_width(), gp_lay.window_height());
            render_input_overlay(&mut gp_pm, &mut te, &gp_snap, &cfg, &gp_lay, &gp_anim);
            assert!(nonzero_alpha_pixels(&gp_pm) > 1000);
        }

        // 3. Recent Form
        let cells = demo_cells(12, "all");
        let h_snap = HistorySnapshot { cells: cells.clone(), status: "Demo".into(), has_token: true };
        let h_lay = build_history_layout(&cells, 1.0, true);
        let mut h_pm = new_pixmap(h_lay.window_width, h_lay.window_height);
        render_history_overlay(&mut h_pm, &mut te, &h_snap, &cfg, &h_lay);
        assert!(nonzero_alpha_pixels(&h_pm) > 500);

        // 4. Home Stats Board + Killer Matchups strip
        let s_snap = demo_home_stats("all");
        let insights = demo_platform_insights();
        let s_lay = build_stats_layout_ext(true, true, true, true, true, true, 1.0);
        let mut s_pm = new_pixmap(s_lay.window_width, s_lay.window_height);
        render_stats_overlay_with_matchups(
            &mut s_pm,
            &mut te,
            &s_snap,
            &insights.killer_matchups,
            &cfg,
            &s_lay,
        );
        assert!(nonzero_alpha_pixels(&s_pm) > 1400);

        // 5. Chase Stopwatch
        let mut cs = ChaseState::new();
        cs.seed_demo(10.0);
        let c_snap = cs.snapshot(12.0);
        let c_lay = build_chase_layout(4, 1.0, true);
        let mut c_pm = new_pixmap(c_lay.window_width, c_lay.window_height);
        render_chase_overlay(&mut c_pm, &mut te, &c_snap, &cfg, &c_lay);
        assert!(nonzero_alpha_pixels(&c_pm) > 500);

        // 6. Recorder Pill
        let mut rs = RecordState::new(0.0);
        rs.seed_demo(20.0);
        let r_snap = rs.snapshot(21.0, 10, 120, false);
        let r_lay = build_record_layout(1.0, true);
        let mut r_pm = new_pixmap(r_lay.window_width, r_lay.window_height);
        render_record_overlay(&mut r_pm, &mut te, &r_snap, &cfg, &r_lay);
        assert!(nonzero_alpha_pixels(&r_pm) > 300);

        // 7. Callout Map (single w/ API badge, dual)
        let cat = load_embedded_catalog();
        let mut ms = MapCalloutState::new(cat, true);
        ms.select_by_slug("coal-tower", 0);
        let m_snap = ms.snapshot(1.0);
        let m_lay = build_map_layout("active", 1, false, 1.0, 5, "box");
        let mut m_pm = new_pixmap(m_lay.window_width, m_lay.window_height);
        render_map_callout_overlay_with_stats(
            &mut m_pm,
            &mut te,
            &m_snap,
            &cfg,
            &m_lay,
            Some("67% ESC · 12G"),
        );
        assert!(nonzero_alpha_pixels(&m_pm) > 2000);

        // Dual-floor Midwich
        ms.select_by_slug("midwich-elementary-school", 0);
        let d_snap = ms.snapshot(2.0);
        let d_lay = build_map_layout("active", 2, false, 1.0, 5, "box");
        let mut d_pm = new_pixmap(d_lay.window_width, d_lay.window_height);
        render_map_callout_overlay(&mut d_pm, &mut te, &d_snap, &cfg, &d_lay);
        assert!(nonzero_alpha_pixels(&d_pm) > 4000);

        // 8. Moonwalk Teacher (KBM + Controller)
        for ctrl in [false, true] {
            let mut mw = MoonwalkCoach::default();
            mw.seed_demo(ctrl);
            let mw_snap = mw.snapshot(100.0);
            let mw_lay = build_moonwalk_layout(1.0);
            let mut mw_pm = new_pixmap(mw_lay.window_width, mw_lay.window_height);
            render_moonwalk_overlay(&mut mw_pm, &mut te, &mw_snap, &cfg, &mw_lay);
            assert!(nonzero_alpha_pixels(&mw_pm) > 1200);
        }
    }
}
