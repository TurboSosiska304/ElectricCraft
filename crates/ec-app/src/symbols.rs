//! Schematic symbol rendering modeled on Electronics Workbench 5.12:
//! thin black line art on a white sheet, blue component labels, black
//! junction dots and authentic logic-gate / instrument icons.

use ec_core::edit::digital_gate_inputs;
use ec_core::{catalog, Component, ElementKind, Point, Schematic};
use egui::{Align2, Color32, FontId, Painter, Pos2, Shape, Stroke, Vec2};

pub const INK: Color32 = Color32::from_rgb(0, 0, 0);
pub const BLUE: Color32 = Color32::from_rgb(127, 127, 255);
pub const SELECT: Color32 = Color32::from_rgb(255, 0, 0);
pub const HOVER: Color32 = Color32::from_rgb(255, 140, 0);
pub const EWB_SILVER: Color32 = Color32::from_rgb(192, 192, 192);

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

pub(crate) fn wire_pin_points(sch: &Schematic, comp: &Component) -> Vec<(u32, Vec2)> {
    let mut map: std::collections::BTreeMap<u32, Vec2> = std::collections::BTreeMap::new();
    if let Some(p) = known_pin_points(comp) {
        for (pin, pt) in p {
            map.insert(pin, pt);
        }
    }
    for (&(el, pin), p) in &sch.derived_pins {
        if el == comp.id {
            let v = Vec2::new(p.x as f32, p.y as f32);
            map.entry(pin).or_insert(v);
        }
    }
    map.into_iter().collect()
}

pub(crate) fn pos_of(comp: &Component) -> Vec2 {
    Vec2::new(comp.position.x as f32, comp.position.y as f32)
}

/// Axis-aligned bounds of a local symbol rectangle transformed by an EWB
/// orientation code. Used by Wave 4 library cells whose glyph extends beyond
/// their terminal positions.
fn rotated_local_bounds(pos: Vec2, rot: u8, min: Vec2, max: Vec2) -> (Vec2, Vec2) {
    let mut lo = Vec2::new(f32::MAX, f32::MAX);
    let mut hi = Vec2::new(f32::MIN, f32::MIN);
    for (x, y) in [(min.x, min.y), (max.x, min.y), (max.x, max.y), (min.x, max.y)] {
        let (dx, dy) = ec_core::orientation_transform(rot, x as i32, y as i32);
        let p = pos + Vec2::new(dx as f32, dy as f32);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    (lo, hi)
}

/// Axis-aligned bounds using the ANALOG library-cell orientation table
/// (codes 2 and 6 mirror horizontally unlike the built-in transform).
fn rotated_analog_bounds(pos: Vec2, rot: u8, min: Vec2, max: Vec2) -> (Vec2, Vec2) {
    let mut lo = Vec2::new(f32::MAX, f32::MAX);
    let mut hi = Vec2::new(f32::MIN, f32::MIN);
    for (x, y) in [(min.x, min.y), (max.x, min.y), (max.x, max.y), (min.x, max.y)] {
        let (mx, my) = match rot & 7 {
            0 => (x, y),
            1 => (-y, x),
            2 => (-x, y),
            3 => (y, x),
            4 => (x, -y),
            5 => (-y, -x),
            6 => (-x, -y),
            _ => (y, -x),
        };
        let p = pos + Vec2::new(mx, my);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    (lo, hi)
}

pub(crate) fn pts_bounds(pts: &[Vec2], pad: f32) -> Option<(Vec2, Vec2)> {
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
        // EWB 5.12 Instrument part-number order:
        // 2 Function Generator, 3 MultiMeter, 4 Oscilloscope, 5 Bode Plotter.
        2 => (pos + Vec2::new(-19.0, -20.0), pos + Vec2::new(38.0, 14.0)),
        3 => (pos + Vec2::new(-19.0, -19.0), pos + Vec2::new(18.0, 16.0)),
        4 => (pos + Vec2::new(-17.0, -20.0), pos + Vec2::new(55.0, 11.0)),
        5 => (pos + Vec2::new(-18.0, -19.0), pos + Vec2::new(82.0, 19.0)),
        6 => (pos + Vec2::new(-7.0, -21.0), pos + Vec2::new(166.0, 11.0)),
        7 => (pos + Vec2::new(-18.0, -22.0), pos + Vec2::new(46.0, 158.0)),
        _ => (pos + Vec2::new(-30.0, -20.0), pos + Vec2::new(36.0, 18.0)),
    }
}

fn special_bounds(sch: &Schematic, comp: &Component) -> Option<(Vec2, Vec2)> {
    let pos = pos_of(comp);
    match &comp.kind {
        ElementKind::Macro { .. } => {
            let pins = wire_pin_points(sch, comp);
            if let Some(b) = pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 3.0) {
                return Some(b);
            }
            return Some((pos - Vec2::new(34.0, 22.0), pos + Vec2::new(42.0, 22.0)));
        }
        ElementKind::External { library, name } if library.eq_ignore_ascii_case("DIGITAL") => {
            let up = name.to_ascii_uppercase();
            let pins = wire_pin_points(sch, comp);
            if matches!(up.as_str(), "PROBER" | "PROBEB" | "PROBE" | "PROBEPROBE") {
                let mut min = pos - Vec2::new(10.0, 10.0);
                let mut max = pos + Vec2::new(10.0, 10.0);
                    let pin = pins
                    .iter()
                    .find(|(p, _)| *p == 0)
                    .map(|(_, p)| *p)
                    .unwrap_or_else(|| {
                        let (dx, dy) = ec_core::orientation_transform(comp.rotation, 20, 0);
                        pos + Vec2::new(dx as f32, dy as f32)
                    });
                min = min.min(pin - Vec2::splat(2.0));
                max = max.max(pin + Vec2::splat(2.0));
                return Some((min, max));
            }
            if up == "VOLT" {
                let mut min = pos + Vec2::new(-16.0, -6.0);
                let mut max = pos + Vec2::new(16.0, 12.0);
                if let Some((_, p)) = pins.first() {
                    min = min.min(*p - Vec2::splat(2.0));
                    max = max.max(*p + Vec2::splat(2.0));
                }
                return Some((min, max));
            }
            if up == "JK3" || up.starts_with("JK3") || up == "JK" || up == "D" {
                return Some((pos + Vec2::new(-22.0, -22.0), pos + Vec2::new(42.0, 42.0)));
            }
            if up == "DN" {
                return Some((pos + Vec2::new(-22.0, -22.0), pos + Vec2::new(42.0, 42.0)));
            }
            if up == "HA" {
                return Some((pos + Vec2::new(-21.0, -16.0), pos + Vec2::new(41.0, 36.0)));
            }
            if up == "FA" {
                return Some((pos + Vec2::new(-21.0, -21.0), pos + Vec2::new(41.0, 41.0)));
            }
            if up == "AD" {
                return Some((pos + Vec2::new(-20.0, -20.0), pos + Vec2::new(70.0, 100.0)));
            }
            if up == "DA" || up == "VDA" {
                return Some((pos + Vec2::new(-20.0, -20.0), pos + Vec2::new(100.0, 40.0)));
            }
            if up == "SEG7D" {
                return Some((pos + Vec2::new(-20.0, -20.0), pos + Vec2::new(40.0, 45.0)));
            }
            if up == "MONO" {
                return Some((pos + Vec2::new(-20.0, -20.0), pos + Vec2::new(70.0, 60.0)));
            }
            // Wave 4 digital cells: include the glyph body, not just pins.
            let local = match up.as_str() {
                "VDD" | "PULL" => Some((-10.0, -22.0, 10.0, 20.0)),
                "TRI" => Some((-20.0, -20.0, 40.0, 12.0)),
                "SCHMITT" => Some((-20.0, -12.0, 40.0, 12.0)),
                "RS" => Some((-20.0, -18.0, 40.0, 18.0)),
                "SEG7" => Some((-20.0, -35.0, 40.0, 35.0)),
                "TABLE" => Some((-20.0, -20.0, 40.0, 20.0)),
                _ => None,
            };
            if let Some((x0, y0, x1, y1)) = local {
                return Some(rotated_local_bounds(
                    pos,
                    comp.rotation & 7,
                    Vec2::new(x0, y0),
                    Vec2::new(x1, y1),
                ));
            }
            if let Some((min, max)) = pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 4.0) {
                return Some((min, max));
            }
            Some((pos + Vec2::new(-22.0, -14.0), pos + Vec2::new(44.0, 14.0)))
        }
        ElementKind::External { library, name } if library.eq_ignore_ascii_case("ANALOG") => {
            let up = name.to_ascii_uppercase();
            if up == "555" {
                return Some((pos + Vec2::new(-22.0, -7.0), pos + Vec2::new(72.0, 42.0)));
            }
            if up == "CLOCK" {
                let mut min = pos + Vec2::new(-15.0, -5.0);
                let mut max = pos + Vec2::new(46.0, 25.0);
                for (_, p) in wire_pin_points(sch, comp) {
                    min = min.min(p - Vec2::splat(2.0));
                    max = max.max(p + Vec2::splat(2.0));
                }
                // Include the blue frequency label on the right.
                max.x = max.x.max(pos.x + 86.0);
                min.y = min.y.min(pos.y - 10.0);
                return Some((min, max));
            }
            if up == "POT" {
                let pins = wire_pin_points(sch, comp);
                let get = |n: u32, fb: Vec2| {
                    pins.iter()
                        .find(|(p, _)| *p == n)
                        .map(|(_, p)| *p)
                        .unwrap_or(pos + fb)
                };
                let p0 = get(0, Vec2::new(-20.0, -10.0));
                let p1 = get(1, Vec2::new(40.0, -10.0));
                let p2 = get(2, Vec2::new(20.0, 10.0));
                let mut min = p0.min(p1).min(p2);
                let mut max = p0.max(p1).max(p2);
                let mid = (p0 + p1) * 0.5;
                let d = p1 - p0;
                if d.length() > 1.0 {
                    let n = perp(d.normalized()) * 7.0;
                    min = min.min(mid + n).min(mid - n);
                    max = max.max(mid + n).max(mid - n);
                }
                let val = comp.value_label().unwrap_or_default();
                let upper = pot_upper_label(comp);
                let chars = val
                    .chars()
                    .count()
                    .max(upper.as_ref().map(|s| s.chars().count()).unwrap_or(0));
                let label_w = (chars as f32 * 6.1 + 8.0).max(20.0);
                let fs = 9.6_f32;
                let extra_line = if upper.is_some() { fs + 2.0 } else { 0.0 };
                let horizontal = (p1.x - p0.x).abs() >= (p1.y - p0.y).abs();
                if horizontal {
                    let cx = (min.x + max.x) * 0.5;
                    max.y += 5.0 + fs + 2.0 + extra_line;
                    min.x = min.x.min(cx - label_w * 0.5);
                    max.x = max.x.max(cx + label_w * 0.5);
                } else {
                    let base_x = max.x + 5.0;
                    max.x = max.x.max(base_x + label_w);
                    max.y += 2.0 + extra_line;
                }
                return Some((min, max));
            }
            if up == "FWB" {
                return Some((pos + Vec2::new(-22.0, -22.0), pos + Vec2::new(42.0, 42.0)));
            }
            if up == "POLY" {
                return Some((pos + Vec2::new(-22.0, -20.0), pos + Vec2::new(62.0, 68.0)));
            }
            if up == "MULT" {
                return Some(match comp.rotation & 7 {
                    6 => (pos + Vec2::new(-22.0, -14.0), pos + Vec2::new(62.0, 58.0)),
                    0 => (pos + Vec2::new(-22.0, -22.0), pos + Vec2::new(62.0, 64.0)),
                    _ => {
                        let pins = wire_pin_points(sch, comp);
                        if let Some((mut min, mut max)) =
                            pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 10.0)
                        {
                            max.y += 20.0;
                            min.y -= 4.0;
                            (min, max)
                        } else {
                            (pos + Vec2::new(-22.0, -22.0), pos + Vec2::new(62.0, 64.0))
                        }
                    }
                });
            }
            if up == "BEEPER" {
                return Some((pos + Vec2::new(-22.0, -18.0), pos + Vec2::new(27.0, 42.0)));
            }
            let label_chars = comp
                .value_label()
                .map(|s| s.chars().count())
                .unwrap_or(0)
                .max(comp.label.as_ref().map(|s| s.chars().count()).unwrap_or(0));
            let label_w = (label_chars as f32 * 6.1 + 10.0).max(24.0);
            let has_label = comp
                .label
                .as_deref()
                .map(str::trim)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            if up == "POLCAP" {
                let rot = comp.rotation & 7;
                if rot & 1 == 1 {
                    return Some((
                        pos + Vec2::new(-20.0, -22.0),
                        pos + Vec2::new(
                            22.0 + label_w,
                            if has_label { 34.0 } else { 24.0 },
                        ),
                    ));
                }
                return Some((
                    pos + Vec2::new(-22.0, -18.0),
                    pos + Vec2::new(
                        label_w * 0.5 + 12.0,
                        if has_label { 50.0 } else { 40.0 },
                    ),
                ));
            }
            if up == "DIAC" {
                return Some(match comp.rotation & 7 {
                    0 => (pos + Vec2::new(-22.0, -13.0), pos + Vec2::new(22.0, 33.0)),
                    7 => (pos + Vec2::new(-16.0, -22.0), pos + Vec2::new(32.0, 22.0)),
                    _ => {
                        let pins = wire_pin_points(sch, comp);
                        pts_bounds(
                            &pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(),
                            16.0,
                        )
                        .unwrap_or((pos - Vec2::splat(24.0), pos + Vec2::splat(24.0)))
                    }
                });
            }
            if up == "TRIAC" {
                return Some(match comp.rotation & 7 {
                    0 => (pos + Vec2::new(-24.0, -16.0), pos + Vec2::new(20.0, 33.0)),
                    7 => (pos + Vec2::new(-15.0, -22.0), pos + Vec2::new(31.0, 22.0)),
                    _ => {
                        let pins = wire_pin_points(sch, comp);
                        pts_bounds(
                            &pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(),
                            16.0,
                        )
                        .unwrap_or((pos - Vec2::splat(24.0), pos + Vec2::splat(24.0)))
                    }
                });
            }
            if up == "SCR" {
                return Some(match comp.rotation & 7 {
                    0 => (pos + Vec2::new(-24.0, -20.0), pos + Vec2::new(20.0, 10.0)),
                    7 => (pos + Vec2::new(-17.0, -27.0), pos + Vec2::new(12.0, 17.0)),
                    _ => {
                        let pins = wire_pin_points(sch, comp);
                        pts_bounds(
                            &pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(),
                            18.0,
                        )
                        .unwrap_or((pos - Vec2::splat(24.0), pos + Vec2::splat(24.0)))
                    }
                });
            }
            if up == "AM" {
                if comp.rotation & 1 == 0 {
                    return Some((
                        pos + Vec2::new(-25.0, -27.0),
                        pos + Vec2::new(24.0 + label_w, 40.0),
                    ));
                }
                let half = (label_w * 0.5 + 10.0).clamp(30.0, 75.0);
                return Some((
                    pos + Vec2::new(-half, -27.0),
                    pos + Vec2::new(half, 40.0),
                ));
            }
            if up == "VARL" {
                let lbl = comp
                    .value_label()
                    .or_else(|| comp.label.clone())
                    .unwrap_or_default();
                let lw = (lbl.chars().count() as f32 * 6.1 + 10.0).max(24.0);
                if comp.rotation & 1 == 0 {
                    return Some((
                        pos + Vec2::new((-22.0_f32).min(10.0 - lw * 0.5), -19.0),
                        pos + Vec2::new(42.0_f32.max(10.0 + lw * 0.5), 29.0),
                    ));
                }
                return Some((
                    pos + Vec2::new(-21.0, -21.0),
                    pos + Vec2::new(7.0_f32.max(15.0 + lw), 43.0),
                ));
            }
            if up == "LOTRA" || up == "TRANS" {
                let lbl = model_tail_label(comp)
                    .or_else(|| comp.label.clone())
                    .unwrap_or_default();
                let lw = (lbl.chars().count() as f32 * 6.1 + 10.0).max(24.0);
                if comp.rotation & 1 == 0 {
                    return Some((
                        pos + Vec2::new((-22.0_f32).min(40.0 - lw * 0.5), -16.0),
                        pos + Vec2::new(102.0_f32.max(40.0 + lw * 0.5), 78.0),
                    ));
                }
                return Some((
                    pos + Vec2::new(-18.0, -21.0),
                    pos + Vec2::new(44.0_f32.max(52.0 + lw), 103.0),
                ));
            }
            if up == "BAR" || up == "DBAR" {
                return Some((
                    pos + Vec2::new(-22.0, -22.0),
                    pos + Vec2::new(
                        (11.0 + label_w * 0.5).max(42.0),
                        if has_label { 122.0 } else { 108.0 },
                    ),
                ));
            }
            let wave4_local = match up.as_str() {
                // Wave 4 B sources use the built-in orientation transform.
                "SINEWAVE" | "TRIWAVE" => Some(false),
                "SQRWAVE" | "FSK" | "PWL" | "FM" | "VARC" | "CRYST" | "ANALOGSW" => {
                    Some(true)
                }
                _ => None,
            };
            if let Some(analog_library) = wave4_local {
                let (x0, y0, x1, y1) = match up.as_str() {
                    "SINEWAVE" | "TRIWAVE" => (-20.0, -20.0, 40.0, 40.0),
                    "SQRWAVE" | "FSK" | "PWL" => (-22.0, -22.0, 50.0, 42.0),
                    "FM" => (-22.0, -22.0, 22.0, 42.0),
                    "VARC" | "CRYST" => (-20.0, -17.0, 20.0, 17.0),
                    _ => (-22.0, -22.0, 42.0, 42.0), // ANALOGSW
                };
                let lmin = Vec2::new(x0, y0);
                let lmax = Vec2::new(x1, y1);
                return Some(if analog_library {
                    rotated_analog_bounds(pos, comp.rotation & 7, lmin, lmax)
                } else {
                    rotated_local_bounds(pos, comp.rotation & 7, lmin, lmax)
                });
            }
            let pins = wire_pin_points(sch, comp);
            if let Some(b) = pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 12.0) {
                return Some(b);
            }
            None
        }
        ElementKind::External { library, name } if library.eq_ignore_ascii_case("CHIP") => {
            let up = name.to_ascii_uppercase();
            match up.as_str() {
                "74181" => Some((pos + Vec2::new(-22.0, -3.0), pos + Vec2::new(182.0, 282.0))),
                "COUNT" => Some((pos + Vec2::new(-22.0, -3.0), pos + Vec2::new(162.0, 122.0))),
                "74151" => Some((pos + Vec2::new(-20.0, -6.0), pos + Vec2::new(160.0, 198.0))),
                "7493" => Some((pos + Vec2::new(-30.0, -5.0), pos + Vec2::new(160.0, 178.0))),
                _ => {
                    let pins = wire_pin_points(sch, comp);
                    pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 10.0)
                }
            }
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
                4 | 16 => {
                    min -= Vec2::splat(14.0);
                    max += Vec2::splat(14.0);
                }
                17 => {
                    min -= Vec2::splat(22.0);
                    max += Vec2::splat(22.0);
                }
                0 => {
                    min -= Vec2::splat(21.0);
                    max += Vec2::splat(21.0);
                }
                2 => {
                    min -= Vec2::splat(22.0);
                    max += Vec2::splat(22.0);
                }
                7 | 10 => {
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
                    min.y -= 2.0;
                    max.y += 2.0;
                }
                18 => {
                    if comp.rotation & 7 == 3 {
                        min = pos + Vec2::new(-16.0, -22.0);
                        max = pos + Vec2::new(60.0, 32.0);
                    } else {
                        min = pos + Vec2::new(-22.0, -16.0);
                        max = pos + Vec2::new(32.0, 38.0);
                    }
                }
                38 => {
                    if comp.rotation & 7 == 7 {
                        min = pos + Vec2::new(-14.0, -22.0);
                        max = pos + Vec2::new(44.0, 34.0);
                    } else {
                        min = pos + Vec2::new(-22.0, -12.0);
                        max = pos + Vec2::new(34.0, 30.0);
                    }
                }
                8 => {
                    min.y -= 58.0;
                    min.x -= 22.0;
                    max.x += 22.0;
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
                14 => {
                    min = pos + Vec2::new(-22.0, -22.0);
                    max = pos + Vec2::new(22.0, 36.0);
                }
                20 => {
                    min = pos + Vec2::new(-22.0, -13.0);
                    max = pos + Vec2::new(18.0, 78.0);
                }
                21 => {
                    min = pos + Vec2::new(-22.0, -18.0);
                    max = pos + Vec2::new(38.0, 54.0);
                }
                22 | 23 | 24 | 25 | 26 | 27 | 28 | 29 | 30 | 31 => {
                    let label_w = model_tail_label(comp)
                        .map(|s| s.chars().count() as f32 * 6.1 + 8.0)
                        .unwrap_or(0.0);
                    if comp.rotation & 1 == 0 {
                        min = pos + Vec2::new(-22.0, -22.0);
                        max = pos + Vec2::new(
                            if label_w > 0.0 { (24.0 + label_w).max(22.0) } else { 22.0 },
                            42.0,
                        );
                    } else {
                        min = pos + Vec2::new(-22.0, -22.0);
                        max = pos + Vec2::new(42.0, if label_w > 0.0 { 40.0 } else { 22.0 });
                    }
                }
                35 => {
                    let label_w = comp.value_label()
                        .map(|s| s.chars().count() as f32 * 6.1 + 8.0)
                        .unwrap_or(0.0);
                    if comp.rotation & 1 == 0 {
                        min = pos + Vec2::new(-21.0, -21.0);
                        max = pos + Vec2::new((54.0 + label_w).max(48.0), 42.0);
                    } else {
                        min = pos + Vec2::new(-21.0, -20.0);
                        max = pos + Vec2::new(43.0, if label_w > 0.0 { 62.0 } else { 48.0 });
                    }
                }
                19 => {
                    min = pos - Vec2::new(34.0, 28.0);
                    max = pos + Vec2::new(44.0, 28.0);
                }
                32..=34 | 36 | 37 => {
                    // Four-terminal controlled sources/switches: keep the
                    // control box, dependent diamond and labels inside bounds.
                    if any {
                        min -= Vec2::new(20.0, 10.0);
                        max += Vec2::new(20.0, 10.0);
                    } else {
                        min = pos - Vec2::new(34.0, 30.0);
                        max = pos + Vec2::new(54.0, 50.0);
                    }
                }
                12 | 13 => {
                    let cx = (min.x + max.x) / 2.0;
                    let cy = (min.y + max.y) / 2.0;
                    min = min.min(Vec2::new(cx - 56.0, cy - 16.0));
                    max = max.max(Vec2::new(cx + 56.0, cy + 16.0));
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
    /// Draw schematic symbols in the unified-size GOST style.
    pub gost: bool,
}

impl<'a> PainterCtx<'a> {
    pub(crate) fn stroke(&self, w: f32) -> Stroke {
        Stroke::new((self.xf.zoom * w).clamp(1.0, 2.6), self.ink)
    }
    pub(crate) fn line(&self, a: Vec2, b: Vec2, stroke: Stroke) {
        self.p.line_segment([self.xf.w(a), self.xf.w(b)], stroke);
    }
    pub(crate) fn polyline(&self, pts: &[Vec2], stroke: Stroke, closed: bool) {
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
    pub(crate) fn circle(&self, c: Vec2, r: f32, fill: Color32, stroke: Stroke) {
        self.p.circle(self.xf.w(c), self.xf.len(r), fill, stroke);
    }
    pub(crate) fn rect(&self, min: Vec2, max: Vec2, fill: Color32, stroke: Stroke) {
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
    pub(crate) fn polygon(&self, pts: &[Vec2], fill: Color32, stroke: Stroke) {
        let screen: Vec<Pos2> = pts.iter().map(|v| self.xf.w(*v)).collect();
        if screen.len() < 3 {
            return;
        }
        self.p.add(Shape::convex_polygon(screen, fill, stroke));
    }
    pub(crate) fn text(&self, at: Vec2, align: Align2, text: &str, size: f32, color: Color32) {
        self.p.text(self.xf.w(at), align, text, FontId::proportional(size), color);
    }
}

pub(crate) fn pin(sch: &Schematic, comp: &Component, n: u32) -> Option<Vec2> {
    sch.pin_position(comp.id, n)
        .map(|p| Vec2::new(p.x as f32, p.y as f32))
}

pub(crate) fn perp(u: Vec2) -> Vec2 {
    Vec2::new(-u.y, u.x)
}

pub(crate) fn arrow_head(ctx: &PainterCtx, tip: Vec2, dir: Vec2, stroke: Stroke) {
    let u = dir.normalized();
    let n = perp(u);
    let base = tip - u * 6.0;
    ctx.line(base + n * 3.5, tip, stroke);
    ctx.line(base - n * 3.5, tip, stroke);
}

pub(crate) fn bezier(p0: Vec2, p1: Vec2, p2: Vec2, steps: usize) -> Vec<Vec2> {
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
        gost: ctx.gost,
    };
    let _ = hovered;

    match &comp.kind {
        ElementKind::Builtin(pn) => draw_builtin(ctx, sch, comp, *pn),
        ElementKind::External { library, name } => {
            draw_external(ctx, sch, comp, library, name)
        }
        ElementKind::Instrument(n) => draw_instrument(ctx, sch, comp, *n),
        ElementKind::Macro { name } => draw_macro_icon(ctx, sch, comp, name),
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
    if matches!(
        comp.kind,
        ElementKind::Instrument(_)
            | ElementKind::Macro { .. }
            | ElementKind::Builtin(14 | 18 | 20 | 21 | 22..=31 | 35)
    ) {
        return;
    }
    if matches!(comp.kind, ElementKind::Builtin(38)) {
        let code = comp.values.first().copied().unwrap_or(0.0).round() as i32;
        let txt = if code == 32 {
            Some("[Space]".to_string())
        } else {
            char::from_u32(code as u32)
                .filter(|c| c.is_ascii_graphic())
                .map(|c| format!("[{c}]"))
        };
        if let Some(txt) = txt {
            let pos = pos_of(comp);
            let fs = 13.0_f32;
            if comp.rotation & 7 == 7 {
                let at = ctx.xf.w(pos + Vec2::new(24.0, 4.0));
                ctx.p.text(
                    at,
                    Align2::LEFT_CENTER,
                    &txt,
                    FontId::proportional(fs),
                    BLUE,
                );
            } else {
                let at = ctx.xf.w(pos + Vec2::new(5.0, 27.4));
                ctx.p.text(
                    at,
                    Align2::CENTER_CENTER,
                    &txt,
                    FontId::proportional(fs),
                    BLUE,
                );
            }
        }
        return;
    }
    if let ElementKind::External { library, name } = &comp.kind {
        let up = name.to_ascii_uppercase();
        if library.eq_ignore_ascii_case("ANALOG")
            && matches!(
                up.as_str(),
                "POT"
                    | "FWB"
                    | "POLY"
                    | "MULT"
                    | "BEEPER"
                    | "555"
                    | "CLOCK"
                    | "OPAMP"
                    | "POLCAP"
                    | "DIAC"
                    | "TRIAC"
                    | "SCR"
                    | "AM"
                    | "BAR"
                    | "DBAR"
                    | "VARL"
                    | "LOTRA"
                    | "TRANS"
            )
        {
            return;
        }
        if library.eq_ignore_ascii_case("CHIP")
            && matches!(up.as_str(), "74181" | "COUNT" | "74151" | "7493")
        {
            return;
        }
        if library.eq_ignore_ascii_case("DIGITAL")
            && matches!(up.as_str(), "AD" | "DA" | "VDA" | "SEG7D" | "MONO")
        {
            return;
        }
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

/// Unified-size GOST-style rendering of built-in schematic parts.
/// Returns `false` for parts that still use the standard renderer.
/// EWB built-in JFET/MOSFET and CCVS rotation affine: T_index(code) + C_code.
fn builtin_rot(rot: u8, v: Vec2, ccvs: bool) -> Vec2 {
    let (x, y) = (v.x, v.y);
    match (rot & 7, ccvs) {
        (0, _) => Vec2::new(x, y),
        (1, false) => Vec2::new(-y + 20.0, x),
        (1, true) => Vec2::new(-y + 21.5, x),
        (2, false) => Vec2::new(-x, y),
        (2, true) => Vec2::new(-x + 30.0, y),
        (3, false) => Vec2::new(y, x),
        (3, true) => Vec2::new(y + 0.5, x),
        (4, false) => Vec2::new(x, 20.0 - y),
        (4, true) => Vec2::new(x, 21.0 - y),
        (5, false) => Vec2::new(20.0 - y, -x),
        (5, true) => Vec2::new(21.5 - y, 30.0 - x),
        (6, false) => Vec2::new(-x, 20.0 - y),
        (6, true) => Vec2::new(-x + 30.0, 21.0 - y),
        (7, false) => Vec2::new(y, -x),
        _ => Vec2::new(y + 0.5, 30.0 - x),
    }
}

pub(crate) fn model_tail_label(comp: &Component) -> Option<String> {
    let tail = comp.model_name.rsplit(':').next().unwrap_or("").trim();
    if tail.is_empty() || tail.eq_ignore_ascii_case("ideal") {
        None
    } else {
        Some(tail.to_string())
    }
}

fn draw_model_name_label(ctx: &PainterCtx, comp: &Component, ccvs: bool) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let text = if ccvs {
        comp.value_label()
    } else {
        model_tail_label(comp)
    };
    let Some(text) = text else { return };
    let fs = 13.0_f32;
    let local_x = if ccvs { 54.0 } else { 24.0 };
    let (anchor, align) = if rot == 0 {
        (pos + Vec2::new(local_x, if ccvs { 11.0 } else { 10.0 }), Align2::LEFT_CENTER)
    } else if rot == 3 {
        if ccvs {
            (pos + Vec2::new(11.0, 57.0), Align2::CENTER_CENTER)
        } else {
            (pos + Vec2::new(10.0, 27.0), Align2::CENTER_CENTER)
        }
    } else {
        (
            pos + builtin_rot(rot, Vec2::new(local_x, if ccvs { 11.0 } else { 10.0 }), ccvs),
            Align2::CENTER_CENTER,
        )
    };
    ctx.p
        .text(ctx.xf.w(anchor), align, &text, FontId::proportional(fs), BLUE);
}

fn draw_jfet(ctx: &PainterCtx, comp: &Component, n_channel: bool) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tr = |x: f32, y: f32| pos + builtin_rot(rot, Vec2::new(x, y), false);
    let st = ctx.stroke(1.15);
    // Channel bar, drain bracket/lead, gate/source line and source lead.
    ctx.line(tr(0.0, -12.5), tr(0.0, 32.5), st);
    ctx.line(tr(0.0, 30.0), tr(20.0, 30.0), st);
    ctx.line(tr(20.0, 30.0), tr(20.0, 40.0), st);
    ctx.line(tr(-20.0, -10.0), tr(20.0, -10.0), st);
    ctx.line(tr(20.0, -10.0), tr(20.0, -20.0), st);
    if n_channel {
        ctx.polygon(
            &[tr(-10.5, -4.5), tr(-10.5, -15.5), tr(-5.5, -10.0)],
            ctx.ink,
            Stroke::NONE,
        );
    } else {
        ctx.polygon(
            &[tr(-4.5, -4.5), tr(-4.5, -15.5), tr(-9.5, -10.0)],
            ctx.ink,
            Stroke::NONE,
        );
    }
    draw_model_name_label(ctx, comp, false);
}

fn draw_mosfet3(ctx: &PainterCtx, comp: &Component, n_channel: bool, depletion: bool) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tr = |x: f32, y: f32| pos + builtin_rot(rot, Vec2::new(x, y), false);
    let st = ctx.stroke(1.15);
    ctx.line(tr(-20.0, -10.0), tr(-5.0, -10.0), st);
    ctx.line(tr(-5.0, -10.0), tr(-5.0, 30.0), st);
    if depletion {
        ctx.line(tr(0.0, -12.5), tr(0.0, 32.5), st);
    } else {
        ctx.line(tr(0.0, -12.5), tr(0.0, -5.0), st);
        ctx.line(tr(0.0, 5.0), tr(0.0, 15.0), st);
        ctx.line(tr(0.0, 25.0), tr(0.0, 32.5), st);
    }
    ctx.line(tr(0.0, 30.0), tr(20.0, 30.0), st);
    ctx.line(tr(20.0, 30.0), tr(20.0, 40.0), st);
    ctx.line(tr(0.0, 10.0), tr(20.0, 10.0), st);
    ctx.line(tr(20.0, 10.0), tr(20.0, -20.0), st);
    ctx.line(tr(0.0, -10.0), tr(20.0, -10.0), st);
    if n_channel {
        ctx.polygon(
            &[tr(13.0, 4.5), tr(13.0, 15.5), tr(8.0, 10.0)],
            ctx.ink,
            Stroke::NONE,
        );
    } else {
        ctx.polygon(
            &[tr(7.0, 4.5), tr(7.0, 15.5), tr(12.0, 10.0)],
            ctx.ink,
            Stroke::NONE,
        );
    }
    draw_model_name_label(ctx, comp, false);
}

fn draw_mosfet4(ctx: &PainterCtx, comp: &Component, n_channel: bool, depletion: bool) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tr = |x: f32, y: f32| pos + builtin_rot(rot, Vec2::new(x, y), false);
    let st = ctx.stroke(1.15);
    ctx.line(tr(-20.0, -10.0), tr(-5.0, -10.0), st);
    ctx.line(tr(-5.0, -10.0), tr(-5.0, 30.0), st);
    if depletion {
        ctx.line(tr(0.0, -12.5), tr(0.0, 32.5), st);
    } else {
        ctx.line(tr(0.0, -12.5), tr(0.0, -5.0), st);
        ctx.line(tr(0.0, 5.0), tr(0.0, 15.0), st);
        ctx.line(tr(0.0, 25.0), tr(0.0, 32.5), st);
    }
    // Drain (pin 1), bulk (pin 3) and source (pin 2) branches are separate.
    ctx.line(tr(0.0, 30.0), tr(20.0, 30.0), st);
    ctx.line(tr(20.0, 30.0), tr(20.0, 40.0), st);
    ctx.line(tr(0.0, 10.0), tr(20.0, 10.0), st);
    ctx.line(tr(0.0, -10.0), tr(20.0, -10.0), st);
    ctx.line(tr(20.0, -10.0), tr(20.0, -20.0), st);
    if n_channel {
        ctx.polygon(
            &[tr(13.0, 4.5), tr(13.0, 15.5), tr(8.0, 10.0)],
            ctx.ink,
            Stroke::NONE,
        );
    } else {
        ctx.polygon(
            &[tr(7.0, 4.5), tr(7.0, 15.5), tr(12.0, 10.0)],
            ctx.ink,
            Stroke::NONE,
        );
    }
    draw_model_name_label(ctx, comp, false);
}

fn draw_ccvs(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let tr = |x: f32, y: f32| pos + builtin_rot(rot, Vec2::new(x, y), true);
    let st = ctx.stroke(1.15);
    let fine = ctx.stroke(1.0);
    // Left control-current box.
    let b = [tr(-18.0, -7.0), tr(-2.0, -7.0), tr(-2.0, 28.0), tr(-18.0, 28.0)];
    ctx.polygon(&b, Color32::WHITE, st);
    // Left leads, internal arrow and filled head.
    ctx.line(tr(-10.0, 28.0), tr(-10.0, 40.5), st);
    ctx.line(tr(-10.0, -19.5), tr(-10.0, -7.0), st);
    ctx.line(tr(-10.0, 20.5), tr(-10.0, 4.5), st);
    ctx.polygon(
        &[tr(-14.0, 4.5), tr(-6.0, 4.5), tr(-10.0, 0.5)],
        ctx.ink,
        Stroke::NONE,
    );
    // Right dependent-source diamond.
    let d = [
        tr(30.0, 28.0),
        tr(47.5, 10.5),
        tr(30.0, -7.0),
        tr(12.5, 10.5),
    ];
    ctx.polygon(&d, Color32::WHITE, st);
    ctx.line(tr(30.0, 28.0), tr(30.0, 40.5), st);
    ctx.line(tr(30.0, -19.5), tr(30.0, -7.0), st);
    // Dashed link between box and diamond.
    for (x0, x1) in [(-2.0_f32, 0.0_f32), (4.5, 6.0), (10.5, 12.5)] {
        ctx.line(tr(x0, 10.5), tr(x1, 10.5), fine);
    }
    // + and - inside the diamond.
    ctx.line(tr(26.5, 17.0), tr(34.0, 17.0), st);
    ctx.line(tr(30.0, 13.0), tr(30.0, 20.5), st);
    ctx.line(tr(26.5, 3.0), tr(34.0, 3.0), st);
    draw_model_name_label(ctx, comp, true);
}

fn draw_builtin_gost(ctx: &PainterCtx, sch: &Schematic, comp: &Component, pn: u32) -> bool {
    let st = ctx.stroke(1.15);
    let two = |sch: &Schematic, comp: &Component| -> Option<(Vec2, Vec2)> {
        Some((pin(sch, comp, 0)?, pin(sch, comp, 1)?))
    };
    match pn {
        1 => {
            let Some((a, b)) = two(sch, comp) else { return true };
            let d = b - a;
            let len = d.length();
            if len < 1.0 { return true; }
            let u = d / len;
            let n = perp(u);
            let mid = (a + b) / 2.0;
            let half_len = ((len - 24.0).clamp(26.0, 46.0) / 2.0).min(len / 2.0);
            let half_w = 7.0;
            let r = vec![
                mid - u * half_len - n * half_w,
                mid + u * half_len - n * half_w,
                mid + u * half_len + n * half_w,
                mid - u * half_len + n * half_w,
            ];
            ctx.line(a, mid - u * half_len, st);
            ctx.line(mid + u * half_len, b, st);
            ctx.polygon(&r, Color32::WHITE, Stroke::NONE);
            ctx.polyline(&r, st, true);
            true
        }
        3 => {
            let Some((a, b)) = two(sch, comp) else { return true };
            let d = b - a;
            let len = d.length();
            if len < 1.0 { return true; }
            let u = d / len;
            let n = perp(u);
            let mid = (a + b) / 2.0;
            let plate = 10.0;
            let gap = 3.2;
            ctx.line(a, mid - u * gap, st);
            ctx.line(mid + u * gap, b, st);
            ctx.line(mid - u * gap - n * plate, mid - u * gap + n * plate, st);
            ctx.line(mid + u * gap - n * plate, mid + u * gap + n * plate, st);
            true
        }
        6 => {
            let Some((a, b)) = two(sch, comp) else { return true };
            let d = b - a;
            let len = d.length();
            if len < 1.0 { return true; }
            let u = d / len;
            let n = perp(u);
            let mid = (a + b) / 2.0;
            let body = (len - 24.0).clamp(30.0, 48.0).min(len);
            let r = body / 8.0;
            let start = mid - u * (body / 2.0);
            let end = mid + u * (body / 2.0);
            ctx.line(a, start, st);
            for j in 0..4 {
                let c = start + u * (r * (2 * j + 1) as f32);
                let mut pts = Vec::new();
                for i in 0..=8 {
                    let ang = std::f32::consts::PI - std::f32::consts::PI * (i as f32 / 8.0);
                    pts.push(c + u * (ang.cos() * r) + n * (ang.sin() * r));
                }
                ctx.polyline(&pts, st, false);
            }
            ctx.line(end, b, st);
            true
        }
        2 => {
            let Some((a, b)) = two(sch, comp) else { return true };
            let d = b - a;
            let len = d.length();
            if len < 1.0 { return true; }
            let u = d / len;
            let n = perp(u);
            let mid = (a + b) / 2.0;
            let plates = [(-15.5_f32, 21.0_f32, 1.1_f32), (-5.0, 10.0, 2.2), (5.0, 21.0, 1.1), (15.5, 10.0, 2.2)];
            ctx.line(a, mid - u * 15.5, st);
            ctx.line(mid + u * 15.5, b, st);
            for (off, half, w) in plates {
                let c = mid + u * off;
                ctx.line(c - n * half, c + n * half, ctx.stroke(w));
            }
            true
        }
        0 => {
            let Some((a, b)) = two(sch, comp) else { return true };
            let d = b - a;
            let len = d.length();
            if len < 1.0 { return true; }
            let u = d / len;
            let n = perp(u);
            let mid = (a + b) / 2.0;
            let r = 20.0;
            ctx.line(a, mid - u * r, st);
            ctx.line(b, mid + u * r, st);
            ctx.circle(mid, r, Color32::WHITE, st);
            let mut pts = Vec::new();
            for i in 0..=16 {
                let t = i as f32 / 16.0;
                let across = ((t - 0.5) * 18.0) * n;
                let along = ((t * std::f32::consts::TAU).sin() * 4.5 + 3.0) * u;
                pts.push(mid + across + along);
            }
            ctx.polyline(&pts, st, false);
            let plus_pos = mid - u * 8.0;
            ctx.line(plus_pos - u * 2.8, plus_pos + u * 2.8, st);
            ctx.line(plus_pos - n * 2.8, plus_pos + n * 2.8, st);
            true
        }
        7 | 10 => {
            let Some((a, b)) = two(sch, comp) else { return true };
            let d = b - a;
            let len = d.length();
            if len < 1.0 { return true; }
            let u = d / len;
            let n = perp(u);
            let mid = (a + b) / 2.0;
            let r = 14.0;
            ctx.line(a, mid - u * r, st);
            ctx.line(b, mid + u * r, st);
            ctx.circle(mid, r, Color32::WHITE, st);
            if pn == 7 {
                let mut pts = Vec::new();
                for i in 0..=14 {
                    let t = i as f32 / 14.0;
                    let along = (t - 0.5) * 14.0;
                    let across = (t * std::f32::consts::TAU).sin() * 4.0;
                    pts.push(mid + u * along + n * across);
                }
                ctx.polyline(&pts, st, false);
            } else {
                let tip = mid + u * 8.0;
                ctx.line(mid - u * 8.0, tip, st);
                arrow_head(ctx, tip, u, st);
            }
            true
        }
        4 | 16 | 17 => {
            draw_diode_like(ctx, sch, comp, pn);
            true
        }
        18 => {
            draw_bulb(ctx, sch, comp);
            true
        }
        19 => {
            let Some((a, b)) = two(sch, comp) else { return true };
            let d = b - a;
            let len = d.length();
            if len < 1.0 { return true; }
            let u = d / len;
            let n = perp(u);
            let mid = (a + b) / 2.0;
            let half_len = ((len - 24.0).clamp(24.0, 40.0) / 2.0).min(len / 2.0);
            let half_w = 5.0;
            let r = vec![
                mid - u * half_len - n * half_w,
                mid + u * half_len - n * half_w,
                mid + u * half_len + n * half_w,
                mid - u * half_len + n * half_w,
            ];
            ctx.line(a, mid - u * half_len, st);
            ctx.line(mid + u * half_len, b, st);
            ctx.polygon(&r, Color32::WHITE, Stroke::NONE);
            ctx.polyline(&r, st, true);
            ctx.line(mid - u * half_len, mid + u * half_len, st);
            true
        }
        38 => {
            draw_switch_symbol(ctx, sch, comp, st);
            true
        }
        15 => {
            let (Some(i0), Some(i1), Some(out)) = (
                pin(sch, comp, 0),
                pin(sch, comp, 1),
                pin(sch, comp, 2),
            ) else {
                return true;
            };
            let left = i0.x.max(i1.x) + 10.0;
            let right = (out.x - 10.0).max(left + 26.0);
            let cy = (i0.y + i1.y) / 2.0;
            let ymin = cy - 28.0;
            let ymax = cy + 28.0;
            let min = Vec2::new(left, ymin);
            let max = Vec2::new(right, ymax);
            ctx.line(i0, Vec2::new(left, i0.y), st);
            ctx.line(i1, Vec2::new(left, i1.y), st);
            ctx.line(Vec2::new(right, cy), out, st);
            ctx.rect(min, max, Color32::WHITE, st);
            let minus = Vec2::new(left + 7.0, i1.y);
            ctx.line(minus - Vec2::new(4.0, 0.0), minus + Vec2::new(4.0, 0.0), st);
            let plus = Vec2::new(left + 7.0, i0.y);
            ctx.line(plus - Vec2::new(3.5, 0.0), plus + Vec2::new(3.5, 0.0), st);
            ctx.line(plus - Vec2::new(0.0, 3.5), plus + Vec2::new(0.0, 3.5), st);
            true
        }
        _ => false,
    }
}

/// SPDT/SPST switch. When pin 2 exists it is drawn as an EWB 3-terminal
/// changeover switch (common pin 0, throws 1 and 2); otherwise the classic
/// two-terminal symbol is used.
fn draw_switch_symbol(ctx: &PainterCtx, sch: &Schematic, comp: &Component, st: Stroke) {
    let (Some(p0), Some(p1)) = (pin(sch, comp, 0), pin(sch, comp, 1)) else {
        return;
    };
    if let Some(p2) = pin(sch, comp, 2) {
        let rot = comp.rotation & 7;
        let contact = |p: Vec2, common: bool| -> Vec2 {
            match rot {
                7 => {
                    if common {
                        p + Vec2::new(0.0, -10.0)
                    } else {
                        p + Vec2::new(0.0, 10.0)
                    }
                }
                0 => {
                    if common {
                        p + Vec2::new(10.0, 0.0)
                    } else {
                        p + Vec2::new(-10.0, 0.0)
                    }
                }
                2 | 6 => {
                    if common {
                        p + Vec2::new(-10.0, 0.0)
                    } else {
                        p + Vec2::new(10.0, 0.0)
                    }
                }
                _ => {
                    if p0.x <= p1.x {
                        if common {
                            p + Vec2::new(10.0, 0.0)
                        } else {
                            p + Vec2::new(-10.0, 0.0)
                        }
                    } else if common {
                        p + Vec2::new(-10.0, 0.0)
                    } else {
                        p + Vec2::new(10.0, 0.0)
                    }
                }
            }
        };
        let c0 = contact(p0, true);
        let c1 = contact(p1, false);
        let c2 = contact(p2, false);
        ctx.line(p0, c0, st);
        ctx.line(p1, c1, st);
        ctx.line(p2, c2, st);
        ctx.circle(c0, 2.0, Color32::WHITE, st);
        ctx.circle(c1, 2.0, Color32::WHITE, st);
        ctx.circle(c2, 2.0, Color32::WHITE, st);
        // Blade is drawn after the contacts; status 1 selects throw 1, status 2 throw 2.
        let target = if comp.status == 1 { c1 } else { c2 };
        ctx.line(c0, target, ctx.stroke(1.1));
    } else {
        let d = p1 - p0;
        let len = d.length();
        if len < 1.0 {
            return;
        }
        let u = d / len;
        let n = perp(u);
        let left = p0 + u * (len * 0.25);
        let right = p0 + u * (len * 0.72);
        ctx.line(p0, left, st);
        ctx.line(right, p1, st);
        if comp.status == 1 {
            ctx.line(left, right, st);
        } else {
            let lever = left + u * (len * 0.48) - n * (len * 0.24);
            ctx.line(left, lever, ctx.stroke(1.3));
        }
        ctx.circle(left, 2.0, Color32::WHITE, st);
        ctx.circle(right, 2.0, Color32::WHITE, st);
    }
}

fn glyph_handedness(rot: u8) -> f32 {
    match rot & 7 {
        1 | 2 | 3 => -1.0,
        _ => 1.0,
    }
}

/// EWB diode / zener / LED: solid triangle pointing along p0->p1 with the
/// cathode bar through the apex; LED adds two hollow arrows.
fn draw_diode_like(ctx: &PainterCtx, sch: &Schematic, comp: &Component, pn: u32) {
    let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) else {
        return;
    };
    let d = b - a;
    let len = d.length();
    if len < 1.0 {
        return;
    }
    let u = d / len;
    let n = perp(u) * glyph_handedness(comp.rotation);
    let st = ctx.stroke(1.15);
    let thick = ctx.stroke(1.55);
    let base = a + u * 16.0;
    let apex = a + u * 28.0;
    ctx.line(a, base, st);
    ctx.line(apex, b, st);
    ctx.polygon(
        &[base + n * 12.0, base - n * 12.0, apex],
        ctx.ink,
        Stroke::NONE,
    );
    ctx.line(apex - n * 13.0, apex + n * 13.0, thick);
    if pn == 16 {
        let hook = 4.2_f32;
        ctx.line(
            apex - n * 13.0,
            apex - n * (13.0 + hook) - u * hook,
            thick,
        );
        ctx.line(
            apex + n * 13.0,
            apex + n * (13.0 + hook) + u * hook,
            thick,
        );
    }
    if pn == 17 {
        let d_arrow = (u + n).normalized();
        let q = (n - u).normalized();
        for sign in [-1.0_f32, 1.0] {
            let start = apex + n * 10.0 + q * (sign * 3.7);
            let tip = start + d_arrow * 16.5;
            let base_mid = tip - d_arrow * 5.5;
            ctx.line(start, base_mid, st);
            ctx.polygon(
                &[tip, base_mid + q * 2.8, base_mid - q * 2.8],
                Color32::WHITE,
                st,
            );
        }
    }
}

/// EWB ammeter / voltmeter: axis-aligned double rectangle, letter near right.
fn draw_meter(ctx: &PainterCtx, sch: &Schematic, comp: &Component, pn: u32) {
    let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) else {
        return;
    };
    let m = (a + b) / 2.0;
    let st = ctx.stroke(1.5);
    let fine = ctx.stroke(1.0);
    let outer_min = m - Vec2::new(55.0, 15.0);
    let outer_max = m + Vec2::new(55.0, 15.0);
    let lead_end = |p: Vec2| -> Vec2 {
        let d = p - m;
        if d.x.abs() >= d.y.abs() {
            Vec2::new(m.x + d.x.signum() * 55.0, m.y)
        } else {
            Vec2::new(m.x, m.y + d.y.signum() * 15.0)
        }
    };
    ctx.line(a, lead_end(a), st);
    ctx.line(b, lead_end(b), st);
    ctx.rect(outer_min, outer_max, Color32::WHITE, st);
    ctx.rect(
        m - Vec2::new(50.0, 10.0),
        m + Vec2::new(50.0, 10.0),
        Color32::WHITE,
        fine,
    );
    let ch = if pn == 12 { "A" } else { "V" };
    let fs = (18.0 * ctx.zoom).clamp(11.0, 48.0);
    ctx.text(
        m + Vec2::new(38.5, -1.0),
        Align2::CENTER_CENTER,
        ch,
        fs,
        ctx.ink,
    );
}

fn draw_transformer(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let (Some(p0), Some(p1), Some(p2), Some(p3)) = (
        pin(sch, comp, 0),
        pin(sch, comp, 1),
        pin(sch, comp, 2),
        pin(sch, comp, 3),
    ) else {
        return;
    };
    let st = ctx.stroke(1.15);
    let left_x = pos.x - 9.0;
    let right_x = pos.x + 9.0;
    let top_y = pos.y + 20.0;
    let bot_y = pos.y - 20.0;
    ctx.line(p0, Vec2::new(left_x, top_y), st);
    ctx.line(p1, Vec2::new(left_x, bot_y), st);
    ctx.line(p2, Vec2::new(right_x, top_y), st);
    ctx.line(p3, Vec2::new(right_x, bot_y), st);
    let mut left_pts = Vec::new();
    let mut right_pts = Vec::new();
    for k in 0..4 {
        let top = top_y - k as f32 * 10.0;
        let cy = top - 5.0;
        for i in 0..=8 {
            let t = i as f32 / 8.0;
            let ang = std::f32::consts::PI * t;
            left_pts.push(Vec2::new(left_x + ang.sin() * 5.0, cy + ang.cos() * 5.0));
            right_pts.push(Vec2::new(right_x - ang.sin() * 5.0, cy + ang.cos() * 5.0));
        }
    }
    ctx.polyline(&left_pts, st, false);
    ctx.polyline(&right_pts, st, false);
    let plus = |c: Vec2| {
        let h = 2.8_f32;
        ctx.line(c - Vec2::new(h, 0.0), c + Vec2::new(h, 0.0), st);
        ctx.line(c - Vec2::new(0.0, h), c + Vec2::new(0.0, h), st);
    };
    plus(pos + Vec2::new(-12.5, 15.0));
    plus(pos + Vec2::new(12.5, -15.0));
    let label = comp
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let tail = comp.model_name.rsplit(':').next().unwrap_or("").trim();
            if tail.is_empty() || tail.eq_ignore_ascii_case("ideal") {
                None
            } else {
                Some(tail.to_string())
            }
        });
    if let Some(txt) = label {
        let fs = 13.0_f32;
        let at = ctx.xf.w(pos + Vec2::new(0.0, 27.0));
        ctx.p.text(
            at,
            Align2::CENTER_CENTER,
            &txt,
            FontId::proportional(fs),
            BLUE,
        );
    }
}

fn draw_relay(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.15);
    let fine = ctx.stroke(1.0);
    let coil_min = pos + Vec2::new(-7.25, 20.8);
    let coil_max = pos + Vec2::new(7.25, 59.9);
    ctx.rect(coil_min, coil_max, Color32::WHITE, st);
    let bulge = |center: Vec2, side: f32| -> Vec<Vec2> {
        let mut pts = Vec::with_capacity(9);
        for i in 0..=8 {
            let t = i as f32 / 8.0;
            let ang = std::f32::consts::PI * t;
            pts.push(center + Vec2::new(side * ang.sin() * 3.2, ang.cos() * 3.2));
        }
        pts
    };
    ctx.polyline(&bulge(pos + Vec2::new(-7.25, 40.3), -1.0), st, false);
    ctx.polyline(&bulge(pos + Vec2::new(7.25, 46.4), 1.0), st, false);
    ctx.polyline(&bulge(pos + Vec2::new(7.25, 32.6), 1.0), st, false);
    let p0 = pin(sch, comp, 0).unwrap_or(pos + Vec2::new(-20.0, 50.0));
    let p1 = pin(sch, comp, 1).unwrap_or(pos + Vec2::new(-20.0, 30.0));
    let p2 = pin(sch, comp, 2).unwrap_or(pos + Vec2::new(-20.0, 0.0));
    let p3 = pin(sch, comp, 3).unwrap_or(pos + Vec2::new(-20.0, 10.0));
    ctx.line(p0, pos + Vec2::new(7.25, 50.0), st);
    ctx.line(p1, pos + Vec2::new(-7.25, 30.0), st);
    ctx.line(pos + Vec2::new(0.0, 20.8), pos + Vec2::new(0.0, 7.0), st);
    let cx = pos.x - 7.5;
    let c_top = Vec2::new(cx, pos.y + 10.0);
    let c_mid = Vec2::new(cx, pos.y);
    let c_bot = Vec2::new(cx, pos.y - 10.0);
    ctx.line(p3, Vec2::new(cx - 2.0, pos.y + 10.0), fine);
    ctx.line(p2, Vec2::new(cx - 2.0, pos.y), fine);
    ctx.line(
        Vec2::new(pos.x - 20.0, pos.y - 10.0),
        Vec2::new(cx - 2.0, pos.y - 10.0),
        fine,
    );
    ctx.circle(c_top, 2.0, Color32::WHITE, st);
    ctx.circle(c_mid, 2.0, Color32::WHITE, st);
    ctx.circle(c_bot, 2.0, Color32::WHITE, st);
    // Top arm with downward hook.
    ctx.polyline(
        &[
            Vec2::new(cx + 2.0, pos.y + 10.0),
            pos + Vec2::new(15.0, 10.0),
            pos + Vec2::new(15.0, 7.0),
        ],
        fine,
        false,
    );
    // Middle blade to bottom arm.
    ctx.polyline(
        &[
            Vec2::new(cx + 2.0, pos.y),
            pos + Vec2::new(-4.5, 0.0),
            pos + Vec2::new(15.0, -10.0),
        ],
        fine,
        false,
    );
    ctx.line(
        Vec2::new(cx + 2.0, pos.y - 10.0),
        pos + Vec2::new(15.0, -10.0),
        fine,
    );
    if let Some(val) = comp.value_label() {
        let fs = 13.0_f32;
        let at = ctx.xf.w(pos + Vec2::new(0.0, 70.0));
        ctx.p.text(
            at,
            Align2::CENTER_CENTER,
            &val,
            FontId::proportional(fs),
            BLUE,
        );
    }
}

fn draw_tdelay(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let p0 = pin(sch, comp, 0).unwrap_or(pos + Vec2::new(-20.0, 0.0));
    let p1 = pin(sch, comp, 1).unwrap_or(pos + Vec2::new(30.0, 0.0));
    let p2 = pin(sch, comp, 2).unwrap_or(pos + Vec2::new(30.0, 10.0));
    let st = ctx.stroke(1.15);
    let sx = if p0.x <= p1.x { 1.0 } else { -1.0 };
    let c0 = p0 + Vec2::new(sx * 10.0, 0.0);
    let c1 = p1 - Vec2::new(sx * 10.0, 0.0);
    let c2 = p2 - Vec2::new(sx * 10.0, 0.0);
    ctx.line(p0, c0, st);
    ctx.line(p1, c1, st);
    ctx.line(p2, c2, st);
    ctx.circle(c0, 2.0, Color32::WHITE, st);
    ctx.circle(c1, 2.0, Color32::WHITE, st);
    ctx.circle(c2, 2.0, Color32::WHITE, st);
    let td_at = ctx.xf.w(pos + Vec2::new(5.0, -11.0));
    ctx.p.text(
        td_at,
        Align2::CENTER_CENTER,
        "TD",
        FontId::proportional(12.0),
        ctx.ink,
    );
    let fs = 13.0_f32;
    if let Some(val) = comp.value_label() {
        let at = ctx.xf.w(pos + Vec2::new(5.0, 30.0));
        ctx.p.text(at, Align2::CENTER_CENTER, &val, FontId::proportional(fs), BLUE);
    }
    if let Some(lbl) = comp.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let at = ctx.xf.w(pos + Vec2::new(5.0, 44.0));
        ctx.p.text(at, Align2::CENTER_CENTER, lbl, FontId::proportional(fs), BLUE);
    }
}

fn bulb_geometry(sch: &Schematic, comp: &Component) -> Option<(Vec2, Vec2, Vec2, Vec2)> {
    let a = pin(sch, comp, 0)?;
    let b = pin(sch, comp, 1)?;
    let d = b - a;
    let len = d.length();
    if len < 1.0 {
        return None;
    }
    let u = d / len;
    let n = perp(u) * glyph_handedness(comp.rotation);
    let m = (a + b) / 2.0;
    let c = m + n * 11.5;
    Some((m, c, u, n))
}

fn draw_bulb(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) else {
        return;
    };
    let Some((m, c, u, n)) = bulb_geometry(sch, comp) else {
        return;
    };
    let st = ctx.stroke(1.15);
    let r = 15.0;
    let p = |uu: f32, nn: f32| c + u * uu + n * nn;
    ctx.circle(c, r, Color32::WHITE, st);
    // Leads run through the lower part of the circle to the filament base.
    ctx.line(a, m - u * 2.4, st);
    ctx.line(b, m + u * 2.4, st);
    // Outer open-bottom arch.
    let mut outer = Vec::new();
    for (uu, nn) in [
        (-2.4_f32, -11.5_f32),
        (-4.2, -10.5),
        (-5.3, -9.0),
        (-5.5, -7.3),
        (-5.5, -2.0),
        (-5.5, 3.2),
        (-5.1, 4.7),
        (-3.8, 5.5),
        (0.0, 5.5),
        (3.8, 5.5),
        (5.1, 4.7),
        (5.5, 3.2),
        (5.5, -2.0),
        (5.5, -7.3),
        (5.3, -9.0),
        (4.2, -10.5),
        (2.4, -11.5),
    ] {
        outer.push(p(uu, nn));
    }
    ctx.polyline(&outer, st, false);
    // Inner rounded oval.
    let mut inner = Vec::new();
    for i in 0..=20 {
        let ang = std::f32::consts::TAU * (i as f32 / 20.0);
        inner.push(p(ang.sin() * 2.7, -0.9 + ang.cos() * 5.5));
    }
    ctx.polyline(&inner, st, true);
    if let Some(val) = comp.value_label() {
        let fs = 13.0_f32;
        let horizontal = (b.x - a.x).abs() >= (b.y - a.y).abs();
        if horizontal {
            let at = ctx.xf.w(c + n * 28.5);
            ctx.p.text(
                at,
                Align2::CENTER_CENTER,
                &val,
                FontId::proportional(fs),
                BLUE,
            );
        } else {
            let at = ctx.xf.w(c + n * (r + 2.0));
            ctx.p.text(
                at,
                Align2::LEFT_CENTER,
                &val,
                FontId::proportional(fs),
                BLUE,
            );
        }
    }
}

fn draw_builtin(ctx: &PainterCtx, sch: &Schematic, comp: &Component, pn: u32) {
    if ctx.gost && draw_builtin_gost(ctx, sch, comp, pn) {
        return;
    }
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
                if len > 1.0 {
                    let u = d / len;
                    let n = perp(u);
                    let mid = (a + b) / 2.0;
                    // EWB battery: two-cell stack, four alternating plates.
                    let plates = [(-15.5_f32, 21.0_f32, 1.1_f32), (-5.0, 10.0, 2.2), (5.0, 21.0, 1.1), (15.5, 10.0, 2.2)];
                    ctx.line(a, mid - u * 15.5, stroke);
                    ctx.line(mid + u * 15.5, b, stroke);
                    for (off, half, w) in plates {
                        let c = mid + u * off;
                        ctx.line(c - n * half, c + n * half, ctx.stroke(w));
                    }
                }
            }
        }
        0 => {
            if let (Some(a), Some(b)) = (pin(sch, comp, 0), pin(sch, comp, 1)) {
                let d = b - a;
                let len = d.length();
                if len > 1.0 {
                    let u = d / len;
                    let n = perp(u);
                    let mid = (a + b) / 2.0;
                    let r = 20.0_f32;
                    ctx.line(a, mid - u * r, stroke);
                    ctx.line(b, mid + u * r, stroke);
                    ctx.circle(mid, r, Color32::WHITE, stroke);
                    // Horizontal sine glyph in the lower half + one '+' near top.
                    let mut pts = Vec::new();
                    for i in 0..=20 {
                        let t = i as f32 / 20.0;
                        let across = ((t - 0.5) * 18.0) * n;
                        let along = ((t * std::f32::consts::TAU).sin() * 4.5 + 3.0) * u;
                        pts.push(mid + across + along);
                    }
                    ctx.polyline(&pts, stroke, false);
                    let plus_pos = mid - u * 8.0;
                    ctx.line(plus_pos - u * 2.8, plus_pos + u * 2.8, stroke);
                    ctx.line(plus_pos - n * 2.8, plus_pos + n * 2.8, stroke);
                }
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
            draw_diode_like(ctx, sch, comp, pn);
        }
        5 | 11 => {
            if let (Some(base), Some(q1), Some(q2)) = (
                pin(sch, comp, 0),
                pin(sch, comp, 1),
                pin(sch, comp, 2),
            ) {
                // Geometry: base bar 12 units toward the collector/emitter side,
                // diagonals leave at ±7.5 from base level, bend to vertical pin stubs.
                let side = if q1.x + q2.x >= 2.0 * base.x { 1.0 } else { -1.0 };
                let bar_x = base.x + side * 12.0;
                let bar_top = Vec2::new(bar_x, base.y + 15.0);
                let bar_bot = Vec2::new(bar_x, base.y - 15.0);
                ctx.line(base, Vec2::new(bar_x, base.y), stroke);
                ctx.line(bar_top, bar_bot, ctx.stroke(1.9));
                let lead_for = |q: Vec2| -> (Vec2, Vec2) {
                    let sign = if q.y >= base.y { 1.0 } else { -1.0 };
                    let start = Vec2::new(bar_x, base.y + sign * 7.5);
                    let bend = Vec2::new(q.x, base.y + (q.y - base.y) * 0.62);
                    (start, bend)
                };
                let (s1, b1) = lead_for(q1);
                let (s2, b2) = lead_for(q2);
                let (col_p, em_p, em_start, em_bend) = if pn == 5 {
                    (q1, q2, s2, b2)
                } else {
                    (q2, q1, s1, b1)
                };
                for (s, bend, q) in [(s1, b1, q1), (s2, b2, q2)] {
                    ctx.line(s, bend, stroke);
                    ctx.line(bend, q, stroke);
                }
                let _ = (col_p, em_p);
                // Solid EWB arrow on the emitter diagonal.
                let dir = (em_bend - em_start).normalized();
                let tip = em_start + dir * ((em_bend - em_start).length() * 0.58);
                let arrow_dir = if pn == 5 { dir } else { -dir };
                let a_len = 7.5_f32;
                let a_half = 3.0_f32;
                let base_c = tip - arrow_dir * a_len;
                let n = perp(arrow_dir);
                let tri = vec![
                    tip,
                    base_c + n * a_half,
                    base_c - n * a_half,
                ];
                ctx.polygon(&tri, INK, Stroke::NONE);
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
                let mid_y = (p0.y + p1.y) / 2.0;
                let half_h = 31.0_f32;
                let top = mid_y + half_h;
                let bot = mid_y - half_h;
                let tip_x = (p2.x - 9.0).max(edge_x + 32.0);
                ctx.line(p0, Vec2::new(edge_x, p0.y), stroke);
                ctx.line(p1, Vec2::new(edge_x, p1.y), stroke);
                ctx.line(Vec2::new(tip_x, mid_y), p2, stroke);
                let tri = vec![
                    Vec2::new(edge_x, top),
                    Vec2::new(edge_x, bot),
                    Vec2::new(tip_x, mid_y),
                ];
                ctx.polyline(&tri, stroke, true);
                // EWB: upper pin 1 is inverting (-), lower pin 0 is non-inverting (+).
                let minus = Vec2::new(edge_x + 7.5, p1.y);
                ctx.line(minus - Vec2::new(4.5, 0.0), minus + Vec2::new(4.5, 0.0), stroke);
                let plus = Vec2::new(edge_x + 7.5, p0.y);
                ctx.line(plus - Vec2::new(4.0, 0.0), plus + Vec2::new(4.0, 0.0), stroke);
                ctx.line(plus - Vec2::new(0.0, 4.0), plus + Vec2::new(0.0, 4.0), stroke);
            }
        }
        8 => {
            if let Some(p) = pin(sch, comp, 0) {
                ctx.line(p, p - Vec2::new(0.0, 40.0), stroke);
                for (dy, half) in [(40.0_f32, 20.0_f32), (48.0, 13.0), (56.0, 4.0)] {
                    ctx.line(p - Vec2::new(half, dy), p + Vec2::new(half, -dy), stroke);
                }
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
            draw_meter(ctx, sch, comp, pn);
        }
        38 => {
            draw_switch_symbol(ctx, sch, comp, stroke);
        }
        18 => {
            draw_bulb(ctx, sch, comp);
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
            draw_transformer(ctx, sch, comp);
        }
        20 => {
            draw_relay(ctx, sch, comp);
        }
        21 => {
            draw_tdelay(ctx, sch, comp);
        }
        22 => {
            draw_jfet(ctx, comp, true);
        }
        23 => {
            draw_jfet(ctx, comp, false);
        }
        24 => {
            draw_mosfet3(ctx, comp, true, true);
        }
        25 => {
            draw_mosfet3(ctx, comp, false, true);
        }
        26 => {
            draw_mosfet4(ctx, comp, true, true);
        }
        27 => {
            draw_mosfet4(ctx, comp, false, true);
        }
        28 => {
            draw_mosfet3(ctx, comp, true, false);
        }
        29 => {
            draw_mosfet3(ctx, comp, false, false);
        }
        30 => {
            draw_mosfet4(ctx, comp, true, false);
        }
        31 => {
            draw_mosfet4(ctx, comp, false, false);
        }
        35 => {
            draw_ccvs(ctx, comp);
        }
        _ => {
            if crate::wave4_a::draw_builtin(ctx, sch, comp, pn)
                || crate::wave4_b::draw_builtin(ctx, sch, comp, pn)
                || crate::wave4_c::draw_builtin(ctx, sch, comp, pn)
            {
                return;
            }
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
        if crate::wave4_a::draw_external(ctx, sch, comp, library, name)
            || crate::wave4_b::draw_external(ctx, sch, comp, library, name)
            || crate::wave4_c::draw_external(ctx, sch, comp, library, name)
        {
            return;
        }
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
            "CLOCK" => {
                draw_clock_source(ctx, sch, comp);
                return;
            }
            "OPAMP" => {
                draw_opamp_external(ctx, sch, comp);
                return;
            }
            "FWB" => {
                draw_fwb(ctx, comp);
                return;
            }
            "POLY" => {
                draw_poly(ctx, sch, comp);
                return;
            }
            "MULT" => {
                draw_mult(ctx, sch, comp);
                return;
            }
            "BEEPER" => {
                draw_beeper(ctx, comp);
                return;
            }
            "POLCAP" => {
                draw_polcap(ctx, comp);
                return;
            }
            "DIAC" => {
                draw_diac_or_triac(ctx, comp, false);
                return;
            }
            "TRIAC" => {
                draw_diac_or_triac(ctx, comp, true);
                return;
            }
            "SCR" => {
                draw_scr(ctx, comp);
                return;
            }
            "AM" => {
                draw_am_source(ctx, comp);
                return;
            }
            "BAR" => {
                draw_bar_display(ctx, comp, false);
                return;
            }
            "DBAR" => {
                draw_bar_display(ctx, comp, true);
                return;
            }
            "VARL" => {
                draw_varl(ctx, comp);
                return;
            }
            "LOTRA" => {
                draw_transmission_line(ctx, comp, true);
                return;
            }
            "TRANS" => {
                draw_transmission_line(ctx, comp, false);
                return;
            }
            _ => {}
        }
    }
    if library.eq_ignore_ascii_case("CHIP") {
        match name.to_ascii_lowercase().as_str() {
            "74181" => {
                draw_chip_74181(ctx, sch, comp);
                return;
            }
            "count" => {
                draw_chip_count(ctx, sch, comp);
                return;
            }
            "74151" => {
                draw_chip_74151(ctx, comp);
                return;
            }
            "7493" => {
                draw_chip_7493(ctx, comp);
                return;
            }
            _ => {}
        }
    }
    if crate::wave4_a::draw_external(ctx, sch, comp, library, name)
        || crate::wave4_b::draw_external(ctx, sch, comp, library, name)
        || crate::wave4_c::draw_external(ctx, sch, comp, library, name)
    {
        return;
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

fn orient_matrix(rot: u8) -> [[f32; 2]; 2] {
    match rot & 7 {
        0 => [[1.0, 0.0], [0.0, 1.0]],
        1 => [[0.0, -1.0], [1.0, 0.0]],
        2 => [[-1.0, 0.0], [0.0, -1.0]],
        3 => [[0.0, 1.0], [1.0, 0.0]],
        4 => [[1.0, 0.0], [0.0, -1.0]],
        5 => [[0.0, -1.0], [-1.0, 0.0]],
        6 => [[-1.0, 0.0], [0.0, 1.0]],
        _ => [[0.0, 1.0], [-1.0, 0.0]],
    }
}

fn orient_pt(m: &[[f32; 2]; 2], p: Vec2) -> Vec2 {
    Vec2::new(m[0][0] * p.x + m[0][1] * p.y, m[1][0] * p.x + m[1][1] * p.y)
}

fn draw_probe_symbol(ctx: &PainterCtx, sch: &Schematic, comp: &Component, up: &str) {
    let pos = pos_of(comp);
    let pin_pos = wire_pin_points(sch, comp)
        .into_iter()
        .find(|(p, _)| *p == 0)
        .map(|(_, p)| p)
        .unwrap_or_else(|| {
            let (dx, dy) = ec_core::orientation_transform(comp.rotation, 20, 0);
            pos + Vec2::new(dx as f32, dy as f32)
        });
    let st = ctx.stroke(1.25);
    let d = pin_pos - pos;
    if d.length() > 9.0 {
        let edge = pos + d.normalized() * 8.5;
        ctx.line(edge, pin_pos, st);
    }
    let on = ctx.signals.get(&(comp.id, 0)).copied().unwrap_or(false);
    ctx.circle(pos, 8.5, Color32::WHITE, st);
    if on {
        let lit = match up {
            "PROBEB" => Color32::from_rgb(56, 132, 255),
            "PROBE" | "PROBEG" => Color32::from_rgb(0, 200, 60),
            _ => Color32::from_rgb(255, 54, 54),
        };
        ctx.circle(pos, 5.2, lit, Stroke::NONE);
        ctx.circle(pos - Vec2::new(1.5, 1.5), 1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 190), Stroke::NONE);
    }
}

fn draw_volt_symbol(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let pin_pos = wire_pin_points(sch, comp)
        .into_iter()
        .find(|(p, _)| *p == 0)
        .map(|(_, p)| p)
        .unwrap_or_else(|| {
            let (dx, dy) = ec_core::orientation_transform(comp.rotation, 0, -20);
            pos + Vec2::new(dx as f32, dy as f32)
        });
    let st = ctx.stroke(1.2);
    let d = pin_pos - pos;
    let dir = if d.length() > 0.1 { d.normalized() } else { Vec2::new(0.0, -1.0) };
    let n = Vec2::new(-dir.y, dir.x);
    // Stem from the symbol anchor to the pin.
    let bar = pos + dir * 2.0;
    ctx.line(bar, pin_pos, st);
    // Short power bar perpendicular to the stem.
    ctx.line(bar - n * 10.0, bar + n * 10.0, ctx.stroke(1.5));
    let fs = (8.6 * ctx.zoom).clamp(8.0, 16.0);
    ctx.text(
        pos - dir * 1.5,
        Align2::CENTER_BOTTOM,
        "+Vcc",
        fs,
        INK,
    );
}

fn draw_ff_symbol(
    ctx: &PainterCtx,
    comp: &Component,
    jk: bool,
    clock_bubble: bool,
    has_top_bottom: bool,
    active_low_async: bool,
) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.15);
    let pin_st = ctx.stroke(1.2);
    let min = pos + Vec2::new(-10.0, -15.0);
    let max = pos + Vec2::new(30.0, 35.0);
    let clock_y = if jk { 10.0 } else { 0.0 };
    // Side leads: pins at -20 / +40, EWB body edges at -10 / +30.
    ctx.line(pos + Vec2::new(-20.0, 20.0), pos + Vec2::new(-10.0, 20.0), pin_st);
    ctx.line(pos + Vec2::new(-20.0, 0.0), pos + Vec2::new(-10.0, 0.0), pin_st);
    if clock_bubble {
        ctx.line(pos + Vec2::new(-20.0, clock_y), pos + Vec2::new(-15.0, clock_y), pin_st);
    } else {
        ctx.line(pos + Vec2::new(-20.0, clock_y), pos + Vec2::new(-10.0, clock_y), pin_st);
    }
    ctx.line(pos + Vec2::new(30.0, 20.0), pos + Vec2::new(40.0, 20.0), pin_st);
    ctx.line(pos + Vec2::new(30.0, 0.0), pos + Vec2::new(40.0, 0.0), pin_st);
    if has_top_bottom && !active_low_async {
        ctx.line(pos + Vec2::new(10.0, 35.0), pos + Vec2::new(10.0, 40.0), pin_st);
        ctx.line(pos + Vec2::new(10.0, -15.0), pos + Vec2::new(10.0, -20.0), pin_st);
    }
    ctx.rect(min, max, Color32::WHITE, st);
    // Clock input: optional inversion bubble at the body edge + dynamic triangle.
    if clock_bubble {
        ctx.circle(pos + Vec2::new(-12.5, clock_y), 2.5, Color32::WHITE, pin_st);
    }
    let tri = vec![
        pos + Vec2::new(-10.0, clock_y - 5.5),
        pos + Vec2::new(-10.0, clock_y + 5.5),
        pos + Vec2::new(0.0, clock_y),
    ];
    ctx.polyline(&tri, ctx.stroke(1.1), false);
    if has_top_bottom && active_low_async {
        ctx.circle(pos + Vec2::new(10.0, 37.5), 2.5, Color32::WHITE, pin_st);
        ctx.circle(pos + Vec2::new(10.0, -17.5), 2.5, Color32::WHITE, pin_st);
    }
    let fs = (8.8 * ctx.zoom).clamp(7.0, 14.5);
    if jk {
        ctx.text(pos + Vec2::new(0.0, 20.0), Align2::CENTER_CENTER, "J", fs, INK);
        ctx.text(pos + Vec2::new(0.0, 0.0), Align2::CENTER_CENTER, "K", fs, INK);
    } else {
        ctx.text(pos + Vec2::new(0.0, 20.0), Align2::CENTER_CENTER, "D", fs, INK);
    }
    ctx.text(pos + Vec2::new(20.0, 20.0), Align2::CENTER_CENTER, "Q", fs, INK);
    ctx.text(pos + Vec2::new(20.0, 0.0), Align2::CENTER_CENTER, "Q", fs, INK);
    ctx.text(pos + Vec2::new(25.5, 5.0), Align2::CENTER_CENTER, "'", fs * 0.9, INK);
}

fn draw_jk_symbol(ctx: &PainterCtx, _sch: &Schematic, comp: &Component, up: &str) {
    let active_low_async = up == "JK" || up.ends_with('N') || up.ends_with('L');
    draw_ff_symbol(ctx, comp, true, true, true, active_low_async);
}

fn draw_adder_symbol(ctx: &PainterCtx, _sch: &Schematic, comp: &Component, up: &str) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.15);
    let min = pos + Vec2::new(-10.0, -15.0);
    let max = pos + Vec2::new(30.0, 35.0);
    // Pins at -20 / +40; EWB body is 40x50 with 10-unit side leads.
    ctx.line(pos + Vec2::new(-20.0, 20.0), pos + Vec2::new(-10.0, 20.0), st);
    ctx.line(pos + Vec2::new(-20.0, 0.0), pos + Vec2::new(-10.0, 0.0), st);
    if up == "HA" {
        ctx.line(pos + Vec2::new(30.0, 20.0), pos + Vec2::new(40.0, 20.0), st);
        ctx.line(pos + Vec2::new(30.0, 0.0), pos + Vec2::new(40.0, 0.0), st);
    } else {
        ctx.line(pos + Vec2::new(30.0, 10.0), pos + Vec2::new(40.0, 10.0), st);
        // Fa carry-in (pin 2) top and carry-out (pin 4) bottom: 5-unit leads.
        ctx.line(pos + Vec2::new(10.0, 35.0), pos + Vec2::new(10.0, 40.0), st);
        ctx.line(pos + Vec2::new(10.0, -15.0), pos + Vec2::new(10.0, -20.0), st);
    }
    ctx.rect(min, max, Color32::WHITE, st);
    let fs = (10.0 * ctx.zoom).clamp(7.2, 15.0);
    if up == "HA" {
        ctx.text(pos + Vec2::new(0.0, 20.0), Align2::CENTER_CENTER, "A", fs, INK);
        ctx.text(pos + Vec2::new(0.0, 0.0), Align2::CENTER_CENTER, "B", fs, INK);
        ctx.text(pos + Vec2::new(20.0, 20.0), Align2::CENTER_CENTER, "Σ", fs, INK);
        ctx.text(pos + Vec2::new(20.0, 0.0), Align2::CENTER_CENTER, "Co", fs, INK);
    } else {
        ctx.text(pos + Vec2::new(10.0, 27.5), Align2::CENTER_CENTER, "Ci", fs, INK);
        ctx.text(pos + Vec2::new(-2.5, 20.0), Align2::CENTER_CENTER, "A", fs, INK);
        ctx.text(pos + Vec2::new(-2.5, 0.0), Align2::CENTER_CENTER, "B", fs, INK);
        ctx.text(pos + Vec2::new(22.5, 10.0), Align2::CENTER_CENTER, "Σ", fs, INK);
        ctx.text(pos + Vec2::new(13.0, -7.5), Align2::CENTER_CENTER, "Co", fs, INK);
    }
}

fn draw_macro_icon(ctx: &PainterCtx, sch: &Schematic, comp: &Component, name: &str) {
    let pins = wire_pin_points(sch, comp);
    let pos = pos_of(comp);
    let (min, max) = if let Some((pmin, pmax)) = pts_bounds(&pins.iter().map(|(_, p)| *p).collect::<Vec<_>>(), 0.0) {
        let cy = (pmin.y + pmax.y) / 2.0;
        let half_h = ((pmax.y - pmin.y) / 2.0).max(15.0);
        (Vec2::new(pmin.x, cy - half_h), Vec2::new(pmax.x, cy + half_h))
    } else {
        (pos - Vec2::new(34.0, 22.0), pos + Vec2::new(42.0, 22.0))
    };
    let st = ctx.stroke(1.2);
    ctx.rect(min, max, Color32::WHITE, st);
    for &(_, p) in &pins {
        // Terminals sit on the macro outline (clamped to the rectangle edge).
        let q = Vec2::new(p.x.clamp(min.x, max.x), p.y.clamp(min.y, max.y));
        ctx.circle(q, 1.3, Color32::WHITE, st);
    }
    let fs = (8.4 * ctx.zoom).clamp(7.5, 15.0);
    ctx.text((min + max) / 2.0, Align2::CENTER_CENTER, name, fs, INK);
}

fn draw_dn_symbol(ctx: &PainterCtx, _sch: &Schematic, comp: &Component) {
    draw_ff_symbol(ctx, comp, false, false, true, true);
}

fn draw_d_symbol(ctx: &PainterCtx, _sch: &Schematic, comp: &Component) {
    draw_ff_symbol(ctx, comp, false, false, false, false);
}

fn draw_clock_source(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let p0 = pin(sch, comp, 0).unwrap_or(pos + Vec2::new(0.0, 40.0));
    let p1 = pin(sch, comp, 1).unwrap_or(pos + Vec2::new(0.0, -20.0));
    let center = pos + Vec2::new(0.0, 10.0);
    let r = 13.0;
    // Leads from the circle boundary to the two pins (usually above/below).
    for p in [p0, p1] {
        let d = p - center;
        if d.length() > r {
            ctx.line(center + d.normalized() * r, p, st);
        }
    }
    ctx.circle(center, r, Color32::WHITE, st);
    // Square wave glyph.
    let wave = vec![
        center + Vec2::new(-8.0, -4.0),
        center + Vec2::new(-4.0, -4.0),
        center + Vec2::new(-4.0, 3.0),
        center + Vec2::new(1.0, 3.0),
        center + Vec2::new(1.0, -4.0),
        center + Vec2::new(6.0, -4.0),
        center + Vec2::new(6.0, 3.0),
        center + Vec2::new(8.5, 3.0),
    ];
    ctx.polyline(&wave, ctx.stroke(1.15), false);
    // Blue EWB-style value label, e.g. "1 kHz/50%".
    let freq = comp.values.first().copied().unwrap_or(1.0)
        * ec_sim_scale_freq(comp.model_units.first().copied().unwrap_or(0));
    let duty = comp.values.get(1).copied().unwrap_or(50.0);
    let duty_txt = if (duty - duty.round()).abs() < 1e-9 {
        format!("{}%", duty.round() as i64)
    } else {
        format!("{duty}%")
    };
    let text = format!("{}/{}", catalog::format_si(freq, "Hz"), duty_txt);
    let fs = (8.6 * ctx.zoom).clamp(8.0, 16.0);
    ctx.text(center + Vec2::new(20.0, 1.0), Align2::LEFT_CENTER, &text, fs, BLUE);
}

fn draw_opamp_external(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let pins = wire_pin_points(sch, comp);
    let get = |p: u32| pins.iter().find(|(k, _)| *k == p).map(|(_, v)| *v);
    let (Some(p0), Some(p1), Some(out)) = (get(0), get(1), get(4)) else {
        return;
    };
    let (Some(sup_top), Some(sup_bot)) = (get(2), get(3)) else {
        return;
    };
    let st = ctx.stroke(1.2);
    let edge_x = p0.x.max(p1.x) + 10.0;
    let mid_y = (p0.y + p1.y) / 2.0;
    let tip_x = (out.x - 8.0).max(edge_x + 30.0);
    let half_h = (((p0.y - p1.y).abs() / 2.0) + 12.0).max(20.0);
    let top_y = mid_y + half_h;
    let bot_y = mid_y - half_h;
    ctx.line(p0, Vec2::new(edge_x, p0.y), st);
    ctx.line(p1, Vec2::new(edge_x, p1.y), st);
    ctx.line(Vec2::new(tip_x, mid_y), out, st);
    // Supply leads from pins to the sloped triangle edges.
    let edge_y_at = |x: f32| -> f32 {
        let t = ((x - edge_x) / (tip_x - edge_x)).clamp(0.0, 1.0);
        top_y + (mid_y - top_y) * t
    };
    let top_edge_y = edge_y_at(sup_top.x);
    let bot_edge_y = mid_y - (top_edge_y - mid_y);
    ctx.line(sup_top, Vec2::new(sup_top.x, top_edge_y), st);
    ctx.line(sup_bot, Vec2::new(sup_bot.x, bot_edge_y), st);
    let tri = vec![
        Vec2::new(edge_x, top_y),
        Vec2::new(edge_x, bot_y),
        Vec2::new(tip_x, mid_y),
    ];
    ctx.polygon(&tri, Color32::WHITE, st);
    // EWB signs: pin 1 is '+', pin 0 is '-'.
    let plus = Vec2::new(edge_x + 8.0, p1.y);
    ctx.line(plus - Vec2::new(4.0, 0.0), plus + Vec2::new(4.0, 0.0), st);
    ctx.line(plus - Vec2::new(0.0, 4.0), plus + Vec2::new(0.0, 4.0), st);
    let minus = Vec2::new(edge_x + 8.0, p0.y);
    ctx.line(minus - Vec2::new(4.0, 0.0), minus + Vec2::new(4.0, 0.0), st);
    if !comp.model_name.is_empty() && !comp.model_name.eq_ignore_ascii_case("ideal") {
        let fs = (8.6 * ctx.zoom).clamp(7.5, 14.0);
        ctx.text(
            Vec2::new(pos.x + 22.0, top_y + 12.0),
            Align2::CENTER_CENTER,
            &comp.model_name,
            fs,
            BLUE,
        );
    }
}

fn ec_sim_scale_freq(code: i64) -> f64 {
    match code {
        0 => 1.0,
        1 => 1e3,
        2 => 1e6,
        3 => 1e9,
        _ => 1.0,
    }
}

fn draw_gost_gate(ctx: &PainterCtx, comp: &Component, name: &str, n: usize) {
    let pos = pos_of(comp);
    let m = orient_matrix(comp.rotation);
    let tf = |v: Vec2| pos + orient_pt(&m, v);
    let st = ctx.stroke(1.25);
    let up = name.to_ascii_uppercase();
    // Uniform GOST rectangle for all gates. The rectangle follows the actual
    // pin span (the 6-input EWB cell has its centre shifted 10 units up).
    let offs = ec_core::edit::digital_pin_offsets(name).unwrap_or_default();
    let mut ys: Vec<f32> = Vec::new();
    for i in 0..n as u32 {
        if let Some((_, _, dy)) = offs.iter().find(|(p, _, _)| *p == i) {
            ys.push(*dy as f32);
        }
    }
    let (y_min, y_max) = (
        ys.iter().copied().fold(0.0f32, f32::min),
        ys.iter().copied().fold(0.0f32, f32::max),
    );
    let cy = (y_min + y_max) / 2.0;
    let half_h = (((y_max - y_min) / 2.0) + 2.0).max(21.0);
    let x0 = -12.0f32;
    let x1 = 16.0f32;
    let rect = vec![
        tf(Vec2::new(x0, cy - half_h)),
        tf(Vec2::new(x1, cy - half_h)),
        tf(Vec2::new(x1, cy + half_h)),
        tf(Vec2::new(x0, cy + half_h)),
    ];
    ctx.polygon(&rect, Color32::WHITE, Stroke::NONE);
    ctx.polyline(&rect, st, true);
    // Input leads.
    for i in 0..n as u32 {
        if let Some((_, _, dy)) = offs.iter().find(|(p, _, _)| *p == i) {
            let y = *dy as f32;
            ctx.line(tf(Vec2::new(-20.0, y)), tf(Vec2::new(x0, y)), st);
        }
    }
    let (out_dx, out_dy) = offs
        .iter()
        .find(|(p, _, _)| *p == n as u32)
        .map(|(_, dx, dy)| (*dx as f32, *dy as f32))
        .unwrap_or((30.0, cy));
    let is_not = up == "NOT" || up == "INV" || up == "INVERTER";
    let is_buf = up == "BUF" || up == "BUFFER";
    let is_nand = up.starts_with("NAND");
    let is_nor = up.starts_with("NOR");
    let is_xor = up.starts_with("XOR") || up.starts_with("XNOR");
    let is_or = up.starts_with("OR") || is_nor || is_xor;
    let inverted = is_not || is_nand || is_nor || up.starts_with("XNOR");
    let (txt, font_sz) = if is_not || is_buf {
        ("1", 15.0)
    } else if is_nand || (up.starts_with("AND") || up == "AND") {
        ("&", 17.0)
    } else if is_xor {
        ("=1", 12.0)
    } else if is_or {
        (">=1", 10.5)
    } else {
        ("?", 12.0)
    };
    let center_local = Vec2::new((x0 + x1) / 2.0, cy);
    let text_sz = (font_sz * ctx.zoom * 0.62).clamp(8.0, 17.0);
    ctx.text(tf(center_local), Align2::CENTER_CENTER, txt, text_sz, INK);
    if inverted {
        let bc = Vec2::new(x1 + 2.6, out_dy);
        ctx.circle(tf(bc), 2.6, Color32::WHITE, st);
        ctx.line(tf(Vec2::new(bc.x + 2.6, out_dy)), tf(Vec2::new(out_dx, out_dy)), st);
    } else {
        ctx.line(tf(Vec2::new(x1, out_dy)), tf(Vec2::new(out_dx, out_dy)), st);
    }
}

fn draw_gate_standard(ctx: &PainterCtx, comp: &Component, name: &str, single: bool, n: usize) {
    let pos = pos_of(comp);
    let m = orient_matrix(comp.rotation);
    let tf = |v: Vec2| pos + orient_pt(&m, v);
    let st = ctx.stroke(1.3);
    let up = name.to_ascii_uppercase();
    let offs = ec_core::edit::digital_pin_offsets(name).unwrap_or_default();
    let out_local = offs
        .iter()
        .find(|(p, _, _)| *p == n as u32)
        .map(|(_, dx, dy)| Vec2::new(*dx as f32, *dy as f32))
        .unwrap_or(Vec2::new(if single { 20.0 } else { 40.0 }, 0.0));
    if single {
        let is_not = matches!(up.as_str(), "NOT" | "INV" | "INVERTER");
        // Compact EWB triangle: pin lead stops at base x=-10.
        ctx.line(tf(Vec2::new(-20.0, 0.0)), tf(Vec2::new(-10.0, 0.0)), st);
        let tri = vec![
            tf(Vec2::new(-10.0, -11.0)),
            tf(Vec2::new(-10.0, 11.0)),
            tf(Vec2::new(12.0, 0.0)),
        ];
        ctx.polyline(&tri, st, true);
        if is_not {
            ctx.circle(tf(Vec2::new(14.5, 0.0)), 2.5, Color32::WHITE, st);
            ctx.line(tf(Vec2::new(17.0, 0.0)), tf(out_local), st);
        } else {
            ctx.line(tf(Vec2::new(12.0, 0.0)), tf(out_local), st);
        }
        return;
    }
    let mut ys: Vec<f32> = Vec::new();
    for i in 0..n as u32 {
        if let Some((_, _, dy)) = offs.iter().find(|(p, _, _)| *p == i) {
            ys.push(*dy as f32);
        }
    }
    if ys.is_empty() {
        ys = vec![10.0, -10.0];
    }
    let y_min = ys.iter().copied().fold(f32::MAX, f32::min);
    let y_max = ys.iter().copied().fold(f32::MIN, f32::max);
    let cy = (y_min + y_max) / 2.0;
    let out_y = out_local.y;
    // EWB 2-input gates use half-height 15 (30 tall); taller with more inputs.
    let h = ((y_max - y_min) / 2.0 + 5.0).max(12.0);
    let is_nand = up.starts_with("NAND");
    let is_nor = up.starts_with("NOR");
    let is_xor = up.starts_with("XOR") || up.starts_with("XNOR");
    let is_or = up.starts_with("OR") || is_nor || is_xor;
    let inverted = is_nand || is_nor || up.starts_with("XNOR");
    let x_left = -10.0f32;
    let x_tip = (24.5 + (h - 15.0) * 0.25)
        .min(out_local.x - if inverted { 5.5 } else { 4.0 })
        .max(18.0);
    let st_body = ctx.stroke(1.3);
    if is_or {
        let x_back_top = x_left;
        let x_back_mid = x_left + h * 0.30;
        let curve_x = |y: f32| -> f32 {
            x_back_top + (x_back_mid - x_back_top) * (1.0 - ((y - cy).abs() / h).min(1.0))
        };
        for &y in &ys {
            let x_end = curve_x(y) - if is_xor { 4.5 } else { 0.0 };
            ctx.line(tf(Vec2::new(-20.0, y)), tf(Vec2::new(x_end, y)), st);
        }
        let mut pts: Vec<Vec2> = Vec::new();
        for i in 0..=12 {
            let t = i as f32 / 12.0;
            let y = h - 2.0 * h * t;
            let x = x_back_top + (x_back_mid - x_back_top) * (1.0 - (y / h).abs());
            pts.push(tf(Vec2::new(x, cy + y)));
        }
        let tip = Vec2::new(x_tip, cy);
        let upper = bezier(
            Vec2::new(x_back_top, cy - h),
            Vec2::new((x_back_top + x_tip) * 0.55, cy - h),
            tip,
            12,
        );
        pts.extend(upper.into_iter().skip(1).map(tf));
        let mut lower = bezier(
            Vec2::new(x_back_top, cy + h),
            Vec2::new((x_back_top + x_tip) * 0.55, cy + h),
            tip,
            12,
        );
        lower.reverse();
        pts.extend(lower.into_iter().skip(1).map(tf));
        ctx.polyline(&pts, st_body, true);
        if is_xor {
            let off = 4.5;
            let mut extra = Vec::new();
            for i in 0..=12 {
                let t = i as f32 / 12.0;
                let y = h - 2.0 * h * t;
                let x = x_back_top - off
                    + (x_back_mid - x_back_top) * (1.0 - (y / h).abs());
                extra.push(tf(Vec2::new(x, cy + y)));
            }
            ctx.polyline(&extra, st_body, false);
        }
        if inverted {
            let c = Vec2::new(x_tip + 3.0, out_y);
            ctx.circle(tf(c), 2.5, Color32::WHITE, st_body);
            ctx.line(
                tf(c + Vec2::new(2.5, 0.0)),
                tf(Vec2::new(out_local.x, out_y)),
                st_body,
            );
        } else {
            ctx.line(tf(tip), tf(out_local), st_body);
        }
    } else {
        let x_flat = (x_tip - h).max(x_left + 4.0);
        for &y in &ys {
            ctx.line(tf(Vec2::new(-20.0, y)), tf(Vec2::new(x_left, y)), st);
        }
        let mut pts: Vec<Vec2> = Vec::new();
        pts.push(tf(Vec2::new(x_left, cy + h)));
        pts.push(tf(Vec2::new(x_flat, cy + h)));
        for i in 0..=16 {
            let a = std::f32::consts::FRAC_PI_2
                - std::f32::consts::PI * (i as f32 / 16.0);
            pts.push(tf(Vec2::new(x_flat + a.cos() * h, cy + a.sin() * h)));
        }
        pts.push(tf(Vec2::new(x_flat, cy - h)));
        pts.push(tf(Vec2::new(x_left, cy - h)));
        ctx.polyline(&pts, st_body, true);
        let tip = Vec2::new(x_flat + h, cy);
        if is_nand {
            let c = tip + Vec2::new(3.0, 0.0);
            ctx.circle(tf(c), 2.5, Color32::WHITE, st_body);
            ctx.line(
                tf(c + Vec2::new(2.5, 0.0)),
                tf(Vec2::new(out_local.x, out_y)),
                st_body,
            );
        } else {
            ctx.line(tf(tip), tf(out_local), st_body);
        }
    }
}

fn draw_digital_cell(ctx: &PainterCtx, sch: &Schematic, comp: &Component, name: &str) {
    let up = name.to_ascii_uppercase();
    let pins = wire_pin_points(sch, comp);
    if matches!(up.as_str(), "PROBER" | "PROBEB" | "PROBE" | "PROBEPROBE") {
        draw_probe_symbol(ctx, sch, comp, &up);
        return;
    }
    if up == "VOLT" {
        draw_volt_symbol(ctx, sch, comp);
        return;
    }
    if up == "HA" || up == "FA" {
        draw_adder_symbol(ctx, sch, comp, &up);
        return;
    }
    if matches!(up.as_str(), "JK3" | "JK3N" | "JK3L" | "JK") {
        draw_jk_symbol(ctx, sch, comp, &up);
        return;
    }
    if up == "DN" {
        draw_dn_symbol(ctx, sch, comp);
        return;
    }
    if up == "D" {
        draw_d_symbol(ctx, sch, comp);
        return;
    }
    if up == "AD" {
        draw_ad_symbol(ctx, comp);
        return;
    }
    if up == "DA" {
        draw_da_symbol(ctx, comp, false);
        return;
    }
    if up == "VDA" {
        draw_da_symbol(ctx, comp, true);
        return;
    }
    if up == "SEG7D" {
        draw_seg7d_symbol(ctx, sch, comp);
        return;
    }
    if up == "MONO" {
        draw_mono_symbol(ctx, comp);
        return;
    }
    if let Some((single, n)) = digital_gate_inputs(name) {
        if ctx.gost {
            draw_gost_gate(ctx, comp, name, n);
        } else {
            draw_gate_standard(ctx, comp, name, single, n);
        }
        return;
    }
    // Generic digital block fallback.
    let (min, max) = external_box(sch, comp);
    ctx.rect(min, max, Color32::WHITE, ctx.stroke(1.15));
    for (_, p) in &pins {
        ctx.circle(*p, 1.6, INK, Stroke::NONE);
    }
    let fs = (8.0 * ctx.zoom).clamp(8.0, 15.0);
    let label = name.trim_end_matches(|c: char| c.is_ascii_digit());
    ctx.text((min + max) / 2.0, Align2::CENTER_CENTER, if label.is_empty() { name } else { label }, fs, INK);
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

fn pot_upper_label(comp: &Component) -> Option<String> {
    if let Some(l) = comp.label.as_ref() {
        let t = l.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if comp.has_legacy_top_ref() {
        let r = comp.ref_id.trim();
        if !r.is_empty() {
            return Some(r.to_string());
        }
    }
    None
}

pub(crate) fn filled_arrow_head(ctx: &PainterCtx, tip: Vec2, dir: Vec2, stroke: Stroke) {
    let u = dir.normalized();
    let n = perp(u);
    let base = tip - u * 8.0;
    ctx.polygon(
        &[tip, base + n * 4.0, base - n * 4.0],
        stroke.color,
        Stroke::NONE,
    );
}

fn rotated_text_screen(
    ctx: &PainterCtx,
    at: Vec2,
    text: &str,
    size: f32,
    color: Color32,
    angle_cw: f32,
) {
    let galley = ctx
        .p
        .layout_no_wrap(text.to_string(), FontId::proportional(size), color);
    let pos = ctx.xf.w(at);
    ctx.p
        .add(egui::epaint::TextShape::new(pos, galley, color).with_angle(angle_cw));
}

fn draw_pot(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let pins = wire_pin_points(sch, comp);
    let get = |n: u32, fb: Vec2| {
        pins.iter()
            .find(|(p, _)| *p == n)
            .map(|(_, p)| *p)
            .unwrap_or(pos + fb)
    };
    let p0 = get(0, Vec2::new(-20.0, -10.0));
    let p1 = get(1, Vec2::new(40.0, -10.0));
    let p2 = get(2, Vec2::new(20.0, 10.0));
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
    // Wiper position along the body follows values[2] percent.
    let frac = ((comp.values.get(2).copied().unwrap_or(50.0) / 100.0).clamp(0.0, 1.0)) as f32;
    let target = start + u * (body_len * frac);
    let dir = (target - p2).normalized();
    let tip = target - dir * 1.5;
    ctx.line(p2, tip, st);
    filled_arrow_head(ctx, tip, dir, st);

    // Blue EWB labels: optional custom/legacy-ref line above value line.
    let val = comp.value_label().unwrap_or_default();
    let upper = pot_upper_label(comp);
    if val.is_empty() && upper.is_none() {
        return;
    }
    let fs = (9.6 * ctx.zoom).clamp(8.5, 20.0);
    let mut min = p0.min(p1).min(p2);
    let mut max = p0.max(p1).max(p2);
    let mid = (p0 + p1) * 0.5;
    min = min.min(mid + n * amp).min(mid - n * amp);
    max = max.max(mid + n * amp).max(mid - n * amp);
    let horizontal = (p1.x - p0.x).abs() >= (p1.y - p0.y).abs();
    if horizontal {
        let cx = (min.x + max.x) * 0.5;
        let anchor = ctx.xf.w(Vec2::new(cx, max.y + 5.0));
        let mut y = anchor.y;
        if !val.is_empty() {
            ctx.p.text(
                Pos2::new(anchor.x, y),
                Align2::CENTER_BOTTOM,
                &val,
                FontId::proportional(fs),
                BLUE,
            );
            y -= fs + 1.5;
        }
        if let Some(up) = upper {
            ctx.p.text(
                Pos2::new(anchor.x, y),
                Align2::CENTER_BOTTOM,
                &up,
                FontId::proportional(fs),
                BLUE,
            );
        }
    } else {
        let anchor = ctx.xf.w(Vec2::new(max.x + 5.0, max.y - 2.0));
        let mut y = anchor.y;
        if !val.is_empty() {
            ctx.p.text(
                Pos2::new(anchor.x, y),
                Align2::LEFT_TOP,
                &val,
                FontId::proportional(fs),
                BLUE,
            );
            y -= fs + 1.5;
        }
        if let Some(up) = upper {
            ctx.p.text(
                Pos2::new(anchor.x, y),
                Align2::LEFT_BOTTOM,
                &up,
                FontId::proportional(fs),
                BLUE,
            );
        }
    }
}

fn draw_fwb(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let left = pos + Vec2::new(-20.0, 10.0);
    let top = pos + Vec2::new(10.0, 40.0);
    let right = pos + Vec2::new(40.0, 10.0);
    let bottom = pos + Vec2::new(10.0, -20.0);
    let st = ctx.stroke(1.2);
    ctx.polygon(&[left, top, right, bottom], Color32::WHITE, st);
    let center = pos + Vec2::new(10.0, 10.0);
    for mid in [
        pos + Vec2::new(-5.0, 25.0),
        pos + Vec2::new(25.0, 25.0),
        pos + Vec2::new(-5.0, -5.0),
        pos + Vec2::new(25.0, -5.0),
    ] {
        let inward = (center - mid).normalized();
        let tangent = Vec2::new(-inward.y, inward.x);
        let base = mid - inward * 1.0;
        let tri = [base + tangent * 8.0, base - tangent * 8.0, mid + inward * 11.5];
        ctx.polygon(&tri, ctx.ink, Stroke::NONE);
    }
}

fn draw_poly(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let fine = ctx.stroke(1.0);
    ctx.rect(
        pos + Vec2::new(-10.0, -18.0),
        pos + Vec2::new(50.0, 48.0),
        Color32::WHITE,
        st,
    );
    let pins = wire_pin_points(sch, comp);
    let get = |n: u32, y: f32| {
        pins.iter()
            .find(|(p, _)| *p == n)
            .map(|(_, p)| *p)
            .unwrap_or(pos + Vec2::new(-20.0, y))
    };
    let rows = [40.0_f32, 30.0, 20.0, 10.0, 0.0, -10.0];
    for (i, y) in rows.iter().enumerate() {
        let pinp = get(i as u32, *y);
        ctx.line(pinp, pos + Vec2::new(-7.5, *y), fine);
    }
    for (bot, top) in [(-13.75_f32, 3.75_f32), (6.25, 23.75), (26.25, 43.75)] {
        ctx.rect(
            pos + Vec2::new(-7.5, bot),
            pos + Vec2::new(7.5, top),
            Color32::WHITE,
            fine,
        );
    }
    let fs_sign = (9.5 * ctx.zoom).clamp(8.0, 18.0);
    for (y, txt) in [
        (40.0_f32, "+"),
        (30.0, "-"),
        (20.0, "+"),
        (10.0, "-"),
        (0.0, "+"),
        (-10.0, "-"),
    ] {
        ctx.text(
            pos + Vec2::new(0.0, y),
            Align2::CENTER_CENTER,
            txt,
            fs_sign,
            ctx.ink,
        );
    }
    let fs_lbl = (8.8 * ctx.zoom).clamp(8.0, 16.0);
    for (y, txt) in [(35.0_f32, "1"), (15.0, "2"), (-5.0, "3")] {
        ctx.text(
            pos + Vec2::new(17.0, y),
            Align2::CENTER_CENTER,
            txt,
            fs_lbl,
            ctx.ink,
        );
    }
    let dc = pos + Vec2::new(32.5, 15.0);
    let diamond = [
        dc + Vec2::new(0.0, 15.0),
        dc + Vec2::new(15.0, 0.0),
        dc + Vec2::new(0.0, -15.0),
        dc + Vec2::new(-15.0, 0.0),
    ];
    ctx.polygon(&diamond, Color32::WHITE, fine);
    ctx.text(
        dc + Vec2::new(0.0, 7.5),
        Align2::CENTER_CENTER,
        "+",
        fs_sign,
        ctx.ink,
    );
    ctx.text(
        dc + Vec2::new(0.0, -7.5),
        Align2::CENTER_CENTER,
        "-",
        fs_sign,
        ctx.ink,
    );
    ctx.line(pos + Vec2::new(19.0, 26.0), pos + Vec2::new(27.0, 18.0), fine);
    ctx.line(pos + Vec2::new(19.0, 4.0), pos + Vec2::new(27.0, 12.0), fine);
    let p6 = pins
        .iter()
        .find(|(p, _)| *p == 6)
        .map(|(_, p)| *p)
        .unwrap_or(pos + Vec2::new(60.0, 30.0));
    let p7 = pins
        .iter()
        .find(|(p, _)| *p == 7)
        .map(|(_, p)| *p)
        .unwrap_or(pos + Vec2::new(60.0, 0.0));
    ctx.line(dc + Vec2::new(0.0, 15.0), p6, fine);
    ctx.line(dc + Vec2::new(0.0, -15.0), p7, fine);
    if let Some(expr) = comp.value_label() {
        let fs = (9.6 * ctx.zoom).clamp(8.5, 20.0);
        ctx.text(
            pos + Vec2::new(20.0, 58.0),
            Align2::CENTER_CENTER,
            &expr,
            fs,
            BLUE,
        );
    }
}

fn draw_mult(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let pins = wire_pin_points(sch, comp);
    let get = |n: u32, fb: Vec2| {
        pins.iter()
            .find(|(p, _)| *p == n)
            .map(|(_, p)| *p)
            .unwrap_or(pos + fb)
    };
    let st = ctx.stroke(1.2);
    let fs = (8.6 * ctx.zoom).clamp(8.0, 16.0);
    let fs_val = (9.6 * ctx.zoom).clamp(8.5, 20.0);
    if rot == 6 {
        let body = [
            pos + Vec2::new(-10.0, 20.0),
            pos + Vec2::new(10.0, 40.0),
            pos + Vec2::new(50.0, 40.0),
            pos + Vec2::new(50.0, 0.0),
            pos + Vec2::new(10.0, 0.0),
        ];
        ctx.polygon(&body, Color32::WHITE, st);
        let p0 = get(0, Vec2::new(60.0, -10.0));
        let p1 = get(1, Vec2::new(60.0, 20.0));
        let p2 = get(2, Vec2::new(-20.0, 20.0));
        ctx.line(pos + Vec2::new(-10.0, 20.0), p2, st);
        ctx.line(pos + Vec2::new(50.0, 20.0), p1, st);
        ctx.polyline(
            &[pos + Vec2::new(29.0, 0.0), pos + Vec2::new(29.0, -10.0), p0],
            st,
            false,
        );
        // Large X in the rectangular body, rotated with the symbol.
        let xc = pos + Vec2::new(30.0, 20.0);
        ctx.line(xc + Vec2::new(-11.0, 6.0), xc + Vec2::new(11.0, -6.0), ctx.stroke(1.6));
        ctx.line(xc + Vec2::new(-11.0, -6.0), xc + Vec2::new(11.0, 6.0), ctx.stroke(1.6));
        rotated_text_screen(
            ctx,
            pos + Vec2::new(56.0, 28.0),
            "X",
            fs,
            ctx.ink,
            std::f32::consts::FRAC_PI_2,
        );
        rotated_text_screen(
            ctx,
            pos + Vec2::new(34.0, -7.0),
            "Y",
            fs,
            ctx.ink,
            std::f32::consts::FRAC_PI_2,
        );
    } else {
        let body = [
            pos + Vec2::new(-10.0, -20.0),
            pos + Vec2::new(-10.0, 20.0),
            pos + Vec2::new(30.0, 20.0),
            pos + Vec2::new(50.0, 0.0),
            pos + Vec2::new(30.0, -20.0),
        ];
        ctx.polygon(&body, Color32::WHITE, st);
        let p0 = get(0, Vec2::new(-20.0, 30.0));
        let p1 = get(1, Vec2::new(-20.0, 0.0));
        let p2 = get(2, Vec2::new(60.0, 0.0));
        ctx.polyline(
            &[p0, pos + Vec2::new(10.0, 30.0), pos + Vec2::new(10.0, 20.0)],
            st,
            false,
        );
        ctx.line(p1, pos + Vec2::new(-10.0, 0.0), st);
        ctx.line(pos + Vec2::new(50.0, 0.0), p2, st);
        let xc = pos + Vec2::new(10.0, 0.0);
        ctx.line(xc + Vec2::new(-6.0, -11.0), xc + Vec2::new(6.0, 11.0), ctx.stroke(1.6));
        ctx.line(xc + Vec2::new(-6.0, 11.0), xc + Vec2::new(6.0, -11.0), ctx.stroke(1.6));
        ctx.text(
            pos + Vec2::new(10.0, 31.0),
            Align2::CENTER_BOTTOM,
            "Y",
            fs,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(-17.0, 5.0),
            Align2::LEFT_BOTTOM,
            "X",
            fs,
            ctx.ink,
        );
    }
    if let Some(val) = comp.value_label() {
        ctx.text(
            pos + Vec2::new(20.0, 54.0),
            Align2::CENTER_CENTER,
            &val,
            fs_val,
            BLUE,
        );
    }
}

fn draw_beeper(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    ctx.rect(
        pos + Vec2::new(-20.0, -15.0),
        pos + Vec2::new(10.0, 15.0),
        Color32::WHITE,
        st,
    );
    let fs_sign = (9.5 * ctx.zoom).clamp(8.0, 18.0);
    ctx.text(
        pos + Vec2::new(-12.5, 10.0),
        Align2::CENTER_CENTER,
        "+",
        fs_sign,
        ctx.ink,
    );
    ctx.text(
        pos + Vec2::new(-12.5, -10.0),
        Align2::CENTER_CENTER,
        "-",
        fs_sign,
        ctx.ink,
    );
    ctx.line(pos + Vec2::new(10.0, 15.0), pos + Vec2::new(25.0, -15.0), st);
    if let Some(val) = comp.value_label() {
        let fs = (9.6 * ctx.zoom).clamp(8.5, 20.0);
        ctx.text(
            pos + Vec2::new(0.0, 32.0),
            Align2::CENTER_CENTER,
            &val,
            fs,
            BLUE,
        );
    }
}

fn draw_chip_74181(ctx: &PainterCtx, _sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let fine = ctx.stroke(1.0);
    let body_min = pos + Vec2::new(20.0, 22.0);
    let body_max = pos + Vec2::new(140.0, 278.0);
    ctx.rect(body_min, body_max, Color32::WHITE, st);
    let fs_pin = (9.5 * ctx.zoom).clamp(7.5, 40.0);
    let fs_name = (12.0 * ctx.zoom).clamp(8.0, 48.0);
    let fs_part = (14.0 * ctx.zoom).clamp(9.0, 52.0);
    let left_names = [
        "B0'", "A0'", "S3", "S2", "S1", "S0", "CN", "M", "F0'", "F1'", "F2'", "GND",
    ];
    let right_names = [
        "F3'", "A=B", "P'", "CN+4", "G'", "B3", "A3", "B2", "A2", "B1", "A1'", "VCC",
    ];
    let right_bubbles = [12u32, 14, 16, 17, 18, 19, 20, 21, 22];
    let left_bubbles = [0u32, 1, 8, 9, 10];
    for i in 0..12u32 {
        let y = 260.0 - i as f32 * 20.0;
        ctx.line(pos + Vec2::new(-20.0, y), pos + Vec2::new(20.0, y), fine);
        ctx.text(
            pos + Vec2::new(0.0, y + 5.5),
            Align2::CENTER_CENTER,
            &format!("{}", i + 1),
            fs_pin,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(28.0, y),
            Align2::LEFT_CENTER,
            left_names[i as usize],
            fs_name,
            ctx.ink,
        );
        let ri = 23 - i; // model index on right, top to bottom
        ctx.line(pos + Vec2::new(140.0, y), pos + Vec2::new(180.0, y), fine);
        ctx.text(
            pos + Vec2::new(160.0, y + 5.5),
            Align2::CENTER_CENTER,
            &format!("{}", ri + 1),
            fs_pin,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(132.0, y),
            Align2::RIGHT_CENTER,
            right_names[i as usize],
            fs_name,
            ctx.ink,
        );
    }
    for &i in &left_bubbles {
        let y = 260.0 - i as f32 * 20.0;
        ctx.circle(pos + Vec2::new(20.0, y), 2.5, Color32::WHITE, fine);
    }
    for &ri in &right_bubbles {
        let y = 260.0 - (23 - ri) as f32 * 20.0;
        ctx.circle(pos + Vec2::new(140.0, y), 2.5, Color32::WHITE, fine);
    }
    ctx.text(
        pos + Vec2::new(80.0, 5.0),
        Align2::CENTER_CENTER,
        "74181",
        fs_part,
        ctx.ink,
    );
}

fn draw_chip_count(ctx: &PainterCtx, _sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let fine = ctx.stroke(1.0);
    ctx.rect(
        pos + Vec2::new(20.0, 22.0),
        pos + Vec2::new(120.0, 118.0),
        Color32::WHITE,
        st,
    );
    let fs_pin = (9.5 * ctx.zoom).clamp(7.5, 40.0);
    let fs_name = (12.0 * ctx.zoom).clamp(8.0, 48.0);
    let fs_part = (14.0 * ctx.zoom).clamp(9.0, 52.0);
    let left_names = ["RO1", "RO2", "CLKA'", "CLKB'"];
    let right_names = ["A", "B", "C", "D"];
    let right_nums = [8u32, 7, 6, 5];
    for i in 0..4usize {
        let y = 100.0 - i as f32 * 20.0;
        ctx.line(pos + Vec2::new(-20.0, y), pos + Vec2::new(20.0, y), fine);
        ctx.text(
            pos + Vec2::new(0.0, y + 5.5),
            Align2::CENTER_CENTER,
            &format!("{}", i + 1),
            fs_pin,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(28.0, y),
            Align2::LEFT_CENTER,
            left_names[i],
            fs_name,
            ctx.ink,
        );
        ctx.line(pos + Vec2::new(120.0, y), pos + Vec2::new(160.0, y), fine);
        ctx.text(
            pos + Vec2::new(140.0, y + 5.5),
            Align2::CENTER_CENTER,
            &format!("{}", right_nums[i]),
            fs_pin,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(112.0, y),
            Align2::RIGHT_CENTER,
            right_names[i],
            fs_name,
            ctx.ink,
        );
    }
    for i in [2u32, 3] {
        let y = 100.0 - i as f32 * 20.0;
        ctx.circle(pos + Vec2::new(20.0, y), 2.5, Color32::WHITE, fine);
    }
    ctx.text(
        pos + Vec2::new(70.0, 5.0),
        Align2::CENTER_CENTER,
        "count",
        fs_part,
        ctx.ink,
    );
}

fn draw_ad_symbol(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let fine = ctx.stroke(1.0);
    ctx.rect(
        pos + Vec2::new(-10.0, -20.0),
        pos + Vec2::new(60.0, 100.0),
        Color32::WHITE,
        st,
    );
    ctx.line(pos + Vec2::new(40.0, -20.0), pos + Vec2::new(40.0, 100.0), fine);
    for y in [60.0_f32, 50.0, 40.0, 30.0, 20.0] {
        ctx.line(pos + Vec2::new(-20.0, y), pos + Vec2::new(-10.0, y), fine);
    }
    for i in 0..9 {
        let y = 80.0 - i as f32 * 10.0;
        ctx.line(pos + Vec2::new(60.0, y), pos + Vec2::new(70.0, y), fine);
    }
    let fs_title = (11.5 * ctx.zoom).clamp(8.0, 48.0);
    let fs_left = (9.3 * ctx.zoom).clamp(7.5, 40.0);
    let fs_right = (8.0 * ctx.zoom).clamp(7.0, 36.0);
    ctx.text(
        pos + Vec2::new(23.0, 88.0),
        Align2::CENTER_CENTER,
        "ADC",
        fs_title,
        ctx.ink,
    );
    let left = ["VIN", "VREF+", "VREF-", "SOC", "OE"];
    for (i, txt) in left.iter().enumerate() {
        let y = 60.0 - i as f32 * 10.0;
        ctx.text(
            pos + Vec2::new(-1.0, y),
            Align2::LEFT_CENTER,
            txt,
            fs_left,
            ctx.ink,
        );
    }
    let right = ["00", "01", "02", "03", "04", "05", "06", "07", "EOC"];
    for (i, txt) in right.iter().enumerate() {
        let y = 80.0 - i as f32 * 10.0;
        ctx.text(
            pos + Vec2::new(58.0, y),
            Align2::RIGHT_CENTER,
            txt,
            fs_right,
            ctx.ink,
        );
    }
}

fn draw_da_symbol(ctx: &PainterCtx, comp: &Component, vda: bool) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let fine = ctx.stroke(1.0);
    let body = [
        pos + Vec2::new(-10.0, -15.0),
        pos + Vec2::new(-10.0, 35.0),
        pos + Vec2::new(75.0, 35.0),
        pos + Vec2::new(100.0, 10.0),
        pos + Vec2::new(75.0, -15.0),
    ];
    ctx.polygon(&body, Color32::WHITE, st);
    // Top data leads: pins x=0..70 at y=+40 down to body top y=35.
    for i in 0..8 {
        let x = i as f32 * 10.0;
        ctx.line(pos + Vec2::new(x, 40.0), pos + Vec2::new(x, 35.0), fine);
    }
    // Left control pins.
    ctx.line(pos + Vec2::new(-20.0, 20.0), pos + Vec2::new(-10.0, 20.0), fine);
    ctx.line(pos + Vec2::new(-20.0, 0.0), pos + Vec2::new(-10.0, 0.0), fine);
    if !vda {
        // DA analog outputs at y=+20 and y=0 from slanted boundary x=90 to pin x=100.
        ctx.line(pos + Vec2::new(90.0, 20.0), pos + Vec2::new(100.0, 20.0), fine);
        ctx.line(pos + Vec2::new(90.0, 0.0), pos + Vec2::new(100.0, 0.0), fine);
    }
    let fs_num = (8.5 * ctx.zoom).clamp(7.0, 36.0);
    for i in 0..8 {
        let x = i as f32 * 10.0;
        ctx.text(
            pos + Vec2::new(x, if vda { 27.5 } else { 28.0 }),
            Align2::CENTER_CENTER,
            &format!("{i}"),
            fs_num,
            ctx.ink,
        );
    }
    let fs_sign = (9.0 * ctx.zoom).clamp(7.5, 38.0);
    ctx.text(
        pos + Vec2::new(-6.0, 20.0),
        Align2::CENTER_CENTER,
        "+",
        fs_sign,
        ctx.ink,
    );
    ctx.text(
        pos + Vec2::new(-6.0, 0.0),
        Align2::CENTER_CENTER,
        "-",
        fs_sign,
        ctx.ink,
    );
    let fs_dac = (14.0 * ctx.zoom).clamp(9.0, 56.0);
    ctx.text(
        pos + Vec2::new(40.5, 9.5),
        Align2::CENTER_CENTER,
        "DAC",
        fs_dac,
        ctx.ink,
    );
    let mark = ctx.stroke(1.4);
    if vda {
        // Downward arrow glyph under DAC.
        ctx.line(pos + Vec2::new(36.2, 1.0), pos + Vec2::new(40.5, -5.0), mark);
        ctx.line(pos + Vec2::new(44.9, 1.0), pos + Vec2::new(40.5, -5.0), mark);
        ctx.line(pos + Vec2::new(40.5, -5.0), pos + Vec2::new(40.5, -10.0), mark);
    } else {
        ctx.line(pos + Vec2::new(40.0, 1.0), pos + Vec2::new(40.0, -9.0), mark);
    }
}

fn draw_seg7d_symbol(ctx: &PainterCtx, sch: &Schematic, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    ctx.rect(
        pos + Vec2::new(-10.0, -15.0),
        pos + Vec2::new(30.0, 45.0),
        Color32::WHITE,
        st,
    );
    // Thick base bar. Adjacent displays 50 units apart clip the facing side so
    // their bars leave a 10-unit gap like EWB.
    let mut bar_x0 = -20.0_f32;
    let mut bar_x1 = 40.0_f32;
    for other in &sch.components {
        if other.id == comp.id {
            continue;
        }
        if let ElementKind::External { library, name } = &other.kind {
            if library.eq_ignore_ascii_case("DIGITAL") && name.eq_ignore_ascii_case("SEG7D") {
                let dx = other.position.x - comp.position.x;
                let dy = other.position.y - comp.position.y;
                if dy.abs() <= 10 {
                    if dx == 50 {
                        bar_x1 = 30.0;
                    } else if dx == -50 {
                        bar_x0 = -10.0;
                    }
                }
            }
        }
    }
    ctx.rect(
        pos + Vec2::new(bar_x0, -20.0),
        pos + Vec2::new(bar_x1, -15.0),
        ctx.ink,
        Stroke::NONE,
    );
}

fn draw_mono_symbol(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let fine = ctx.stroke(1.0);
    ctx.rect(
        pos + Vec2::new(-20.0, -20.0),
        pos + Vec2::new(50.0, 60.0),
        Color32::WHITE,
        st,
    );
    let fs_title = (10.0 * ctx.zoom).clamp(8.0, 44.0);
    let fs_label = (8.8 * ctx.zoom).clamp(7.5, 38.0);
    ctx.text(
        pos + Vec2::new(17.5, 53.0),
        Align2::CENTER_CENTER,
        "MONOSTABLE",
        fs_title,
        ctx.ink,
    );
    for (y, txt) in [
        (40.0_f32, "VCC"),
        (30.0, "RT/CT"),
        (20.0, "CT"),
        (10.0, "A1"),
        (0.0, "A2"),
    ] {
        ctx.text(
            pos + Vec2::new(-12.0, y),
            Align2::LEFT_CENTER,
            txt,
            fs_label,
            ctx.ink,
        );
    }
    ctx.text(
        pos + Vec2::new(39.0, 30.0),
        Align2::LEFT_CENTER,
        "Q",
        fs_label,
        ctx.ink,
    );
    ctx.text(
        pos + Vec2::new(39.0, 10.0),
        Align2::LEFT_CENTER,
        "W",
        fs_label,
        ctx.ink,
    );
    // Right upper output Q: pin 2 at (+70,+30).
    ctx.line(pos + Vec2::new(50.0, 30.0), pos + Vec2::new(70.0, 30.0), st);
    // Right lower output W: inversion bubble tangent to edge + stub to pin 3 (+60,+10).
    ctx.circle(pos + Vec2::new(52.5, 10.0), 2.5, Color32::WHITE, fine);
    ctx.line(pos + Vec2::new(55.0, 10.0), pos + Vec2::new(60.0, 10.0), st);
    // Edge trigger wedges on A1/A2 rows.
    for y in [10.0_f32, 0.0] {
        ctx.polyline(
            &[
                pos + Vec2::new(-20.0, y + 2.5),
                pos + Vec2::new(-14.0, y),
                pos + Vec2::new(-20.0, y - 2.5),
            ],
            fine,
            false,
        );
    }
}

fn draw_chip_74151(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let fine = ctx.stroke(1.0);
    ctx.rect(
        pos + Vec2::new(20.0, 22.5),
        pos + Vec2::new(120.0, 197.5),
        Color32::WHITE,
        st,
    );
    let fs_pin = (9.5 * ctx.zoom).clamp(7.5, 42.0);
    let fs_name = (12.5 * ctx.zoom).clamp(8.0, 50.0);
    let fs_part = (15.0 * ctx.zoom).clamp(9.0, 58.0);
    let left_names = ["D3", "D2", "D1", "D0", "Y", "W", "G'", "GND"];
    let right_names = ["VCC", "D4", "D5", "D6", "D7", "A", "B", "C"];
    for i in 0..8usize {
        let y = 180.0 - i as f32 * 20.0;
        if i == 6 {
            // Active-low G' on pin 7: lead stops at bubble left edge, bubble tangent to body.
            ctx.line(pos + Vec2::new(-20.0, y), pos + Vec2::new(16.0, y), fine);
        } else {
            ctx.line(pos + Vec2::new(-20.0, y), pos + Vec2::new(20.0, y), fine);
        }
        ctx.text(
            pos + Vec2::new(0.0, y + 3.5),
            Align2::CENTER_BOTTOM,
            &format!("{}", i + 1),
            fs_pin,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(32.5, y),
            Align2::LEFT_CENTER,
            left_names[i],
            fs_name,
            ctx.ink,
        );
        ctx.line(pos + Vec2::new(120.0, y), pos + Vec2::new(160.0, y), fine);
        ctx.text(
            pos + Vec2::new(140.0, y + 3.5),
            Align2::CENTER_BOTTOM,
            &format!("{}", 16 - i),
            fs_pin,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(108.5, y),
            Align2::RIGHT_CENTER,
            right_names[i],
            fs_name,
            ctx.ink,
        );
    }
    ctx.circle(pos + Vec2::new(18.0, 60.0), 2.0, Color32::WHITE, fine);
    ctx.text(
        pos + Vec2::new(20.0, 3.0),
        Align2::LEFT_CENTER,
        "74151",
        fs_part,
        ctx.ink,
    );
}

fn draw_chip_7493(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let st = ctx.stroke(1.2);
    let fine = ctx.stroke(1.0);
    ctx.rect(
        pos + Vec2::new(20.0, 22.5),
        pos + Vec2::new(120.0, 177.5),
        Color32::WHITE,
        st,
    );
    let fs_pin = (9.5 * ctx.zoom).clamp(7.5, 42.0);
    let fs_name = (12.5 * ctx.zoom).clamp(8.0, 50.0);
    let fs_part = (15.0 * ctx.zoom).clamp(9.0, 58.0);
    let left_names = ["CKB", "RO1", "RO2", "NC", "VCC", "NC", "NC"];
    let right_names = ["CKA", "NC", "QA", "QD", "GND", "QB", "QC"];
    for i in 0..7usize {
        let y = 160.0 - i as f32 * 20.0;
        let lx = if i == 4 { -30.0 } else { -20.0 };
        ctx.line(pos + Vec2::new(lx, y), pos + Vec2::new(20.0, y), fine);
        ctx.text(
            pos + Vec2::new(0.0, y + 3.5),
            Align2::CENTER_BOTTOM,
            &format!("{}", i + 1),
            fs_pin,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(32.5, y),
            Align2::LEFT_CENTER,
            left_names[i],
            fs_name,
            ctx.ink,
        );
        ctx.line(pos + Vec2::new(120.0, y), pos + Vec2::new(160.0, y), fine);
        ctx.text(
            pos + Vec2::new(140.0, y + 3.5),
            Align2::CENTER_BOTTOM,
            &format!("{}", 14 - i),
            fs_pin,
            ctx.ink,
        );
        ctx.text(
            pos + Vec2::new(108.5, y),
            Align2::RIGHT_CENTER,
            right_names[i],
            fs_name,
            ctx.ink,
        );
    }
    ctx.text(
        pos + Vec2::new(20.0, 3.0),
        Align2::LEFT_CENTER,
        "7493",
        fs_part,
        ctx.ink,
    );
}

/// EWB library-cell rotation matrix (codes 2 and 6 differ from built-in parts).
fn ewb_rot_vec(rot: u8, v: Vec2) -> Vec2 {
    match rot & 7 {
        0 => v,
        1 => Vec2::new(-v.y, v.x),
        2 => Vec2::new(-v.x, v.y),
        3 => Vec2::new(v.y, v.x),
        4 => Vec2::new(v.x, -v.y),
        5 => Vec2::new(-v.y, -v.x),
        6 => Vec2::new(-v.x, -v.y),
        _ => Vec2::new(v.y, -v.x),
    }
}

fn analog_blue_label_lines(
    ctx: &PainterCtx,
    comp: &Component,
    value_world: Vec2,
    value_align: Align2,
    label_world: Vec2,
    label_align: Align2,
) {
    let fs = 13.0_f32;
    if let Some(val) = comp.value_label() {
        let at = ctx.xf.w(value_world);
        ctx.p
            .text(at, value_align, &val, FontId::proportional(fs), BLUE);
    }
    if let Some(lbl) = comp.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let at = ctx.xf.w(label_world);
        ctx.p
            .text(at, label_align, lbl, FontId::proportional(fs), BLUE);
    }
}

fn draw_polcap(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let shift = if rot & 1 == 1 {
        Vec2::new(-2.0, 1.0)
    } else {
        Vec2::ZERO
    };
    let tr = |x: f32, y: f32| pos + ewb_rot_vec(rot, Vec2::new(x, y)) + shift;
    let st = ctx.stroke(1.15);
    // Leads and straight positive plate at x=-3.
    ctx.line(tr(-20.0, 0.0), tr(-3.0, 0.0), st);
    ctx.line(tr(-3.0, -15.0), tr(-3.0, 15.0), st);
    // Curved negative plate: arc of circle centre (+29,0), radius 25.
    let mut arc = Vec::new();
    let start = std::f32::consts::PI - 0.643_501_1_f32;
    let end = std::f32::consts::PI + 0.643_501_1_f32;
    for i in 0..=18 {
        let t = start + (end - start) * (i as f32 / 18.0);
        arc.push(tr(29.0 + 25.0 * t.cos(), 25.0 * t.sin()));
    }
    ctx.polyline(&arc, st, false);
    ctx.line(tr(4.0, 0.0), tr(20.0, 0.0), st);
    // Plus sign near positive plate.
    ctx.line(tr(-15.0, 11.0), tr(-7.0, 11.0), st);
    ctx.line(tr(-11.0, 7.0), tr(-11.0, 15.0), st);
    if rot & 1 == 1 {
        analog_blue_label_lines(
            ctx,
            comp,
            pos + Vec2::new(22.0, 0.0),
            Align2::LEFT_CENTER,
            pos + Vec2::new(22.0, 11.0),
            Align2::LEFT_CENTER,
        );
    } else {
        analog_blue_label_lines(
            ctx,
            comp,
            pos + Vec2::new(0.0, 31.0),
            Align2::CENTER_CENTER,
            pos + Vec2::new(0.0, 42.0),
            Align2::CENTER_CENTER,
        );
    }
}

fn draw_diac_or_triac(ctx: &PainterCtx, comp: &Component, triac: bool) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let shift = if triac {
        Vec2::new(-2.0, 0.0)
    } else if rot == 0 {
        Vec2::ZERO
    } else if rot & 1 == 1 {
        Vec2::new(-2.0, 0.0)
    } else {
        Vec2::ZERO
    };
    let tr = |x: f32, y: f32| pos + ewb_rot_vec(rot, Vec2::new(x, y)) + shift;
    let st = ctx.stroke(1.15);
    // Main lead through the body (logical y=+10 in rot0).
    ctx.line(tr(-20.0, 10.0), tr(20.0, 10.0), st);
    // Two rails and the two opposing triangles.
    ctx.line(tr(-5.0, -11.0), tr(-5.0, 31.0), st);
    ctx.line(tr(5.0, -11.0), tr(5.0, 31.0), st);
    ctx.polygon(
        &[tr(-5.0, -8.0), tr(-5.0, 10.0), tr(5.0, 1.0)],
        ctx.ink,
        Stroke::NONE,
    );
    ctx.polygon(
        &[tr(5.0, 10.0), tr(5.0, 28.0), tr(-5.0, 19.0)],
        ctx.ink,
        Stroke::NONE,
    );
    if triac {
        ctx.line(tr(6.0, 4.0), tr(20.0, -10.0), st);
    }
}

fn draw_scr(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let shift = Vec2::new(-2.0, -5.0);
    let tr = |x: f32, y: f32| pos + ewb_rot_vec(rot, Vec2::new(x, y)) + shift;
    let st = ctx.stroke(1.15);
    let thick = ctx.stroke(1.5);
    ctx.line(tr(-20.0, 0.0), tr(-2.0, 0.0), st);
    ctx.line(tr(10.0, 0.0), tr(20.0, 0.0), st);
    ctx.line(tr(10.0, -13.0), tr(10.0, 12.0), thick);
    ctx.polygon(
        &[tr(-2.0, 12.0), tr(-2.0, -13.0), tr(10.0, 0.0)],
        ctx.ink,
        Stroke::NONE,
    );
    // Gate lead.
    ctx.line(tr(12.0, -2.0), tr(20.0, -10.0), st);
}

fn draw_am_source(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let shift = Vec2::new(-2.0, -4.0);
    let tr = |x: f32, y: f32| pos + ewb_rot_vec(rot, Vec2::new(x, y)) + shift;
    let st = ctx.stroke(1.15);
    ctx.circle(tr(0.0, 10.0), 20.0, Color32::WHITE, st);
    ctx.line(tr(0.0, 30.0), tr(0.0, 40.0), st);
    ctx.line(tr(0.0, -10.0), tr(0.0, -20.0), st);
    // Plus sign in upper half.
    ctx.line(tr(-4.0, 19.0), tr(4.0, 19.0), st);
    ctx.line(tr(0.0, 15.0), tr(0.0, 23.0), st);
    // AM lettering in the lower half.
    let fs = (11.0 * ctx.zoom).clamp(8.0, 40.0);
    ctx.text(
        tr(0.0, 2.0),
        Align2::CENTER_CENTER,
        "AM",
        fs,
        ctx.ink,
    );
    if rot & 1 == 0 {
        analog_blue_label_lines(
            ctx,
            comp,
            pos + Vec2::new(22.0, 5.0),
            Align2::LEFT_CENTER,
            pos + Vec2::new(22.0, 16.0),
            Align2::LEFT_CENTER,
        );
    } else {
        analog_blue_label_lines(
            ctx,
            comp,
            pos + Vec2::new(9.0, 26.0),
            Align2::CENTER_CENTER,
            pos + Vec2::new(9.0, 37.0),
            Align2::CENTER_CENTER,
        );
    }
}

fn draw_bar_display(ctx: &PainterCtx, comp: &Component, dbar: bool) {
    let pos = pos_of(comp);
    let frame_min = pos + Vec2::new(-9.0, -20.0);
    let frame_max = pos + Vec2::new(31.0, 90.0);
    let st = ctx.stroke(1.15);
    let thick = ctx.stroke(2.4);
    let fine = ctx.stroke(1.0);
    ctx.rect(frame_min, frame_max, Color32::WHITE, thick);
    for k in 0..10 {
        let cy = 80.0 - k as f32 * 10.0;
        ctx.rect(
            pos + Vec2::new(-1.0, cy - 2.5),
            pos + Vec2::new(23.0, cy + 2.5),
            Color32::WHITE,
            fine,
        );
        let draw_row = !dbar || k == 9;
        if draw_row {
            ctx.line(pos + Vec2::new(-20.0, cy), pos + Vec2::new(-9.0, cy), st);
            ctx.line(pos + Vec2::new(31.0, cy), pos + Vec2::new(40.0, cy), st);
        }
    }
    let fs = 13.0_f32;
    if let Some(val) = comp.value_label() {
        let at = ctx.xf.w(pos + Vec2::new(11.0, 101.0));
        ctx.p
            .text(at, Align2::CENTER_CENTER, &val, FontId::proportional(fs), BLUE);
    }
    if let Some(lbl) = comp.label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let at = ctx.xf.w(pos + Vec2::new(11.0, 112.0));
        ctx.p
            .text(at, Align2::CENTER_CENTER, lbl, FontId::proportional(fs), BLUE);
    }
}

fn analog_lib_t(rot: u8, base: Vec2, trans: [Vec2; 8]) -> Vec2 {
    ewb_rot_vec(rot & 7, base) + trans[(rot & 7) as usize]
}

fn draw_varl(ctx: &PainterCtx, comp: &Component) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let trans = [
        Vec2::new(0.0, 0.0),
        Vec2::new(-12.0, 0.0),
        Vec2::new(20.0, 0.0),
        Vec2::new(-2.0, 0.0),
        Vec2::new(0.0, -10.0),
        Vec2::new(-12.0, 20.0),
        Vec2::new(20.0, -10.0),
        Vec2::new(-2.0, 20.0),
    ];
    let tr = |x: f32, y: f32| pos + analog_lib_t(rot, Vec2::new(x, y), trans);
    let st = ctx.stroke(1.15);
    ctx.line(tr(-20.0, -10.0), tr(-10.0, -10.0), st);
    let mut pts = Vec::new();
    for k in 0..4 {
        let cx = -5.0 + 10.0 * k as f32;
        for i in 0..=8 {
            let a = std::f32::consts::PI - std::f32::consts::PI * (i as f32 / 8.0);
            pts.push(tr(cx + 5.0 * a.cos(), -10.0 + 5.0 * a.sin()));
        }
    }
    ctx.polyline(&pts, st, false);
    ctx.line(tr(30.0, -10.0), tr(40.0, -10.0), st);
    let tip = tr(25.0, 7.0);
    ctx.line(tr(0.0, -17.0), tip, st);
    arrow_head(ctx, tip, ewb_rot_vec(rot, Vec2::new(1.0, 1.0)), st);
    if let Some(val) = comp.value_label() {
        let fs = 13.0_f32;
        if rot & 1 == 0 {
            let at = ctx.xf.w(pos + Vec2::new(10.0, 20.0));
            ctx.p
                .text(at, Align2::CENTER_CENTER, &val, FontId::proportional(fs), BLUE);
        } else {
            let at = ctx.xf.w(pos + Vec2::new(15.0, 11.0));
            ctx.p
                .text(at, Align2::LEFT_CENTER, &val, FontId::proportional(fs), BLUE);
        }
    }
}

/// Stadium/capsule outline helper (rounded rectangle with radius = half height).
fn capsule_points(x0: f32, x1: f32, y0: f32, y1: f32, r: f32) -> Vec<Vec2> {
    let mut pts = Vec::new();
    let arc = |pts: &mut Vec<Vec2>, cx: f32, cy: f32, a0: f32, a1: f32| {
        for i in 0..=8 {
            let a = a0 + (a1 - a0) * (i as f32 / 8.0);
            pts.push(Vec2::new(cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    pts.push(Vec2::new(x0 + r, y1));
    pts.push(Vec2::new(x1 - r, y1));
    arc(&mut pts, x1 - r, y1 - r, std::f32::consts::FRAC_PI_2, 0.0);
    pts.push(Vec2::new(x1, y0 + r));
    arc(&mut pts, x1 - r, y0 + r, 0.0, -std::f32::consts::FRAC_PI_2);
    pts.push(Vec2::new(x0 + r, y0));
    arc(
        &mut pts,
        x0 + r,
        y0 + r,
        -std::f32::consts::FRAC_PI_2,
        -std::f32::consts::PI,
    );
    pts.push(Vec2::new(x0, y1 - r));
    arc(
        &mut pts,
        x0 + r,
        y1 - r,
        std::f32::consts::PI,
        std::f32::consts::FRAC_PI_2,
    );
    pts
}

fn draw_transmission_line(ctx: &PainterCtx, comp: &Component, lossy: bool) {
    let pos = pos_of(comp);
    let rot = comp.rotation & 7;
    let trans = [
        Vec2::new(0.0, 0.0),
        Vec2::new(28.0, 0.0),
        Vec2::new(80.0, 0.0),
        Vec2::new(-2.0, 0.0),
        Vec2::new(0.0, 30.0),
        Vec2::new(28.0, 80.0),
        Vec2::new(80.0, 30.0),
        Vec2::new(-2.0, 80.0),
    ];
    let tr = |x: f32, y: f32| pos + analog_lib_t(rot, Vec2::new(x, y), trans);
    let st = ctx.stroke(1.15);
    // Two interlocking rounded loops forming the EWB transmission line icon.
    for pts in [
        capsule_points(0.0, 90.0, 13.0, 43.0, 15.0),
        capsule_points(-10.0, 80.0, -13.0, 17.0, 15.0),
    ] {
        let world: Vec<Vec2> = pts
            .iter()
            .map(|p| tr(p.x, p.y))
            .collect();
        ctx.polyline(&world, st, true);
    }
    // Pin leads meet the loop ends.
    ctx.line(tr(-20.0, 30.0), tr(0.0, 30.0), st);
    ctx.line(tr(-20.0, 0.0), tr(-10.0, 0.0), st);
    ctx.line(tr(100.0, 30.0), tr(90.0, 30.0), st);
    ctx.line(tr(100.0, 0.0), tr(80.0, 0.0), st);
    if lossy {
        // Internal series resistance zigzag of the lossy line.
        let mut rz = vec![tr(10.0, 15.0)];
        for i in 0..8 {
            let x = 10.0 + (i as f32 + 0.5) * (60.0 / 8.0);
            let y = if i % 2 == 0 { 25.0 } else { 5.0 };
            rz.push(tr(x, y));
        }
        rz.push(tr(70.0, 15.0));
        ctx.polyline(&rz, st, false);
    }
    let label = model_tail_label(comp).or_else(|| {
        comp.label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    });
    if let Some(text) = label {
        let fs = 13.0_f32;
        if rot & 1 == 0 {
            let at = ctx.xf.w(pos + Vec2::new(40.0, 65.0));
            ctx.p
                .text(at, Align2::CENTER_CENTER, &text, FontId::proportional(fs), BLUE);
        } else {
            let at = ctx.xf.w(pos + Vec2::new(52.0, 41.0));
            ctx.p
                .text(at, Align2::LEFT_CENTER, &text, FontId::proportional(fs), BLUE);
        }
    }
}

fn draw_instrument(ctx: &PainterCtx, sch: &Schematic, comp: &Component, pn: u32) {
    let pos = pos_of(comp);
    let (min, max) = instrument_box(comp, pn);
    let st = ctx.stroke(1.15);
    let fine = ctx.stroke(1.0);
    let terminal = |p: Vec2| {
        ctx.circle(p, 2.3, Color32::WHITE, fine);
    };
    match pn {
        2 => {
            // Function Generator: silver body, three waveform panels, three bottom terminals.
            ctx.rect(min, max, EWB_SILVER, st);
            let panel_w = 15.0_f32;
            let panel_h = 10.0_f32;
            let panel_y = 1.0_f32;
            for (i, center_x) in [-10.0_f32, 10.0, 30.0].into_iter().enumerate() {
                let pmin = pos + Vec2::new(center_x - panel_w / 2.0, panel_y);
                let pmax = pos + Vec2::new(center_x + panel_w / 2.0, panel_y + panel_h);
                ctx.rect(pmin, pmax, Color32::WHITE, fine);
                let cy = panel_y + panel_h / 2.0;
                match i {
                    0 => {
                        let mut pts = Vec::new();
                        for k in 0..=10 {
                            let t = k as f32 / 10.0;
                            pts.push(pos + Vec2::new(center_x - 5.0 + t * 10.0, cy + (t * std::f32::consts::TAU).sin() * 2.4));
                        }
                        ctx.polyline(&pts, ctx.stroke(1.2), false);
                    }
                    1 => {
                        let pts = vec![
                            pos + Vec2::new(center_x - 5.0, cy - 2.4),
                            pos + Vec2::new(center_x, cy + 3.0),
                            pos + Vec2::new(center_x + 5.0, cy - 2.4),
                        ];
                        ctx.polyline(&pts, ctx.stroke(1.2), false);
                    }
                    _ => {
                        let pts = vec![
                            pos + Vec2::new(center_x - 5.0, cy - 2.2),
                            pos + Vec2::new(center_x - 5.0, cy + 2.2),
                            pos + Vec2::new(center_x + 2.5, cy + 2.2),
                            pos + Vec2::new(center_x + 2.5, cy - 2.2),
                            pos + Vec2::new(center_x + 5.0, cy - 2.2),
                        ];
                        ctx.polyline(&pts, ctx.stroke(1.2), false);
                    }
                }
            }
            let sign_fs = (8.0 * ctx.zoom).clamp(7.0, 13.0);
            ctx.text(pos + Vec2::new(-10.0, -4.0), Align2::CENTER_CENTER, "−", sign_fs, INK);
            ctx.text(pos + Vec2::new(30.0, -4.0), Align2::CENTER_CENTER, "+", sign_fs, INK);
            for (_, p) in wire_pin_points(sch, comp) {
                terminal(p);
            }
        }
        3 => {
            // MultiMeter: compact silver meter with blank display, -/+ signs and two terminals.
            ctx.rect(min, max, EWB_SILVER, st);
            let disp_min = pos + Vec2::new(-14.0, -1.0);
            let disp_max = pos + Vec2::new(13.0, 11.0);
            ctx.rect(disp_min, disp_max, Color32::WHITE, ctx.stroke(1.2));
            let sign_fs = (8.0 * ctx.zoom).clamp(7.0, 13.0);
            ctx.text(pos + Vec2::new(-10.0, -6.0), Align2::CENTER_CENTER, "−", sign_fs, INK);
            ctx.text(pos + Vec2::new(10.0, -6.0), Align2::CENTER_CENTER, "+", sign_fs, INK);
            for (_, p) in wire_pin_points(sch, comp) {
                terminal(p);
            }
        }
        4 => {
            // Oscilloscope: silver body, white screen with gray sine, 2 bottom + 2 right terminals.
            ctx.rect(min, max, EWB_SILVER, st);
            let s_min = pos + Vec2::new(-13.0, -14.0);
            let s_max = pos + Vec2::new(24.0, 7.0);
            ctx.rect(s_min, s_max, Color32::WHITE, ctx.stroke(1.2));
            let mut pts = Vec::new();
            for k in 0..=28 {
                let t = k as f32 / 28.0;
                let x = s_min.x + (s_max.x - s_min.x) * t;
                let cy = (s_min.y + s_max.y) / 2.0;
                let y = cy + (t * std::f32::consts::TAU * 1.5).sin() * 5.0;
                pts.push(Vec2::new(x, y));
            }
            ctx.polyline(&pts, ctx.stroke(2.0), false);
            for (_, p) in wire_pin_points(sch, comp) {
                terminal(p);
            }
        }
        5 => {
            // Bode Plotter: body + white response screen + IN/OUT labels + 4 terminals.
            ctx.rect(min, max, EWB_SILVER, st);
            let s_min = pos + Vec2::new(-14.0, -10.0);
            let s_max = pos + Vec2::new(30.0, 12.0);
            ctx.rect(s_min, s_max, Color32::WHITE, ctx.stroke(1.2));
            let curve = vec![
                pos + Vec2::new(-8.0, 6.0),
                pos + Vec2::new(6.0, 6.0),
                pos + Vec2::new(20.0, -5.0),
            ];
            ctx.polyline(&curve, ctx.stroke(1.4), false);
            let fs = (10.0 * ctx.zoom).clamp(7.5, 15.0);
            ctx.text(pos + Vec2::new(36.0, 4.0), Align2::CENTER_CENTER, "IN", fs, INK);
            ctx.text(pos + Vec2::new(67.0, 4.0), Align2::CENTER_CENTER, "OUT", fs, INK);
            for (_, p) in wire_pin_points(sch, comp) {
                terminal(p);
            }
        }
        6 => {
            // Word Generator: silver outer box, inset white display, terminal strip below.
            ctx.rect(min, max, EWB_SILVER, st);
            let screen_min = pos + Vec2::new(-2.0, -8.0);
            let screen_max = pos + Vec2::new(150.0, 7.0);
            ctx.rect(screen_min, screen_max, Color32::WHITE, ctx.stroke(1.1));
            let fs = (9.2 * ctx.zoom).clamp(8.0, 16.0);
            ctx.text(pos + Vec2::new(30.0, -0.5), Align2::CENTER_CENTER, "0000", fs, INK);
            ctx.text(pos + Vec2::new(112.0, -0.5), Align2::CENTER_CENTER, "XXXX", fs, INK);
            for pin_i in 0..16u32 {
                let p = pos + Vec2::new(150.0 - pin_i as f32 * 10.0, -15.0);
                terminal(p);
            }
            terminal(pos + Vec2::new(160.0, -5.0));
            terminal(pos + Vec2::new(160.0, 5.0));
        }
        7 => {
            // Logic Analyzer: tall silver box, 16 left terminals, inset white waveform panel.
            ctx.rect(min, max, EWB_SILVER, st);
            let panel_min = pos + Vec2::new(0.0, -14.0);
            let panel_max = pos + Vec2::new(42.0, 154.0);
            ctx.rect(panel_min, panel_max, Color32::WHITE, ctx.stroke(1.2));
            for pin_i in 0..16u32 {
                let y = 145.0 - pin_i as f32 * 10.0;
                terminal(pos + Vec2::new(-10.0, y));
                let x0 = 4.0;
                let amp = 3.0;
                let hi = if pin_i % 3 == 0 { 0.0 } else { 4.0 };
                let pts = vec![
                    pos + Vec2::new(x0, y - amp),
                    pos + Vec2::new(x0 + hi, y - amp),
                    pos + Vec2::new(x0 + hi, y + amp),
                    pos + Vec2::new(x0 + 12.0, y + amp),
                    pos + Vec2::new(x0 + 12.0, y - amp),
                    pos + Vec2::new(x0 + 20.0, y - amp),
                    pos + Vec2::new(x0 + 20.0, y + amp),
                    pos + Vec2::new(x0 + 28.0, y + amp),
                    pos + Vec2::new(x0 + 28.0, y - amp),
                    pos + Vec2::new(x0 + 36.0, y - amp),
                ];
                ctx.polyline(&pts, ctx.stroke(1.0), false);
            }
        }
        _ => {
            ctx.rect(min, max, Color32::WHITE, st);
            let name = catalog::instrument_name(pn);
            let fs = (8.0 * ctx.zoom).clamp(7.5, 14.0);
            ctx.text((min + max) / 2.0, Align2::CENTER_CENTER, name, fs, INK);
        }
    }
}
