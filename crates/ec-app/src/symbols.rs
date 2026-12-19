//! Schematic symbol rendering modeled on Electronics Workbench 5.12:
//! thin black line art on a white sheet, blue component labels, black
//! junction dots and authentic logic-gate / instrument icons.

use ec_core::edit::{digital_gate_inputs, digital_pin_offsets};
use ec_core::{catalog, Component, ElementKind, Point, Schematic};
use egui::{Align2, Color32, FontId, Painter, Pos2, Shape, Stroke, Vec2};

pub const INK: Color32 = Color32::from_rgb(0, 0, 0);
pub const BLUE: Color32 = Color32::from_rgb(0, 0, 235);
pub const SELECT: Color32 = Color32::from_rgb(255, 0, 0);
pub const HOVER: Color32 = Color32::from_rgb(255, 140, 0);
pub const EWB_SILVER: Color32 = Color32::from_rgb(192, 192, 192);
pub const EWB_GRAY: Color32 = Color32::from_rgb(128, 128, 128);
pub const EWB_DARK: Color32 = Color32::from_rgb(64, 64, 64);

#[derive(Clone, Copy)]
pub struct Xf {
    pub origin: Pos2,
    pub center: Vec2,
    pub zoom: f32,
}

impl Xf {
    pub fn p(&self, w: Point) -> Pos2 {
        self.w(Vec2::new(w.x as f32, w.y as f32))
    }
    /// EWB files store schematic coordinates with Y increasing upward; the
    /// screen has Y downward, so the Y axis is flipped here.
    pub fn w(&self, v: Vec2) -> Pos2 {
        let d = v - self.center;
        self.origin + Vec2::new(d.x * self.zoom, -d.y * self.zoom)
    }
    pub fn world(&self, s: Pos2) -> Vec2 {
        let d = s - self.origin;
        self.center + Vec2::new(d.x / self.zoom, -d.y / self.zoom)
    }
    pub fn rect(&self, min: Vec2, max: Vec2) -> egui::Rect {
        egui::Rect::from_two_pos(self.w(min), self.w(max))
    }
    pub fn len(&self, v: f32) -> f32 {
        v * self.zoom
    }
}

/// Ten basic wire colors (0..9) plus the custom slot (`Wire::custom_color`).
pub const BASIC_WIRE_COLORS: [(&str, [u8; 3]); 10] = [
    ("Black", [0, 0, 0]),
    ("Red", [230, 20, 20]),
    ("Green", [0, 150, 0]),
    ("Blue", [0, 0, 235]),
    ("Orange", [255, 128, 0]),
    ("Teal", [0, 150, 150]),
    ("Purple", [140, 0, 200]),
    ("Pink", [230, 70, 160]),
    ("Amber", [230, 160, 0]),
    ("Gray", [110, 110, 110]),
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
    // Legacy EWB palette indices found in imported files:
    // 11 = blue, 14 = red, 12 = teal/green, 13 = purple, etc.
    match code {
        11 => Color32::from_rgb(0, 0, 255),
        12 => Color32::from_rgb(0, 150, 150),
        13 => Color32::from_rgb(140, 0, 200),
        14 => Color32::from_rgb(255, 0, 0),
        n => {
            let c = BASIC_WIRE_COLORS[n as usize % BASIC_WIRE_COLORS.len()].1;
            Color32::from_rgb(c[0], c[1], c[2])
        }
    }
}

fn known_pin_points(comp: &Component) -> Option<Vec<(u32, Vec2)>> {
    comp.known_pins().map(|pins| {
        pins.into_iter()
            .map(|(p, dx, dy)| {
                (
                    p,
                    Vec2::new(
                        comp.position.x as f32 + dx as f32,
                        comp.position.y as f32 + dy as f32,
                    ),
                )
            })
            .collect()
    })
}

fn wire_pin_points(sch: &Schematic, comp: &Component) -> Vec<(u32, Vec2)> {
    if let Some(p) = known_pin_points(comp) {
        return p;
    }
    let mut out: Vec<(u32, Vec2)> = sch
        .derived_pins
        .iter()
        .filter(|&(&(el, _), _)| el == comp.id)
        .map(|(&(_, pin), p)| (pin, Vec2::new(p.x as f32, p.y as f32)))
        .collect();
    out.sort_by_key(|(p, _)| *p);
    out
}

fn pos_of(comp: &Component) -> Vec2 {
    Vec2::new(comp.position.x as f32, comp.position.y as f32)
}

fn pts_bounds(pts: &[Vec2], pad: f32) -> Option<(Vec2, Vec2)> {
    if pts.is_empty() {
        return None;
    }
    let mut min = pts[0];
    let mut max = pts[0];
    for p in pts {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    Some((min - Vec2::splat(pad), max + Vec2::splat(pad)))
}

fn external_pin_points(sch: &Schematic, comp: &Component) -> Vec<Vec2> {
    wire_pin_points(sch, comp).into_iter().map(|(_, p)| p).collect()
}

/// Visual box for an instrument symbol (EWB-like compact icons).
fn instrument_box(comp: &Component, pn: u32) -> (Vec2, Vec2) {
    let pos = pos_of(comp);
    match pn {
        2 => (pos + Vec2::new(-30.0, -20.0), pos + Vec2::new(38.0, 14.0)), // oscilloscope
        3 => (pos + Vec2::new(-32.0, -18.0), pos + Vec2::new(38.0, 16.0)), // Bode plotter
        4 => (pos + Vec2::new(-18.0, -18.0), pos + Vec2::new(30.0, 18.0)), // multimeter
        5 => (pos + Vec2::new(-34.0, -20.0), pos + Vec2::new(34.0, 18.0)), // function generator
        6 => (pos + Vec2::new(-4.0, -19.0), pos + Vec2::new(154.0, 22.0)), // word generator
        7 => (pos + Vec2::new(-18.0, -24.0), pos + Vec2::new(50.0, 158.0)), // logic analyzer
        _ => (pos + Vec2::new(-30.0, -20.0), pos + Vec2::new(36.0, 18.0)),
    }
}

fn special_bounds(sch: &Schematic, comp: &Component) -> Option<(Vec2, Vec2)> {
    let pos = pos_of(comp);
    match &comp.kind {
        ElementKind::External { library, name } if library.eq_ignore_ascii_case("DIGITAL") => {
            let pins = wire_pin_points(sch, comp);
            if let Some((mut min, mut max)) = pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 4.0) {
                // make sure the body is at least reasonably sized
                let up = name.to_ascii_uppercase();
                if matches!(up.as_str(), "PROBER" | "PROBEB" | "PROBE" | "VOLT") {
                    min = min.min(pos + Vec2::new(-22.0, -12.0));
                    max = max.max(pos + Vec2::new(12.0, 12.0));
                }
                return Some((min, max));
            }
            Some((pos + Vec2::new(-22.0, -14.0), pos + Vec2::new(44.0, 14.0)))
        }
        ElementKind::External { library, name } if library.eq_ignore_ascii_case("ANALOG") => {
            let up = name.to_ascii_uppercase();
            if up == "555" {
                return Some((pos + Vec2::new(-22.0, -7.0), pos + Vec2::new(72.0, 42.0)));
            }
            if up == "POT" {
                let pins = wire_pin_points(sch, comp);
                if let Some(b) = pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 10.0) {
                    return Some(b);
                }
            }
            let pins = wire_pin_points(sch, comp);
            if let Some(b) = pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 12.0) {
                return Some(b);
            }
            None
        }
        ElementKind::External { .. } => {
            let pins = wire_pin_points(sch, comp);
            pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 10.0)
        }
        ElementKind::Instrument(pn) => {
            let (mut min, mut max) = instrument_box(comp, *pn);
            for (_, p) in wire_pin_points(sch, comp) {
                min = min.min(p - Vec2::splat(4.0));
                max = max.max(p + Vec2::splat(4.0));
            }
            Some((min, max))
        }
        _ => None,
    }
}

pub fn external_box(sch: &Schematic, comp: &Component) -> (Vec2, Vec2) {
    if let Some(b) = special_bounds(sch, comp) {
        return b;
    }
    let pts = external_pin_points(sch, comp);
    let label = match &comp.kind {
        ElementKind::External { library, name } => format!("{library}:{name}"),
        ElementKind::Instrument(n) => catalog::instrument_name(*n).to_string(),
        _ => String::new(),
    };
    let approx_w = ((label.chars().count() as f32) * 7.5 + 34.0).clamp(58.0, 190.0);
    let approx_h = 46.0;
    if let Some((min, max)) = pts_bounds(&pts, 0.0) {
        let cx = (min.x + max.x) / 2.0;
        let cy = (min.y + max.y) / 2.0;
        let w = (max.x - min.x).max(approx_w);
        let h = (max.y - min.y).max(approx_h);
        return (Vec2::new(cx - w / 2.0, cy - h / 2.0), Vec2::new(cx + w / 2.0, cy + h / 2.0));
    }
    let pos = pos_of(comp);
    (pos + Vec2::new(-approx_w / 2.0 + 10.0, -approx_h / 2.0), pos + Vec2::new(approx_w / 2.0 + 10.0, approx_h / 2.0))
}

/// World-space axis-aligned bounding box of a component symbol.
pub fn component_bounds(sch: &Schematic, comp: &Component) -> (Vec2, Vec2) {
    if let Some(b) = special_bounds(sch, comp) {
        return b;
    }
    match &comp.kind {
        ElementKind::Builtin(pn) => {
            let pos = pos_of(comp);
            let mut min = Vec2::new(f32::MAX, f32::MAX);
            let mut max = Vec2::new(f32::MIN, f32::MIN);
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
                1 => {
                    min -= Vec2::splat(8.0);
                    max += Vec2::splat(8.0);
                }
                3 => {
                    min -= Vec2::splat(12.0);
                    max += Vec2::splat(12.0);
                }
                4 | 16 | 17 => {
                    min -= Vec2::splat(11.0);
                    max += Vec2::splat(11.0);
                }
                0 | 2 | 7 | 10 => {
                    min -= Vec2::splat(14.0);
                    max += Vec2::splat(14.0);
                }
                5 | 11 => {
                    min -= Vec2::splat(9.0);
                    max += Vec2::splat(9.0);
                }
                6 => {
                    min -= Vec2::splat(9.0);
                    max += Vec2::splat(9.0);
                }
                15 => {
                    min -= Vec2::splat(3.0);
                    max += Vec2::splat(3.0);
                }
                18 => {
                    min -= Vec2::splat(13.0);
                    max += Vec2::splat(13.0);
                }
                38 => {
                    min -= Vec2::splat(4.0);
                    max += Vec2::splat(4.0);
                }
                8 => {
                    min.y -= 28.0;
                    min.x -= 16.0;
                    max.x += 16.0;
                }
                9 => {
                    min = pos + Vec2::new(-22.0, -16.0);
                    max = pos + Vec2::new(-8.0, -4.0);
                    any = true;
                }
                39 => {
                    min = pos - Vec2::new(5.0, 5.0);
                    max = pos + Vec2::new(5.0, 5.0);
                    any = true;
                }
                14 | 19 | 20 | 21 | 22..=37 => {
                    min = pos - Vec2::new(34.0, 28.0);
                    max = pos + Vec2::new(44.0, 28.0);
                }
                12 | 13 => {
                    let cx = (min.x + max.x) / 2.0;
                    let cy = (min.y + max.y) / 2.0;
                    min = min.min(Vec2::new(cx - 18.0, cy - 18.0));
                    max = max.max(Vec2::new(cx + 18.0, cy + 18.0));
                }
                _ => {}
            }
            let _ = any;
            (min, max)
        }
        _ => external_box(sch, comp),
    }
}

pub fn hit_component(sch: &Schematic, comp: &Component, w: Vec2, tol: f32) -> bool {
    let (min, max) = component_bounds(sch, comp);
    let pad = match &comp.kind {
        ElementKind::Builtin(39) => 5.0,
        ElementKind::Builtin(9) => 7.0,
        ElementKind::Builtin(8) => 7.0,
        _ => tol,
    };
    w.x >= min.x - pad && w.x <= max.x + pad && w.y >= min.y - pad && w.y <= max.y + pad
}

pub struct PainterCtx<'a> {
    pub p: &'a Painter,
    pub xf: Xf,
    pub zoom: f32,
    /// Color of symbol outlines (black normally, red for selected).
    pub ink: Color32,
    /// Current digital probe values keyed by `(element, pin)`.
    pub signals: &'a std::collections::HashMap<(usize, u32), bool>,
}

impl<'a> PainterCtx<'a> {
    fn stroke(&self, w: f32) -> Stroke {
        Stroke::new((self.xf.zoom * w).clamp(1.0, 2.6), self.ink)
    }
    fn line(&self, a: Vec2, b: Vec2, stroke: Stroke) {
        self.p.line_segment([self.xf.w(a), self.xf.w(b)], stroke);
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
        self.p.circle(self.xf.w(c), self.xf.len(r), fill, stroke);
    }
    fn rect(&self, min: Vec2, max: Vec2, fill: Color32, stroke: Stroke) {
        let r = self.xf.rect(min, max);
        self.p.rect_filled(r, egui::CornerRadius::ZERO, fill);
        if stroke.width > 0.0 {
            self.p.rect_stroke(
                r,
                egui::CornerRadius::ZERO,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
    }
    fn text(&self, at: Vec2, align: Align2, text: &str, size: f32, color: Color32) {
        self.p.text(self.xf.w(at), align, text, FontId::proportional(size), color);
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
    let base = tip - u * 6.0;
    ctx.line(base + n * 3.5, tip, stroke);
    ctx.line(base - n * 3.5, tip, stroke);
}

fn bezier(p0: Vec2, p1: Vec2, p2: Vec2, steps: usize) -> Vec<Vec2> {
    let mut out = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = p0 * (1.0 - t) * (1.0 - t) + p1 * (2.0 * (1.0 - t) * t) + p2 * (t * t);
        out.push(a);
    }
    out
}

pub fn draw_component(
    ctx: &PainterCtx,
    sch: &Schematic,
    comp: &Component,
    selected: bool,
    hovered: bool,
) {
    if comp.is_node_marker() {
        return;
    }
    let (min, max) = component_bounds(sch, comp);
    let ctx = &PainterCtx {
        p: ctx.p,
        xf: ctx.xf,
        zoom: ctx.zoom,
        ink: if selected { SELECT } else { INK },
        signals: ctx.signals,
    };
    let _ = hovered;

    match &comp.kind {
        ElementKind::Builtin(pn) => draw_builtin(ctx, sch, comp, *pn),
        ElementKind::External { library, name } => {
            draw_external(ctx, sch, comp, library, name)
        }
        ElementKind::Instrument(n) => draw_instrument(ctx, sch, comp, *n),
    }

    draw_labels(ctx, sch, comp, min, max, selected);
}

fn draw_labels(
    ctx: &PainterCtx,
    _sch: &Schematic,
    comp: &Component,
    min: Vec2,
    max: Vec2,
    selected: bool,
) {
    if comp.is_node_marker() || comp.is_connector() || comp.is_ground() {
        return;
    }
    if matches!(comp.kind, ElementKind::Instrument(_)) {
        return;
    }
    let is_external = matches!(comp.kind, ElementKind::External { .. });
    let fs = (9.6 * ctx.zoom).clamp(8.5, 20.0);
    let ref_txt = comp.ref_id.trim();
    let val_txt = comp
        .value_label()
        .or_else(|| comp.label.clone())
        .unwrap_or_default();
    let r = ctx.xf.rect(min, max);
    if is_external {
        if !val_txt.is_empty() {
            ctx.p.text(
                Pos2::new(r.center().x, r.bottom() + 3.0),
                Align2::CENTER_TOP,
                &val_txt,
                FontId::proportional(fs),
                BLUE,
            );
        }
        return;
    }
    let show_ref = selected && !ref_txt.is_empty();
    let vertical = (max.y - min.y) > (max.x - min.x) * 1.15
        && matches!(comp.kind, ElementKind::Builtin(1 | 2 | 3 | 6 | 16 | 17 | 14));
    if vertical {
        let x = r.right() + 5.0;
        let cy = r.center().y;
        if show_ref && !val_txt.is_empty() {
            ctx.p.text(
                Pos2::new(x, cy - 1.0),
                Align2::LEFT_BOTTOM,
                ref_txt,
                FontId::proportional(fs),
                BLUE,
            );
            ctx.p.text(
                Pos2::new(x, cy + 1.0),
                Align2::LEFT_TOP,
                &val_txt,
                FontId::proportional(fs),
                BLUE,
            );
        } else if show_ref {
            ctx.p.text(
                Pos2::new(x, cy),
                Align2::LEFT_CENTER,
                ref_txt,
                FontId::proportional(fs),
                BLUE,
            );
        } else if !val_txt.is_empty() {
            ctx.p.text(
                Pos2::new(x, cy),
                Align2::LEFT_CENTER,
                &val_txt,
                FontId::proportional(fs),
                BLUE,
            );
        }
    } else {
        let cx = r.center().x;
        let mut y = r.top() - 3.0;
        if !val_txt.is_empty() {
            ctx.p.text(
                Pos2::new(cx, y),
                Align2::CENTER_BOTTOM,
                &val_txt,
                FontId::proportional(fs),
                BLUE,
            );
            y -= fs + 1.0;
        }
        if show_ref {
            ctx.p.text(
                Pos2::new(cx, y),
                Align2::CENTER_BOTTOM,
                ref_txt,
                FontId::proportional(fs),
                BLUE,
            );
        }
    }
}

fn draw_builtin(ctx: &PainterCtx, sch: &Schematic, comp: &Component, pn: u32) {
    let stroke = ctx.stroke(1.15);
    match pn {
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
                let amp = 7.5;
                let seg = body_len / 6.0;
                for i in 0..6 {
                    let sgn = if i % 2 == 0 { 1.0 } else { -1.0 };
                    let base = start + u * (seg * (i as f32 + 0.5));
                    pts.push(base + n * (amp * sgn));
                }
                pts.push(start + u * body_len);
                pts.push(b);
                ctx.polyline(&pts, stroke, false);
            }
        }
        3 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let mid = (a + b) / 2.0;
                let gap = 4.0;
                let plate = 13.0;
                ctx.line(a, mid - u * gap, stroke);
                ctx.line(b, mid + u * gap, stroke);
                ctx.line(mid - u * gap - n * plate, mid - u * gap + n * plate, stroke);
                ctx.line(mid + u * gap - n * plate, mid + u * gap + n * plate, stroke);
            }
        }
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
                ctx.line(g1 - n * 14.0, g1 + n * 14.0, stroke);
                ctx.line(g2 - n * 7.0, g2 + n * 7.0, ctx.stroke(2.2));
                let plus = g1 - u * 9.0 + n * 12.0;
                ctx.line(plus - n * 3.0, plus + n * 3.0, stroke);
                ctx.line(plus - u * 3.0, plus + u * 3.0, stroke);
            }
        }
        0 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let mid = (a + b) / 2.0;
                let r = 15.0;
                ctx.line(a, mid - u * r, stroke);
                ctx.line(b, mid + u * r, stroke);
                ctx.circle(mid, r, Color32::WHITE, stroke);
                let mut pts = Vec::new();
                for i in 0..=20 {
                    let t = i as f32 / 20.0;
                    let along = (t - 0.5) * 18.0;
                    let across = (t * std::f32::consts::TAU).sin() * 5.0;
                    pts.push(mid + u * along + n * across);
                }
                ctx.polyline(&pts, stroke, false);
                // + and - signs near the terminals
                let plus_pos = mid - u * r - n * 8.0 + u * 3.0;
                ctx.line(plus_pos - u * 2.5, plus_pos + u * 2.5, stroke);
                ctx.line(plus_pos - n * 2.5, plus_pos + n * 2.5, stroke);
                let minus_pos = mid + u * r + n * 8.0 - u * 3.0;
                ctx.line(minus_pos - u * 2.5, minus_pos + u * 2.5, stroke);
            }
        }
        7 | 10 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let mid = (a + b) / 2.0;
                let r = 15.0;
                ctx.line(a, mid - u * r, stroke);
                ctx.line(b, mid + u * r, stroke);
                ctx.circle(mid, r, Color32::WHITE, stroke);
                let tip = mid + u * 8.0;
                ctx.line(mid - u * 8.0, tip, stroke);
                arrow_head(ctx, tip, u, stroke);
                if pn == 7 {
                    let mut pts = Vec::new();
                    for i in 0..=16 {
                        let t = i as f32 / 16.0;
                        let along = (t - 0.5) * 14.0;
                        let across = (t * std::f32::consts::TAU).sin() * 3.5;
                        pts.push(mid + u * along + perp(u) * (across + 4.0));
                    }
                    ctx.polyline(&pts, stroke, false);
                }
            }
        }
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
                ctx.line(tri_b - n * 12.0, tri_b + n * 12.0, ctx.stroke(1.5));
                if pn == 16 {
                    ctx.line(tri_b - n * 12.0, tri_b - n * 12.0 - u * 5.0, stroke);
                    ctx.line(tri_b + n * 12.0, tri_b + n * 12.0 + u * 5.0, stroke);
                }
                if pn == 17 {
                    for k in [-5.0f32, 4.0] {
                        let s = mid + n * k + u * 3.0;
                        let e = s + (n * 0.8 + u * 0.6) * 13.0;
                        ctx.line(s, e, stroke);
                        arrow_head(ctx, e, n * 0.8 + u * 0.6, stroke);
                    }
                }
            }
        }
        5 | 11 => {
            if let (Some(base), Some(c), Some(e)) = (
                pin(sch, comp, 0),
                pin(sch, comp, 1),
                pin(sch, comp, 2),
            ) {
                let (col, em) = if c.y >= e.y { (c, e) } else { (e, c) };
                let side = if col.x >= base.x { 1.0 } else { -1.0 };
                let bar_x = base.x + side * ((col.x - base.x).abs() * 0.42).max(10.0);
                let bar_top = Vec2::new(bar_x, base.y - 10.0);
                let bar_bot = Vec2::new(bar_x, base.y + 10.0);
                ctx.line(base, Vec2::new(bar_x, base.y), stroke);
                ctx.line(bar_top, bar_bot, ctx.stroke(1.8));
                let col_start = Vec2::new(bar_x, base.y - 4.5);
                let em_start = Vec2::new(bar_x, base.y + 4.5);
                ctx.line(col_start, col, stroke);
                ctx.line(em_start, em, stroke);
                let dir_e = (em - em_start).normalized();
                let tip = em_start + dir_e * ((em - em_start).length() * 0.62);
                if pn == 5 {
                    arrow_head(ctx, tip, dir_e, ctx.stroke(1.25));
                } else {
                    arrow_head(ctx, tip, -dir_e, ctx.stroke(1.25));
                }
            }
        }
        6 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let r = 9.0f32;
                let body_len = (4.0 * 2.0 * r).min(len - 10.0);
                let lead = (len - body_len) / 2.0;
                ctx.line(a, a + u * lead, stroke);
                ctx.line(b - u * lead, b, stroke);
                let base = a + u * lead;
                let bumps = 4;
                let br = body_len / bumps as f32 / 2.0;
                let mut pts = Vec::new();
                for k in 0..bumps {
                    let start = base + u * (k as f32 * br * 2.0);
                    let center = start + u * br;
                    for i in 0..=8 {
                        let ang = std::f32::consts::PI * (i as f32 / 8.0);
                        pts.push(center - u * (ang.cos() * br) + n * (ang.sin() * br));
                    }
                }
                ctx.polyline(&pts, stroke, false);
            }
        }
        15 => {
            if let (Some(p0), Some(p1), Some(p2)) = (
                pin(sch, comp, 0),
                pin(sch, comp, 1),
                pin(sch, comp, 2),
            ) {
                let edge_x = p0.x.max(p1.x) + 10.0;
                let top = p0.y.min(p1.y) - 7.0;
                let bot = p0.y.max(p1.y) + 7.0;
                let mid_y = (p0.y + p1.y) / 2.0;
                let tip_x = (p2.x - 10.0).max(edge_x + 32.0);
                ctx.line(p0, Vec2::new(edge_x, p0.y), stroke);
                ctx.line(p1, Vec2::new(edge_x, p1.y), stroke);
                ctx.line(Vec2::new(tip_x, mid_y), p2, stroke);
                let tri = vec![
                    Vec2::new(edge_x, top),
                    Vec2::new(edge_x, bot),
                    Vec2::new(tip_x, mid_y),
                ];
                ctx.polyline(&tri, stroke, true);
                // EWB pin 0 is inverting (-), pin 1 is non-inverting (+).
                let minus = Vec2::new(edge_x + 6.5, p0.y);
                ctx.line(minus - Vec2::new(2.6, 0.0), minus + Vec2::new(2.6, 0.0), stroke);
                let plus = Vec2::new(edge_x + 6.5, p1.y);
                ctx.line(plus - Vec2::new(2.6, 0.0), plus + Vec2::new(2.6, 0.0), stroke);
                ctx.line(plus - Vec2::new(0.0, 2.6), plus + Vec2::new(0.0, 2.6), stroke);
            }
        }
        8 => {
            if let Some(p) = pin(sch, comp, 0) {
                ctx.line(p, p - Vec2::new(0.0, 9.0), stroke);
                ctx.line(p - Vec2::new(-16.0, 9.0), p - Vec2::new(16.0, 9.0), stroke);
                ctx.line(p - Vec2::new(-10.0, 15.0), p - Vec2::new(10.0, 15.0), stroke);
                ctx.line(p - Vec2::new(-4.5, 21.0), p - Vec2::new(4.5, 21.0), stroke);
            }
        }
        39 => {
            if let Some(p) = pin(sch, comp, 0) {
                ctx.circle(p, 3.4, INK, Stroke::NONE);
            }
        }
        9 => {
            // EWB connector terminal: solid black junction dot.
            let c = pos_of(comp) + Vec2::new(-15.0, -10.0);
            ctx.circle(c, 4.4, INK, Stroke::NONE);
        }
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
                let fs = (12.0 * ctx.zoom).clamp(9.0, 20.0);
                ctx.p.text(
                    ctx.xf.w(mid),
                    Align2::CENTER_CENTER,
                    ch,
                    FontId::proportional(fs),
                    INK,
                );
            }
        }
        38 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                let u = d / len;
                let n = perp(u);
                let left = a + u * (len * 0.25);
                let right = a + u * (len * 0.72);
                ctx.line(a, left, stroke);
                ctx.line(right, b, stroke);
                let lever = left + u * (len * 0.48) - n * (len * 0.24);
                ctx.line(left, lever, ctx.stroke(1.3));
                ctx.circle(left, 2.2, Color32::WHITE, stroke);
                ctx.circle(right, 2.2, Color32::WHITE, stroke);
            }
        }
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
                ctx.circle(mid, r, Color32::WHITE, stroke);
                let k = r * 0.7;
                ctx.line(mid - u * k - n * k, mid + u * k + n * k, stroke);
                ctx.line(mid - u * k + n * k, mid + u * k - n * k, stroke);
            }
        }
        19 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let mid = (a + b) / 2.0;
                let d = b - a;
                let u = d.normalized();
                let n = perp(u);
                let r = 12.0;
                ctx.line(a, mid - u * r, stroke);
                ctx.line(mid + u * r, b, stroke);
                let corners = vec![
                    mid - u * r - n * 5.0,
                    mid + u * r - n * 5.0,
                    mid + u * r + n * 5.0,
                    mid - u * r + n * 5.0,
                ];
                ctx.polyline(&corners, stroke, true);
                ctx.line(mid - u * r, mid + u * r, stroke);
            }
        }
        14 => {
            // Transformer: two coils flanking two core lines.
            if let (Some(a), Some(b), Some(c), Some(d)) = (
                pin(sch, comp, 0),
                pin(sch, comp, 1),
                pin(sch, comp, 2),
                pin(sch, comp, 3),
            ) {
                let cx = (a.x + c.x) / 2.0;
                let top = a.y.min(b.y).min(c.y).min(d.y) + 6.0;
                let bot = a.y.max(b.y).max(c.y).max(d.y) - 6.0;
                let h = (bot - top) / 8.0;
                for side in [-1.0f32, 1.0] {
                    let x = cx + side * 5.0;
                    let mut pts = Vec::new();
                    for i in 0..4 {
                        let y0 = top + i as f32 * 2.0 * h;
                        let center = Vec2::new(x + side * h, y0 + h);
                        for k in 0..=6 {
                            let ang = std::f32::consts::PI * (k as f32 / 6.0);
                            pts.push(Vec2::new(
                                center.x - side * (ang.cos() * h),
                                center.y - ang.sin() * h,
                            ));
                        }
                    }
                    ctx.polyline(&pts, stroke, false);
                }
                ctx.line(Vec2::new(cx - 1.5, top), Vec2::new(cx - 1.5, bot), stroke);
                ctx.line(Vec2::new(cx + 1.5, top), Vec2::new(cx + 1.5, bot), stroke);
                ctx.line(a, Vec2::new(cx - 5.0, top + 6.0), stroke);
                ctx.line(b, Vec2::new(cx - 5.0, bot - 6.0), stroke);
                ctx.line(c, Vec2::new(cx + 5.0, top + 6.0), stroke);
                ctx.line(d, Vec2::new(cx + 5.0, bot - 6.0), stroke);
            }
        }
        _ => {
            let label = short_name(comp, pn);
            draw_generic_box(ctx, sch, comp, &label);
        }
    }
}

fn short_name(comp: &Component, pn: u32) -> String {
    let _ = comp;
    let name = catalog::part_name(pn);
    match pn {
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
        _ => name.chars().take(10).collect(),
    }
}

fn draw_generic_box(ctx: &PainterCtx, sch: &Schematic, comp: &Component, label: &str) {
    let pos = pos_of(comp);
    let min = pos - Vec2::new(30.0, 22.0);
    let max = pos + Vec2::new(38.0, 22.0);
    ctx.rect(min, max, Color32::WHITE, ctx.stroke(1.1));
    for (pin, p) in wire_pin_points(sch, comp) {
        let q = Vec2::new(p.x.clamp(min.x, max.x), p.y.clamp(min.y, max.y));
        if (q - p).length() > 0.5 {
            ctx.line(p, q, ctx.stroke(1.1));
        }
        ctx.circle(p, 1.8, INK, Stroke::NONE);
        let _ = pin;
    }
    let fs = (8.2 * ctx.zoom).clamp(8.0, 16.0);
    ctx.p.text(
        ctx.xf.w((min + max) / 2.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(fs),
        INK,
    );
}

// ───────────────────────── external library / instruments ─────────────────────────

fn draw_external(
    ctx: &PainterCtx,
    sch: &Schematic,
    comp: &Component,
    library: &str,
    name: &str,
) {
    if library.eq_ignore_ascii_case("DIGITAL") {
        draw_digital_cell(ctx, sch, comp, name);
        return;
    }
    if library.eq_ignore_ascii_case("ANALOG") {
        match name.to_ascii_uppercase().as_str() {
            "555" => {
                draw_ic_555(ctx, sch, comp);
                return;
            }
            "POT" => {
                draw_pot(ctx, sch, comp);
                return;
            }
            _ => {}
        }
    }
    // Fallback macro block (white box, thin black border, short name).
    let (min, max) = external_box(sch, comp);
    ctx.rect(min, max, Color32::WHITE, ctx.stroke(1.15));
    for (_, p) in wire_pin_points(sch, comp) {
        ctx.circle(p, 1.8, INK, Stroke::NONE);
    }
    let fs = (8.6 * ctx.zoom).clamp(8.0, 17.0);
    let short = name.to_string();
    ctx.p.text(
        ctx.xf.w((min + max) / 2.0),
        Align2::CENTER_CENTER,
        short,
        FontId::proportional(fs),
        INK,
    );
    let _ = library;
}

#[allow(dead_code)]
fn gate_body_points(
    ctx: &PainterCtx,
    shape: &str,
    h: f32,
    x_left: f32,
    x_tip: f32,
    input_ys: &[f32],
    out_pin: Vec2,
    out_bubble: bool,
) {
    let st = ctx.stroke(1.3);
    match shape {
        "AND" => {
            let x_flat = x_left + 6.0;
            let mut pts = vec![Vec2::new(x_left, h), Vec2::new(x_flat, h)];
            for i in 0..=16 {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * (i as f32 / 16.0);
                pts.push(Vec2::new(x_flat + a.cos() * h, a.sin() * h));
            }
            pts.push(Vec2::new(x_flat, -h));
            pts.push(Vec2::new(x_left, -h));
            ctx.polyline(&pts, st, false);
            let tip = Vec2::new(x_flat + h, 0.0);
            if out_bubble {
                let c = tip + Vec2::new(3.2, 0.0);
                ctx.circle(c, 2.6, Color32::WHITE, st);
                ctx.line(c + Vec2::new(2.6, 0.0), out_pin, st);
            } else {
                ctx.line(tip, out_pin, st);
            }
        }
        "OR" | "XOR" => {
            // Build shield-like OR body in gate-local coordinates (y=0 center).
            let x_back_top = x_left;
            let x_back_mid = x_left + h * 0.32;
            let x_back_bot = x_left;
            let mut pts: Vec<Vec2> = Vec::new();
            // back concave curve bottom -> top
            for i in 0..=12 {
                let t = i as f32 / 12.0;
                let y = h - 2.0 * h * t; // +h -> -h
                let x = x_back_top + (x_back_mid - x_back_top) * (1.0 - (y / h).abs());
                pts.push(Vec2::new(x, y));
            }
            // top curve from back-top to tip
            let top_start = Vec2::new(x_back_top, -h);
            let top_ctrl = Vec2::new((x_back_top + x_tip) * 0.55, -h * 1.0);
            let tip = Vec2::new(x_tip, 0.0);
            pts.extend(bezier(top_start, top_ctrl, tip, 12).into_iter().skip(1));
            // bottom curve from tip back to back-bottom
            let bot_start = Vec2::new(x_back_bot, h);
            let bot_ctrl = Vec2::new((x_back_bot + x_tip) * 0.55, h * 1.0);
            let mut lower = bezier(bot_start, bot_ctrl, tip, 12);
            lower.reverse();
            pts.extend(lower.into_iter().skip(1));
            ctx.polyline(&pts, st, false);
            if shape == "XOR" {
                let off = 4.5;
                let mut extra = Vec::new();
                for i in 0..=12 {
                    let t = i as f32 / 12.0;
                    let y = h - 2.0 * h * t;
                    let x = x_back_top - off + (x_back_mid - x_back_top) * (1.0 - (y / h).abs());
                    extra.push(Vec2::new(x, y));
                }
                ctx.polyline(&extra, st, false);
            }
            if out_bubble {
                let c = tip + Vec2::new(3.2, 0.0);
                ctx.circle(c, 2.6, Color32::WHITE, st);
                ctx.line(c + Vec2::new(2.6, 0.0), out_pin, st);
            } else {
                ctx.line(tip, out_pin, st);
            }
        }
        "BUF" | "NOT" => {
            let tri = vec![
                Vec2::new(x_left, -11.0),
                Vec2::new(x_left, 11.0),
                Vec2::new(x_tip, 0.0),
            ];
            ctx.polyline(&tri, st, true);
            if out_bubble {
                let c = Vec2::new(x_tip + 3.0, 0.0);
                ctx.circle(c, 2.6, Color32::WHITE, st);
                ctx.line(c + Vec2::new(2.6, 0.0), out_pin, st);
            } else {
                ctx.line(Vec2::new(x_tip, 0.0), out_pin, st);
            }
        }
        _ => {}
    }
    // input leads from pins to the body's input edge
    for &y in input_ys {
        let x_end = match shape {
            "AND" => x_left + 1.0,
            "OR" => x_left + 3.0,
            "XOR" => x_left - 3.0,
            _ => x_left,
        };
        let pin = out_pin; // unused
        let _ = pin;
        ctx.line(Vec2::new(x_left - 12.0, y), Vec2::new(x_end, y), st);
    }
}

fn draw_digital_cell(ctx: &PainterCtx, sch: &Schematic, comp: &Component, name: &str) {
    let pos = pos_of(comp);
    let up = name.to_ascii_uppercase();
    let pins = wire_pin_points(sch, comp);
    // Probe / Volt indicators
    if matches!(up.as_str(), "PROBER" | "PROBEB" | "PROBE" | "PROBEPROBE") {
        let pin_pos = pins
            .iter()
            .find(|(p, _)| *p == 0)
            .map(|(_, p)| *p)
            .unwrap_or(pos + Vec2::new(20.0, 0.0));
        let min = pos + Vec2::new(-18.0, -10.0);
        let max = pos + Vec2::new(8.0, 10.0);
        ctx.rect(min, max, Color32::WHITE, ctx.stroke(1.2));
        ctx.line(max, pin_pos, ctx.stroke(1.2));
        let on = ctx.signals.get(&(comp.id, 0)).copied().unwrap_or(false);
        let off = Color32::from_rgb(235, 235, 235);
        let lit = if up == "PROBEB" {
            Color32::from_rgb(40, 120, 255)
        } else {
            Color32::from_rgb(255, 30, 30)
        };
        ctx.circle((min + max) / 2.0, 5.0, if on { lit } else { off }, ctx.stroke(1.0));
        return;
    }
    if up == "VOLT" {
        let pin_pos = pins
            .iter()
            .find(|(p, _)| *p == 0)
            .map(|(_, p)| *p)
            .unwrap_or(pos + Vec2::new(0.0, -20.0));
        let min = pos + Vec2::new(-15.0, -8.0);
        let max = pos + Vec2::new(15.0, 8.0);
        ctx.rect(min, max, Color32::WHITE, ctx.stroke(1.2));
        ctx.line(Vec2::new(pos.x, min.y), pin_pos, ctx.stroke(1.2));
        let fs = (8.2 * ctx.zoom).clamp(8.0, 15.0);
        ctx.text(pos, Align2::CENTER_CENTER, "V", fs, INK);
        return;
    }
    if let Some((single, n)) = digital_gate_inputs(name) {
        if single {
            let in_pin = pins
                .iter()
                .find(|(p, _)| *p == 0)
                .map(|(_, p)| *p)
                .unwrap_or(pos + Vec2::new(-20.0, 0.0));
            let out_pin = pins
                .iter()
                .find(|(p, _)| *p == 1)
                .map(|(_, p)| *p)
                .unwrap_or(pos + Vec2::new(20.0, 0.0));
            let mid_y = (in_pin.y + out_pin.y) * 0.5;
            let base = Vec2::new(pos.x, mid_y);
            let is_not = matches!(up.as_str(), "NOT" | "INV" | "INVERTER");
            // input lead up to the triangle
            ctx.line(in_pin, base + Vec2::new(-6.0, 0.0), ctx.stroke(1.2));
            // draw triangle & bubble manually (gate_body uses local y approximation, so draw directly here)
            let st = ctx.stroke(1.3);
            let tri = vec![
                base + Vec2::new(-6.0, -11.0),
                base + Vec2::new(-6.0, 11.0),
                base + Vec2::new(9.0, 0.0),
            ];
            ctx.polyline(&tri, st, true);
            if is_not {
                let c = base + Vec2::new(11.6, 0.0);
                ctx.circle(c, 2.6, Color32::WHITE, st);
                ctx.line(c + Vec2::new(2.6, 0.0), out_pin, st);
            } else {
                ctx.line(base + Vec2::new(9.0, 0.0), out_pin, st);
            }
        } else {
            let mut input_ys: Vec<f32> = Vec::new();
            let mut any_x = pos.x - 20.0;
            for pin_i in 0..n as u32 {
                if let Some((_, p)) = pins.iter().find(|(p, _)| *p == pin_i) {
                    input_ys.push(p.y);
                    any_x = any_x.max(p.x);
                } else {
                    let offs = digital_pin_offsets(name).unwrap_or_default();
                    if let Some((_, dx, dy)) = offs.iter().find(|(p, _, _)| *p == pin_i) {
                        input_ys.push(pos.y + *dy as f32);
                        any_x = any_x.max(pos.x + *dx as f32);
                    }
                }
            }
            let out_pin = pins
                .iter()
                .find(|(p, _)| *p == n as u32)
                .map(|(_, p)| *p)
                .unwrap_or(pos + Vec2::new(40.0, 0.0));
            let mid_y = (out_pin.y + input_ys.iter().cloned().fold(out_pin.y, f32::min)
                + input_ys.iter().cloned().fold(out_pin.y, f32::max))
                / 3.0;
            let base = Vec2::new(pos.x, mid_y);
            let max_y = input_ys
                .iter()
                .map(|y| (y - base.y).abs())
                .fold(0.0f32, f32::max);
            let h = (max_y + 7.0).max(13.0);
            let is_nand = up.starts_with("NAND") || up == "NAND";
            let is_nor = up.starts_with("NOR") || up == "NOR";
            let is_xor = up.starts_with("XOR") || up.starts_with("XNOR");
            let is_or = up.starts_with("OR") || is_nor || is_xor;
            let x_left = base.x - 7.0;
            let x_tip = if is_or {
                base.x + (14.0 + h * 0.62).min(28.0)
            } else {
                base.x + (8.0 + h).min(28.0)
            };
            // input leads
            let st = ctx.stroke(1.3);
            for &y in &input_ys {
                let x_end = if is_or { x_left + 2.0 } else { x_left + 2.0 };
                ctx.line(Vec2::new(any_x, y), Vec2::new(x_end, y), st);
            }
            if is_or {
                let shape = if is_xor { "XOR" } else { "OR" };
                let mut pts: Vec<Vec2> = Vec::new();
                let x_back_top = x_left;
                let x_back_mid = x_left + h * 0.30;
                for i in 0..=12 {
                    let t = i as f32 / 12.0;
                    let y = base.y + h - 2.0 * h * t;
                    let x = x_back_top + (x_back_mid - x_back_top) * (1.0 - ((y - base.y) / h).abs());
                    pts.push(Vec2::new(x, y));
                }
                let tip = Vec2::new(x_tip, base.y);
                pts.extend(
                    bezier(
                        Vec2::new(x_back_top, base.y - h),
                        Vec2::new((x_back_top + x_tip) * 0.55, base.y - h),
                        tip,
                        12,
                    )
                    .into_iter()
                    .skip(1),
                );
                let mut lower = bezier(
                    Vec2::new(x_back_top, base.y + h),
                    Vec2::new((x_back_top + x_tip) * 0.55, base.y + h),
                    tip,
                    12,
                );
                lower.reverse();
                pts.extend(lower.into_iter().skip(1));
                ctx.polyline(&pts, st, false);
                if shape == "XOR" {
                    let off = 4.5;
                    let mut extra = Vec::new();
                    for i in 0..=12 {
                        let t = i as f32 / 12.0;
                        let y = base.y + h - 2.0 * h * t;
                        let x = x_back_top - off
                            + (x_back_mid - x_back_top) * (1.0 - ((y - base.y) / h).abs());
                        extra.push(Vec2::new(x, y));
                    }
                    ctx.polyline(&extra, st, false);
                }
                if is_nand || is_nor || up.starts_with("XNOR") {
                    let c = Vec2::new(x_tip + 3.0, base.y);
                    ctx.circle(c, 2.6, Color32::WHITE, st);
                    ctx.line(c + Vec2::new(2.6, 0.0), out_pin, st);
                } else {
                    ctx.line(tip, out_pin, st);
                }
            } else {
                let x_flat = x_left + 6.0;
                let mut pts = vec![Vec2::new(x_left, base.y + h), Vec2::new(x_flat, base.y + h)];
                for i in 0..=16 {
                    let a = -std::f32::consts::FRAC_PI_2
                        + std::f32::consts::PI * (i as f32 / 16.0);
                    pts.push(Vec2::new(
                        x_flat + a.cos() * h,
                        base.y + a.sin() * h,
                    ));
                }
                pts.push(Vec2::new(x_flat, base.y - h));
                pts.push(Vec2::new(x_left, base.y - h));
                ctx.polyline(&pts, st, false);
                let tip = Vec2::new(x_flat + h, base.y);
                let has_bubble = is_nand;
                if has_bubble {
                    let c = tip + Vec2::new(3.2, 0.0);
                    ctx.circle(c, 2.6, Color32::WHITE, st);
                    ctx.line(c + Vec2::new(2.6, 0.0), out_pin, st);
                } else {
                    ctx.line(tip, out_pin, st);
                }
            }
        }
        return;
    }
    // Generic digital block fallback
    let (min, max) = external_box(sch, comp);
    ctx.rect(min, max, Color32::WHITE, ctx.stroke(1.15));
    for (_, p) in &pins {
        ctx.circle(*p, 1.6, INK, Stroke::NONE);
    }
    let fs = (8.0 * ctx.zoom).clamp(8.0, 15.0);
    ctx.text((min + max) / 2.0, Align2::CENTER_CENTER, name, fs, INK);
    let _ = gate_body_points;
}

fn draw_ic_555(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let min = pos + Vec2::new(-20.0, -8.0);
    let max = pos + Vec2::new(70.0, 40.0);
    ctx.rect(min, max, Color32::WHITE, ctx.stroke(1.2));
    let fs = (7.8 * ctx.zoom).clamp(7.2, 14.0);
    ctx.text(pos + Vec2::new(25.0, 34.0), Align2::CENTER_CENTER, "555", fs, INK);
    // Stored pin coordinates (y-up): left pins 0..3 bottom→top? In EWB display
    // the top row is GND/VCC, bottom row RES/CON.
    let left_labels = ["GND", "TRI", "OUT", "RES"];
    let right_labels = ["VCC", "DIS", "THR", "CON"];
    for (i, lbl) in left_labels.iter().enumerate() {
        let y = 30.0 - i as f32 * 10.0;
        ctx.text(pos + Vec2::new(-16.0, y), Align2::LEFT_CENTER, lbl, fs, INK);
    }
    for (i, lbl) in right_labels.iter().enumerate() {
        let y = 30.0 - i as f32 * 10.0;
        ctx.text(pos + Vec2::new(66.0, y), Align2::RIGHT_CENTER, lbl, fs, INK);
    }
    for (_, p) in wire_pin_points(sch, comp) {
        ctx.circle(p, 1.5, INK, Stroke::NONE);
    }
}

fn draw_pot(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pins = wire_pin_points(sch, comp);
    let p0 = pins
        .iter()
        .find(|(p, _)| *p == 0)
        .map(|(_, p)| *p)
        .unwrap_or(pos_of(comp) + Vec2::new(0.0, -20.0));
    let p1 = pins
        .iter()
        .find(|(p, _)| *p == 1)
        .map(|(_, p)| *p)
        .unwrap_or(pos_of(comp) + Vec2::new(0.0, 20.0));
    let p2 = pins
        .iter()
        .find(|(p, _)| *p == 2)
        .map(|(_, p)| *p)
        .unwrap_or(pos_of(comp) + Vec2::new(-20.0, 0.0));
    let st = ctx.stroke(1.15);
    let d = p1 - p0;
    let len = d.length();
    if len < 1.0 {
        return;
    }
    let u = d / len;
    let n = perp(u);
    let body_len = (len - 18.0).clamp(20.0, 44.0).min(len);
    let lead = (len - body_len) / 2.0;
    let start = p0 + u * lead;
    let mut pts = vec![p0, start];
    let amp = 7.0;
    let seg = body_len / 6.0;
    for i in 0..6 {
        let sgn = if i % 2 == 0 { 1.0 } else { -1.0 };
        let base = start + u * (seg * (i as f32 + 0.5));
        pts.push(base + n * (amp * sgn));
    }
    pts.push(start + u * body_len);
    pts.push(p1);
    ctx.polyline(&pts, st, false);
    // wiper arrow from pin 2 to the resistor body at ~60%
    let target = start + u * (body_len * 0.62);
    let dir = (target - p2).normalized();
    let tip = target - dir * 2.0;
    ctx.line(p2, tip, st);
    arrow_head(ctx, tip, dir, st);
}

fn draw_instrument(ctx: &PainterCtx, sch: &Schematic, comp: &Component, pn: u32) {
    let pos = pos_of(comp);
    let (min, max) = instrument_box(comp, pn);
    let st = ctx.stroke(1.15);
    match pn {
        2 => {
            // Oscilloscope: box with a screen and a waveform
            ctx.rect(min, max, Color32::WHITE, st);
            let inner_min = min + Vec2::new(4.0, 4.0);
            let inner_max = max - Vec2::new(4.0, 5.0);
            ctx.rect(inner_min, inner_max, Color32::WHITE, ctx.stroke(1.0));
            let mut pts = Vec::new();
            let cx = (inner_min.x + inner_max.x) / 2.0;
            let cy = (inner_min.y + inner_max.y) / 2.0;
            for i in 0..=16 {
                let t = i as f32 / 16.0;
                let x = inner_min.x + (inner_max.x - inner_min.x) * t;
                let y = cy - (t * std::f32::consts::TAU).sin() * ((inner_max.y - inner_min.y) * 0.30);
                pts.push(Vec2::new(x, y));
            }
            ctx.polyline(&pts, ctx.stroke(1.0), false);
            let _ = cx;
        }
        3 => {
            // Bode Plotter: box with a response curve and IN / OUT labels
            ctx.rect(min, max, Color32::WHITE, st);
            let fs = (7.2 * ctx.zoom).clamp(7.0, 13.0);
            ctx.text((min + max) / 2.0, Align2::CENTER_CENTER, "|BODE|", fs, INK);
        }
        5 => {
            // Function Generator: 3 waveform icons above 3 terminals
            ctx.rect(min, max, Color32::WHITE, st);
            let cy = min.y + 13.0;
            let fs = (7.0 * ctx.zoom).clamp(7.0, 12.0);
            let cx = (min.x + max.x) / 2.0;
            let mut pts = Vec::new();
            for i in 0..=12 {
                let t = i as f32 / 12.0;
                pts.push(Vec2::new(
                    cx - 22.0 + t * 13.0,
                    cy - (t * std::f32::consts::TAU).sin() * 3.2,
                ));
            }
            ctx.polyline(&pts, ctx.stroke(1.0), false);
            let mut tri = Vec::new();
            for i in 0..=4 {
                let t = i as f32 / 4.0;
                let y = if i % 2 == 0 { 3.2 } else { -3.2 };
                tri.push(Vec2::new(cx - 4.0 + t * 8.0, cy + y));
            }
            ctx.polyline(&tri, ctx.stroke(1.0), false);
            let mut sq = vec![Vec2::new(cx + 8.0, cy + 3.0)];
            for i in 0..=6 {
                let t = i as f32 / 6.0;
                let y = if i % 2 == 0 { -3.0 } else { 3.0 };
                sq.push(Vec2::new(cx + 8.0 + t * 11.0, cy + y));
            }
            ctx.polyline(&sq, ctx.stroke(1.0), false);
            let _ = fs;
        }
        6 => {
            // Word Generator: light box with "0000 XXXX" and 16 pin circles below.
            let box_min = pos + Vec2::new(-4.0, -9.0);
            let box_max = pos + Vec2::new(154.0, 20.0);
            ctx.rect(box_min, box_max, EWB_SILVER, st);
            let fs = (9.2 * ctx.zoom).clamp(8.0, 16.0);
            ctx.text(
                pos + Vec2::new(30.0, 6.0),
                Align2::CENTER_CENTER,
                "0000",
                fs,
                INK,
            );
            ctx.text(
                pos + Vec2::new(112.0, 6.0),
                Align2::CENTER_CENTER,
                "XXXX",
                fs,
                INK,
            );
            for pin_i in 0..16u32 {
                let px = pos.x + 150.0 - pin_i as f32 * 10.0;
                let pp = Vec2::new(px, pos.y - 15.0);
                ctx.line(Vec2::new(px, pos.y - 9.0), pp + Vec2::new(0.0, 2.3), ctx.stroke(1.0));
                ctx.circle(pp, 2.3, Color32::WHITE, ctx.stroke(1.0));
            }
        }
        7 => {
            // Logic Analyzer: tall box with channel circles on the left and tiny waveforms.
            let box_min = pos + Vec2::new(-18.0, -22.0);
            let box_max = pos + Vec2::new(46.0, 158.0);
            ctx.rect(box_min, box_max, EWB_SILVER, st);
            for pin_i in 0..16u32 {
                let y = pos.y + 145.0 - pin_i as f32 * 10.0;
                ctx.circle(Vec2::new(pos.x - 10.0, y), 2.4, Color32::WHITE, ctx.stroke(1.0));
            }
            let mut y = pos.y - 12.0;
            while y < pos.y + 148.0 {
                let pts = vec![
                    Vec2::new(pos.x + 4.0, y),
                    Vec2::new(pos.x + 10.0, y),
                    Vec2::new(pos.x + 10.0, y + 3.0),
                    Vec2::new(pos.x + 16.0, y + 3.0),
                    Vec2::new(pos.x + 16.0, y),
                    Vec2::new(pos.x + 24.0, y),
                ];
                ctx.polyline(&pts, ctx.stroke(0.9), false);
                y += 10.0;
            }
        }
        4 => {
            ctx.rect(min, max, Color32::WHITE, st);
            let fs = (10.0 * ctx.zoom).clamp(8.0, 16.0);
            ctx.text((min + max) / 2.0, Align2::CENTER_CENTER, "M", fs, INK);
            // + / - terminal signs
            ctx.text(min + Vec2::new(4.0, -8.0), Align2::CENTER_CENTER, "+", 7.0, INK);
            ctx.text(min + Vec2::new(4.0, 8.0), Align2::CENTER_CENTER, "-", 7.0, INK);
        }
        _ => {
            ctx.rect(min, max, Color32::WHITE, st);
            let name = catalog::instrument_name(pn);
            let fs = (8.0 * ctx.zoom).clamp(7.5, 14.0);
            ctx.text((min + max) / 2.0, Align2::CENTER_CENTER, name, fs, INK);
        }
    }
    // pin dots/leads for instruments with known wires
    if !matches!(pn, 6 | 7) {
        for (_, p) in wire_pin_points(sch, comp) {
            let q = Vec2::new(p.x.clamp(min.x, max.x), p.y.clamp(min.y, max.y));
            if (q - p).length() > 1.0 {
                ctx.line(q, p, st);
            }
            ctx.circle(p, 1.8, INK, Stroke::NONE);
        }
    }
}
