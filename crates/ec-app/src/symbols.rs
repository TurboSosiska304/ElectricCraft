//! Schematic symbol rendering with egui painter.
//!
//! Symbols are drawn in ElectricCraft's modern take on the classic EWB 5.12
//! look: crisp navy ink on a light drafting sheet, blue reference designators
//! and warm value labels.

use ec_core::{catalog, Component, ElementKind, Point, Schematic};
use egui::{Align2, Color32, FontId, Painter, Pos2, Shape, Stroke, Vec2};

pub const INK: Color32 = Color32::from_rgb(22, 48, 82);
pub const INK_SOFT: Color32 = Color32::from_rgb(64, 92, 128);
pub const REF_BLUE: Color32 = Color32::from_rgb(29, 78, 216);
pub const VALUE_RED: Color32 = Color32::from_rgb(153, 52, 18);
pub const SELECT: Color32 = Color32::from_rgb(14, 165, 233);
pub const HOVER: Color32 = Color32::from_rgb(245, 158, 11);
pub const EXT_ANALOG: Color32 = Color32::from_rgb(180, 83, 9);
pub const EXT_DIGITAL: Color32 = Color32::from_rgb(13, 148, 136);
pub const EXT_CHIP: Color32 = Color32::from_rgb(124, 58, 237);

#[derive(Clone, Copy)]
pub struct Xf {
    /// Screen position of the view center.
    pub origin: Pos2,
    /// World coordinate at the view center (in EWB file units).
    pub center: Vec2,
    pub zoom: f32,
}

impl Xf {
    pub fn p(&self, w: Point) -> Pos2 {
        self.w(Vec2::new(w.x as f32, w.y as f32))
    }
    pub fn w(&self, v: Vec2) -> Pos2 {
        self.origin + (v - self.center) * self.zoom
    }
    pub fn world(&self, s: Pos2) -> Vec2 {
        self.center + (s - self.origin) / self.zoom
    }
    pub fn len(&self, v: f32) -> f32 {
        v * self.zoom
    }
}

/// Ten basic wire colors (0..9) plus the custom slot (stored in `Wire::custom_color`).
pub const BASIC_WIRE_COLORS: [(&str, [u8; 3]); 10] = [
    ("Graphite", [30, 41, 59]),
    ("Red", [220, 38, 38]),
    ("Green", [22, 163, 74]),
    ("Blue", [37, 99, 235]),
    ("Orange", [234, 88, 12]),
    ("Teal", [13, 148, 136]),
    ("Purple", [147, 51, 234]),
    ("Pink", [219, 39, 119]),
    ("Amber", [217, 119, 6]),
    ("Slate", [100, 116, 139]),
];

pub fn custom_rgb_to_color(rgb: u32) -> Color32 {
    Color32::from_rgb(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    )
}

pub fn color_to_custom_rgb(c: Color32) -> u32 {
    ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | (c.b() as u32)
}

/// Resolve the color used to draw a wire: custom color overrides the palette index.
pub fn wire_display_color(wire: &ec_core::Wire) -> Color32 {
    if let Some(rgb) = wire.custom_color {
        return custom_rgb_to_color(rgb);
    }
    wire_color(wire.color)
}

pub fn wire_color(code: u32) -> Color32 {
    if let Some((_, c)) = BASIC_WIRE_COLORS.get(code as usize) {
        return Color32::from_rgb(c[0], c[1], c[2]);
    }
    // Legacy EWB palette indices found in imported files.
    let legacy = [
        Color32::from_rgb(37, 99, 235), // 11 blue
        Color32::from_rgb(8, 145, 178), // 12 cyan
        Color32::from_rgb(147, 51, 234),// 13 violet
        Color32::from_rgb(22, 163, 74), // 14 green
    ];
    let n = code as usize;
    legacy[(n - 11) % legacy.len()]
}

fn external_pin_points(sch: &Schematic, comp: &Component) -> Vec<Vec2> {
    if let Some(pins) = comp.known_pins() {
        return pins
            .into_iter()
            .map(|(_, dx, dy)| {
                Vec2::new(
                    comp.position.x as f32 + dx as f32,
                    comp.position.y as f32 + dy as f32,
                )
            })
            .collect();
    }
    sch.derived_pins
        .iter()
        .filter(|&(&(el, _), _)| el == comp.id)
        .map(|(_, p)| Vec2::new(p.x as f32, p.y as f32))
        .collect()
}

pub fn external_box(sch: &Schematic, comp: &Component) -> (Vec2, Vec2) {
    let pts = external_pin_points(sch, comp);
    let mut any = false;
    let mut min = Vec2::new(f32::MAX, f32::MAX);
    let mut max = Vec2::new(f32::MIN, f32::MIN);
    for p in pts {
        any = true;
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    let label = match &comp.kind {
        ElementKind::External { library, name } => format!("{library}:{name}"),
        ElementKind::Instrument(n) => catalog::instrument_name(*n).to_string(),
        _ => String::new(),
    };
    let approx_w = ((label.chars().count() as f32) * 7.5 + 34.0).clamp(58.0, 190.0);
    let approx_h = 46.0;
    if !any {
        let cx = comp.position.x as f32 + 10.0;
        let cy = comp.position.y as f32;
        return (
            Vec2::new(cx - approx_w / 2.0, cy - approx_h / 2.0),
            Vec2::new(cx + approx_w / 2.0, cy + approx_h / 2.0),
        );
    }
    // The drawn body sits between the pin columns (a small margin inside pins).
    let body_min = Vec2::new(min.x + 18.0, min.y + 2.0);
    let body_max = Vec2::new(max.x - 18.0, max.y - 2.0);
    let w = (body_max.x - body_min.x).max(approx_w);
    let h = (body_max.y - body_min.y).max(approx_h);
    let cx = (min.x + max.x) / 2.0;
    let cy = (min.y + max.y) / 2.0;
    (
        Vec2::new(cx - w / 2.0, cy - h / 2.0),
        Vec2::new(cx + w / 2.0, cy + h / 2.0),
    )
}

/// World-space axis-aligned bounding box of a component symbol.
pub fn component_bounds(sch: &Schematic, comp: &Component) -> (Vec2, Vec2) {
    match &comp.kind {
        ElementKind::Builtin(pn) => {
            let mut min = Vec2::new(f32::MAX, f32::MAX);
            let mut max = Vec2::new(f32::MIN, f32::MIN);
            let pos = Vec2::new(comp.position.x as f32, comp.position.y as f32);
            let mut any = false;
            let pins: Vec<(u32, i32, i32)> = if let Some(p) = &comp.pins {
                p.clone()
            } else {
                catalog::pin_offsets(*pn, comp.rotation)
                    .map(|p| p.to_vec())
                    .unwrap_or_default()
            };
            for (_, dx, dy) in pins {
                let p = pos + Vec2::new(dx as f32, dy as f32);
                min = min.min(p);
                max = max.max(p);
                any = true;
            }
            if !any {
                min = pos - Vec2::new(28.0, 22.0);
                max = pos + Vec2::new(38.0, 22.0);
            }
            match *pn {
                // Ground extends below its pin.
                8 => {
                    max.y += 26.0;
                    min.x -= 16.0;
                    max.x += 16.0;
                }
                // Generic boxes are larger than their tiny pin clusters.
                14 | 19 | 20 | 21 | 22 | 23 | 24 | 25 | 26 | 27 | 28 | 29 | 30 | 31 | 36 | 37 => {
                    min = pos - Vec2::new(34.0, 28.0);
                    max = pos + Vec2::new(44.0, 28.0);
                }
                // Sources: circle around the pin midpoint.
                0 | 2 | 7 | 10 => {
                    let pad = 16.0;
                    min -= Vec2::new(pad, pad);
                    max += Vec2::new(pad, pad);
                }
                15 => {
                    min.x -= 4.0;
                    max.x += 2.0;
                }
                _ => {}
            }
            (min, max)
        }
        _ => external_box(sch, comp),
    }
}

pub fn hit_component(sch: &Schematic, comp: &Component, w: Vec2, tol: f32) -> bool {
    let (min, max) = component_bounds(sch, comp);
    // Node markers and connectors have tiny hit targets.
    let pad = match &comp.kind {
        ElementKind::Builtin(39) => 6.0,
        ElementKind::Builtin(9) => 8.0,
        ElementKind::Builtin(8) => 8.0,
        _ => tol,
    };
    w.x >= min.x - pad && w.x <= max.x + pad && w.y >= min.y - pad && w.y <= max.y + pad
}

pub struct PainterCtx<'a> {
    pub p: &'a Painter,
    pub xf: Xf,
    pub zoom: f32,
}

impl<'a> PainterCtx<'a> {
    fn stroke(&self, w: f32) -> Stroke {
        Stroke::new((self.xf.zoom * w).clamp(1.0, 3.2), INK)
    }
    fn line(&self, a: Vec2, b: Vec2, stroke: Stroke) {
        self.p
            .line_segment([self.xf.w(a), self.xf.w(b)], stroke);
    }
    fn polyline(&self, pts: &[Vec2], stroke: Stroke, closed: bool) {
        let screen: Vec<Pos2> = pts.iter().map(|v| self.xf.w(*v)).collect();
        if screen.len() < 2 {
            return;
        }
        if closed {
            self.p.add(Shape::closed_line(screen, stroke));
        } else {
            self.p.add(Shape::line(screen, stroke));
        }
    }
    fn circle(&self, c: Vec2, r: f32, fill: Color32, stroke: Stroke) {
        self.p
            .circle(self.xf.w(c), self.xf.len(r), fill, stroke);
    }
    fn text(&self, at: Vec2, align: Align2, text: &str, size: f32, color: Color32) {
        self.p.text(
            self.xf.w(at),
            align,
            text,
            FontId::proportional(size),
            color,
        );
    }
}

fn pin(sch: &Schematic, comp: &Component, n: u32) -> Option<Vec2> {
    sch.pin_position(comp.id, n)
        .map(|p| Vec2::new(p.x as f32, p.y as f32))
}

fn perp(u: Vec2) -> Vec2 {
    Vec2::new(-u.y, u.x)
}

fn arrow_head(ctx: &PainterCtx, tip: Vec2, dir: Vec2, stroke: Stroke) {
    let u = dir.normalized();
    let n = perp(u);
    let base = tip - u * 8.0;
    ctx.line(base + n * 4.5, tip, stroke);
    ctx.line(base - n * 4.5, tip, stroke);
}

pub fn draw_component(
    ctx: &PainterCtx,
    sch: &Schematic,
    comp: &Component,
    selected: bool,
    hovered: bool,
) {
    let (min, max) = component_bounds(sch, comp);
    let fs = (10.2 * ctx.zoom).clamp(9.5, 22.0);

    // Selection / hover halo.
    if selected || hovered {
        let color = if selected { SELECT } else { HOVER };
        let pad = 6.0;
        let r = egui::Rect::from_min_max(
            ctx.xf.w(min - Vec2::splat(pad)),
            ctx.xf.w(max + Vec2::splat(pad)),
        );
        ctx.p.rect_filled(
            r,
            egui::CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26),
        );
        ctx.p.rect_stroke(
            r,
            egui::CornerRadius::same(6),
            Stroke::new(1.6_f32, color),
            egui::StrokeKind::Inside,
        );
    }

    match &comp.kind {
        ElementKind::Builtin(pn) => draw_builtin(ctx, sch, comp, *pn),
        ElementKind::External { library, .. } => {
            draw_external(ctx, sch, comp, library)
        }
        ElementKind::Instrument(n) => draw_instrument(ctx, comp, *n),
    }

    // Reference designator and value labels.
    let is_node = comp.is_node_marker();
    let is_conn = comp.is_connector();
    let is_ground = comp.is_ground();
    if !is_node && !is_ground {
        if !comp.ref_id.is_empty() && (!is_conn || ctx.zoom > 2.6) {
            let anchor = if is_conn {
                Vec2::new(min.x, min.y - 2.0)
            } else {
                Vec2::new(min.x, min.y - 4.0)
            };
            ctx.text(anchor, Align2::LEFT_BOTTOM, &comp.ref_id, fs, REF_BLUE);
        }
    }
    if let Some(val) = comp.value_label() {
        let anchor = Vec2::new(min.x, max.y + 4.0);
        ctx.text(anchor, Align2::LEFT_TOP, &val, fs * 0.94, VALUE_RED);
    } else if let Some(label) = &comp.label {
        if !label.is_empty() {
            let anchor = Vec2::new(min.x, max.y + 4.0);
            ctx.text(anchor, Align2::LEFT_TOP, label, fs * 0.94, VALUE_RED);
        }
    }
}

fn draw_builtin(ctx: &PainterCtx, sch: &Schematic, comp: &Component, pn: u32) {
    let stroke = ctx.stroke(1.35);
    let thick = ctx.stroke(2.4);
    match pn {
        // Resistor
        1 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let body_len = (len - 20.0).clamp(24.0, 40.0).min(len);
                let lead = (len - body_len) / 2.0;
                let start = a + u * lead;
                let mut pts = vec![a, start];
                let amp = 8.5;
                let seg = body_len / 6.0;
                let dirs = [1.0, -1.0, 1.0, -1.0, 1.0, -1.0];
                for (i, sgn) in dirs.iter().enumerate() {
                    let base = start + u * (seg * (i as f32 + 0.5));
                    pts.push(base + n * (amp * sgn));
                }
                pts.push(start + u * body_len);
                pts.push(b);
                ctx.polyline(&pts, stroke, false);
            } else {
                draw_box(ctx, comp, "R");
            }
        }
        // Capacitor (polarised variants share the look)
        3 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let mid = (a + b) / 2.0;
                let gap = 4.5;
                let plate = 14.0;
                ctx.line(a, mid - u * gap, stroke);
                ctx.line(b, mid + u * gap, stroke);
                ctx.line(mid - u * gap - n * plate, mid - u * gap + n * plate, thick);
                ctx.line(mid + u * gap - n * plate, mid + u * gap + n * plate, thick);
            } else {
                draw_box(ctx, comp, "C");
            }
        }
        // Battery
        2 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let mid = (a + b) / 2.0;
                let g1 = mid - u * 3.5;
                let g2 = mid + u * 3.5;
                ctx.line(a, g1, stroke);
                ctx.line(g2, b, stroke);
                ctx.line(g1 - n * 15.0, g1 + n * 15.0, ctx.stroke(1.2));
                ctx.line(g2 - n * 8.0, g2 + n * 8.0, thick);
                // plus sign next to the long plate on the "a" side
                let plus = g1 - u * 9.0 + n * 12.0;
                ctx.line(plus - n * 3.0, plus + n * 3.0, ctx.stroke(1.0));
                ctx.line(plus - u * 3.0, plus + u * 3.0, ctx.stroke(1.0));
            } else {
                draw_box(ctx, comp, "V");
            }
        }
        // AC voltage source
        0 | 7 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let mid = (a + b) / 2.0;
                let r = 14.0;
                ctx.line(a, mid - u * r, stroke);
                ctx.line(b, mid + u * r, stroke);
                ctx.circle(mid, r, Color32::TRANSPARENT, stroke);
                if pn == 0 {
                    // sine wave
                    let mut pts = Vec::new();
                    for i in 0..=16 {
                        let t = i as f32 / 16.0;
                        let along = (t - 0.5) * 18.0;
                        let across = (t * std::f32::consts::TAU).sin() * 5.5;
                        pts.push(mid + u * along + n * across);
                    }
                    ctx.polyline(&pts, ctx.stroke(1.15), false);
                } else {
                    let tip = mid + u * 8.0;
                    ctx.line(mid - u * 8.0, tip, ctx.stroke(1.15));
                    arrow_head(ctx, tip, u, ctx.stroke(1.15));
                }
            } else {
                draw_box(ctx, comp, if pn == 0 { "AC" } else { "I" });
            }
        }
        // DC current source
        10 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let mid = (a + b) / 2.0;
                let r = 14.0;
                ctx.line(a, mid - u * r, stroke);
                ctx.line(b, mid + u * r, stroke);
                ctx.circle(mid, r, Color32::TRANSPARENT, stroke);
                let tip = mid + u * 7.0;
                ctx.line(mid - u * 7.0, tip, ctx.stroke(1.15));
                arrow_head(ctx, tip, u, ctx.stroke(1.15));
            } else {
                draw_box(ctx, comp, "I");
            }
        }
        // Diode / Zener / LED
        4 | 16 | 17 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let mid = (a + b) / 2.0;
                let r = 12.0;
                let tri_a = mid - u * r;
                let tri_b = mid + u * r;
                ctx.line(a, tri_a, stroke);
                ctx.line(tri_b, b, stroke);
                let tri = vec![tri_a, tri_b - n * 10.0, tri_b + n * 10.0];
                ctx.polyline(&tri, stroke, true);
                ctx.line(tri_b - n * 12.0, tri_b + n * 12.0, thick);
                if pn == 16 {
                    // zener wings
                    ctx.line(tri_b - n * 12.0, tri_b - n * 12.0 - u * 5.0, stroke);
                    ctx.line(tri_b + n * 12.0, tri_b + n * 12.0 + u * 5.0, stroke);
                }
                if pn == 17 {
                    // light arrows
                    for k in [-6.0f32, 4.0] {
                        let s = mid + n * k + u * 3.0;
                        let e = s + (n * 0.8 + u * 0.6) * 14.0;
                        ctx.line(s, e, ctx.stroke(1.1));
                        arrow_head(ctx, e, n * 0.8 + u * 0.6, ctx.stroke(1.1));
                    }
                }
            } else {
                draw_box(ctx, comp, "D");
            }
        }
        // NPN / PNP transistors
        5 | 11 => {
            if let (Some(base), Some(c), Some(e)) = (pin(sch, comp, 0), pin(sch, comp, 1), pin(sch, comp, 2)) {
                // identify collector (upper) and emitter (lower) by y
                let (col, em) = if c.y <= e.y { (c, e) } else { (e, c) };
                let side = if col.x >= base.x { 1.0 } else { -1.0 };
                let bar_x = base.x + side * ((col.x - base.x).abs() * 0.48).max(12.0);
                let cy = base.y;
                let hh = 12.0;
                let bar_top = Vec2::new(bar_x, cy - hh);
                let bar_bot = Vec2::new(bar_x, cy + hh);
                ctx.line(base, Vec2::new(bar_x, cy), stroke);
                ctx.line(bar_top, bar_bot, thick);
                let col_start = Vec2::new(bar_x, cy - hh * 0.45);
                let em_start = Vec2::new(bar_x, cy + hh * 0.45);
                ctx.line(col_start, col, stroke);
                ctx.line(em_start, em, stroke);
                // Base bar is on the side towards the collector/emitter pins.
                let dir_e = (em - em_start).normalized();
                let tip = em_start + dir_e * ((em - em_start).length() * 0.55);
                if pn == 5 {
                    // NPN: arrow points away from base towards emitter pin
                    arrow_head(ctx, tip, dir_e, ctx.stroke(1.3));
                } else {
                    // PNP: arrow points towards the base
                    arrow_head(ctx, tip, -dir_e, ctx.stroke(1.3));
                }
            } else {
                draw_box(ctx, comp, "Q");
            }
        }
        // Inductor
        6 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let r = 11.0f32;
                let body_len = (3.0 * r + r).min(len - 8.0);
                let lead = (len - body_len) / 2.0;
                ctx.line(a, a + u * lead, stroke);
                ctx.line(b - u * lead, b, stroke);
                let base = a + u * lead;
                let mut pts = Vec::new();
                let bumps = 3;
                let br = body_len / bumps as f32 / 2.0;
                for k in 0..bumps {
                    let start = base + u * (k as f32 * br * 2.0);
                    let center = start + u * br;
                    for i in 0..=8 {
                        let ang = std::f32::consts::PI * (i as f32 / 8.0);
                        let p = center - u * (ang.cos() * br) + n * (ang.sin() * br);
                        pts.push(p);
                    }
                }
                ctx.polyline(&pts, stroke, false);
            } else {
                draw_box(ctx, comp, "L");
            }
        }
        // Operational amplifier
        15 => {
            if let (Some(p0), Some(p1), Some(p2)) = (pin(sch, comp, 0), pin(sch, comp, 1), pin(sch, comp, 2)) {
                let x_in = p0.x.max(p1.x);
                let x_out = p2.x;
                let top = p0.y.min(p1.y) - 8.0;
                let bot = p0.y.max(p1.y) + 8.0;
                let mid_y = (p0.y + p1.y) / 2.0;
                // leads from input pins to the triangle edge
                let edge_x = x_in + 12.0;
                ctx.line(p0, Vec2::new(edge_x, p0.y), stroke);
                ctx.line(p1, Vec2::new(edge_x, p1.y), stroke);
                ctx.line(Vec2::new(x_out, mid_y), p2, stroke);
                let tri = vec![
                    Vec2::new(edge_x, top),
                    Vec2::new(edge_x, bot),
                    Vec2::new(x_out, mid_y),
                ];
                ctx.polyline(&tri, stroke, true);
                // + and - marks next to pin 0 / pin 1
                let plus = Vec2::new(edge_x + 8.0, p0.y);
                ctx.line(plus - Vec2::new(3.5, 0.0), plus + Vec2::new(3.5, 0.0), ctx.stroke(1.0));
                ctx.line(plus - Vec2::new(0.0, 3.5), plus + Vec2::new(0.0, 3.5), ctx.stroke(1.0));
                let minus = Vec2::new(edge_x + 8.0, p1.y);
                ctx.line(minus - Vec2::new(3.5, 0.0), minus + Vec2::new(3.5, 0.0), ctx.stroke(1.0));
            } else {
                draw_box(ctx, comp, "OP");
            }
        }
        // Ground
        8 => {
            if let Some(p) = pin(sch, comp, 0) {
                ctx.line(p, p + Vec2::new(0.0, 9.0), stroke);
                ctx.line(p + Vec2::new(-15.0, 9.0), p + Vec2::new(15.0, 9.0), thick);
                ctx.line(p + Vec2::new(-9.5, 15.0), p + Vec2::new(9.5, 15.0), stroke);
                ctx.line(p + Vec2::new(-4.5, 21.0), p + Vec2::new(4.5, 21.0), stroke);
            } else {
                draw_box(ctx, comp, "GND");
            }
        }
        // Node marker
        39 => {
            if let Some(p) = pin(sch, comp, 0) {
                let r = 3.6f32;
                ctx.circle(p, r + 1.2, Color32::from_rgb(244, 246, 249), Stroke::NONE);
                ctx.circle(p, r, INK, Stroke::NONE);
            }
        }
        // Connector terminal (small open diamond)
        9 => {
            let pos = Vec2::new(comp.position.x as f32 - 15.0, comp.position.y as f32 - 10.0);
            let r = 5.0;
            let pts = vec![
                pos + Vec2::new(0.0, -r),
                pos + Vec2::new(r, 0.0),
                pos + Vec2::new(0.0, r),
                pos + Vec2::new(-r, 0.0),
            ];
            ctx.polyline(&pts, ctx.stroke(1.2), true);
            ctx.circle(pos, 1.8, INK, Stroke::NONE);
        }
        // Voltmeter / Ammeter
        12 | 13 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let mid = (a + b) / 2.0;
                let r = 15.0;
                ctx.line(a, mid - u * r, stroke);
                ctx.line(b, mid + u * r, stroke);
                ctx.circle(mid, r, Color32::WHITE, stroke);
                let ch = if pn == 12 { "A" } else { "V" };
                let fs = (12.0 * ctx.zoom).clamp(9.0, 22.0);
                ctx.p.text(
                    ctx.xf.w(mid),
                    Align2::CENTER_CENTER,
                    ch,
                    FontId::proportional(fs),
                    INK,
                );
            } else {
                draw_box(ctx, comp, if pn == 12 { "A" } else { "V" });
            }
        }
        // Switch
        38 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let left = a + u * (len * 0.2);
                let right = a + u * (len * 0.8);
                ctx.line(a, left, stroke);
                ctx.line(right, b, stroke);
                // lever from left contact, lifted away from right contact
                let lever = left + u * (len * 0.52) - n * (len * 0.22);
                ctx.line(left, lever, ctx.stroke(1.6));
                ctx.circle(left, 2.6, Color32::WHITE, stroke);
                ctx.circle(right, 2.6, Color32::WHITE, stroke);
            } else {
                draw_box(ctx, comp, "S");
            }
        }
        // Bulb
        18 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let mid = (a + b) / 2.0;
                let r = 14.0;
                ctx.line(a, mid - u * r, stroke);
                ctx.line(b, mid + u * r, stroke);
                ctx.circle(mid, r, Color32::from_rgb(255, 251, 235), stroke);
                let k = r * 0.7;
                ctx.line(mid - u * k - n * k, mid + u * k + n * k, ctx.stroke(1.1));
                ctx.line(mid - u * k + n * k, mid + u * k - n * k, ctx.stroke(1.1));
            } else {
                draw_box(ctx, comp, "LAMP");
            }
        }
        // Fuse
        19 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let mid = (a + b) / 2.0;
                let d = b - a;
                let u = d.normalized();
                let r = 12.0;
                ctx.line(a, mid - u * r, stroke);
                ctx.line(mid + u * r, b, stroke);
                let n = perp(u);
                let corners = vec![
                    mid - u * r - n * 5.0,
                    mid + u * r - n * 5.0,
                    mid + u * r + n * 5.0,
                    mid - u * r + n * 5.0,
                ];
                ctx.polyline(&corners, stroke, true);
                ctx.line(mid - u * r, mid + u * r, ctx.stroke(1.0));
            } else {
                draw_box(ctx, comp, "F");
            }
        }
        // Relay / timed switch / transformer / MOSFET / controlled sources / generic
        _ => {
            let label = short_name(comp, pn);
            draw_box_with_pins(ctx, comp, &label);
        }
    }
}

fn short_name(comp: &Component, pn: u32) -> String {
    let name = catalog::part_name(pn);
    let mut s: String = match pn {
        14 => "XFMR".into(),
        20 => "RELAY".into(),
        21 => "T-DELAY".into(),
        22 | 23 => "JFET".into(),
        24..=31 => "MOSFET".into(),
        32 => "VCVS".into(),
        33 => "CCCS".into(),
        34 => "VCCS".into(),
        35 => "CCVS".into(),
        36 | 37 => "SW".into(),
        _ => name.to_string(),
    };
    if s.len() > 10 {
        s = s.chars().take(10).collect();
    }
    if let Some(model) = comp.model_name.as_str().strip_prefix("") {
        if !model.is_empty() && s.is_empty() {
            s = model.to_string();
        }
    }
    s
}

fn draw_box(ctx: &PainterCtx, comp: &Component, label: &str) {
    let pos = Vec2::new(comp.position.x as f32, comp.position.y as f32);
    let min = pos - Vec2::new(26.0, 20.0);
    let max = pos + Vec2::new(36.0, 20.0);
    draw_rect_symbol(ctx, min, max, label, INK, Color32::from_rgb(248, 250, 252));
}

fn draw_box_with_pins(ctx: &PainterCtx, comp: &Component, label: &str) {
    let pos = Vec2::new(comp.position.x as f32, comp.position.y as f32);
    let min = pos - Vec2::new(34.0, 26.0);
    let max = pos + Vec2::new(44.0, 26.0);
    if comp.part_num().is_some() {
        for (_, dx, dy) in comp.effective_pins() {
            let p = pos + Vec2::new(dx as f32, dy as f32);
            // leader to box edge if outside
            let q = Vec2::new(p.x.clamp(min.x, max.x), p.y.clamp(min.y, max.y));
            if (q - p).length() > 0.5 {
                ctx.line(p, q, ctx.stroke(1.25));
            }
        }
    }
    draw_rect_symbol(ctx, min, max, label, INK, Color32::from_rgb(248, 250, 252));
}

fn draw_rect_symbol(
    ctx: &PainterCtx,
    min: Vec2,
    max: Vec2,
    label: &str,
    outline: Color32,
    fill: Color32,
) {
    let r = egui::Rect::from_min_max(ctx.xf.w(min), ctx.xf.w(max));
    ctx.p.rect_filled(r, egui::CornerRadius::same(3), fill);
    ctx.p.rect_stroke(
        r,
        egui::CornerRadius::same(3),
        Stroke::new((ctx.xf.zoom * 1.25).clamp(1.0, 2.6), outline),
        egui::StrokeKind::Inside,
    );
    let fs = (8.2 * ctx.zoom).clamp(8.0, 16.0);
    ctx.p.text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(fs),
        outline,
    );
}

fn draw_external(ctx: &PainterCtx, sch: &Schematic, comp: &Component, library: &str) {
    let (min, max) = external_box(sch, comp);
    let (outline, tint) = match library {
        "ANALOG" => (EXT_ANALOG, Color32::from_rgb(255, 251, 240)),
        "DIGITAL" => (EXT_DIGITAL, Color32::from_rgb(240, 253, 250)),
        "CHIP" => (EXT_CHIP, Color32::from_rgb(247, 244, 255)),
        _ => (INK_SOFT, Color32::from_rgb(248, 250, 252)),
    };
    let screen_rect = egui::Rect::from_min_max(ctx.xf.w(min), ctx.xf.w(max));
    ctx.p.rect_filled(screen_rect, egui::CornerRadius::same(5), tint);
    ctx.p.rect_stroke(
        screen_rect,
        egui::CornerRadius::same(5),
        Stroke::new((ctx.xf.zoom * 1.35).clamp(1.1, 2.8), outline),
        egui::StrokeKind::Inside,
    );
    // Pin leads from the box edge to each known pin, with a small dot.
    let box_rect = egui::Rect::from_min_max(ctx.xf.w(min), ctx.xf.w(max));
    for w in external_pin_points(sch, comp) {
        let sp = ctx.xf.w(w);
        let q = Pos2::new(
            sp.x.clamp(box_rect.left(), box_rect.right()),
            sp.y.clamp(box_rect.top(), box_rect.bottom()),
        );
        if (sp - q).length() > 1.0 {
            ctx.p.line_segment([q, sp], Stroke::new((ctx.zoom * 1.25).clamp(1.0, 2.2), outline));
        }
        ctx.circle(w, 2.4, outline, Stroke::NONE);
    }
    // label text
    let type_name = match &comp.kind {
        ElementKind::External { library, name } => format!("{library}:{name}"),
        _ => String::new(),
    };
    let fs = (8.6 * ctx.zoom).clamp(8.0, 17.0);
    let center = (min + max) / 2.0;
    let short = type_name
        .split_once(':')
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| type_name.clone());
    let has_ref = !comp.ref_id.is_empty();
    if has_ref {
        ctx.p.text(
            ctx.xf.w(center - Vec2::new(0.0, fs * ctx.zoom * 0.48)),
            Align2::CENTER_CENTER,
            &short,
            FontId::proportional(fs),
            outline,
        );
        ctx.p.text(
            ctx.xf.w(center + Vec2::new(0.0, fs * ctx.zoom * 0.5)),
            Align2::CENTER_CENTER,
            &comp.ref_id,
            FontId::proportional(fs * 0.95),
            REF_BLUE,
        );
    } else {
        ctx.p.text(
            ctx.xf.w(center),
            Align2::CENTER_CENTER,
            &short,
            FontId::proportional(fs),
            outline,
        );
    }
}

fn draw_instrument(ctx: &PainterCtx, comp: &Component, pn: u32) {
    let name = catalog::instrument_name(pn);
    let (min, max) = {
        let pos = Vec2::new(comp.position.x as f32, comp.position.y as f32);
        let w = 92.0f32.max(name.chars().count() as f32 * 7.0 + 26.0);
        let h = 44.0f32;
        (
            pos - Vec2::new(w * 0.35, h / 2.0),
            pos + Vec2::new(w * 0.65, h / 2.0),
        )
    };
    let rect = egui::Rect::from_min_max(ctx.xf.w(min), ctx.xf.w(max));
    ctx.p.rect_filled(rect, egui::CornerRadius::same(6), Color32::from_rgb(239, 246, 255));
    ctx.p.rect_stroke(
        rect,
        egui::CornerRadius::same(6),
        Stroke::new((ctx.xf.zoom * 1.3).clamp(1.0, 2.6), Color32::from_rgb(37, 99, 235)),
        egui::StrokeKind::Inside,
    );
    let fs = (9.5 * ctx.zoom).clamp(8.5, 18.0);
    ctx.p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(fs),
        Color32::from_rgb(30, 64, 175),
    );
}
