//! Wave 4 (b) EWB 5.12 symbol drawing.
//!
//! Each group owns its own module; `draw_builtin` / `draw_external` return
//! `true` when the element was handled. Use `crate::symbols::*` helpers
//! (`PainterCtx`, `pos_of`, `wire_pin_points`, `pin`, `perp`, ...).
//!
//! Owned library cells:
//! * `DIGITAL:Tri` — tri-state buffer (D, EN; triangle body).
//! * `DIGITAL:Schmitt` — Schmitt trigger (input, output; hysteresis loop).
//! * `DIGITAL:RS` — RS flip-flop (R, S, Q, Q'; labelled rectangle).
//! * `DIGITAL:Seg7` — 7-segment display (a..g, COM; seven-segment "8" glyph).
//! * `DIGITAL:Table` — 4x4 lookup/truth-table block (A..D, Y0..Y3).
//! * `ANALOG:sinewave` — voltage-controlled sine source (+ / - outputs, Vc).
//! * `ANALOG:triwave` — voltage-controlled triangle source (+ / - outputs, Vc).

use crate::symbols::*;
use ec_core::{Component, Schematic};
use egui::{Align2, Color32, Stroke, Vec2};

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
    if library.eq_ignore_ascii_case("DIGITAL") {
        if name.eq_ignore_ascii_case("Tri") {
            draw_tri(ctx, sch, comp);
            return true;
        }
        if name.eq_ignore_ascii_case("Schmitt") {
            draw_schmitt(ctx, sch, comp);
            return true;
        }
        if name.eq_ignore_ascii_case("RS") {
            draw_rs(ctx, sch, comp);
            return true;
        }
        if name.eq_ignore_ascii_case("Seg7") {
            draw_seg7(ctx, sch, comp);
            return true;
        }
        if name.eq_ignore_ascii_case("Table") {
            draw_table(ctx, sch, comp);
            return true;
        }
        return false;
    }
    if library.eq_ignore_ascii_case("ANALOG") {
        if name.eq_ignore_ascii_case("sinewave") {
            draw_wave_source(ctx, sch, comp, false);
            return true;
        }
        if name.eq_ignore_ascii_case("triwave") {
            draw_wave_source(ctx, sch, comp, true);
            return true;
        }
    }
    false
}

/// Float mirror of `ec_core::orientation_transform` for base symbol geometry.
fn rv(rot: u8, x: f32, y: f32) -> Vec2 {
    match rot & 7 {
        0 => Vec2::new(x, y),
        1 => Vec2::new(-y, x),
        2 => Vec2::new(-x, -y),
        3 => Vec2::new(y, x),
        4 => Vec2::new(x, -y),
        5 => Vec2::new(-y, -x),
        6 => Vec2::new(-x, y),
        _ => Vec2::new(y, -x),
    }
}

fn pin_at(sch: &Schematic, comp: &Component, n: u32, fallback: Vec2) -> Vec2 {
    pin(sch, comp, n).unwrap_or(fallback)
}

fn dot(ctx: &PainterCtx, p: Vec2) {
    ctx.circle(p, 1.35, INK, Stroke::NONE);
}

fn label_fs(zoom: f32) -> f32 {
    (8.5 * zoom).clamp(6.5, 15.0)
}

fn small_fs(zoom: f32) -> f32 {
    (6.6 * zoom).clamp(5.5, 12.0)
}

fn mini_arrow(ctx: &PainterCtx, tip: Vec2, dir: Vec2, stroke: Stroke) {
    let u = dir.normalized();
    let n = perp(u);
    let base = tip - u * 2.4;
    ctx.line(base + n * 1.5, tip, stroke);
    ctx.line(base - n * 1.5, tip, stroke);
}

/// Tri-state buffer: triangle body, data input on the left, active enable on
/// the bottom edge, output from the tip.
fn draw_tri(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);
    let fs = small_fs(ctx.zoom);

    let p_data = pin_at(sch, comp, 0, tp(-20.0, 0.0));
    let p_en = pin_at(sch, comp, 1, tp(10.0, -20.0));
    let p_out = pin_at(sch, comp, 2, tp(40.0, 0.0));

    ctx.polygon(
        &[tp(-10.0, 11.0), tp(-10.0, -11.0), tp(28.0, 0.0)],
        Color32::WHITE,
        st,
    );
    ctx.line(p_data, tp(-10.0, 0.0), st);
    // Enable lead reaches the lower sloped edge at x = 10.
    ctx.line(p_en, tp(10.0, -5.3), st);
    ctx.line(tp(28.0, 0.0), p_out, st);

    ctx.text(tp(-2.5, 0.0), Align2::CENTER_CENTER, "D", fs, INK);
    ctx.text(tp(14.5, -13.0), Align2::CENTER_CENTER, "EN", fs, INK);
    ctx.text(tp(33.0, 4.0), Align2::CENTER_CENTER, "Y", fs, INK);
    dot(ctx, p_data);
    dot(ctx, p_en);
    dot(ctx, p_out);
}

/// Schmitt trigger: triangle body with a hysteresis loop + directional arrows.
fn draw_schmitt(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);
    let thin = ctx.stroke(0.95);

    let p_in = pin_at(sch, comp, 0, tp(-20.0, 0.0));
    let p_out = pin_at(sch, comp, 1, tp(40.0, 0.0));

    ctx.polygon(
        &[tp(-10.0, 10.0), tp(-10.0, -10.0), tp(28.0, 0.0)],
        Color32::WHITE,
        st,
    );
    ctx.line(p_in, tp(-10.0, 0.0), st);
    ctx.line(tp(28.0, 0.0), p_out, st);

    // Hysteresis glyph: small loop with opposing arrows on top and bottom.
    let lp = [
        tp(-3.0, -2.6),
        tp(7.0, -2.6),
        tp(7.0, 2.6),
        tp(-3.0, 2.6),
        tp(-3.0, -2.6),
    ];
    ctx.polyline(&lp, thin, false);
    mini_arrow(ctx, tp(7.0, 2.6), rv(rot, 1.0, 0.0), thin);
    mini_arrow(ctx, tp(-3.0, -2.6), rv(rot, -1.0, 0.0), thin);
    dot(ctx, p_in);
    dot(ctx, p_out);
}

/// RS flip-flop: rectangular block labelled R, S on the left and Q, Q' on the
/// right.
fn draw_rs(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);
    let fs = label_fs(ctx.zoom);

    let p_r = pin_at(sch, comp, 0, tp(-20.0, 10.0));
    let p_s = pin_at(sch, comp, 1, tp(-20.0, -10.0));
    let p_q = pin_at(sch, comp, 2, tp(40.0, 10.0));
    let p_qn = pin_at(sch, comp, 3, tp(40.0, -10.0));

    ctx.polygon(
        &[
            tp(-10.0, -17.0),
            tp(30.0, -17.0),
            tp(30.0, 17.0),
            tp(-10.0, 17.0),
        ],
        Color32::WHITE,
        st,
    );
    ctx.line(p_r, tp(-10.0, 10.0), st);
    ctx.line(p_s, tp(-10.0, -10.0), st);
    ctx.line(tp(30.0, 10.0), p_q, st);
    ctx.line(tp(30.0, -10.0), p_qn, st);

    ctx.text(tp(-3.0, 10.0), Align2::CENTER_CENTER, "R", fs, INK);
    ctx.text(tp(-3.0, -10.0), Align2::CENTER_CENTER, "S", fs, INK);
    ctx.text(tp(22.5, 10.0), Align2::CENTER_CENTER, "Q", fs, INK);
    ctx.text(tp(22.5, -10.0), Align2::CENTER_CENTER, "Q'", fs, INK);

    dot(ctx, p_r);
    dot(ctx, p_s);
    dot(ctx, p_q);
    dot(ctx, p_qn);
}

/// Raw 7-segment display without decoder: a..g pins down the left side, common
/// on the right, with a seven-segment "8" glyph in the window.
fn draw_seg7(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);
    let seg_st = ctx.stroke(1.3);
    let small = small_fs(ctx.zoom);

    ctx.polygon(
        &[
            tp(-10.0, -34.0),
            tp(30.0, -34.0),
            tp(30.0, 34.0),
            tp(-10.0, 34.0),
        ],
        Color32::WHITE,
        st,
    );

    let names = ["a", "b", "c", "d", "e", "f", "g"];
    for (i, name) in names.iter().enumerate() {
        let y = 30.0 - i as f32 * 10.0;
        let p = pin_at(sch, comp, i as u32, tp(-20.0, y));
        ctx.line(p, tp(-10.0, y), st);
        ctx.text(tp(-5.5, y), Align2::CENTER_CENTER, name, small, INK);
        dot(ctx, p);
    }
    let p_com = pin_at(sch, comp, 7, tp(40.0, 0.0));
    ctx.line(tp(30.0, 0.0), p_com, st);
    dot(ctx, p_com);
    ctx.text(tp(10.0, -28.5), Align2::CENTER_CENTER, "COM", small, INK);

    // Seven-segment "8" glyph centred in the display window.
    let cx = 10.0;
    let hw = 5.0;
    let top = 18.0;
    let mid = 0.0;
    let bot = -18.0;
    let segs = [
        ((cx - hw, top), (cx + hw, top)),
        ((cx + hw, top - 1.5), (cx + hw, mid + 1.5)),
        ((cx + hw, mid - 1.5), (cx + hw, bot + 1.5)),
        ((cx - hw, bot), (cx + hw, bot)),
        ((cx - hw, mid - 1.5), (cx - hw, bot + 1.5)),
        ((cx - hw, top - 1.5), (cx - hw, mid + 1.5)),
        ((cx - hw, mid), (cx + hw, mid)),
    ];
    for ((x1, y1), (x2, y2)) in segs {
        ctx.line(tp(x1, y1), tp(x2, y2), seg_st);
    }
}

/// Lookup table / truth-table block: four inputs A..D on the left, four
/// outputs Y0..Y3 on the right, and a compact 2x2 table grid in the centre.
fn draw_table(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);
    let thin = ctx.stroke(0.9);
    let small = small_fs(ctx.zoom);

    ctx.polygon(
        &[
            tp(-10.0, -19.0),
            tp(30.0, -19.0),
            tp(30.0, 19.0),
            tp(-10.0, 19.0),
        ],
        Color32::WHITE,
        st,
    );

    let in_labels = ["A", "B", "C", "D"];
    let out_labels = ["Y0", "Y1", "Y2", "Y3"];
    for i in 0..4usize {
        let y = 15.0 - i as f32 * 10.0;
        let p_in = pin_at(sch, comp, i as u32, tp(-20.0, y));
        ctx.line(p_in, tp(-10.0, y), st);
        ctx.text(tp(-4.0, y), Align2::CENTER_CENTER, in_labels[i], small, INK);
        dot(ctx, p_in);

        let p_out = pin_at(sch, comp, (4 + i) as u32, tp(40.0, y));
        ctx.line(tp(30.0, y), p_out, st);
        ctx.text(tp(23.5, y), Align2::CENTER_CENTER, out_labels[i], small, INK);
        dot(ctx, p_out);
    }

    // Truth-table grid: 8x12 box split into four cells.
    for (a, b) in [
        ((6.0, -6.0), (14.0, -6.0)),
        ((14.0, -6.0), (14.0, 6.0)),
        ((14.0, 6.0), (6.0, 6.0)),
        ((6.0, 6.0), (6.0, -6.0)),
        ((10.0, -6.0), (10.0, 6.0)),
        ((6.0, 0.0), (14.0, 0.0)),
    ] {
        ctx.line(tp(a.0, a.1), tp(b.0, b.1), thin);
    }
}

/// Voltage-controlled sine / triangle wave source: circular source body with
/// `+` and `-` output terminals and a `Vc` control input on the right.
fn draw_wave_source(ctx: &PainterCtx, sch: &Schematic, comp: &Component, triangle: bool) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tp = |x: f32, y: f32| pos + rv(rot, x, y);
    let st = ctx.stroke(1.15);
    let wave_st = ctx.stroke(1.2);
    let small = small_fs(ctx.zoom);

    let p_pos = pin_at(sch, comp, 0, tp(0.0, 40.0));
    let p_neg = pin_at(sch, comp, 1, tp(0.0, -20.0));
    let p_vc = pin_at(sch, comp, 2, tp(40.0, 10.0));

    // Leads from the circle boundary (centre (0,10), r=20) to the terminals.
    ctx.line(tp(0.0, 30.0), p_pos, st);
    ctx.line(tp(0.0, -10.0), p_neg, st);
    ctx.line(tp(20.0, 10.0), p_vc, st);
    ctx.circle(tp(0.0, 10.0), 20.0, Color32::WHITE, st);

    // Polarity marks.
    let pm = ctx.stroke(1.05);
    ctx.line(tp(-3.5, 22.0), tp(3.5, 22.0), pm);
    ctx.line(tp(0.0, 18.5), tp(0.0, 25.5), pm);
    ctx.line(tp(-3.5, -2.0), tp(3.5, -2.0), pm);

    if triangle {
        let pts = [
            tp(-11.0, 10.0),
            tp(-5.5, 4.0),
            tp(0.0, 16.0),
            tp(5.5, 4.0),
            tp(11.0, 10.0),
        ];
        ctx.polyline(&pts, wave_st, false);
    } else {
        let mut pts = Vec::with_capacity(25);
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            let x = -11.0 + 22.0 * t;
            let y = 10.0 + 5.5 * (t * std::f32::consts::TAU).sin();
            pts.push(tp(x, y));
        }
        ctx.polyline(&pts, wave_st, false);
    }

    ctx.text(tp(29.0, 15.0), Align2::CENTER_CENTER, "Vc", small, INK);
    dot(ctx, p_pos);
    dot(ctx, p_neg);
    dot(ctx, p_vc);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ec_core::Point;

    const OWNED: &[(&str, &str)] = &[
        ("DIGITAL", "Tri"),
        ("DIGITAL", "Schmitt"),
        ("DIGITAL", "RS"),
        ("DIGITAL", "Seg7"),
        ("DIGITAL", "Table"),
        ("ANALOG", "sinewave"),
        ("ANALOG", "triwave"),
    ];

    fn with_ctx(f: impl FnOnce(&PainterCtx)) {
        let egui_ctx = egui::Context::default();
        let mut f = Some(f);
        let _ = egui_ctx.run(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::new("wave4_b_test"),
            ));
            let signals = std::collections::HashMap::new();
            let pctx = PainterCtx {
                p: &painter,
                xf: Xf {
                    origin: egui::pos2(0.0, 0.0),
                    center: Vec2::ZERO,
                    zoom: 1.0,
                },
                zoom: 1.0,
                ink: INK,
                signals: &signals,
                gost: false,
            };
            f.take().unwrap()(&pctx);
        });
    }

    #[test]
    fn draw_external_owns_exactly_the_seven_cells() {
        with_ctx(|ctx| {
            let mut sch = Schematic::default();
            for &(lib, name) in OWNED {
                for rot in 0u8..8 {
                    let mut comp = ec_core::edit::make_external(
                        lib,
                        name,
                        sch.components.len(),
                        Point::new(0, 0),
                    );
                    comp.rotation = rot;
                    comp.pins = ec_core::edit::external_pin_offsets(lib, name, rot);
                    let id = comp.id;
                    sch.components.push(comp);
                    let comp = &sch.components[id];
                    assert!(
                        draw_external(ctx, &sch, comp, lib, name),
                        "{lib}:{name} rot {rot} should be drawn"
                    );
                    // Case-insensitive dispatch.
                    assert!(
                        draw_external(
                            ctx,
                            &sch,
                            comp,
                            &lib.to_ascii_lowercase(),
                            &name.to_ascii_uppercase(),
                        ),
                        "{lib}:{name} rot {rot} mixed-case dispatch"
                    );
                }
            }
        });
    }

    #[test]
    fn draw_external_rejects_unowned_names() {
        with_ctx(|ctx| {
            let sch = Schematic::default();
            for (lib, name) in [
                ("DIGITAL", "And2"),
                ("DIGITAL", "Seg7D"),
                ("DIGITAL", "D"),
                ("DIGITAL", "JK"),
                ("ANALOG", "555"),
                ("ANALOG", "clock"),
                ("ANALOG", "sine"),
                ("ANALOG", "tri"),
                ("CHIP", "74151"),
                ("DIGITAL", "sinewave"),
                ("ANALOG", "Tri"),
                ("FOO", "Tri"),
            ] {
                let comp = ec_core::edit::make_external(lib, name, 0, Point::new(0, 0));
                assert!(
                    !draw_external(ctx, &sch, &comp, lib, name),
                    "{lib}:{name} must not be owned"
                );
            }
        });
    }

    #[test]
    fn draw_builtin_does_not_own_any_part() {
        with_ctx(|ctx| {
            let sch = Schematic::default();
            let comp = ec_core::edit::make_external("DIGITAL", "Tri", 0, Point::new(0, 0));
            for pn in 32..=37 {
                assert!(!draw_builtin(ctx, &sch, &comp, pn));
            }
        });
    }
}
