//! Wave 4 (a) EWB 5.12 symbol drawing.
//!
//! Owns built-in controlled sources (`VCVS` 32, `CCCS` 33, `VCCS` 34),
//! controlled switches (`36`, `37`) and the `DIGITAL:Vdd` / `DIGITAL:Pull`
//! single-pin library cells. `draw_builtin` / `draw_external` return `true`
//! only for elements handled here.

use crate::symbols::*;
use ec_core::{Component, Schematic};
use egui::{Align2, Color32, Stroke, Vec2};

/// Float equivalent of `ec_core::orientation_transform` for local glyph points.
fn rot_vec(rot: u8, v: Vec2) -> Vec2 {
    match rot & 7 {
        0 => v,
        1 => Vec2::new(-v.y, v.x),
        2 => Vec2::new(-v.x, -v.y),
        3 => Vec2::new(v.y, v.x),
        4 => Vec2::new(v.x, -v.y),
        5 => Vec2::new(-v.y, -v.x),
        6 => Vec2::new(-v.x, v.y),
        _ => Vec2::new(v.y, -v.x),
    }
}

/// Local symbol frame anchored at the component position and rotated by its
/// EWB orientation code. Local coordinates match the rotation-0 pin table.
#[derive(Clone, Copy)]
struct Local {
    pos: Vec2,
    rot: u8,
}

impl Local {
    fn new(comp: &Component) -> Self {
        // Prefer explicit editor pin geometry when present: `make_component`
        // rotates explicit pins quarter-turn by quarter-turn, which can differ
        // from the catalog table's mirror codes.
        let mut rot = comp.rotation & 7;
        if let Some(pins) = &comp.pins {
            let has_four = pins.iter().any(|(p, _, _)| *p == 3);
            let (bx, by) = if has_four { (-10, 40) } else { (0, -20) };
            if let Some(&(_, px, py)) = pins.iter().find(|(p, _, _)| *p == 0) {
                if let Some(found) = (0..8u8).find(|&r| {
                    ec_core::orientation_transform(r, bx, by) == (px, py)
                }) {
                    rot = found;
                }
            }
        }
        Self {
            pos: pos_of(comp),
            rot,
        }
    }

    fn pt(&self, x: f32, y: f32) -> Vec2 {
        self.pos + rot_vec(self.rot, Vec2::new(x, y))
    }

    fn line(&self, ctx: &PainterCtx, a: (f32, f32), b: (f32, f32), st: Stroke) {
        ctx.line(self.pt(a.0, a.1), self.pt(b.0, b.1), st);
    }

    fn poly(&self, ctx: &PainterCtx, pts: &[(f32, f32)], fill: Color32, st: Stroke) {
        let screen: Vec<Vec2> = pts.iter().map(|&(x, y)| self.pt(x, y)).collect();
        ctx.polygon(&screen, fill, st);
    }

    fn plus(&self, ctx: &PainterCtx, x: f32, y: f32, h: f32, st: Stroke) {
        self.line(ctx, (x - h, y), (x + h, y), st);
        self.line(ctx, (x, y - h), (x, y + h), st);
    }

    fn minus(&self, ctx: &PainterCtx, x: f32, y: f32, h: f32, st: Stroke) {
        self.line(ctx, (x - h, y), (x + h, y), st);
    }
}

fn local_pin(lo: Local, n: u32) -> Vec2 {
    let (x, y) = match n {
        0 => (-10.0, 40.0),
        1 => (-10.0, -20.0),
        2 => (30.0, -20.0),
        _ => (30.0, 40.0),
    };
    lo.pt(x, y)
}

fn terminal_pin(sch: &Schematic, comp: &Component, lo: Local, n: u32) -> Vec2 {
    pin(sch, comp, n).unwrap_or_else(|| local_pin(lo, n))
}

fn draw_current_arrow(ctx: &PainterCtx, lo: Local, x: f32) {
    let st = ctx.stroke(1.15);
    lo.line(ctx, (x, 21.0), (x, 7.0), st);
    lo.poly(
        ctx,
        &[(x - 4.0, 7.0), (x + 4.0, 7.0), (x, 1.0)],
        ctx.ink,
        Stroke::NONE,
    );
}

/// Controlled source (`32` VCVS, `33` CCCS, `34` VCCS): control port on the
/// left (voltage `+/-` or current-sense arrow), dependent source on the right
/// (voltage diamond with `+/-` or current-source diamond with an arrow).
fn draw_controlled_source(
    ctx: &PainterCtx,
    sch: &Schematic,
    comp: &Component,
    pn: u32,
) {
    let lo = Local::new(comp);
    let st = ctx.stroke(1.15);
    let fine = ctx.stroke(1.0);
    let p0 = terminal_pin(sch, comp, lo, 0);
    let p1 = terminal_pin(sch, comp, lo, 1);
    let p2 = terminal_pin(sch, comp, lo, 2);
    let p3 = terminal_pin(sch, comp, lo, 3);

    ctx.line(p0, lo.pt(-10.0, 28.0), st);
    ctx.line(p1, lo.pt(-10.0, -7.0), st);
    ctx.line(p3, lo.pt(30.0, 28.0), st);
    ctx.line(p2, lo.pt(30.0, -7.0), st);

    // Left control port.
    lo.poly(
        ctx,
        &[(-18.0, -7.0), (-2.0, -7.0), (-2.0, 28.0), (-18.0, 28.0)],
        Color32::WHITE,
        st,
    );
    if pn == 33 {
        draw_current_arrow(ctx, lo, -10.0);
    } else {
        lo.plus(ctx, -10.0, 17.0, 3.2, st);
        lo.minus(ctx, -10.0, 3.0, 3.2, st);
    }

    // Dashed control link.
    for (x0, x1) in [(-2.0_f32, 0.0_f32), (4.5, 6.5), (11.0, 12.5)] {
        lo.line(ctx, (x0, 10.5), (x1, 10.5), fine);
    }

    // Right dependent source diamond.
    lo.poly(
        ctx,
        &[(30.0, 28.0), (47.5, 10.5), (30.0, -7.0), (12.5, 10.5)],
        Color32::WHITE,
        st,
    );
    if pn == 32 {
        lo.plus(ctx, 30.0, 17.0, 3.2, st);
        lo.minus(ctx, 30.0, 3.0, 3.2, st);
    } else {
        draw_current_arrow(ctx, lo, 30.0);
    }

    for p in [p0, p1, p2, p3] {
        ctx.circle(p, 1.5, ctx.ink, Stroke::NONE);
    }

    let label = match pn {
        32 => "VCVS",
        33 => "CCCS",
        _ => "VCCS",
    };
    let fs = (7.8 * ctx.zoom).clamp(7.0, 15.0);
    ctx.text(lo.pt(10.0, 34.5), Align2::CENTER_CENTER, label, fs, ctx.ink);
}

/// Controlled switch (`36` voltage-controlled, `37` current-controlled):
/// control port on the left, switch contacts on the right.
fn draw_controlled_switch(
    ctx: &PainterCtx,
    sch: &Schematic,
    comp: &Component,
    pn: u32,
) {
    let lo = Local::new(comp);
    let st = ctx.stroke(1.15);
    let fine = ctx.stroke(1.0);
    let p0 = terminal_pin(sch, comp, lo, 0);
    let p1 = terminal_pin(sch, comp, lo, 1);
    let p2 = terminal_pin(sch, comp, lo, 2);
    let p3 = terminal_pin(sch, comp, lo, 3);

    ctx.line(p0, lo.pt(-10.0, 28.0), st);
    ctx.line(p1, lo.pt(-10.0, -7.0), st);
    ctx.line(p3, lo.pt(30.0, 27.2), st);
    ctx.line(p2, lo.pt(30.0, -6.2), st);

    // Left control port.
    lo.poly(
        ctx,
        &[(-18.0, -7.0), (-2.0, -7.0), (-2.0, 28.0), (-18.0, 28.0)],
        Color32::WHITE,
        st,
    );
    if pn == 37 {
        draw_current_arrow(ctx, lo, -10.0);
    } else {
        lo.plus(ctx, -10.0, 17.0, 3.2, st);
        lo.minus(ctx, -10.0, 3.0, 3.2, st);
    }

    // Dashed control link to the switch.
    for (x0, x1) in [
        (-2.0_f32, 0.0_f32),
        (4.5, 7.0),
        (11.5, 14.0),
        (18.5, 21.0),
        (25.5, 27.5),
    ] {
        lo.line(ctx, (x0, 10.5), (x1, 10.5), fine);
    }

    // Switch contacts and blade (status 1 closes the switch).
    let top = lo.pt(30.0, 25.0);
    let bottom = lo.pt(30.0, -4.0);
    ctx.circle(top, 2.2, Color32::WHITE, st);
    ctx.circle(bottom, 2.2, Color32::WHITE, st);
    if comp.status == 1 {
        lo.line(ctx, (30.0, 22.8), (30.0, -1.8), st);
    } else {
        lo.line(ctx, (30.0, 22.8), (24.5, 0.0), ctx.stroke(1.3));
    }

    for p in [p0, p1, p2, p3] {
        ctx.circle(p, 1.5, ctx.ink, Stroke::NONE);
    }

    let fs = (7.8 * ctx.zoom).clamp(7.0, 15.0);
    ctx.text(lo.pt(10.0, 34.5), Align2::CENTER_CENTER, "SW", fs, ctx.ink);
}

/// Draw one of the group's built-in parts (`PartNum` 32..37); return false if
/// this group does not own `pn`.
pub(crate) fn draw_builtin(
    ctx: &PainterCtx,
    sch: &Schematic,
    comp: &Component,
    pn: u32,
) -> bool {
    match pn {
        32..=34 => {
            draw_controlled_source(ctx, sch, comp, pn);
            true
        }
        36 | 37 => {
            draw_controlled_switch(ctx, sch, comp, pn);
            true
        }
        _ => false,
    }
}

fn draw_vdd(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let lo = Local::new(comp);
    let st = ctx.stroke(1.15);
    let lead = pin(sch, comp, 0).unwrap_or_else(|| lo.pt(0.0, -20.0));
    ctx.line(lead, lo.pt(0.0, 0.0), st);
    // Supply rail bar.
    ctx.line(lo.pt(-8.0, 0.0), lo.pt(8.0, 0.0), st);
    ctx.circle(lead, 1.6, ctx.ink, Stroke::NONE);
    let fs = (7.8 * ctx.zoom).clamp(7.0, 15.0);
    ctx.text(lo.pt(0.0, 8.0), Align2::CENTER_CENTER, "Vdd", fs, ctx.ink);
}

fn draw_pull(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let lo = Local::new(comp);
    let st = ctx.stroke(1.15);
    let lead = pin(sch, comp, 0).unwrap_or_else(|| lo.pt(0.0, -20.0));
    ctx.line(lead, lo.pt(0.0, -12.0), st);
    let zigzag = [
        (0.0_f32, -12.0_f32),
        (5.0, -10.5),
        (-5.0, -7.5),
        (5.0, -4.5),
        (-5.0, -1.5),
        (5.0, 1.5),
        (-5.0, 4.5),
        (0.0, 6.0),
    ];
    let pts: Vec<Vec2> = zigzag.iter().map(|&(x, y)| lo.pt(x, y)).collect();
    ctx.polyline(&pts, st, false);
    ctx.line(lo.pt(0.0, 6.0), lo.pt(0.0, 10.0), st);
    ctx.line(lo.pt(-8.0, 10.0), lo.pt(8.0, 10.0), st);
    ctx.circle(lead, 1.6, ctx.ink, Stroke::NONE);
    let fs = (7.8 * ctx.zoom).clamp(7.0, 15.0);
    ctx.text(lo.pt(0.0, 17.0), Align2::CENTER_CENTER, "Pull", fs, ctx.ink);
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
    if !library.eq_ignore_ascii_case("DIGITAL") {
        return false;
    }
    if name.eq_ignore_ascii_case("Vdd") {
        draw_vdd(ctx, sch, comp);
        true
    } else if name.eq_ignore_ascii_case("Pull") {
        draw_pull(ctx, sch, comp);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ec_core::Point;

    fn with_painter<F>(f: F)
    where
        F: for<'a, 'b> Fn(&'a PainterCtx<'b>),
    {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(900.0, 700.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let painter = ui.painter().clone();
                let xf = Xf {
                    origin: egui::Pos2::new(450.0, 350.0),
                    center: Vec2::ZERO,
                    zoom: 2.0,
                };
                let signals = std::collections::HashMap::new();
                let pctx = PainterCtx {
                    p: &painter,
                    xf,
                    zoom: xf.zoom,
                    ink: INK,
                    signals: &signals,
                    gost: false,
                };
                f(&pctx);
            });
        });
    }

    #[test]
    fn dispatch_owned_builtins_and_reject_others() {
        let mut sch = Schematic::default();
        for pn in [32_u32, 33, 34, 36, 37] {
            for rot in 0..8u8 {
                let id = sch.add_builtin(pn, Point::new(100, 100), (rot % 4) as u32);
                sch.components[id].rotation = rot;
                sch.components[id].pins = None;
            }
        }
        let unowned = [1_u32, 8, 15, 35, 38, 39, 99];
        for pn in unowned {
            let id = sch.add_builtin(pn, Point::new(200, 100), 0);
            sch.components[id].pins = None;
        }

        with_painter(|ctx| {
            for comp in &sch.components {
                let pn = comp.part_num().unwrap();
                let owned = matches!(pn, 32..=34 | 36 | 37);
                let handled = draw_builtin(ctx, &sch, comp, pn);
                assert_eq!(handled, owned, "part {pn} rot {}", comp.rotation);
            }
        });
    }

    #[test]
    fn dispatch_owned_externals_and_reject_others() {
        let mut sch = Schematic::default();
        let owned = [
            ("DIGITAL", "Vdd"),
            ("digital", "vdd"),
            ("DIGITAL", "VDD"),
            ("Digital", "Pull"),
            ("DIGITAL", "PULL"),
            ("digital", "pull"),
        ];
        for (lib, name) in owned {
            for rot in 0..8u8 {
                let id = sch.add_external(lib, name, Point::new(100, 100));
                sch.components[id].rotation = rot;
            }
        }
        let unowned = [
            ("DIGITAL", "And2"),
            ("DIGITAL", "Vss"),
            ("DIGITAL", "Probe"),
            ("ANALOG", "Vdd"),
            ("ANALOG", "Pull"),
            ("CHIP", "Pull"),
        ];
        for (lib, name) in unowned {
            let id = sch.add_external(lib, name, Point::new(200, 100));
            let _ = id;
        }

        with_painter(|ctx| {
            for comp in &sch.components {
                let (library, name) = match &comp.kind {
                    ec_core::ElementKind::External { library, name } => {
                        (library.as_str(), name.as_str())
                    }
                    _ => panic!("expected external component"),
                };
                let expected = library.eq_ignore_ascii_case("DIGITAL")
                    && (name.eq_ignore_ascii_case("Vdd") || name.eq_ignore_ascii_case("Pull"));
                let handled = draw_external(ctx, &sch, comp, library, name);
                assert_eq!(handled, expected, "{library}:{name} rot {}", comp.rotation);
            }
        });
    }
}
