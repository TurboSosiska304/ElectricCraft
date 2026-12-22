//! Wave 4 (c) EWB 5.12 symbol drawing.
//!
//! Each group owns its own module; `draw_builtin` / `draw_external` return
//! `true` when the element was handled. Use `crate::symbols::*` helpers
//! (`PainterCtx`, `pos_of`, `wire_pin_points`, `pin`, `perp`, ...).
//!
//! Owned library cells:
//! * `ANALOG:sqrwave` — voltage-controlled square-wave source (control box
//!   with `+`/`-`, dashed coupling, output diamond with square-wave glyph).
//! * `ANALOG:fm` — FM source (circle with `+` and `FM`, top/bottom leads).
//! * `ANALOG:fsk` — voltage-controlled FSK source (control box + `FSK`
//!   diamond).
//! * `ANALOG:pwl` — voltage-controlled piecewise-linear source (control box +
//!   `PWL` diamond).
//! * `ANALOG:varc` — variable capacitor (two plates with diagonal arrow).
//! * `ANALOG:cryst` — crystal resonator (two outer plates + quartz slab).
//! * `ANALOG:analogsw` — four-terminal analog switch (crossed switch
//!   contacts with control pair top/bottom and signal pair left/right).
//!
//! Geometry follows the EWB 5.12 symbol WMFs, mapped to the y-up schematic
//! anchor. Rotation/reflection uses the EWB library-cell transform (matching
//! `wave4_c::rotate_offset` in `ec-core` and `ewb_rot_vec` in `symbols.rs`).

use crate::symbols::*;
use ec_core::{Component, Schematic};
use egui::{Align2, Color32, Vec2};

/// Draw one of the group's built-in parts (`PartNum` 32..37); return false if
/// this group does not own `pn`.
pub(crate) fn draw_builtin(
    _ctx: &PainterCtx,
    _sch: &Schematic,
    _comp: &Component,
    _pn: u32,
) -> bool {
    false
}

/// Draw one of the group's library cells; return false if this group does not
/// own `library:name`.
pub(crate) fn draw_external(
    ctx: &PainterCtx,
    sch: &Schematic,
    comp: &Component,
    library: &str,
    name: &str,
) -> bool {
    if !library.eq_ignore_ascii_case("ANALOG") {
        return false;
    }
    match name.to_ascii_lowercase().as_str() {
        "sqrwave" => draw_ctrl_source(ctx, sch, comp, WaveGlyph::Square),
        "fsk" => draw_ctrl_source(ctx, sch, comp, WaveGlyph::Fsk),
        "pwl" => draw_ctrl_source(ctx, sch, comp, WaveGlyph::Pwl),
        "fm" => draw_fm(ctx, sch, comp),
        "varc" => draw_varc(ctx, sch, comp),
        "cryst" => draw_cryst(ctx, sch, comp),
        "analogsw" => draw_analogsw(ctx, sch, comp),
        _ => return false,
    }
    true
}

/// EWB library-cell rotation/reflection matrix (codes 2 and 6 are the
/// library mirror variants, matching `ewb_rot_vec` / `analog_rotate_offset`).
fn rv(rot: u8, x: f32, y: f32) -> Vec2 {
    match rot & 7 {
        0 => Vec2::new(x, y),
        1 => Vec2::new(-y, x),
        2 => Vec2::new(-x, y),
        3 => Vec2::new(y, x),
        4 => Vec2::new(x, -y),
        5 => Vec2::new(-y, -x),
        6 => Vec2::new(-x, -y),
        _ => Vec2::new(y, -x),
    }
}

fn pin_or(sch: &Schematic, comp: &Component, n: u32, fallback: Vec2) -> Vec2 {
    pin(sch, comp, n).unwrap_or(fallback)
}

#[derive(Clone, Copy)]
enum WaveGlyph {
    Square,
    Fsk,
    Pwl,
}

/// `sqrwave`, `fsk` and `pwl` share the controlled-source outline: a control
/// box on the left (pins 0/1), dashed coupling, and an output diamond on the
/// right (pins 2/3) containing the waveform or source lettering.
fn draw_ctrl_source(ctx: &PainterCtx, sch: &Schematic, comp: &Component, glyph: WaveGlyph) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);
    let thin = ctx.stroke(0.95);

    let p_ctrl_neg = pin_or(sch, comp, 0, tp(-10.0, -20.0));
    let p_ctrl_pos = pin_or(sch, comp, 1, tp(-10.0, 40.0));
    let p_out_neg = pin_or(sch, comp, 2, tp(30.0, -20.0));
    let p_out_pos = pin_or(sch, comp, 3, tp(30.0, 40.0));

    // Control box: x -18..-2, y -8..28 in base coordinates.
    let ctrl_box = [
        tp(-18.0, -8.0),
        tp(-2.0, -8.0),
        tp(-2.0, 28.0),
        tp(-18.0, 28.0),
    ];
    ctx.polygon(&ctrl_box, Color32::WHITE, st);
    ctx.line(tp(-10.0, 28.0), p_ctrl_pos, st);
    ctx.line(tp(-10.0, -8.0), p_ctrl_neg, st);

    // Control polarity marks.
    let pm = ctx.stroke(1.0);
    ctx.line(tp(-13.5, 18.5), tp(-6.5, 18.5), pm);
    ctx.line(tp(-10.0, 15.0), tp(-10.0, 22.0), pm);
    ctx.line(tp(-13.5, 2.0), tp(-6.5, 2.0), pm);

    // Dashed coupling from the control box to the output diamond.
    for (x0, x1) in [(-2.0, 0.0), (4.5, 6.0), (10.5, 12.0)] {
        ctx.line(tp(x0, 10.0), tp(x1, 10.0), thin);
    }

    // Output diamond centred at (30, 10), vertices 17.5 from centre.
    let diamond = [
        tp(12.5, 10.0),
        tp(30.0, 27.5),
        tp(47.5, 10.0),
        tp(30.0, -7.5),
    ];
    ctx.polygon(&diamond, Color32::WHITE, st);
    ctx.line(tp(30.0, 27.5), p_out_pos, st);
    ctx.line(tp(30.0, -7.5), p_out_neg, st);

    // Output polarity marks.
    ctx.line(tp(26.5, 18.5), tp(33.5, 18.5), pm);
    ctx.line(tp(30.0, 15.0), tp(30.0, 22.0), pm);
    ctx.line(tp(26.5, 1.5), tp(33.5, 1.5), pm);

    match glyph {
        WaveGlyph::Square => {
            // Two-level square wave glyph inside the diamond.
            let wave = [
                tp(22.5, 5.0),
                tp(22.5, 12.5),
                tp(30.0, 12.5),
                tp(30.0, 5.0),
                tp(37.5, 5.0),
                tp(37.5, 12.5),
            ];
            ctx.polyline(&wave, ctx.stroke(1.15), false);
        }
        WaveGlyph::Fsk => {
            let fs = (8.0 * ctx.zoom).clamp(7.0, 24.0);
            ctx.text(tp(30.0, 10.0), Align2::CENTER_CENTER, "FSK", fs, ctx.ink);
        }
        WaveGlyph::Pwl => {
            let fs = (8.0 * ctx.zoom).clamp(7.0, 24.0);
            ctx.text(tp(30.0, 10.0), Align2::CENTER_CENTER, "PWL", fs, ctx.ink);
        }
    }
}

/// FM source: circular source body with `+` and `FM`, top/bottom leads.
fn draw_fm(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);

    let p_pos = pin_or(sch, comp, 0, tp(0.0, 40.0));
    let p_neg = pin_or(sch, comp, 1, tp(0.0, -20.0));

    // Leads and circle body (centre (0, 10), radius 20).
    ctx.line(tp(0.0, 30.0), p_pos, st);
    ctx.line(tp(0.0, -10.0), p_neg, st);
    ctx.circle(tp(0.0, 10.0), 20.0, Color32::WHITE, st);

    // Plus sign in the upper half (same placement as the EWB AM/FM sources).
    let pm = ctx.stroke(1.05);
    ctx.line(tp(-4.0, 19.0), tp(4.0, 19.0), pm);
    ctx.line(tp(0.0, 15.0), tp(0.0, 23.0), pm);

    // FM lettering in the lower half of the source circle.
    let fs = (10.0 * ctx.zoom).clamp(7.5, 28.0);
    ctx.text(tp(0.0, 3.0), Align2::CENTER_CENTER, "FM", fs, ctx.ink);
}

/// Variable capacitor: two straight plates, horizontal leads and a diagonal
/// variable arrow through both plates (EWB `varc`).
fn draw_varc(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);

    let p0 = pin_or(sch, comp, 0, tp(-20.0, 0.0));
    let p1 = pin_or(sch, comp, 1, tp(20.0, 0.0));

    ctx.line(p0, tp(-5.0, 0.0), st);
    ctx.line(tp(5.0, 0.0), p1, st);
    // Two parallel capacitor plates, x = -5 and +5, y = -15..15.
    ctx.line(tp(-5.0, -15.0), tp(-5.0, 15.0), st);
    ctx.line(tp(5.0, -15.0), tp(5.0, 15.0), st);

    // Variable arrow from lower-left to upper-right with a filled head.
    let tip = tp(15.0, 15.0);
    ctx.line(tp(-15.0, -15.0), tip, st);
    filled_arrow_head(ctx, tip, rv(rot, 1.0, 1.0), st);
}

/// Crystal resonator: two outer plates with a rectangular quartz slab between
/// them and horizontal leads.
fn draw_cryst(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);

    let p0 = pin_or(sch, comp, 0, tp(-20.0, 0.0));
    let p1 = pin_or(sch, comp, 1, tp(20.0, 0.0));

    // Leads to the outer electrode plates.
    ctx.line(p0, tp(-7.5, 0.0), st);
    ctx.line(tp(7.5, 0.0), p1, st);
    ctx.line(tp(-7.5, -12.5), tp(-7.5, 12.5), st);
    ctx.line(tp(7.5, -12.5), tp(7.5, 12.5), st);

    // Quartz slab rectangle between the plates.
    let slab = [
        tp(-5.0, -15.0),
        tp(5.0, -15.0),
        tp(5.0, 15.0),
        tp(-5.0, 15.0),
    ];
    ctx.polygon(&slab, Color32::WHITE, st);
}

/// Analog switch: crossed switch-contact bowtie. In the base orientation the
/// control pair is vertical (top pin 1 `+`, bottom pin 0 `-`) and the switch
/// contacts are horizontal (left pin 2, right pin 3).
fn draw_analogsw(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);

    let p_ctrl_neg = pin_or(sch, comp, 0, tp(10.0, -20.0));
    let p_ctrl_pos = pin_or(sch, comp, 1, tp(10.0, 40.0));
    let p_sw_a = pin_or(sch, comp, 2, tp(-20.0, 10.0));
    let p_sw_b = pin_or(sch, comp, 3, tp(40.0, 10.0));

    // Leads from terminals to the contact body.
    ctx.line(p_ctrl_pos, tp(10.0, 17.5), st);
    ctx.line(p_ctrl_neg, tp(10.0, 2.5), st);
    ctx.line(p_sw_a, tp(-5.0, 10.0), st);
    ctx.line(tp(25.0, 10.0), p_sw_b, st);

    // Left and right vertical contact bars.
    ctx.line(tp(-5.0, -5.0), tp(-5.0, 10.0), st);
    ctx.line(tp(-5.0, 10.0), tp(-5.0, 25.0), st);
    ctx.line(tp(25.0, -5.0), tp(25.0, 10.0), st);
    ctx.line(tp(25.0, 10.0), tp(25.0, 25.0), st);

    // Upper and lower switch triangles meeting at the vertical control points.
    let upper_left = [
        tp(-5.0, 25.0),
        tp(-5.0, 10.0),
        tp(10.0, 17.5),
        tp(-5.0, 25.0),
    ];
    let lower_left = [
        tp(-5.0, -5.0),
        tp(10.0, 2.5),
        tp(-5.0, 10.0),
        tp(-5.0, -5.0),
    ];
    let upper_right = [
        tp(10.0, 17.5),
        tp(25.0, 25.0),
        tp(25.0, 10.0),
        tp(10.0, 17.5),
    ];
    let lower_right = [
        tp(10.0, 2.5),
        tp(25.0, -5.0),
        tp(25.0, 10.0),
        tp(10.0, 2.5),
    ];
    ctx.polyline(&upper_left, st, false);
    ctx.polyline(&lower_left, st, false);
    ctx.polyline(&upper_right, st, false);
    ctx.polyline(&lower_right, st, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ec_core::{Point, Schematic};

    fn with_painter<R>(f: impl FnOnce(&PainterCtx) -> R) -> R {
        let ctx = egui::Context::default();
        let mut out = None;
        let mut f = Some(f);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(800.0, 600.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("wave4_c_test"));
            let p = ctx.layer_painter(layer);
            let xf = Xf {
                origin: egui::Pos2::new(400.0, 300.0),
                center: egui::Vec2::ZERO,
                zoom: 1.0,
            };
            let signals = std::collections::HashMap::new();
            let pctx = PainterCtx {
                p: &p,
                xf,
                zoom: 1.0,
                ink: INK,
                signals: &signals,
                gost: false,
            };
            out = Some((f.take().expect("frame runs once"))(&pctx));
        });
        out.expect("egui frame ran")
    }

    fn dispatch(library: &str, name: &str, rotation: u8) -> bool {
        let sch = Schematic::default();
        let mut comp = ec_core::edit::make_external(library, name, 0, Point::new(0, 0));
        comp.rotation = rotation;
        with_painter(|ctx| draw_external(ctx, &sch, &comp, library, name))
    }

    #[test]
    fn owned_names_draw_and_return_true() {
        for name in ["sqrwave", "fm", "fsk", "pwl", "varc", "cryst", "analogsw"] {
            assert!(dispatch("ANALOG", name, 0), "ANALOG:{name} should draw");
        }
        // Case-insensitive library and cell names.
        assert!(dispatch("analog", "SqrWave", 0));
        assert!(dispatch("Analog", "FM", 0));
        assert!(dispatch("aNaLoG", "FsK", 0));
        assert!(dispatch("ANALOG", "PwL", 0));
        assert!(dispatch("Analog", "VaRc", 0));
        assert!(dispatch("analog", "CRYST", 0));
        assert!(dispatch("AnAlOg", "AnalogSW", 0));
    }

    #[test]
    fn owned_names_draw_across_all_rotations() {
        for name in ["sqrwave", "fm", "fsk", "pwl", "varc", "cryst", "analogsw"] {
            for rot in 0..8u8 {
                assert!(
                    dispatch("ANALOG", name, rot),
                    "ANALOG:{name} rot {rot} should draw"
                );
            }
        }
    }

    #[test]
    fn unowned_names_return_false() {
        for (lib, name) in [
            ("DIGITAL", "sqrwave"),
            ("CHIP", "sqrwave"),
            ("ANALOG", "sinewave"),
            ("ANALOG", "triwave"),
            ("ANALOG", "am"),
            ("ANALOG", "555"),
            ("ANALOG", "unknown"),
            ("", "varc"),
        ] {
            assert!(
                !dispatch(lib, name, 0),
                "{lib}:{name} should not be owned by wave4_c"
            );
        }
        let sch = Schematic::default();
        let comp = ec_core::edit::make_external("ANALOG", "fm", 0, Point::new(0, 0));
        with_painter(|ctx| {
            for pn in 32..=37 {
                assert!(!draw_builtin(ctx, &sch, &comp, pn));
            }
        });
    }
}
