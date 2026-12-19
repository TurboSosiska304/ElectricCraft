mod symbols;

use ec_core::{catalog, ElementKind, Schematic};
use ec_ewb::{import_file, ImportedEwb};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2,
    Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

use symbols::{PainterCtx, Xf};

// ───────────────────────────── theme ─────────────────────────────

const BG: Color32 = Color32::from_rgb(15, 18, 23);
const PANEL: Color32 = Color32::from_rgb(23, 27, 34);
const PANEL_HI: Color32 = Color32::from_rgb(30, 36, 45);
const PANEL_HOVER: Color32 = Color32::from_rgb(38, 46, 58);
const BORDER: Color32 = Color32::from_rgb(46, 56, 70);
const TEXT: Color32 = Color32::from_rgb(228, 233, 242);
const MUTED: Color32 = Color32::from_rgb(138, 150, 168);
const ACCENT: Color32 = Color32::from_rgb(56, 189, 248);
const ACCENT_DIM: Color32 = Color32::from_rgb(18, 56, 76);
const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
const PAPER: Color32 = Color32::from_rgb(244, 246, 249);
const GRID_MINOR: Color32 = Color32::from_rgb(232, 237, 243);
const GRID_MAJOR: Color32 = Color32::from_rgb(216, 224, 234);
const OK_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const ERR_RED: Color32 = Color32::from_rgb(248, 113, 113);

// ───────────────────────────── data ─────────────────────────────

struct LoadedDoc {
    path: PathBuf,
    schematic: Schematic,
    encryption_type: u8,
    description: String,
    raw_size: usize,
    doc_size: usize,
    doc_roundtrip: bool,
    checksum: Option<(u32, u32, bool)>,
    nets: Vec<ec_core::Net>,
    load_ms: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Selection {
    Component(usize),
    Wire(usize),
}

#[derive(Clone, Copy)]
struct ViewState {
    center: Vec2,
    zoom: f32,
    fit_pending: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            center: Vec2::ZERO,
            zoom: 1.4,
            fit_pending: true,
        }
    }
}

struct PickerEntry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
}

struct Picker {
    open: bool,
    cwd: PathBuf,
    entries: Vec<PickerEntry>,
    error: Option<String>,
    path_edit: String,
}

impl Picker {
    fn new() -> Self {
        let cwd = default_start_dir();
        let mut p = Self {
            open: false,
            path_edit: cwd.display().to_string(),
            cwd,
            entries: Vec::new(),
            error: None,
        };
        p.refresh();
        p
    }

    fn set_dir(&mut self, dir: PathBuf) {
        self.cwd = dir;
        self.path_edit = self.cwd.display().to_string();
        self.refresh();
    }

    fn refresh(&mut self) {
        self.entries.clear();
        self.error = None;
        let rd = match std::fs::read_dir(&self.cwd) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(format!("Cannot read directory: {e}"));
                return;
            }
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let meta = entry.metadata().ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            if is_dir {
                self.entries.push(PickerEntry {
                    name,
                    path,
                    is_dir: true,
                    size: 0,
                });
            } else if path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("ewb"))
                .unwrap_or(false)
            {
                self.entries.push(PickerEntry {
                    name,
                    path,
                    is_dir: false,
                    size: meta.map(|m| m.len()).unwrap_or(0),
                });
            }
        }
        self.entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }
}

struct App {
    doc: Option<LoadedDoc>,
    error: Option<String>,
    picker: Picker,
    view: ViewState,
    selection: Option<Selection>,
    palette_group: catalog::PartGroup,
    palette_hover: Option<String>,
    show_grid: bool,
    left_open: bool,
    cursor_world: Option<Vec2>,
    status: String,
    samples: Vec<(String, PathBuf)>,
    auto_fit: bool,
    last_canvas: Option<Vec2>,
}

fn default_start_dir() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut cur: Option<&Path> = Some(cwd.as_path());
    while let Some(d) = cur {
        for rel in ["EWB512/CIRCUITS", "../EWB512/CIRCUITS", "EWB512"] {
            let c = d.join(rel);
            if c.is_dir() {
                return c;
            }
        }
        cur = d.parent();
    }
    let labs = cwd.parent().map(|p| p.join("labs_for_tests"));
    if let Some(l) = labs {
        if l.is_dir() {
            return l;
        }
    }
    cwd
}

fn find_samples() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut roots: Vec<PathBuf> = vec![cwd.clone()];
    if let Some(p) = cwd.parent() {
        roots.push(p.to_path_buf());
    }
    for root in roots {
        let candidates = [
            ("555 astable", root.join("EWB512/CIRCUITS/555-1.ewb")),
            ("μA741 op-amp", root.join("EWB512/CIRCUITS/COMPLEX/ua741.ewb")),
            (
                "Laba: NE inverter",
                root.join("labs_for_tests/lr1/varik1_ne_inversiya.ewb"),
            ),
        ];
        for (label, path) in candidates {
            if path.is_file() && !out.iter().any(|(_, p)| p == &path) {
                out.push((label.to_string(), path));
            }
        }
    }
    out
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL_HI;
        visuals.faint_bg_color = PANEL_HI;
        visuals.extreme_bg_color = BG;
        visuals.widgets.noninteractive.bg_fill = PANEL;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        visuals.widgets.inactive.bg_fill = PANEL_HI;
        visuals.widgets.inactive.weak_bg_fill = PANEL_HI;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        visuals.widgets.hovered.bg_fill = PANEL_HOVER;
        visuals.widgets.hovered.weak_bg_fill = PANEL_HOVER;
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
        visuals.widgets.active.bg_fill = ACCENT_DIM;
        visuals.widgets.active.weak_bg_fill = ACCENT_DIM;
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
        visuals.selection.bg_fill = ACCENT_DIM;
        visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
        visuals.window_corner_radius = CornerRadius::same(10);
        cc.egui_ctx.set_visuals(visuals);

        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
        cc.egui_ctx.set_style(style);

        let mut app = Self {
            doc: None,
            error: None,
            picker: Picker::new(),
            view: ViewState::default(),
            selection: None,
            palette_group: catalog::PartGroup::Basic,
            palette_hover: None,
            show_grid: true,
            left_open: true,
            cursor_world: None,
            status: "Drop an .ewb file here or press Open".to_string(),
            samples: find_samples(),
            auto_fit: true,
            last_canvas: None,
        };
        if let Some(path) = initial {
            app.load_path(&path);
        }
        app
    }

    fn load_path(&mut self, path: &Path) {
        let t0 = Instant::now();
        match import_file(path) {
            Ok(imp) => {
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                let LoadedDoc {
                    path,
                    schematic,
                    encryption_type,
                    description,
                    raw_size,
                    doc_size,
                    doc_roundtrip,
                    checksum,
                    nets,
                    load_ms,
                } = build_doc(imp, path, ms);
                let msg = format!(
                    "Opened {} · {} components · {} wires · {} nets",
                    path.file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    schematic.components.len(),
                    schematic.wires.len(),
                    nets.len()
                );
                self.doc = Some(LoadedDoc {
                    path: path.to_path_buf(),
                    schematic,
                    encryption_type,
                    description,
                    raw_size,
                    doc_size,
                    doc_roundtrip,
                    checksum,
                    nets,
                    load_ms,
                });
                self.view.fit_pending = true;
                self.auto_fit = true;
                self.last_canvas = None;
                self.selection = None;
                self.error = None;
                self.status = msg;
            }
            Err(e) => {
                let msg = format!("Failed to open {}: {e}", path.display());
                self.error = Some(msg.clone());
                self.status = msg;
            }
        }
    }

    fn open_picker(&mut self) {
        let dir = self
            .doc
            .as_ref()
            .and_then(|d| d.path.parent().map(|p| p.to_path_buf()))
            .filter(|p| p.is_dir())
            .unwrap_or_else(default_start_dir);
        self.picker.set_dir(dir);
        self.picker.open = true;
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let mut open = false;
        let mut fit = false;
        let mut grid = false;
        let mut left = false;
        let mut clear_err = false;
        let mut esc = false;
        ctx.input(|i| {
            if i.key_pressed(egui::Key::O) && !i.modifiers.ctrl {
                open = true;
            }
            if i.key_pressed(egui::Key::F) {
                fit = true;
            }
            if i.key_pressed(egui::Key::G) {
                grid = true;
            }
            if i.key_pressed(egui::Key::B) {
                left = !left;
            }
            if i.key_pressed(egui::Key::Escape) {
                esc = true;
            }
            if i.key_pressed(egui::Key::Enter) && self.error.is_some() {
                clear_err = true;
            }
        });
        if open && !self.picker.open {
            self.open_picker();
        }
        if esc {
            if self.picker.open {
                self.picker.open = false;
            } else {
                self.error = None;
            }
        }
        if clear_err {
            self.error = None;
        }
        if fit {
            self.view.fit_pending = true;
            // Fit is applied in the canvas pass on the next frame.
            ctx.request_repaint();
        }
        if grid {
            self.show_grid = !self.show_grid;
        }
        if left {
            self.left_open = !self.left_open;
        }
    }

    fn handle_dropped(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(p) = dropped.into_iter().next() {
            self.load_path(&p);
        }
    }
}

fn build_doc(imp: ImportedEwb, path: &Path, load_ms: f64) -> LoadedDoc {
    let ImportedEwb {
        decoded,
        schematic,
        document_roundtrip_exact,
        ..
    } = imp;
    let nets = schematic.nets();
    let raw_size = std::fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);
    LoadedDoc {
        path: path.to_path_buf(),
        encryption_type: decoded.header.encryption_type,
        description: decoded.header.description.clone(),
        doc_size: decoded.document.len(),
        doc_roundtrip: document_roundtrip_exact,
        checksum: match (
            decoded.checksum,
            decoded.computed_checksum,
            decoded.checksum_valid,
        ) {
            (Some(a), Some(b), Some(ok)) => Some((a, b, ok)),
            _ => None,
        },
        nets,
        schematic,
        raw_size,
        load_ms,
    }
}

// ───────────────────────────── widgets ─────────────────────────────

fn tb_button(ui: &mut Ui, label: &str, active: bool, hint: &str) -> egui::Response {
    let fill = if active { ACCENT_DIM } else { PANEL_HI };
    let stroke = Stroke::new(1.0_f32, if active { ACCENT } else { BORDER });
    ui.add(
        egui::Button::new(RichText::new(label).color(TEXT).size(13.0))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(6),
    )
    .on_hover_text(hint)
}

fn group_color(g: catalog::PartGroup) -> Color32 {
    match g {
        catalog::PartGroup::Sources => Color32::from_rgb(248, 113, 113),
        catalog::PartGroup::Basic => Color32::from_rgb(56, 189, 248),
        catalog::PartGroup::Diodes => Color32::from_rgb(251, 191, 36),
        catalog::PartGroup::Transistors => Color32::from_rgb(52, 211, 153),
        catalog::PartGroup::Analog => Color32::from_rgb(251, 146, 60),
        catalog::PartGroup::Digital => Color32::from_rgb(45, 212, 191),
        catalog::PartGroup::Indicators => Color32::from_rgb(232, 121, 249),
        catalog::PartGroup::Controls => Color32::from_rgb(129, 140, 248),
        catalog::PartGroup::Instruments => Color32::from_rgb(96, 165, 250),
    }
}

fn short_part_label(pn: u32) -> &'static str {
    match pn {
        0 => "AC Voltage",
        1 => "Resistor",
        2 => "Battery",
        3 => "Capacitor",
        4 => "Diode",
        5 => "NPN",
        6 => "Inductor",
        7 => "AC Current",
        8 => "Ground",
        9 => "Connector",
        10 => "DC Current",
        11 => "PNP",
        12 => "Ammeter",
        13 => "Voltmeter",
        14 => "Transformer",
        15 => "Op-Amp",
        16 => "Zener",
        17 => "LED",
        18 => "Bulb",
        19 => "Fuse",
        20 => "Relay",
        21 => "Time Switch",
        22 => "N-JFET",
        23 => "P-JFET",
        24 => "N-MOS DEP",
        25 => "P-MOS DEP",
        26 => "N-MOS DEP 4",
        27 => "P-MOS DEP 4",
        28 => "N-MOS ENH",
        29 => "P-MOS ENH",
        30 => "N-MOS ENH 4",
        31 => "P-MOS ENH 4",
        32 => "VCVS",
        33 => "CCCS",
        34 => "VCCS",
        35 => "CCVS",
        36 => "V-Switch",
        37 => "I-Switch",
        38 => "Switch",
        39 => "Node",
        _ => "Part",
    }
}

fn fmt_bytes(n: usize) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

// ───────────────────────────── update ─────────────────────────────

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_shortcuts(ctx);
        self.handle_dropped(ctx);

        let mut do_open = false;
        let mut do_fit = false;
        let mut do_grid = false;
        let mut do_left = false;
        let mut do_center = false;
        let mut pending_open: Option<PathBuf> = None;

        // ── top toolbar ──
        egui::TopBottomPanel::top("topbar")
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(12, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // logo mark
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(26.0, 26.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(7), ACCENT_DIM);
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(7),
                        Stroke::new(1.2_f32, ACCENT),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "⚡",
                        FontId::proportional(15.0),
                        ACCENT,
                    );
                    ui.vertical(|ui| {
                        ui.add_space(0.0);
                        ui.label(RichText::new("ElectricCraft").size(16.5).strong().color(TEXT));
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("EWB 5.12 schematic studio")
                            .size(11.5)
                            .color(MUTED),
                    );
                    ui.add_space(10.0);
                    ui.separator();
                    if tb_button(ui, "Open", false, "Open an .ewb file (O)").clicked() {
                        do_open = true;
                    }
                    if tb_button(ui, "Fit", false, "Zoom to fit schematic (F)").clicked() {
                        do_fit = true;
                    }
                    if tb_button(ui, "Center", false, "Center view on schematic").clicked() {
                        do_center = true;
                    }
                    if tb_button(ui, "Grid", self.show_grid, "Toggle drafting grid (G)").clicked() {
                        do_grid = true;
                    }
                    if tb_button(ui, "Browser", self.left_open, "Toggle schematic browser (B)").clicked() {
                        do_left = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(doc) = &self.doc {
                            let name = doc
                                .path
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(name)
                                    .monospace()
                                    .size(12.5)
                                    .color(MUTED),
                            );
                        }
                    });
                });
            });

        // ── palette strip ──
        let mut palette_group = self.palette_group;
        egui::TopBottomPanel::top("palette")
            .frame(
                Frame::default()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("PALETTE").size(10.5).color(MUTED).strong());
                    ui.add_space(2.0);
                    for g in catalog::PartGroup::ALL {
                        let selected = g == palette_group;
                        let fill = if selected { PANEL_HOVER } else { PANEL };
                        let stroke = Stroke::new(1.0_f32, if selected { group_color(g) } else { BORDER });
                        let resp = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("    {}", g.title()))
                                        .size(12.5)
                                        .color(if selected { TEXT } else { MUTED }),
                                )
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(14),
                            )
                            .on_hover_text(group_hint(g));
                        // colored dot before the label
                        let r = resp.rect;
                        ui.painter().circle_filled(
                            Pos2::new(r.left() + 14.0, r.center().y),
                            3.0,
                            group_color(g),
                        );
                        if resp.clicked() {
                            palette_group = g;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if palette_group == catalog::PartGroup::Instruments {
                        for (pn, name) in [
                            (2u32, "Oscilloscope"),
                            (3, "Bode Plotter"),
                            (4, "MultiMeter"),
                            (5, "Function Gen"),
                            (6, "Word Generator"),
                            (7, "Logic Analyzer"),
                            (8, "Logic Converter"),
                        ] {
                            palette_chip(ui, &mut self.palette_hover, name, group_color(catalog::PartGroup::Instruments), &format!("Instrument · PartNum {pn}"));
                        }
                    } else {
                        let any = catalog::PARTS
                            .iter()
                            .filter(|p| p.group == palette_group)
                            .collect::<Vec<_>>();
                        if any.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Library blocks (ANALOG / DIGITAL / CHIP) are imported from ExtComp records and shown as colored blocks on the sheet.",
                                )
                                .size(12.0)
                                .color(MUTED),
                            );
                        }
                        for p in any {
                            palette_chip(
                                ui,
                                &mut self.palette_hover,
                                short_part_label(p.partnum),
                                group_color(p.group),
                                &format!("{} · PartNum {} — {}", p.description, p.partnum, p.name),
                            );
                        }
                    }
                });
            });
        self.palette_group = palette_group;

        // ── status bar ──
        let sel_info = self.selection_context();
        egui::TopBottomPanel::bottom("statusbar")
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(12, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.status).size(11.5).color(MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let zoom = self.view.zoom;
                        ui.label(
                            RichText::new(format!("{:.0}%", zoom * 100.0))
                                .monospace()
                                .size(11.5)
                                .color(MUTED),
                        );
                        if let Some(w) = self.cursor_world {
                            ui.label(
                                RichText::new(format!("x {:.0}  y {:.0}", w.x, w.y))
                                    .monospace()
                                    .size(11.5)
                                    .color(MUTED),
                            );
                        }
                        if let Some(txt) = sel_info {
                            ui.label(RichText::new(txt).size(11.5).color(ACCENT));
                        }
                    });
                });
            });

        // ── left browser panel ──
        if self.left_open {
            let mut left_selection = self.selection;
            let mut center_comp = false;
            egui::SidePanel::left("browser")
                .exact_width(282.0)
                .frame(
                    Frame::default()
                        .fill(PANEL)
                        .inner_margin(Margin::symmetric(10, 10)),
                )
                .show(ctx, |ui| {
                    if let Some(doc) = &self.doc {
                        ui.label(RichText::new("SCHEMATIC").size(10.5).color(MUTED).strong());
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(
                                doc.path
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_default(),
                            )
                            .size(15.0)
                            .strong()
                            .color(TEXT),
                        );
                        if !doc.description.is_empty() {
                            let first = doc.description.lines().next().unwrap_or("").trim();
                            if !first.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(first).size(11.5).color(MUTED),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&doc.description);
                            }
                        }
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            badge(ui, &format!("EWB enc {}", doc.encryption_type), MUTED);
                            if doc.doc_roundtrip {
                                badge(ui, "doc roundtrip exact", OK_GREEN);
                            } else {
                                badge(ui, "doc roundtrip DIFFERS", ERR_RED);
                            }
                            if let Some((_, _, ok)) = doc.checksum {
                                if ok {
                                    badge(ui, "CRC-32 OK", OK_GREEN);
                                } else {
                                    badge(ui, "CRC mismatch", ERR_RED);
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "{} components · {} wires · {} nets · {} (doc {}) · {:.1} ms",
                                doc.schematic.components.len(),
                                doc.schematic.wires.len(),
                                doc.nets.len(),
                                fmt_bytes(doc.raw_size),
                                fmt_bytes(doc.doc_size),
                                doc.load_ms
                            ))
                            .size(11.0)
                            .color(MUTED),
                        );
                        ui.add_space(8.0);
                        ui.separator();

                        // search box
                        ui.add_space(4.0);
                        ui.label(RichText::new("COMPONENTS").size(10.5).color(MUTED).strong());
                        ui.add_space(2.0);
                        ScrollArea::vertical()
                            .id_salt("components_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for c in &doc.schematic.components {
                                    if c.is_node_marker() {
                                        continue;
                                    }
                                    let selected = left_selection == Some(Selection::Component(c.id));
                                    let fill = if selected { ACCENT_DIM } else { Color32::TRANSPARENT };
                                    let resp = ui.add(
                                        egui::Button::new(
                                            RichText::new(format!(
                                                "{:<7} {}",
                                                if c.ref_id.is_empty() {
                                                    format!("#{}", c.id)
                                                } else {
                                                    c.ref_id.clone()
                                                },
                                                c.value_label()
                                                    .unwrap_or_else(|| short_type_name(c))
                                            ))
                                            .monospace()
                                            .size(12.0)
                                            .color(if selected { TEXT } else { MUTED }),
                                        )
                                        .fill(fill)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(4)
                                        .min_size(Vec2::new(ui.available_width(), 22.0)),
                                    );
                                    if resp.clicked() {
                                        left_selection = Some(Selection::Component(c.id));
                                        center_comp = true;
                                    }
                                }
                            });
                    } else {
                        ui.vertical_centered(|ui| {
                            ui.add_space(40.0);
                            ui.label(RichText::new("No schematic loaded").color(MUTED));
                            ui.add_space(8.0);
                            if ui.button("Open .ewb…").clicked() {
                                do_open = true;
                            }
                        });
                    }
                });
            self.selection = left_selection;
            if center_comp {
                do_center = true;
            }
        }

        // ── central canvas ──
        let mut view = self.view;
        let mut selection = self.selection;
        let mut cursor_world = self.cursor_world;
        let mut status_override: Option<String> = None;
        let mut open_request = false;
        let mut auto_fit = self.auto_fit;
        let mut last_canvas = self.last_canvas;

        egui::CentralPanel::default()
            .frame(Frame::default().fill(PAPER).inner_margin(Margin::same(0)))
            .show(ctx, |ui| {
                let (response, painter) =
                    ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
                let rect = response.rect;
                painter.rect_filled(rect, CornerRadius::ZERO, PAPER);

                let Some(doc) = &self.doc else {
                    if let Some(sample) = draw_empty_state(ui, &painter, rect, &self.samples, &mut open_request) {
                        pending_open = Some(sample);
                    }
                    return;
                };
                let sch = &doc.schematic;

                // Keep the schematic fitted while the window is being laid out
                // or resized, until the user interacts with the view.
                if auto_fit && last_canvas != Some(rect.size()) {
                    last_canvas = Some(rect.size());
                    view.fit_pending = true;
                }
                // Fit-to-view request.
                if view.fit_pending {
                    if let Some((min, max)) = sch.bounds() {
                        let bw = (max.x - min.x) as f32 + 160.0;
                        let bh = (max.y - min.y) as f32 + 160.0;
                        let z = (rect.width() / bw).min(rect.height() / bh);
                        view.zoom = z.clamp(0.32, 3.0);
                        view.center = Vec2::new(
                            (min.x + max.x) as f32 / 2.0,
                            (min.y + max.y) as f32 / 2.0,
                        );
                    }
                    view.fit_pending = false;
                }

                let mut xf = Xf {
                    origin: rect.center(),
                    center: view.center,
                    zoom: view.zoom,
                };

                // Pointer interaction (zoom at pointer, pan, hover, select).
                let pointer = response.hover_pos().or(response.interact_pointer_pos());
                if response.hovered() {
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    let zoom_delta = ui.input(|i| i.zoom_delta());
                    let factor = if zoom_delta != 1.0 {
                        zoom_delta
                    } else if scroll != 0.0 {
                        (scroll * 0.0016).exp()
                    } else {
                        1.0
                    };
                    if factor != 1.0 {
                        auto_fit = false;
                        let p = pointer.unwrap_or(rect.center());
                        let before = xf.world(p);
                        view.zoom = (view.zoom * factor).clamp(0.15, 10.0);
                        xf.zoom = view.zoom;
                        let after = xf.world(p);
                        view.center += before - after;
                        xf.center = view.center;
                    }
                }
                if response.dragged_by(egui::PointerButton::Primary)
                    || response.dragged_by(egui::PointerButton::Middle)
                {
                    auto_fit = false;
                    let d = response.drag_delta();
                    view.center -= d / view.zoom;
                    xf.center = view.center;
                }
                if let Some(p) = pointer {
                    cursor_world = Some(xf.world(p));
                } else {
                    cursor_world = None;
                }

                // Grid.
                if self.show_grid {
                    draw_grid(&painter, rect, &xf);
                }

                // Hit testing.
                let mut hovered_comp: Option<usize> = None;
                let mut hovered_wire: Option<usize> = None;
                if let Some(p) = pointer {
                    let w = xf.world(p);
                    let mut best_area = f32::MAX;
                    for c in &sch.components {
                        if symbols::hit_component(sch, c, w, 2.5) {
                            let (min, max) = symbols::component_bounds(sch, c);
                            let area = (max.x - min.x) * (max.y - min.y)
                                + if c.is_node_marker() || c.is_connector() { -5000.0 } else { 0.0 };
                            if area < best_area {
                                best_area = area;
                                hovered_comp = Some(c.id);
                            }
                        }
                    }
                    if hovered_comp.is_none() {
                        let tol = 6.0 / xf.zoom;
                        for (i, wire) in sch.wires.iter().enumerate() {
                            let pts = sch.wire_points(wire);
                            if polyline_hit(&pts, w, tol) {
                                hovered_wire = Some(i);
                                break;
                            }
                        }
                    }
                }

                if response.clicked() {
                    if let Some(p) = response.interact_pointer_pos() {
                        let _ = p;
                        if let Some(id) = hovered_comp {
                            selection = Some(Selection::Component(id));
                        } else if let Some(i) = hovered_wire {
                            selection = Some(Selection::Wire(i));
                        } else {
                            selection = None;
                        }
                    }
                }

                // Culling helper in screen space.
                let clip = rect.expand(80.0);
                let pctx = PainterCtx {
                    p: &painter,
                    xf,
                    zoom: xf.zoom,
                };

                // Wires.
                for (i, wire) in sch.wires.iter().enumerate() {
                    let pts = sch.wire_points_with(wire, |el, pin| {
                        // builtin pins plus derived pins
                        sch.pin_position(el, pin)
                    });
                    if pts.len() < 2 {
                        continue;
                    }
                    let screen: Vec<Pos2> = pts.iter().map(|p| xf.p(*p)).collect();
                    if !screen_bbox_hits(&screen, clip) {
                        continue;
                    }
                    let selected = selection == Some(Selection::Wire(i));
                    let hovered = hovered_wire == Some(i);
                    let base = symbols::wire_color(wire.color);
                    let w_base = (xf.zoom * 1.45).clamp(1.4, 3.4);
                    if selected || hovered {
                        let glow = if selected { symbols::SELECT } else { symbols::HOVER };
                        painter.add(Shape::line(
                            screen.clone(),
                            Stroke::new(w_base + 4.0, Color32::from_rgba_unmultiplied(glow.r(), glow.g(), glow.b(), 70)),
                        ));
                    }
                    painter.add(Shape::line(
                        screen.clone(),
                        Stroke::new(
                            w_base,
                            if selected { symbols::SELECT } else { base },
                        ),
                    ));
                    // junction dot if two wire ends meet mid-way? (handled by NODE markers)
                }

                // Components (normal pass).
                for c in &sch.components {
                    if c.is_node_marker() {
                        continue;
                    }
                    let (min, max) = symbols::component_bounds(sch, c);
                    let r = Rect::from_min_max(xf.w(min - Vec2::splat(30.0)), xf.w(max + Vec2::splat(30.0)));
                    if !clip.intersects(r) {
                        continue;
                    }
                    let selected = selection == Some(Selection::Component(c.id));
                    let hovered = hovered_comp == Some(c.id);
                    symbols::draw_component(&pctx, sch, c, selected, hovered);
                }
                // Node markers on top.
                for c in &sch.components {
                    if !c.is_node_marker() {
                        continue;
                    }
                    let selected = selection == Some(Selection::Component(c.id));
                    let hovered = hovered_comp == Some(c.id);
                    symbols::draw_component(&pctx, sch, c, selected, hovered);
                }

                // Hover / selection details card overlay.
                if let Some(id) = selection_component(selection) {
                    if let Some(c) = sch.element(id) {
                        let (min, max) = symbols::component_bounds(sch, c);
                        let _ = (min, max);
                    }
                }
                if let Some(id) = hovered_comp {
                    if let Some(c) = sch.element(id) {
                        status_override = Some(format!(
                            "{} · {} · {}",
                            if c.ref_id.is_empty() { format!("#{}", c.id) } else { c.ref_id.clone() },
                            c.type_name(),
                            c.value_label().unwrap_or_default()
                        ));
                    }
                }
            });

        self.view = view;
        self.selection = selection;
        self.cursor_world = cursor_world;
        self.auto_fit = auto_fit;
        self.last_canvas = last_canvas;
        if let Some(s) = status_override {
            self.status = s;
        } else if self.error.is_none() {
            if let Some(doc) = &self.doc {
                self.status = format!(
                    "{} · {} components · {} wires · {} nets — scroll to zoom, drag to pan, click to select",
                    doc.path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    doc.schematic.components.len(),
                    doc.schematic.wires.len(),
                    doc.nets.len()
                );
            }
        }

        if do_open || open_request {
            self.open_picker();
        }
        if do_fit {
            self.view.fit_pending = true;
        }
        if do_center {
            if let Some(doc) = &self.doc {
                if let Some((min, max)) = doc.schematic.bounds() {
                    self.view.center = Vec2::new(
                        (min.x + max.x) as f32 / 2.0,
                        (min.y + max.y) as f32 / 2.0,
                    );
                }
            }
        }
        if do_grid {
            self.show_grid = !self.show_grid;
        }
        if do_left {
            self.left_open = !self.left_open;
        }

        // ── file picker window ──
        if self.picker.open {
            if let Some(p) = self.show_picker(ctx) {
                pending_open = Some(p);
            }
        }

        // ── error window ──
        if let Some(err) = self.error.clone() {
            egui::Window::new("Could not open file")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_TOP, [0.0, 84.0])
                .show(ctx, |ui| {
                    ui.label(RichText::new(err).color(ERR_RED));
                    ui.add_space(4.0);
                    if ui.button("Dismiss").clicked() {
                        self.error = None;
                    }
                });
        }

        if let Some(p) = pending_open {
            self.picker.open = false;
            self.load_path(&p);
        }
    }
}

impl App {
    fn selection_context(&self) -> Option<String> {
        let doc = self.doc.as_ref()?;
        match self.selection? {
            Selection::Component(id) => {
                let c = doc.schematic.element(id)?;
                Some(format!(
                    "Selected: {} ({})",
                    if c.ref_id.is_empty() {
                        format!("#{}", c.id)
                    } else {
                        c.ref_id.clone()
                    },
                    c.type_name()
                ))
            }
            Selection::Wire(i) => {
                let w = doc.schematic.wires.get(i)?;
                let names: Vec<String> = [w.from, w.to]
                    .iter()
                    .map(|ep| {
                        let r = doc
                            .schematic
                            .element(ep.element)
                            .map(|c| c.ref_id.clone())
                            .unwrap_or_default();
                        format!("{r}[{}].{}", ep.element, ep.pin)
                    })
                    .collect();
                Some(format!("Selected wire: {} → {}", names[0], names[1]))
            }
        }
    }

    fn show_picker(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        let mut chosen: Option<PathBuf> = None;
        let mut close = false;
        egui::Window::new("Open Electronics Workbench circuit")
            .collapsible(false)
            .resizable(true)
            .default_size([680.0, 480.0])
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Up").clicked() {
                        if let Some(parent) = self.picker.cwd.parent() {
                            let p = parent.to_path_buf();
                            self.picker.set_dir(p);
                        }
                    }
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.picker.path_edit)
                            .desired_width(470.0)
                            .font(TextStyle::Monospace),
                    );
                    let go = ui.button("Go").clicked()
                        || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if go {
                        let p = PathBuf::from(self.picker.path_edit.trim());
                        if p.is_dir() {
                            self.picker.set_dir(p);
                        } else if p.is_file() {
                            chosen = Some(p);
                        } else {
                            self.picker.error = Some(format!("No such path: {}", p.display()));
                        }
                    }
                });
                ui.add_space(4.0);
                if let Some(err) = &self.picker.error {
                    ui.label(RichText::new(err).color(ERR_RED).size(12.0));
                }
                let cwd_label = self.picker.cwd.display().to_string();
                ui.label(RichText::new(cwd_label).monospace().size(11.5).color(MUTED));
                ui.separator();
                let mut nav: Option<PathBuf> = None;
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(340.0)
                    .show(ui, |ui| {
                        if self.picker.entries.is_empty() {
                            ui.label(RichText::new("No folders or .ewb files here").color(MUTED));
                        }
                        for (i, e) in self.picker.entries.iter().enumerate() {
                            let (tag, color) = if e.is_dir {
                                ("DIR", AMBER)
                            } else {
                                ("EWB", ACCENT)
                            };
                            let label = if e.is_dir {
                                e.name.clone()
                            } else {
                                format!("{}   ({} )", e.name, fmt_bytes(e.size as usize))
                            };
                            let resp = ui
                                .push_id(i, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(tag)
                                                .monospace()
                                                .size(10.5)
                                                .color(color)
                                                .strong(),
                                        );
                                        ui.add(
                                            egui::Button::new(
                                                RichText::new(label).size(13.0).color(TEXT),
                                            )
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE)
                                            .corner_radius(4),
                                        )
                                    })
                                    .inner
                                })
                                .inner;
                            if resp.clicked() {
                                if e.is_dir {
                                    nav = Some(e.path.clone());
                                } else {
                                    chosen = Some(e.path.clone());
                                }
                            }
                        }
                    });
                if let Some(dir) = nav {
                    self.picker.set_dir(dir);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    ui.label(
                        RichText::new("Tip: you can also drag & drop an .ewb file onto the window.")
                            .size(11.5)
                            .color(MUTED),
                    );
                });
            });
        if close {
            self.picker.open = false;
        }
        chosen
    }
}

// ───────────────────────────── helpers ─────────────────────────────

fn draw_empty_state(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    samples: &[(String, PathBuf)],
    open_request: &mut bool,
) -> Option<PathBuf> {
    let mut chosen: Option<PathBuf> = None;
    let center = rect.center();
    let card_w = 520.0f32.min(rect.width() - 40.0);
    let card_h = if samples.is_empty() { 250.0 } else { 350.0 };
    let card = Rect::from_center_size(center, Vec2::new(card_w, card_h));
    painter.rect_filled(card, CornerRadius::same(16), Color32::WHITE);
    painter.rect_stroke(
        card,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, Color32::from_rgb(219, 226, 236)),
        StrokeKind::Inside,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(card.shrink(26.0))
            .layout(Layout::top_down(Align::Center)),
    );
    child.add_space(8.0);
    child.label(
        RichText::new("ElectricCraft")
            .size(28.0)
            .strong()
            .color(Color32::from_rgb(15, 42, 74)),
    );
    child.label(
        RichText::new("Open an Electronics Workbench 5.x schematic")
            .size(14.5)
            .color(Color32::from_rgb(80, 96, 118)),
    );
    child.add_space(6.0);
    child.label(
        RichText::new("Drop an .ewb file here, click Open, or press O")
            .size(12.5)
            .color(Color32::from_rgb(120, 134, 154)),
    );
    child.add_space(12.0);
    let btn = child.add(
        egui::Button::new(RichText::new("  Open .ewb file…  ").size(15.0).color(Color32::from_rgb(8, 22, 36)))
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(8),
    );
    if btn.clicked() {
        *open_request = true;
    }
    if !samples.is_empty() {
        child.add_space(16.0);
        child.label(
            RichText::new("or try a bundled sample")
                .size(12.0)
                .color(Color32::from_rgb(120, 134, 154)),
        );
        child.add_space(2.0);
        for (label, path) in samples {
            let resp = child.add(
                egui::Button::new(
                    RichText::new(format!("{label}   ·   {}", path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()))
                        .size(12.5)
                        .color(Color32::from_rgb(24, 64, 110)),
                )
                .fill(Color32::from_rgb(238, 245, 253))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(206, 224, 244)))
                .corner_radius(6),
            );
            if resp.clicked() {
                chosen = Some(path.clone());
            }
        }
    }
    chosen
}

fn draw_grid(painter: &egui::Painter, rect: Rect, xf: &Xf) {
    let tl = xf.world(rect.left_top());
    let br = xf.world(rect.right_bottom());
    let (x0, x1) = (tl.x.min(br.x), tl.x.max(br.x));
    let (y0, y1) = (tl.y.min(br.y), tl.y.max(br.y));
    let minor = 10.0f32;
    let major = 50.0f32;
    if minor * xf.zoom >= 6.5 {
        draw_grid_lines(painter, rect, xf, x0, x1, y0, y1, minor, GRID_MINOR, 1.0, false);
    }
    if major * xf.zoom >= 6.0 {
        draw_grid_lines(painter, rect, xf, x0, x1, y0, y1, major, GRID_MAJOR, 1.0, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_grid_lines(
    painter: &egui::Painter,
    rect: Rect,
    xf: &Xf,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    step: f32,
    color: Color32,
    width: f32,
    vertical_only_major: bool,
) {
    let _ = vertical_only_major;
    let stroke = Stroke::new(width, color);
    let start_x = (x0 / step).floor() * step;
    let mut x = start_x;
    let mut guard = 0;
    while x <= x1 && guard < 2000 {
        let sx = xf.w(Vec2::new(x, 0.0)).x;
        painter.line_segment(
            [Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())],
            stroke,
        );
        x += step;
        guard += 1;
    }
    let start_y = (y0 / step).floor() * step;
    let mut y = start_y;
    guard = 0;
    while y <= y1 && guard < 2000 {
        let sy = xf.w(Vec2::new(0.0, y)).y;
        painter.line_segment(
            [Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)],
            stroke,
        );
        y += step;
        guard += 1;
    }
}

fn polyline_hit(pts: &[ec_core::Point], w: Vec2, tol: f32) -> bool {
    if pts.len() < 2 {
        return false;
    }
    for seg in pts.windows(2) {
        let a = Vec2::new(seg[0].x as f32, seg[0].y as f32);
        let b = Vec2::new(seg[1].x as f32, seg[1].y as f32);
        if dist_point_segment(w, a, b) <= tol {
            return true;
        }
    }
    false
}

fn dist_point_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 <= f32::EPSILON {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

fn screen_bbox_hits(pts: &[Pos2], clip: Rect) -> bool {
    let mut min = Pos2::new(f32::MAX, f32::MAX);
    let mut max = Pos2::new(f32::MIN, f32::MIN);
    for p in pts {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    clip.intersects(Rect::from_min_max(min, max))
}

fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26);
    Frame::default()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110)))
        .inner_margin(Margin::symmetric(6, 2))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(color).strong());
        });
}

fn palette_chip(
    ui: &mut Ui,
    hover: &mut Option<String>,
    label: &str,
    color: Color32,
    hint: &str,
) {
    let resp = ui
        .add(
            egui::Button::new(RichText::new(label).size(12.0).color(TEXT))
                .fill(PANEL)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(6),
        )
        .on_hover_text(hint);
    // colored marker at the left edge of the chip
    let r = resp.rect;
    ui.painter().circle_filled(Pos2::new(r.left() + 8.0, r.center().y), 2.6, color);
    if resp.hovered() {
        *hover = Some(label.to_string());
    }
}

fn group_hint(g: catalog::PartGroup) -> &'static str {
    match g {
        catalog::PartGroup::Sources => "Power and signal sources",
        catalog::PartGroup::Basic => "Passive components and wiring primitives",
        catalog::PartGroup::Diodes => "Diodes, LEDs and Zener diodes",
        catalog::PartGroup::Transistors => "BJTs, JFETs and MOSFETs",
        catalog::PartGroup::Analog => "Analog integrated circuits",
        catalog::PartGroup::Digital => "Digital library blocks (DIGITAL:*)",
        catalog::PartGroup::Indicators => "Meters, lamps and probes",
        catalog::PartGroup::Controls => "Switches, relays and controlled switches",
        catalog::PartGroup::Instruments => "Virtual test instruments",
    }
}

fn short_type_name(c: &ec_core::Component) -> String {
    match &c.kind {
        ElementKind::Builtin(pn) => short_part_label(*pn).to_string(),
        ElementKind::Instrument(n) => catalog::instrument_name(*n).to_string(),
        ElementKind::External { name, .. } => name.clone(),
    }
}

fn selection_component(s: Option<Selection>) -> Option<usize> {
    match s {
        Some(Selection::Component(id)) => Some(id),
        _ => None,
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let initial = args
        .iter()
        .skip(1)
        .find(|a| !a.starts_with('-'))
        .map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([980.0, 620.0])
            .with_title("ElectricCraft — EWB schematic studio"),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "ElectricCraft",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, initial)))),
    )
}
