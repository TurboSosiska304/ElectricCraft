mod symbols;

use ec_core::edit::{snap_delta, snap_point, GRID};
use ec_core::{catalog, project, ElementKind, Endpoint, Point, Schematic};
use ec_ewb::{export_schematic_ewb, import_file, Header, ImportedEwb};
use ec_sim::{
    build_circuit, digital_input_pins, simulate_digital, solve_dc, solve_transient, DcResult,
    DigitalInputPin, DigitalResult, SimOptions, SwitchInfo, TranResult,
};
use std::collections::{HashMap, HashSet};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2,
    Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

use symbols::{PainterCtx, Xf, EWB_DARK, EWB_GRAY, EWB_SILVER};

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
const PAPER: Color32 = Color32::from_rgb(255, 255, 255);
const GRID_MINOR: Color32 = Color32::from_rgb(244, 244, 244);
const GRID_MAJOR: Color32 = Color32::from_rgb(229, 229, 229);
const OK_GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const ERR_RED: Color32 = Color32::from_rgb(248, 113, 113);

// ───────────────────────────── data ─────────────────────────────

struct LoadedDoc {
    path: PathBuf,
    schematic: Schematic,
    /// `Some(n)` for files imported from `.ewb`, `None` for `.ecsch`.
    encryption_type: Option<u8>,
    header: Header,
    description: String,
    raw_size: usize,
    doc_size: usize,
    doc_roundtrip: bool,
    checksum: Option<(u32, u32, bool)>,
    nets: Vec<ec_core::Net>,
    load_ms: f64,
    modified: bool,
    is_new: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Selection {
    Component(usize),
    Wire(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PaletteItem {
    Builtin(u32),
    Instrument(u32),
    Library(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Select,
    Place(PaletteItem),
    Wire,
}

struct DragState {
    id: usize,
    start_cursor: Vec2,
    applied: Point,
    pushed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveFormat {
    Ecsch,
    Ewb,
}

struct WireColorPopup {
    wire: usize,
    screen_pos: Pos2,
    custom_open: bool,
    custom_rgb: [u8; 3],
}

struct SaveDialog {
    dir: PathBuf,
    entries: Vec<PickerEntry>,
    path_edit: String,
    filename: String,
    format: SaveFormat,
    error: Option<String>,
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

fn list_entries(dir: &Path) -> (Vec<PickerEntry>, Option<String>) {
    let mut entries = Vec::new();
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => return (entries, Some(format!("Cannot read directory: {e}"))),
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        if is_dir {
            entries.push(PickerEntry {
                name,
                path,
                is_dir: true,
                size: 0,
            });
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ewb") || e.eq_ignore_ascii_case("ecsch"))
            .unwrap_or(false)
        {
            entries.push(PickerEntry {
                name,
                path,
                is_dir: false,
                size: meta.map(|m| m.len()).unwrap_or(0),
            });
        }
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    (entries, None)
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
        let (entries, error) = list_entries(&self.cwd);
        self.entries = entries;
        self.error = error;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SimMode {
    Dc,
    Tran,
    Digital,
}

enum SimOutput {
    Dc(DcResult),
    Tran(TranResult),
    Digital(DigitalResult),
    Error(String),
}

struct SimPanel {
    open: bool,
    mode: SimMode,
    dt: f64,
    tstop: f64,
    uic: bool,
    closed_switches: HashSet<usize>,
    digital_inputs: HashMap<(usize, u32), bool>,
    switches: Vec<SwitchInfo>,
    input_pins: Vec<DigitalInputPin>,
    node_names: Vec<String>,
    result: Option<SimOutput>,
    show_traces: Vec<bool>,
}

impl Default for SimPanel {
    fn default() -> Self {
        Self {
            open: false,
            mode: SimMode::Dc,
            dt: 1e-4,
            tstop: 0.01,
            uic: false,
            closed_switches: HashSet::new(),
            digital_inputs: HashMap::new(),
            switches: Vec::new(),
            input_pins: Vec::new(),
            node_names: Vec::new(),
            result: None,
            show_traces: Vec::new(),
        }
    }
}

impl SimPanel {
    fn options(&self) -> SimOptions {
        SimOptions {
            dt: self.dt,
            tstop: self.tstop,
            uic: self.uic,
            closed_switches: self.closed_switches.clone(),
            digital_inputs: self.digital_inputs.clone(),
            ..SimOptions::default()
        }
    }
}

struct ComponentProps {
    comp_id: usize,
    ref_id: String,
    label: String,
    model_name: String,
    values: Vec<f64>,
    model_units: Vec<i64>,
}

impl ComponentProps {
    fn from_component(c: &ec_core::Component) -> Self {
        Self {
            comp_id: c.id,
            ref_id: c.ref_id.clone(),
            label: c.label.clone().unwrap_or_default(),
            model_name: c.model_name.clone(),
            values: c.values.clone(),
            model_units: c.model_units.clone(),
        }
    }
}

#[derive(Clone)]
struct WordGenUi {
    open: bool,
    element: Option<usize>,
    pos: Pos2,
    address_edit: u16,
    current_addr: u16,
    initial: u16,
    final_word: u16,
    edit_text: String,
    initial_text: String,
    final_text: String,
    /// Custom pattern data by address; by default word at address `a` is `a`.
    data: HashMap<u16, u16>,
    freq: String,
    cycle: bool,
    burst: bool,
    external_trigger: bool,
    cycle_last: f64,
    auto_pos: bool,
}

impl Default for WordGenUi {
    fn default() -> Self {
        Self {
            open: false,
            element: None,
            pos: Pos2::new(-1.0, -1.0),
            address_edit: 0,
            current_addr: 0,
            initial: 0,
            final_word: 3,
            edit_text: "0000".into(),
            initial_text: "0000".into(),
            final_text: "0003".into(),
            data: HashMap::new(),
            freq: "1".into(),
            cycle: false,
            burst: false,
            external_trigger: false,
            cycle_last: 0.0,
            auto_pos: true,
        }
    }
}

impl WordGenUi {
    fn word_at(&self, addr: u16) -> u16 {
        self.data.get(&addr).copied().unwrap_or(addr)
    }
}

#[derive(Clone)]
struct LogicAnalyzerUi {
    open: bool,
    element: Option<usize>,
    pos: Pos2,
    history: Vec<[Option<bool>; 16]>,
    auto_pos: bool,
}

impl Default for LogicAnalyzerUi {
    fn default() -> Self {
        Self {
            open: false,
            element: None,
            pos: Pos2::new(-1.0, -1.0),
            history: Vec::new(),
            auto_pos: true,
        }
    }
}

struct App {
    doc: Option<LoadedDoc>,
    error: Option<String>,
    picker: Picker,
    view: ViewState,
    selection: Option<Selection>,
    palette_group: catalog::PartGroup,
    show_grid: bool,
    left_open: bool,
    cursor_world: Option<Vec2>,
    status: String,
    samples: Vec<(String, PathBuf)>,
    auto_fit: bool,
    last_canvas: Option<Vec2>,
    canvas_rect: Option<Rect>,
    // editing
    tool: Tool,
    place_rotation: u32,
    wire_start: Option<Endpoint>,
    undo_stack: Vec<Schematic>,
    redo_stack: Vec<Schematic>,
    drag: Option<DragState>,
    save_dialog: Option<SaveDialog>,
    wire_color_popup: Option<WireColorPopup>,
    component_props: Option<ComponentProps>,
    help_open: bool,
    sim: SimPanel,
    wordgen: WordGenUi,
    logic_analyzer: LogicAnalyzerUi,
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
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut cur: Option<&Path> = Some(cwd.as_path());
    while let Some(d) = cur {
        roots.push(d.to_path_buf());
        cur = d.parent();
    }
    if let Some(p) = cwd.parent() {
        roots.push(p.to_path_buf());
    }
    let candidates: [(&str, &str); 5] = [
        ("Voltage divider (sample)", "samples/divider.ecsch"),
        ("RC low-pass (sample)", "samples/rc_lowpass.ecsch"),
        ("555 astable", "EWB512/CIRCUITS/555-1.ewb"),
        ("μA741 op-amp", "EWB512/CIRCUITS/COMPLEX/ua741.ewb"),
        (
            "Laba: NE inverter",
            "labs_for_tests/lr1/varik1_ne_inversiya.ewb",
        ),
    ];
    for root in roots {
        for (label, rel) in candidates {
            let path = root.join(rel);
            if path.is_file() && !out.iter().any(|(_, p)| p == &path) {
                out.push((label.to_string(), path));
            }
        }
    }
    out.truncate(5);
    out
}

fn install_style(ctx: &egui::Context) {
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
        ctx.set_visuals(visuals);

        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
        ctx.set_style(style);

}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        install_style(&cc.egui_ctx);
        Self::fresh(initial)
    }

    fn fresh(initial: Option<PathBuf>) -> Self {
        let mut app = Self {
            doc: None,
            error: None,
            picker: Picker::new(),
            view: ViewState::default(),
            selection: None,
            palette_group: catalog::PartGroup::Basic,
            show_grid: false,
            left_open: true,
            cursor_world: None,
            status: "Drop an .ewb / .ecsch file here or press Open".to_string(),
            samples: find_samples(),
            auto_fit: true,
            last_canvas: None,
            canvas_rect: None,
            tool: Tool::Select,
            place_rotation: 0,
            wire_start: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            drag: None,
            save_dialog: None,
            wire_color_popup: None,
            component_props: None,
            help_open: false,
            sim: SimPanel::default(),
            wordgen: WordGenUi::default(),
            logic_analyzer: LogicAnalyzerUi::default(),
        };
        if let Some(path) = initial {
            app.load_path(&path);
        }
        app
    }

    fn load_path(&mut self, path: &Path) {
        let t0 = Instant::now();
        let is_ecsch = path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ecsch"))
            .unwrap_or(false);
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let result: Result<LoadedDoc, String> = if is_ecsch {
            let raw_size = std::fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);
            match project::load_project(path) {
                Ok((mut sch, description)) => {
                    sch.name = name;
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    Ok(LoadedDoc {
                        path: path.to_path_buf(),
                        nets: sch.nets(),
                        header: Header::canonical(&description, 2),
                        schematic: sch,
                        encryption_type: None,
                        description,
                        raw_size,
                        doc_size: 0,
                        doc_roundtrip: true,
                        checksum: None,
                        load_ms: ms,
                        modified: false,
                        is_new: false,
                    })
                }
                Err(e) => Err(e),
            }
        } else {
            match import_file(path) {
                Ok(imp) => {
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    Ok(build_doc(imp, path, ms))
                }
                Err(e) => Err(e.to_string()),
            }
        };
        match result {
            Ok(doc) => {
                self.status = format!(
                    "Opened {} · {} components · {} wires · {} nets",
                    doc.path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    doc.schematic.components.len(),
                    doc.schematic.wires.len(),
                    doc.nets.len()
                );
                self.doc = Some(doc);
                self.view.fit_pending = true;
                self.auto_fit = true;
                self.last_canvas = None;
                self.selection = None;
                self.tool = Tool::Select;
                self.wire_start = None;
                self.drag = None;
                self.wire_color_popup = None;
                self.component_props = None;
                self.undo_stack.clear();
                self.redo_stack.clear();
                self.sim.open = false;
                self.sim.result = None;
                self.sim.show_traces.clear();
                self.sim.node_names.clear();
                self.refresh_sim_targets();
                self.wordgen = WordGenUi::default();
                self.logic_analyzer = LogicAnalyzerUi::default();
                let wg = self.doc.as_ref().and_then(|d| {
                    d.schematic
                        .components
                        .iter()
                        .find(|c| matches!(c.kind, ElementKind::Instrument(6)))
                        .map(|c| c.id)
                });
                let la = self.doc.as_ref().and_then(|d| {
                    d.schematic
                        .components
                        .iter()
                        .find(|c| matches!(c.kind, ElementKind::Instrument(7)))
                        .map(|c| c.id)
                });
                if let Some(id) = la {
                    self.logic_analyzer.open = true;
                    self.logic_analyzer.element = Some(id);
                }
                if let Some(id) = wg {
                    self.open_wordgen(id);
                }
                self.error = None;
            }
            Err(e) => {
                let msg = format!("Failed to open {}: {e}", path.display());
                self.error = Some(msg.clone());
                self.status = msg;
            }
        }
    }

    fn open_wordgen(&mut self, id: usize) {
        if self.wordgen.element != Some(id) {
            let pos = if self.wordgen.pos.x > 0.0 {
                self.wordgen.pos
            } else {
                Pos2::new(300.0, 600.0)
            };
            self.wordgen = WordGenUi::default();
            self.wordgen.pos = pos;
        }
        self.wordgen.open = true;
        self.wordgen.element = Some(id);
        // Keep existing pattern if the same instrument was opened before.
        self.wordgen.current_addr = self.wordgen.initial;
        self.wordgen.edit_text = format!("{:04X}", self.wordgen.address_edit);
        self.wordgen.initial_text = format!("{:04X}", self.wordgen.initial);
        self.wordgen.final_text = format!("{:04X}", self.wordgen.final_word);
        self.sync_wordgen_inputs();
        self.run_digital_silent();
    }

    fn sync_wordgen_inputs(&mut self) {
        if let Some(id) = self.wordgen.element {
            let word = self.wordgen.word_at(self.wordgen.current_addr);
            for pin in 0..16u32 {
                self.sim
                    .digital_inputs
                    .insert((id, pin), (word >> pin) & 1 == 1);
            }
        }
    }

    fn run_digital_silent(&mut self) {
        self.sync_wordgen_inputs();
        if let Some(sch) = self.doc.as_ref().map(|d| d.schematic.clone()) {
            self.sim.mode = SimMode::Digital;
            run_simulation(&mut self.sim, Some(&sch));
        }
    }

    fn capture_la_snapshot(&mut self) {
        let Some(id) = self.logic_analyzer.element else {
            return;
        };
        if let Some(SimOutput::Digital(d)) = &self.sim.result {
            let mut snap: [Option<bool>; 16] = [None; 16];
            for k in 0..16u32 {
                if let Some(p) = d.probes.iter().find(|p| p.element == id && p.pin == k) {
                    snap[k as usize] = Some(p.value);
                }
            }
            self.logic_analyzer.history.push(snap);
            if self.logic_analyzer.history.len() > 256 {
                self.logic_analyzer.history.remove(0);
            }
        }
    }

    fn run_digital_step(&mut self) {
        self.sync_wordgen_inputs();
        if let Some(sch) = self.doc.as_ref().map(|d| d.schematic.clone()) {
            self.sim.mode = SimMode::Digital;
            run_simulation(&mut self.sim, Some(&sch));
            self.capture_la_snapshot();
        }
    }

    fn wordgen_step(&mut self) {
        let next = if self.wordgen.current_addr < self.wordgen.initial
            || self.wordgen.current_addr >= self.wordgen.final_word
        {
            self.wordgen.initial
        } else {
            self.wordgen.current_addr + 1
        };
        self.wordgen.current_addr = next;
        self.run_digital_step();
    }

    fn wordgen_burst(&mut self) {
        let initial = self.wordgen.initial;
        let final_word = self.wordgen.final_word.max(initial);
        self.wordgen.burst = false;
        let mut a = initial;
        loop {
            self.wordgen.current_addr = a;
            self.run_digital_step();
            if a >= final_word || a == u16::MAX {
                break;
            }
            a += 1;
        }
    }

    fn wordgen_pattern_reset(&mut self) {
        self.wordgen.data.clear();
        self.wordgen.address_edit = self.wordgen.initial;
        self.wordgen.edit_text = format!("{:04X}", self.wordgen.address_edit);
    }

    fn refresh_sim_targets(&mut self) {
        let opts = self.sim.options();
        let Some(doc) = &self.doc else {
            self.sim.switches.clear();
            self.sim.input_pins.clear();
            return;
        };
        let circuit = build_circuit(&doc.schematic, &opts);
        self.sim.switches = circuit.switches;
        self.sim.input_pins = digital_input_pins(&doc.schematic);
        let valid: HashSet<usize> = self.sim.switches.iter().map(|s| s.comp_id).collect();
        self.sim.closed_switches.retain(|id| valid.contains(id));
        for pin in &self.sim.input_pins {
            self.sim
                .digital_inputs
                .entry((pin.element, pin.pin))
                .or_insert(false);
        }
    }

    fn new_blank(&mut self) {
        let doc = LoadedDoc {
            path: PathBuf::new(),
            schematic: Schematic::default(),
            encryption_type: None,
            header: Header::canonical("", 2),
            description: String::new(),
            raw_size: 0,
            doc_size: 0,
            doc_roundtrip: true,
            checksum: None,
            nets: Vec::new(),
            load_ms: 0.0,
            modified: true,
            is_new: true,
        };
        self.doc = Some(doc);
        self.view = ViewState::default();
        self.view.fit_pending = true;
        self.auto_fit = true;
        self.last_canvas = None;
        self.selection = None;
        self.tool = Tool::Select;
        self.wire_start = None;
        self.drag = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.sim.open = false;
        self.sim.result = None;
        self.sim.show_traces.clear();
        self.sim.node_names.clear();
        self.sim.switches.clear();
        self.sim.input_pins.clear();
        self.wordgen = WordGenUi::default();
        self.logic_analyzer = LogicAnalyzerUi::default();
        self.error = None;
        self.status =
            "New schematic — pick a component in the palette and click the sheet to place it"
                .to_string();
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

    // ───────────── editing commands ─────────────

    fn push_undo(&mut self) {
        if let Some(doc) = &mut self.doc {
            self.undo_stack.push(doc.schematic.clone());
            self.redo_stack.clear();
            doc.modified = true;
        }
    }

    fn mark_changed(&mut self) {
        if let Some(doc) = &mut self.doc {
            doc.modified = true;
            doc.nets = doc.schematic.nets();
        }
    }

    fn edit_undo(&mut self) {
        let Some(prev) = self.undo_stack.pop() else { return };
        if let Some(doc) = &mut self.doc {
            let cur = std::mem::replace(&mut doc.schematic, prev);
            self.redo_stack.push(cur);
            doc.nets = doc.schematic.nets();
            doc.modified = true;
        }
        self.selection = None;
        self.drag = None;
        self.wire_start = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.status = "Undo".to_string();
    }

    fn edit_redo(&mut self) {
        let Some(next) = self.redo_stack.pop() else { return };
        if let Some(doc) = &mut self.doc {
            let cur = std::mem::replace(&mut doc.schematic, next);
            self.undo_stack.push(cur);
            doc.nets = doc.schematic.nets();
            doc.modified = true;
        }
        self.selection = None;
        self.drag = None;
        self.wire_start = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.status = "Redo".to_string();
    }

    fn edit_delete(&mut self) {
        let Some(sel) = self.selection else { return };
        if self.doc.is_none() {
            return;
        }
        self.push_undo();
        let msg;
        if let Some(doc) = &mut self.doc {
            match sel {
                Selection::Component(id) => {
                    let name = doc
                        .schematic
                        .element(id)
                        .map(|c| {
                            if c.ref_id.is_empty() {
                                format!("#{id}")
                            } else {
                                c.ref_id.clone()
                            }
                        })
                        .unwrap_or_default();
                    doc.schematic.remove_component(id);
                    msg = format!("Deleted {name}");
                }
                Selection::Wire(i) => {
                    doc.schematic.remove_wire(i);
                    msg = "Deleted wire".to_string();
                }
            }
        } else {
            return;
        }
        self.selection = None;
        self.wire_start = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.mark_changed();
        self.status = msg;
    }

    fn edit_rotate(&mut self, id: usize) {
        let can = self
            .doc
            .as_ref()
            .and_then(|d| d.schematic.element(id))
            .map(|c| matches!(c.kind, ElementKind::Builtin(pn) if !matches!(pn, 8 | 9 | 39)))
            .unwrap_or(false);
        if !can {
            return;
        }
        self.push_undo();
        if let Some(doc) = &mut self.doc {
            doc.schematic.rotate_component(id);
        }
        self.mark_changed();
        self.status = "Rotated component".to_string();
    }

    fn edit_nudge(&mut self, dx: i32, dy: i32) {
        let Some(Selection::Component(id)) = self.selection else { return };
        if self.doc.is_none() {
            return;
        }
        self.push_undo();
        if let Some(doc) = &mut self.doc {
            doc.schematic.translate_component(id, dx, dy);
        }
        self.mark_changed();
        self.status = format!("Moved by ({dx}, {dy})");
    }

    fn open_save_dialog(&mut self, format: SaveFormat) {
        let Some(doc) = &self.doc else { return };
        let dir = doc
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .filter(|p| p.is_dir())
            .unwrap_or_else(default_start_dir);
        let stem = if doc.is_new {
            "schematic".to_string()
        } else {
            doc.path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "schematic".to_string())
        };
        let ext = match format {
            SaveFormat::Ecsch => "ecsch",
            SaveFormat::Ewb => "ewb",
        };
        let (entries, _) = list_entries(&dir);
        self.save_dialog = Some(SaveDialog {
            path_edit: dir.display().to_string(),
            dir,
            entries,
            filename: format!("{stem}.{ext}"),
            format,
            error: None,
        });
    }

    fn save_quick(&mut self) {
        let Some(doc) = &self.doc else { return };
        let is_ecsch = !doc.is_new
            && doc
                .path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("ecsch"))
                .unwrap_or(false);
        if !is_ecsch {
            self.open_save_dialog(SaveFormat::Ecsch);
            return;
        }
        let path = doc.path.clone();
        match project::save_project(&path, &doc.schematic, &doc.description) {
            Ok(()) => {
                if let Some(doc) = &mut self.doc {
                    doc.modified = false;
                    doc.raw_size = std::fs::metadata(&path).map(|m| m.len() as usize).unwrap_or(0);
                }
                self.status = format!("Saved {}", path.display());
                self.error = None;
            }
            Err(e) => {
                self.error = Some(format!("Save failed: {e}"));
            }
        }
    }

    fn export_quick_dialog(&mut self) {
        if self.doc.is_some() {
            self.open_save_dialog(SaveFormat::Ewb);
        }
    }

    fn perform_save(&mut self, sd: &SaveDialog) -> Result<PathBuf, String> {
        let doc = self.doc.as_ref().ok_or_else(|| "No schematic loaded".to_string())?;
        let mut fname = sd.filename.trim().to_string();
        if fname.is_empty() {
            return Err("Filename is empty".to_string());
        }
        let ext = match sd.format {
            SaveFormat::Ecsch => "ecsch",
            SaveFormat::Ewb => "ewb",
        };
        if !fname.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
            fname.push_str(&format!(".{ext}"));
        }
        if fname.contains('/') {
            return Err("Filename must not contain '/'".to_string());
        }
        let path = sd.dir.join(&fname);
        match sd.format {
            SaveFormat::Ecsch => {
                project::save_project(&path, &doc.schematic, &doc.description)?;
            }
            SaveFormat::Ewb => {
                let header = if doc.encryption_type.is_some() {
                    doc.header.with_encryption_type(2)
                } else {
                    Header::canonical(&doc.description, 2)
                };
                let bytes = export_schematic_ewb(&doc.schematic, &header)
                    .map_err(|e| format!("export failed: {e}"))?;
                std::fs::write(&path, bytes)
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            }
        }
        let raw_size = std::fs::metadata(&path).map(|m| m.len() as usize).unwrap_or(0);
        if let Some(doc) = &mut self.doc {
            doc.path = path.clone();
            doc.is_new = false;
            doc.modified = false;
            doc.raw_size = raw_size;
            doc.doc_size = 0;
            doc.checksum = None;
            doc.doc_roundtrip = true;
            match sd.format {
                SaveFormat::Ecsch => {
                    doc.encryption_type = None;
                    doc.header = Header::canonical(&doc.description, 2);
                }
                SaveFormat::Ewb => {
                    doc.encryption_type = Some(2);
                    if !doc
                        .header
                        .description
                        .eq(&doc.description)
                    {
                        doc.header = Header::canonical(&doc.description, 2);
                    }
                }
            }
        }
        Ok(path)
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input();
        let mut open = false;
        let mut fit = false;
        let mut grid = false;
        let mut left = false;
        let mut esc = false;
        let mut r_key = false;
        let mut w_key = false;
        let mut delete = false;
        let mut undo = false;
        let mut redo = false;
        let mut save = false;
        let mut save_as = false;
        let mut export = false;
        let mut help = false;
        let mut nudge = (0i32, 0i32);
        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                esc = true;
            }
            if i.key_pressed(egui::Key::F1) {
                help = true;
            }
            if !typing {
                if i.key_pressed(egui::Key::O) && !i.modifiers.ctrl {
                    open = true;
                }
                if i.key_pressed(egui::Key::F) {
                    fit = true;
                }
                if i.key_pressed(egui::Key::G) {
                    grid = !grid;
                }
                if i.key_pressed(egui::Key::B) {
                    left = !left;
                }
                if i.key_pressed(egui::Key::R) {
                    r_key = true;
                }
                if i.key_pressed(egui::Key::W) {
                    w_key = true;
                }
                if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) {
                    delete = true;
                }
                if i.key_pressed(egui::Key::ArrowLeft) {
                    nudge.0 -= GRID;
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    nudge.0 += GRID;
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    nudge.1 -= GRID;
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    nudge.1 += GRID;
                }
                if i.modifiers.ctrl || i.modifiers.command {
                    if i.key_pressed(egui::Key::Z) {
                        if i.modifiers.shift {
                            redo = true;
                        } else {
                            undo = true;
                        }
                    }
                    if i.key_pressed(egui::Key::Y) {
                        redo = true;
                    }
                    if i.key_pressed(egui::Key::S) {
                        if i.modifiers.shift {
                            save_as = true;
                        } else {
                            save = true;
                        }
                    }
                    if i.key_pressed(egui::Key::E) {
                        export = true;
                    }
                }
            }
        });

        if help {
            self.help_open = !self.help_open;
        }
        if esc {
            if self.picker.open {
                self.picker.open = false;
            } else if self.wire_color_popup.is_some() {
                self.wire_color_popup = None;
            } else if self.component_props.is_some() {
                self.component_props = None;
            } else if self.help_open {
                self.help_open = false;
            } else if self.wordgen.open {
                self.wordgen.open = false;
            } else if self.logic_analyzer.open {
                self.logic_analyzer.open = false;
            } else if self.save_dialog.is_some() {
                self.save_dialog = None;
            } else if self.tool != Tool::Select {
                self.tool = Tool::Select;
                self.wire_start = None;
                self.drag = None;
            } else if self.error.is_some() {
                self.error = None;
            } else {
                self.selection = None;
            }
        }
        if open && !self.picker.open {
            self.open_picker();
        }
        if fit {
            self.view.fit_pending = true;
            ctx.request_repaint();
        }
        if grid {
            self.show_grid = !self.show_grid;
        }
        if left {
            self.left_open = !self.left_open;
        }
        if w_key {
            self.tool = if self.tool == Tool::Wire {
                Tool::Select
            } else {
                Tool::Wire
            };
            self.wire_start = None;
        }
        if r_key {
            if let Tool::Place(_) = self.tool {
                self.place_rotation = (self.place_rotation + 1) % 4;
            } else if let Some(Selection::Component(id)) = self.selection {
                self.edit_rotate(id);
            }
        }
        if delete {
            self.edit_delete();
        }
        if nudge != (0, 0) {
            self.edit_nudge(nudge.0, nudge.1);
        }
        if undo {
            self.edit_undo();
        }
        if redo {
            self.edit_redo();
        }
        if save {
            self.save_quick();
        }
        if save_as {
            self.open_save_dialog(SaveFormat::Ecsch);
        }
        if export {
            self.export_quick_dialog();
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
        if let Some(p) = dropped.first() {
            let p = p.clone();
            self.load_path(&p);
        }
    }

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
                Some(format!("Selected wire: {} -> {}", names[0], names[1]))
            }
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
    let header = decoded.header.clone();
    let encryption_type = Some(decoded.header.encryption_type);
    let description = decoded.header.description.clone();
    let nets = schematic.nets();
    let raw_size = std::fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);
    LoadedDoc {
        path: path.to_path_buf(),
        encryption_type,
        header,
        description,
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
        modified: false,
        is_new: false,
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

fn palette_item_label(item: PaletteItem) -> String {
    match item {
        PaletteItem::Builtin(pn) => short_part_label(pn).to_string(),
        PaletteItem::Instrument(pn) => catalog::instrument_name(pn).to_string(),
        PaletteItem::Library(name) => format!("DIGITAL:{name}"),
    }
}

const DIGITAL_LIBRARY_CHIPS: [&str; 15] = [
    "Not", "And2", "And3", "And4", "Nand2", "Nand3", "Nand4", "Nand5", "Or2", "Or4", "Nor2",
    "Xor2", "ProbeR", "ProbeB", "Volt",
];

fn fmt_bytes(n: usize) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

fn tool_hint(tool: Tool) -> String {
    match tool {
        Tool::Select => "Select: click to pick, drag a component to move ({GRID}-unit grid), R rotate, Del delete, W wire, Ctrl+Z undo".to_string(),
        Tool::Place(item) => format!(
            "Placing {} — click on the sheet to place, R rotate, Esc / right-click cancel",
            palette_item_label(item)
        ),
        Tool::Wire => "Wire: click a pin of the first component, then a pin of the second; Esc / right-click cancel".to_string(),
    }
}

// ───────────────────────────── hit testing ─────────────────────────────

fn hit_component_at(sch: &Schematic, w: Vec2) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut best_area = f32::MAX;
    for c in &sch.components {
        if c.is_node_marker() {
            continue;
        }
        if symbols::hit_component(sch, c, w, 2.5) {
            let (min, max) = symbols::component_bounds(sch, c);
            let mut area = (max.x - min.x) * (max.y - min.y);
            if c.is_node_marker() || c.is_connector() {
                area -= 5000.0;
            }
            if area < best_area {
                best_area = area;
                best = Some(c.id);
            }
        }
    }
    best
}

fn hit_wire_at(sch: &Schematic, w: Vec2, tol: f32) -> Option<usize> {
    for (i, wire) in sch.wires.iter().enumerate() {
        let pts = sch.wire_points(wire);
        if polyline_hit(&pts, w, tol) {
            return Some(i);
        }
    }
    None
}

fn hit_pin_at(sch: &Schematic, w: Vec2, tol: f32) -> Option<(Endpoint, Vec2)> {
    let mut best: Option<(Endpoint, Vec2, f32)> = None;
    for el in 0..sch.components.len() {
        let mut pins = sch.component_pins(el);
        if pins.is_empty() {
            if let Some(comp) = sch.element(el) {
                if let Some(kp) = comp.known_pins() {
                    pins = kp
                        .into_iter()
                        .map(|(pin, dx, dy)| (pin, comp.position.offset(dx, dy)))
                        .collect();
                }
            }
        }
        for (pin, p) in pins {
            let pw = Vec2::new(p.x as f32, p.y as f32);
            let d = (pw - w).length();
            if d <= tol && best.as_ref().map(|b| d < b.2).unwrap_or(true) {
                best = Some((Endpoint { element: el, pin }, pw, d));
            }
        }
    }
    best.map(|(ep, p, _)| (ep, p))
}

fn make_ghost(sch: &Schematic, item: PaletteItem, pos: Point, quarter: u32) -> ec_core::Component {
    match item {
        PaletteItem::Builtin(pn) => {
            let mut c = ec_core::edit::make_component(pn, 0, pos, quarter);
            c.ref_id = sch.next_ref_id(pn);
            c
        }
        PaletteItem::Instrument(pn) => ec_core::Component {
            id: 0,
            kind: ElementKind::Instrument(pn),
            ref_id: catalog::instrument_name(pn).to_string(),
            position: pos,
            rotation: 0,
            pins: None,
            values: Vec::new(),
            model_units: Vec::new(),
            model_name: String::new(),
            label: None,
            status: 0,
            extra: Vec::new(),
        },
        PaletteItem::Library(name) => {
            let mut c = ec_core::edit::make_external("DIGITAL", name, 0, pos);
            c.ref_id = sch.next_ref_prefix("U");
            c
        }
    }
}

// ───────────────────────────── update ─────────────────────────────

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw_app(ctx);
    }
}

impl App {
    fn draw_app(&mut self, ctx: &egui::Context) {
        self.handle_shortcuts(ctx);
        self.handle_dropped(ctx);
        let mut do_open = false;
        let mut do_new = false;
        let mut do_save = false;
        let mut do_export = false;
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
                    ui.label(RichText::new("ElectricCraft").size(16.5).strong().color(TEXT));
                    ui.label(
                        RichText::new("EWB 5.12 schematic studio")
                            .size(11.0)
                            .color(MUTED),
                    );
                    ui.separator();
                    if tb_button(ui, "New", false, "Create a blank schematic").clicked() {
                        do_new = true;
                    }
                    if tb_button(ui, "Open", false, "Open an .ewb / .ecsch file (O)").clicked() {
                        do_open = true;
                    }
                    if tb_button(ui, "Save", false, "Save project (Ctrl+S)").clicked() {
                        do_save = true;
                    }
                    if tb_button(ui, "Export .ewb", false, "Export as Electronics Workbench 5 .ewb (Ctrl+E)").clicked() {
                        do_export = true;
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
                            let dirty = doc.modified || doc.is_new;
                            let name = if doc.is_new {
                                "untitled.ecsch".to_string()
                            } else {
                                doc.path
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_default()
                            };
                            let text = if dirty { format!("● {name}") } else { name };
                            ui.label(
                                RichText::new(text)
                                    .monospace()
                                    .size(12.0)
                                    .color(if dirty { AMBER } else { MUTED }),
                            );
                        }
                    });
                });
            });

        // ── edit toolbar ──
        egui::TopBottomPanel::top("tools")
            .frame(
                Frame::default()
                    .fill(PANEL_HI)
                    .inner_margin(Margin::symmetric(12, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let select_active = matches!(self.tool, Tool::Select);
                    if tb_button(ui, "Select", select_active, "Select / move components (Esc)").clicked() {
                        self.tool = Tool::Select;
                        self.wire_start = None;
                    }
                    let wire_active = self.tool == Tool::Wire;
                    if tb_button(ui, "Wire", wire_active, "Draw a wire between two pins (W)").clicked() {
                        self.tool = if wire_active { Tool::Select } else { Tool::Wire };
                        self.wire_start = None;
                    }
                    if tb_button(ui, "Rotate", false, "Rotate placement ghost or selected component (R)").clicked() {
                        if let Tool::Place(_) = self.tool {
                            self.place_rotation = (self.place_rotation + 1) % 4;
                        } else if let Some(Selection::Component(id)) = self.selection {
                            self.edit_rotate(id);
                        }
                    }
                    if tb_button(ui, "Delete", false, "Delete selected component or wire (Del)").clicked() {
                        self.edit_delete();
                    }
                    ui.separator();
                    if tb_button(ui, "Undo", false, "Undo (Ctrl+Z)").clicked() {
                        self.edit_undo();
                    }
                    if tb_button(ui, "Redo", false, "Redo (Ctrl+Y)").clicked() {
                        self.edit_redo();
                    }
                    ui.separator();
                    if tb_button(ui, "Simulate", self.sim.open, "Run DC / transient / digital simulation").clicked() {
                        self.sim.open = !self.sim.open;
                        if self.sim.open {
                            self.refresh_sim_targets();
                        }
                    }
                    if tb_button(ui, "Help", self.help_open, "Quick guide and testing checklist (F1)").clicked() {
                        self.help_open = !self.help_open;
                    }
                    ui.separator();
                    let hint_color = if matches!(self.tool, Tool::Select) { MUTED } else { ACCENT };
                    ui.add(egui::Label::new(RichText::new(tool_hint(self.tool)).size(11.0).color(hint_color)).truncate());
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
                            let item = PaletteItem::Instrument(pn);
                            let active = self.tool == Tool::Place(item);
                            let resp = palette_chip(
                                ui,
                                name,
                                group_color(catalog::PartGroup::Instruments),
                                &format!("Instrument · PartNum {pn} — click to place"),
                                active,
                            );
                            if resp.clicked() {
                                self.tool = if active { Tool::Select } else { Tool::Place(item) };
                                self.place_rotation = 0;
                                self.wire_start = None;
                            }
                        }
                    } else if palette_group == catalog::PartGroup::Digital {
                        for name in DIGITAL_LIBRARY_CHIPS {
                            let item = PaletteItem::Library(name);
                            let active = self.tool == Tool::Place(item);
                            let resp = palette_chip(
                                ui,
                                name,
                                group_color(catalog::PartGroup::Digital),
                                &format!("DIGITAL:{name} — click to place"),
                                active,
                            );
                            if resp.clicked() {
                                self.tool = if active { Tool::Select } else { Tool::Place(item) };
                                self.place_rotation = 0;
                                self.wire_start = None;
                            }
                        }
                    } else {
                        let any = catalog::PARTS
                            .iter()
                            .filter(|p| p.group == palette_group && p.partnum != 39)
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
                            let item = PaletteItem::Builtin(p.partnum);
                            let active = self.tool == Tool::Place(item);
                            let resp = palette_chip(
                                ui,
                                short_part_label(p.partnum),
                                group_color(p.group),
                                &format!("{} · PartNum {} — click to place", p.description, p.partnum),
                                active,
                            );
                            if resp.clicked() {
                                self.tool = if active { Tool::Select } else { Tool::Place(item) };
                                self.place_rotation = 0;
                                self.wire_start = None;
                            }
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
                        ui.horizontal(|ui| {
                            let display_name = if doc.is_new {
                                "untitled.ecsch".to_string()
                            } else {
                                doc.path
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_default()
                            };
                            ui.label(
                                RichText::new(display_name)
                                    .size(15.0)
                                    .strong()
                                    .color(TEXT),
                            );
                            if doc.modified {
                                ui.label(RichText::new("modified").size(11.0).color(AMBER));
                            }
                        });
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
                            match doc.encryption_type {
                                Some(n) => badge(ui, &format!("EWB enc {n}"), MUTED),
                                None => badge(ui, ".ecsch project", ACCENT),
                            }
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
                                "{} components · {} wires · {} nets · {} · {:.1} ms",
                                doc.schematic.components.len(),
                                doc.schematic.wires.len(),
                                doc.nets.len(),
                                fmt_bytes(doc.raw_size),
                                doc.load_ms
                            ))
                            .size(11.0)
                            .color(MUTED),
                        );
                        ui.add_space(8.0);
                        ui.separator();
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

        // ── central canvas (editing) ──
        let mut open_request = false;
        let mut open_wordgen_req: Option<usize> = None;
        let mut open_la_req: Option<usize> = None;
        {
            let App {
                doc: doc_opt,
                view,
                selection,
                tool,
                place_rotation,
                wire_start,
                undo_stack,
                redo_stack,
                drag,
                cursor_world,
                auto_fit,
                last_canvas,
                canvas_rect,
                show_grid,
                status,
                wire_color_popup,
                component_props,
                ..
            } = self;
            let mut status_override: Option<String> = None;

            egui::CentralPanel::default()
                .frame(Frame::default().fill(PAPER).inner_margin(Margin::same(0)))
                .show(ctx, |ui| {
                    let (response, painter) =
                        ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
                    let rect = response.rect;
                    *canvas_rect = Some(rect);
                    painter.rect_filled(rect, CornerRadius::ZERO, PAPER);

                    if doc_opt.is_none() {
                        if let Some(sample) =
                            draw_empty_state(ui, &painter, rect, &self.samples, &mut open_request)
                        {
                            pending_open = Some(sample);
                        }
                        return;
                    }

                    let doc = doc_opt.as_mut().unwrap();
                    let sch = &mut doc.schematic;

                    // Keep fitted while the window is being laid out, until user interaction.
                    if *auto_fit && *last_canvas != Some(rect.size()) {
                        *last_canvas = Some(rect.size());
                        view.fit_pending = true;
                    }
                    if view.fit_pending {
                        if let Some((min, max)) = sch.bounds() {
                            let bw = (max.x - min.x) as f32 + 160.0;
                            let bh = (max.y - min.y) as f32 + 160.0;
                            let z = (rect.width() / bw).min(rect.height() / bh);
                            view.zoom = z.clamp(0.32, 1.3);
                            view.center = Vec2::new(
                                (min.x + max.x) as f32 / 2.0,
                                (min.y + max.y) as f32 / 2.0,
                            );
                        } else {
                            view.zoom = 1.4;
                            view.center = Vec2::ZERO;
                        }
                        view.fit_pending = false;
                    }

                    let mut xf = Xf {
                        origin: rect.center(),
                        center: view.center,
                        zoom: view.zoom,
                    };

                    // Scroll / pinch zoom at pointer.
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
                            *auto_fit = false;
                            let p = pointer.unwrap_or(rect.center());
                            let before = xf.world(p);
                            view.zoom = (view.zoom * factor).clamp(0.15, 10.0);
                            xf.zoom = view.zoom;
                            let after = xf.world(p);
                            view.center += before - after;
                            xf.center = view.center;
                        }
                    }

                    // Start dragging a component (Select tool).
                    if response.drag_started_by(egui::PointerButton::Primary)
                        && *tool == Tool::Select
                    {
                        // Use the press origin (not the already-moved pointer) so
                        // thin symbols are still grabbed reliably.
                        let origin = ui
                            .input(|i| i.pointer.press_origin())
                            .or(pointer);
                        if let Some(p) = origin {
                            let w = xf.world(p);
                            if let Some(id) = hit_component_at(sch, w) {
                                if let Some(c) = sch.element(id) {
                                    let _ = c;
                                    *drag = Some(DragState {
                                        id,
                                        start_cursor: w,
                                        applied: Point::new(0, 0),
                                        pushed: false,
                                    });
                                }
                            }
                        }
                    }

                    if let Some(d) = drag.as_mut() {
                        if let Some(p) = response.interact_pointer_pos().or(pointer) {
                            let w = xf.world(p);
                            let raw_dx = (w.x - d.start_cursor.x).round() as i32;
                            let raw_dy = (w.y - d.start_cursor.y).round() as i32;
                            let (sdx, sdy) = snap_delta(raw_dx, raw_dy);
                            let ddx = sdx - d.applied.x;
                            let ddy = sdy - d.applied.y;
                            if (ddx != 0 || ddy != 0)
                                && d.id < sch.components.len()
                            {
                                if !d.pushed {
                                    undo_stack.push(sch.clone());
                                    redo_stack.clear();
                                    doc.modified = true;
                                    d.pushed = true;
                                }
                                sch.translate_component(d.id, ddx, ddy);
                                d.applied = Point::new(sdx, sdy);
                                *auto_fit = false;
                            }
                        }
                        if response.drag_stopped()
                            || !response.dragged_by(egui::PointerButton::Primary)
                        {
                            if d.pushed {
                                doc.nets = sch.nets();
                                let name = sch
                                    .element(d.id)
                                    .map(|c| c.ref_id.clone())
                                    .unwrap_or_default();
                                status_override = Some(format!("Moved {name}"));
                            }
                            *drag = None;
                        }
                    }

                    // Panning: middle mouse, or primary drag on empty canvas in Select mode.
                    if response.dragged_by(egui::PointerButton::Middle)
                        || (response.dragged_by(egui::PointerButton::Primary)
                            && drag.is_none()
                            && *tool == Tool::Select)
                    {
                        *auto_fit = false;
                        let d = response.drag_delta();
                        view.center -= d / view.zoom;
                        xf.center = view.center;
                    }

                    // Pointer world position for the status bar.
                    *cursor_world = pointer.map(|p| xf.world(p));

                    // Hit testing.
                    let mut hovered_comp: Option<usize> = None;
                    let mut hovered_wire: Option<usize> = None;
                    let mut hovered_pin: Option<(Endpoint, Vec2)> = None;
                    let mut pointer_world: Option<Vec2> = None;
                    if let Some(p) = pointer {
                        let w = xf.world(p);
                        pointer_world = Some(w);
                        hovered_comp = hit_component_at(sch, w);
                        if hovered_comp.is_none() {
                            hovered_wire = hit_wire_at(sch, w, 6.0 / xf.zoom);
                        }
                        if *tool == Tool::Wire {
                            hovered_pin = hit_pin_at(sch, w, 10.0 / xf.zoom);
                        }
                    }

                    // Clicks: selection, placement and wiring.
                    if response.clicked_by(egui::PointerButton::Secondary) {
                        if *tool != Tool::Select {
                            *tool = Tool::Select;
                            *wire_start = None;
                        }
                    }
                    if response.clicked_by(egui::PointerButton::Primary) {
                        match *tool {
                            Tool::Select => {
                                if let Some(id) = hovered_comp {
                                    *selection = Some(Selection::Component(id));
                                } else if let Some(i) = hovered_wire {
                                    *selection = Some(Selection::Wire(i));
                                } else {
                                    *selection = None;
                                }
                            }
                            Tool::Place(item) => {
                                if let Some(p) = response.interact_pointer_pos() {
                                    let w = xf.world(p);
                                    let pos = snap_point(Point::new(
                                        w.x.round() as i32,
                                        w.y.round() as i32,
                                    ));
                                    undo_stack.push(sch.clone());
                                    redo_stack.clear();
                                    doc.modified = true;
                                    let new_id = match item {
                                        PaletteItem::Builtin(pn) => {
                                            sch.add_builtin(pn, pos, *place_rotation)
                                        }
                                        PaletteItem::Instrument(pn) => sch.add_instrument(pn, pos),
                                        PaletteItem::Library(name) => {
                                            sch.add_external("DIGITAL", name, pos)
                                        }
                                    };
                                    doc.nets = sch.nets();
                                    *selection = Some(Selection::Component(new_id));
                                    let name = sch
                                        .element(new_id)
                                        .map(|c| c.ref_id.clone())
                                        .unwrap_or_default();
                                    status_override = Some(format!(
                                        "Placed {} {} at ({}, {})",
                                        palette_item_label(item),
                                        name,
                                        pos.x,
                                        pos.y
                                    ));
                                }
                            }
                            Tool::Wire => {
                                if let Some((ep, _)) = hovered_pin {
                                    match *wire_start {
                                        None => {
                                            *wire_start = Some(ep);
                                        }
                                        Some(start) if start == ep => {
                                            *wire_start = None;
                                        }
                                        Some(start) => {
                                            undo_stack.push(sch.clone());
                                            redo_stack.clear();
                                            doc.modified = true;
                                            let wi = sch.add_wire(start, ep);
                                            doc.nets = sch.nets();
                                            *selection = Some(Selection::Wire(wi));
                                            *wire_start = None;
                                            status_override = Some("Wire added".to_string());
                                        }
                                    }
                                } else if wire_start.is_some() {
                                    *wire_start = None;
                                }
                            }
                        }
                    }

                    // Double click on a wire (Select tool) opens the color palette.
                    if response.double_clicked_by(egui::PointerButton::Primary)
                        && *tool == Tool::Select
                    {
                        if let Some(i) = hovered_wire {
                            if let Some(w) = sch.wires.get(i) {
                                *selection = Some(Selection::Wire(i));
                                let pos = response
                                    .interact_pointer_pos()
                                    .unwrap_or_else(|| rect.center());
                                let rgb = match w.custom_color {
                                    Some(c) => [
                                        ((c >> 16) & 255) as u8,
                                        ((c >> 8) & 255) as u8,
                                        (c & 255) as u8,
                                    ],
                                    None => {
                                        let c = symbols::wire_color(w.color);
                                        [c.r(), c.g(), c.b()]
                                    }
                                };
                                *wire_color_popup = Some(WireColorPopup {
                                    wire: i,
                                    screen_pos: pos,
                                    custom_open: w.custom_color.is_some(),
                                    custom_rgb: rgb,
                                });
                                status_override =
                                    Some("Wire color palette — pick a basic color or Custom".into());
                            }
                        }
                    }

                    // Double click on a component opens its properties editor.
                    if response.double_clicked_by(egui::PointerButton::Primary)
                        && *tool == Tool::Select
                    {
                        if let Some(id) = hovered_comp {
                            if let Some(c) = sch.element(id) {
                                *selection = Some(Selection::Component(id));
                                match c.kind {
                                    ElementKind::Instrument(6) => {
                                        open_wordgen_req = Some(id);
                                    }
                                    ElementKind::Instrument(7) => {
                                        open_la_req = Some(id);
                                    }
                                    _ => {
                                        *component_props = Some(ComponentProps::from_component(c));
                                        status_override =
                                            Some(format!("Properties of {}", c.type_name()));
                                    }
                                }
                            }
                        }
                    }

                    // ---- drawing ----
                    if *show_grid {
                        draw_grid(&painter, rect, &xf);
                    }
                    let clip = rect.expand(80.0);
                    let pctx = PainterCtx {
                        p: &painter,
                        xf,
                        zoom: xf.zoom,
                        ink: symbols::INK,
                    };

                    // Wires.
                    for (i, wire) in sch.wires.iter().enumerate() {
                        let pts = sch.wire_points_with(wire, |el, pin| sch.pin_position(el, pin));
                        if pts.len() < 2 {
                            continue;
                        }
                        let screen: Vec<Pos2> = pts.iter().map(|p| xf.p(*p)).collect();
                        if !screen_bbox_hits(&screen, clip) {
                            continue;
                        }
                        let selected = *selection == Some(Selection::Wire(i));
                        let hovered = hovered_wire == Some(i);
                        let base = symbols::wire_display_color(wire);
                        let w_base = (xf.zoom * 1.2).clamp(1.0, 2.4);
                        if selected || hovered {
                            let glow = if selected { symbols::SELECT } else { symbols::HOVER };
                            painter.add(Shape::line(
                                screen.clone(),
                                Stroke::new(
                                    w_base + 4.0,
                                    Color32::from_rgba_unmultiplied(
                                        glow.r(),
                                        glow.g(),
                                        glow.b(),
                                        70,
                                    ),
                                ),
                            ));
                        }
                        painter.add(Shape::line(
                            screen.clone(),
                            Stroke::new(w_base, if selected { symbols::SELECT } else { base }),
                        ));
                    }

                    // Components (EWB hides node markers by default).
                    for c in &sch.components {
                        if c.is_node_marker() {
                            continue;
                        }
                        let (min, max) = symbols::component_bounds(sch, c);
                        let r = xf.rect(min - Vec2::splat(30.0), max + Vec2::splat(30.0));
                        if !clip.intersects(r) {
                            continue;
                        }
                        let selected = *selection == Some(Selection::Component(c.id));
                        let hovered = hovered_comp == Some(c.id) && *tool == Tool::Select;
                        symbols::draw_component(&pctx, sch, c, selected, hovered);
                    }

                    // Ghost preview for placement.
                    if let Tool::Place(item) = *tool {
                        if let Some(w) = pointer_world {
                            let pos = snap_point(Point::new(w.x.round() as i32, w.y.round() as i32));
                            let ghost = make_ghost(sch, item, pos, *place_rotation);
                            let mut tmp = Schematic::default();
                            tmp.components.push(ghost);
                            let c = &tmp.components[0];
                            symbols::draw_component(&pctx, &tmp, c, false, true);
                        }
                    }

                    // Pin highlight + wire preview.
                    if let Some((_, pw)) = hovered_pin {
                        let sp = xf.w(pw);
                        painter.circle_stroke(
                            sp,
                            7.5,
                            Stroke::new(2.2_f32, symbols::HOVER),
                        );
                        painter.circle_filled(sp, 3.0, symbols::HOVER);
                    }
                    if let Some(start_ep) = *wire_start {
                        if let Some(p0) = sch.pin_position(start_ep.element, start_ep.pin) {
                            let s = xf.p(p0);
                            let e = match (hovered_pin, pointer) {
                                (Some((_, pw)), _) => xf.w(pw),
                                (None, Some(p)) => p,
                                _ => s,
                            };
                            let stroke =
                                Stroke::new((xf.zoom * 1.5).clamp(1.5, 3.0), ACCENT);
                            // orthogonal preview: horizontal then vertical
                            let corner = Pos2::new(e.x, s.y);
                            painter.line_segment([s, corner], stroke);
                            painter.line_segment([corner, e], stroke);
                            painter.circle_filled(s, 4.5, ACCENT);
                            painter.circle_stroke(e, 5.0, Stroke::new(1.8_f32, ACCENT));
                        }
                    }

                    // Hovered component summary for the status bar.
                    if status_override.is_none() {
                        if let Some(id) = hovered_comp {
                            if let Some(c) = sch.element(id) {
                                status_override = Some(format!(
                                    "{} · {} · {}",
                                    if c.ref_id.is_empty() {
                                        format!("#{}", c.id)
                                    } else {
                                        c.ref_id.clone()
                                    },
                                    c.type_name(),
                                    c.value_label().unwrap_or_default()
                                ));
                            }
                        }
                    }
                });

            if let Some(s) = status_override {
                *status = s;
            }
        }

        if let Some(id) = open_wordgen_req {
            self.open_wordgen(id);
        }
        if let Some(id) = open_la_req {
            self.logic_analyzer.open = true;
            self.logic_analyzer.element = Some(id);
        }
        if do_new {
            self.new_blank();
        }
        if do_open || open_request {
            self.open_picker();
        }
        if do_save {
            self.save_quick();
        }
        if do_export {
            self.export_quick_dialog();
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

        // Update default status text (tool hints / file summary) unless a hover
        // or action message was set during the canvas pass.
        self.refresh_status();

        // ── file picker window ──
        if self.picker.open {
            if let Some(p) = self.show_picker(ctx) {
                self.picker.open = false;
                pending_open = Some(p);
            }
        }

        // ── save dialog ──
        self.show_save_dialog(ctx);

        // ── wire color palette ──
        self.show_wire_color_popup(ctx);

        // ── simulation panel ──
        self.show_simulation(ctx);

        // ── component properties ──
        self.show_component_props(ctx);

        // ── help window ──
        self.show_help(ctx);

        // ── EWB-style instrument windows ──
        self.show_wordgen(ctx);
        self.show_logic_analyzer(ctx);

        // ── error window ──
        if let Some(err) = self.error.clone() {
            egui::Window::new("Notice")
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
            self.load_path(&p);
        }
    }
}

impl App {
    fn refresh_status(&mut self) {
        if self.doc.is_none() {
            return;
        }
        // Action/hover messages set during the canvas pass survive here only if
        // they are not the generic summary (we keep them simple: tool hints win
        // when a non-Select tool is active).
        if self.tool != Tool::Select {
            self.status = tool_hint(self.tool);
        } else if self.status.starts_with("Placing ")
            || self.status.starts_with("Wire:")
            || self.status == "Drop an .ewb / .ecsch file here or press Open"
        {
            self.status = tool_hint(Tool::Select);
        }
    }

    fn show_picker(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        let mut chosen: Option<PathBuf> = None;
        let mut close = false;
        egui::Window::new("Open schematic")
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
                            ui.label(RichText::new("No folders or .ewb/.ecsch files here").color(MUTED));
                        }
                        for (i, e) in self.picker.entries.iter().enumerate() {
                            let (tag, color) = if e.is_dir {
                                ("DIR", AMBER)
                            } else if e
                                .name
                                .to_ascii_lowercase()
                                .ends_with(".ecsch")
                            {
                                ("EC ", ACCENT)
                            } else {
                                ("EWB", ACCENT)
                            };
                            let label = if e.is_dir {
                                e.name.clone()
                            } else {
                                format!("{}   ({})", e.name, fmt_bytes(e.size as usize))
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
                        RichText::new("Tip: you can also drag & drop an .ewb / .ecsch file onto the window.")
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

    fn show_wire_color_popup(&mut self, ctx: &egui::Context) {
        let Some(mut popup) = self.wire_color_popup.take() else { return };
        let Some(doc) = self.doc.as_mut() else { return };
        if popup.wire >= doc.schematic.wires.len() {
            return;
        }
        let mut keep_open = true;
        let mut changed = false;
        let screen = ctx.input(|i| i.screen_rect());
        let pos = Pos2::new(
            popup.screen_pos.x.clamp(8.0, (screen.right() - 300.0).max(8.0)),
            popup.screen_pos.y.clamp(8.0, (screen.bottom() - 250.0).max(8.0)),
        );
        let wire = &mut doc.schematic.wires[popup.wire];
        let mut close_after = false;
        egui::Window::new("wire_color_popup")
            .id(egui::Id::new("wire_color_popup"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .frame(
                Frame::default()
                    .fill(PANEL_HI)
                    .stroke(Stroke::new(1.2_f32, ACCENT))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Wire #{} · color", popup.wire + 1))
                            .size(12.0)
                            .strong()
                            .color(TEXT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(14.0).color(MUTED))
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(4),
                            )
                            .on_hover_text("Close (Esc)")
                            .clicked()
                        {
                            keep_open = false;
                        }
                    });
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    for (idx, (name, rgb)) in symbols::BASIC_WIRE_COLORS.iter().enumerate() {
                        let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                        let selected = wire.custom_color.is_none() && wire.color as usize == idx;
                        if color_swatch(ui, color, selected, name).clicked() {
                            wire.color = idx as u32;
                            wire.custom_color = None;
                            changed = true;
                            close_after = true;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let custom_color = Color32::from_rgb(
                        popup.custom_rgb[0],
                        popup.custom_rgb[1],
                        popup.custom_rgb[2],
                    );
                    let selected = wire.custom_color.is_some();
                    if color_swatch(
                        ui,
                        custom_color,
                        selected,
                        "Custom color (11th) — open full palette",
                    )
                    .clicked()
                    {
                        popup.custom_open = !popup.custom_open;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Custom color (11th)…").size(12.0).color(TEXT),
                            )
                            .fill(if popup.custom_open { ACCENT_DIM } else { PANEL })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if popup.custom_open { ACCENT } else { BORDER },
                            ))
                            .corner_radius(6),
                        )
                        .on_hover_text("Open the color picker and choose any color")
                        .clicked()
                    {
                        popup.custom_open = !popup.custom_open;
                    }
                });
                if popup.custom_open {
                    ui.add_space(4.0);
                    ui.separator();
                    let mut color = Color32::from_rgb(
                        popup.custom_rgb[0],
                        popup.custom_rgb[1],
                        popup.custom_rgb[2],
                    );
                    let resp = egui::color_picker::color_picker_color32(
                        ui,
                        &mut color,
                        egui::color_picker::Alpha::Opaque,
                    );
                    if resp {
                        popup.custom_rgb = [color.r(), color.g(), color.b()];
                        wire.custom_color = Some(symbols::color_to_custom_rgb(color));
                        wire.color = 10;
                        changed = true;
                    }
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Custom {:#08x}",
                                symbols::color_to_custom_rgb(color)
                            ))
                            .monospace()
                            .size(11.0)
                            .color(MUTED),
                        );
                        if ui.button("Apply custom").clicked() {
                            wire.custom_color = Some(symbols::color_to_custom_rgb(color));
                            wire.color = 10;
                            changed = true;
                            close_after = true;
                        }
                    });
                }
            });
        if changed {
            doc.modified = true;
        }
        if close_after {
            keep_open = false;
        }
        if keep_open {
            self.wire_color_popup = Some(popup);
        }
    }

    fn show_simulation(&mut self, ctx: &egui::Context) {
        if !self.sim.open {
            return;
        }
        let App { sim, doc, .. } = self;
        let sch_opt = doc.as_ref().map(|d| &d.schematic);
        let mut open = sim.open;
        let mut run_clicked = false;
        {
            let SimPanel {
                mode,
                dt,
                tstop,
                uic,
                closed_switches,
                digital_inputs,
                switches,
                input_pins,
                node_names,
                result,
                show_traces,
                ..
            } = &mut *sim;
            egui::Window::new("Simulation")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_size([780.0, 640.0])
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(mode, SimMode::Dc, "DC operating point");
                        ui.selectable_value(mode, SimMode::Tran, "Transient");
                        ui.selectable_value(mode, SimMode::Digital, "Digital logic");
                    });
                    ui.add_space(4.0);
                    match *mode {
                        SimMode::Dc => {
                            ui.label(
                                RichText::new(
                                    "Capacitors are open, inductors are shorts, sinusoidal sources are zero at DC.",
                                )
                                .size(11.5)
                                .color(MUTED),
                            );
                        }
                        SimMode::Tran => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("dt (s):").color(MUTED));
                                ui.add(
                                    egui::DragValue::new(dt)
                                        .speed(1e-5)
                                        .range(1e-9..=10.0)
                                        .max_decimals(9),
                                );
                                ui.add_space(8.0);
                                ui.label(RichText::new("tstop (s):").color(MUTED));
                                ui.add(
                                    egui::DragValue::new(tstop)
                                        .speed(1e-3)
                                        .range(1e-9..=100.0)
                                        .max_decimals(9),
                                );
                                ui.add_space(8.0);
                                ui.checkbox(uic, "Zero initial conditions (UIC)");
                            });
                        }
                        SimMode::Digital => {
                            ui.label(
                                RichText::new(
                                    "Combinational logic: NOT, BUF, AND/NAND, OR/NOR, XOR/XNOR gates, probes and Logic Analyzer.",
                                )
                                .size(11.5)
                                .color(MUTED),
                            );
                        }
                    }
                    if !switches.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Switches:").size(11.5).color(MUTED));
                            for sw in switches.iter() {
                                let label = if sw.ref_id.is_empty() {
                                    format!("#{}", sw.comp_id)
                                } else {
                                    sw.ref_id.clone()
                                };
                                let mut is_closed = closed_switches.contains(&sw.comp_id);
                                if ui
                                    .checkbox(&mut is_closed, format!("{label} closed"))
                                    .changed()
                                {
                                    if is_closed {
                                        closed_switches.insert(sw.comp_id);
                                    } else {
                                        closed_switches.remove(&sw.comp_id);
                                    }
                                }
                            }
                        });
                    }
                    if *mode == SimMode::Digital && !input_pins.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Word Generator inputs:").size(11.5).color(MUTED));
                            for pin in input_pins.iter() {
                                let val = digital_inputs
                                    .entry((pin.element, pin.pin))
                                    .or_insert(false);
                                ui.checkbox(val, RichText::new(&pin.label).size(11.5).color(TEXT));
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("  Run simulation  ")
                                        .color(Color32::from_rgb(8, 22, 36)),
                                )
                                .fill(ACCENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(6),
                            )
                            .clicked()
                        {
                            run_clicked = true;
                        }
                        if result.is_some() && ui.button("Clear").clicked() {
                            *result = None;
                            show_traces.clear();
                        }
                    });
                    ui.separator();
                    match result {
                        None => {
                            ui.label(
                                RichText::new("Configure options and press Run simulation.")
                                    .color(MUTED),
                            );
                        }
                        Some(SimOutput::Error(e)) => {
                            ui.label(RichText::new(format!("Simulation failed: {e}")).color(ERR_RED));
                        }
                        Some(SimOutput::Dc(dc)) => {
                            if !dc.warnings.is_empty() {
                                sim_warnings(ui, &dc.warnings);
                            }
                            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Node voltages ({} Newton iteration{})",
                                        dc.iterations,
                                        if dc.iterations == 1 { "" } else { "s" }
                                    ))
                                    .strong()
                                    .color(TEXT),
                                );
                                egui::Grid::new("dc_nodes")
                                    .num_columns(2)
                                    .striped(true)
                                    .spacing([24.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Node").color(MUTED));
                                        ui.label(RichText::new("Voltage").color(MUTED));
                                        ui.end_row();
                                        for (n, v) in dc.node_voltages.iter().enumerate() {
                                            let name = node_names
                                                .get(n)
                                                .cloned()
                                                .unwrap_or_else(|| format!("N{n}"));
                                            ui.label(
                                                RichText::new(name)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(TEXT),
                                            );
                                            ui.label(
                                                RichText::new(format!("{v:.6} V"))
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(if v.abs() < 1e-9 { MUTED } else { ACCENT }),
                                            );
                                            ui.end_row();
                                        }
                                    });
                                if !dc.meters.is_empty() {
                                    ui.add_space(8.0);
                                    ui.label(RichText::new("Meters").strong().color(TEXT));
                                    egui::Grid::new("dc_meters")
                                        .num_columns(2)
                                        .striped(true)
                                        .spacing([24.0, 4.0])
                                        .show(ui, |ui| {
                                            for m in &dc.meters {
                                                let (sym, unit) = match m.kind {
                                                    ec_sim::MeterKind::Voltage => ("V", "V"),
                                                    ec_sim::MeterKind::Current => ("A", "A"),
                                                };
                                                ui.label(
                                                    RichText::new(format!("{} ({sym})", m.ref_id))
                                                        .monospace()
                                                        .size(12.0)
                                                        .color(TEXT),
                                                );
                                                ui.label(
                                                    RichText::new(format!("{:.6} {unit}", m.value))
                                                        .monospace()
                                                        .size(12.0)
                                                        .color(ACCENT),
                                                );
                                                ui.end_row();
                                            }
                                        });
                                }
                            });
                        }
                        Some(SimOutput::Tran(t)) => {
                            draw_tran_panel(ui, t, show_traces, node_names);
                        }
                        Some(SimOutput::Digital(d)) => {
                            if !d.warnings.is_empty() {
                                sim_warnings(ui, &d.warnings);
                            }
                            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Digital state · {} iteration(s) · {}",
                                        d.iterations,
                                        if d.settled { "settled" } else { "not settled" }
                                    ))
                                    .color(if d.settled { OK_GREEN } else { AMBER })
                                    .strong(),
                                );
                                ui.add_space(4.0);
                                if d.inputs.is_empty() && d.probes.is_empty() {
                                    ui.label(
                                        RichText::new("No digital inputs/probes found.")
                                            .color(MUTED),
                                    );
                                }
                                egui::Grid::new("digital_state")
                                    .num_columns(2)
                                    .striped(true)
                                    .spacing([24.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Signal").color(MUTED));
                                        ui.label(RichText::new("Value").color(MUTED));
                                        ui.end_row();
                                        for s in d.inputs.iter().chain(d.probes.iter()) {
                                            ui.label(
                                                RichText::new(&s.label)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(TEXT),
                                            );
                                            let (txt, col) = if s.value {
                                                ("1  HIGH", OK_GREEN)
                                            } else {
                                                ("0  low", MUTED)
                                            };
                                            ui.label(
                                                RichText::new(txt)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(col),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });
                        }
                    }
                });
        }
        sim.open = open;
        if run_clicked {
            run_simulation(sim, sch_opt);
        }
    }

    fn show_wordgen(&mut self, ctx: &egui::Context) {
        if !self.wordgen.open {
            return;
        }
        let mut open = self.wordgen.open;
        let mut pos = self.wordgen.pos;
        let mut address_edit = self.wordgen.address_edit;
        let mut current_addr = self.wordgen.current_addr;
        let mut initial = self.wordgen.initial;
        let mut final_word = self.wordgen.final_word;
        let mut edit_text = self.wordgen.edit_text.clone();
        let mut initial_text = self.wordgen.initial_text.clone();
        let mut final_text = self.wordgen.final_text.clone();
        let mut data = self.wordgen.data.clone();
        let mut freq = self.wordgen.freq.clone();
        let mut cycle = self.wordgen.cycle;
        let mut burst = self.wordgen.burst;
        let mut external_trigger = self.wordgen.external_trigger;
        let mut auto_pos = self.wordgen.auto_pos;
        let mut action: Option<u8> = None; // 1 step, 2 burst, 3 pattern reset

        if auto_pos {
            let screen = ctx.input(|i| i.screen_rect());
            pos = Pos2::new(
                (screen.width() * 0.15)
                    .max(8.0)
                    .min((screen.width() - 380.0).max(8.0)),
                (screen.height() - 460.0)
                    .max(56.0)
                    .min((screen.height() - 430.0).max(56.0)),
            );
        }
        let word_at = |a: u16, data: &HashMap<u16, u16>| -> u16 {
            data.get(&a).copied().unwrap_or(a)
        };

        egui::Window::new("ewb_wordgen")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .frame(
                Frame::default()
                    .fill(EWB_SILVER)
                    .stroke(Stroke::new(1.5_f32, EWB_DARK))
                    .corner_radius(0)
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                classic_scope(ui, |ui| {
                    if ewb_titlebar(ui, "Word Generator", &mut pos, &mut open) {
                        auto_pos = false;
                    }
                    Frame::default()
                        .fill(EWB_SILVER)
                        .inner_margin(Margin::symmetric(6, 5))
                        .show(ui, |ui| {
                            ui.set_width(372.0);
                            ui.horizontal_top(|ui| {
                                // Left pattern list (addresses Initial..Final), like EWB's list box.
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(62.0, 236.0), Sense::hover());
                                let p = ui.painter_at(rect);
                                p.rect_filled(rect, 0.0, Color32::WHITE);
                                p.rect_stroke(
                                    rect,
                                    0.0,
                                    Stroke::new(1.0_f32, Color32::BLACK),
                                    StrokeKind::Inside,
                                );
                                let sb = Rect::from_min_max(
                                    pos2(rect.right() - 13.0, rect.top() + 1.0),
                                    pos2(rect.right() - 1.0, rect.bottom() - 1.0),
                                );
                                p.rect_filled(sb, 0.0, EWB_SILVER);
                                p.rect_stroke(
                                    sb,
                                    0.0,
                                    Stroke::new(1.0_f32, Color32::from_rgb(128, 128, 128)),
                                    StrokeKind::Inside,
                                );
                                let up = Rect::from_min_size(sb.min, vec2(12.0, 12.0));
                                let down = Rect::from_min_size(
                                    pos2(sb.left(), sb.bottom() - 12.0),
                                    vec2(12.0, 12.0),
                                );
                                p.rect_filled(up, 0.0, EWB_SILVER);
                                p.rect_filled(down, 0.0, EWB_SILVER);
                                for (c, dir) in [(up.center(), -1.0f32), (down.center(), 1.0f32)] {
                                    p.line_segment(
                                        [c + vec2(-3.0, -2.0 * dir), c + vec2(0.0, 2.0 * dir)],
                                        Stroke::new(1.1_f32, Color32::BLACK),
                                    );
                                    p.line_segment(
                                        [c + vec2(3.0, -2.0 * dir), c + vec2(0.0, 2.0 * dir)],
                                        Stroke::new(1.1_f32, Color32::BLACK),
                                    );
                                }
                                let top_addr = initial;
                                let max_rows = 14usize;
                                for i in 0..max_rows {
                                    let a = top_addr.saturating_add(i as u16);
                                    if a > final_word && i > 0 {
                                        break;
                                    }
                                    let row = Rect::from_min_size(
                                        pos2(rect.left() + 2.0, rect.top() + 4.0 + i as f32 * 15.0),
                                        vec2(46.0, 14.0),
                                    );
                                    if a == current_addr {
                                        p.rect_filled(row, 0.0, Color32::BLACK);
                                    }
                                    let col = if a == current_addr {
                                        Color32::WHITE
                                    } else {
                                        Color32::BLACK
                                    };
                                    p.text(
                                        pos2(row.left() + 3.0, row.top()),
                                        Align2::LEFT_TOP,
                                        format!("{a:04X}"),
                                        FontId::monospace(10.5),
                                        col,
                                    );
                                    let resp = ui.interact(
                                        row,
                                        ui.id().with(("wg_row", i)),
                                        Sense::click(),
                                    );
                                    if resp.clicked() {
                                        address_edit = a;
                                        edit_text = format!("{a:04X}");
                                    }
                                }

                                ui.add_space(2.0);
                                ui.vertical(|ui| {
                                    ui.set_width(290.0);
                                    ewb_group(ui, "Address", 284.0, |ui| {
                                        ui.horizontal_top(|ui| {
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                                                // Edit
                                                ui.horizontal(|ui| {
                                                    ui.add_sized([40.0, 18.0], egui::Label::new(RichText::new("Edit").size(11.0).color(Color32::BLACK)));
                                                    if ewb_edit_field(ui, &mut edit_text, 48.0).changed() {
                                                        edit_text = edit_text.chars().filter(|c| c.is_ascii_hexdigit()).take(4).collect::<String>().to_ascii_uppercase();
                                                        if let Ok(v) = u16::from_str_radix(&edit_text, 16) { address_edit = v; }
                                                    }
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.add_sized([40.0, 18.0], egui::Label::new(RichText::new("Current").size(11.0).color(Color32::BLACK)));
                                                    ewb_static_field(ui, &format!("{current_addr:04X}"), 48.0);
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.add_sized([40.0, 18.0], egui::Label::new(RichText::new("Initial").size(11.0).color(Color32::BLACK)));
                                                    if ewb_edit_field(ui, &mut initial_text, 48.0).changed() {
                                                        initial_text = initial_text.chars().filter(|c| c.is_ascii_hexdigit()).take(4).collect::<String>().to_ascii_uppercase();
                                                        if let Ok(v) = u16::from_str_radix(&initial_text, 16) { initial = v; }
                                                    }
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.add_sized([40.0, 18.0], egui::Label::new(RichText::new("Final").size(11.0).color(Color32::BLACK)));
                                                    if ewb_edit_field(ui, &mut final_text, 48.0).changed() {
                                                        final_text = final_text.chars().filter(|c| c.is_ascii_hexdigit()).take(4).collect::<String>().to_ascii_uppercase();
                                                        if let Ok(v) = u16::from_str_radix(&final_text, 16) { final_word = v; }
                                                    }
                                                });
                                            });
                                            ui.add_space(4.0);
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                                                if ewb_button(ui, "Cycle", cycle, 72.0).clicked() {
                                                    cycle = !cycle;
                                                    burst = false;
                                                    if cycle {
                                                        current_addr = initial;
                                                        action = Some(4);
                                                    }
                                                }
                                                if ewb_button(ui, "Burst", burst, 72.0).clicked() {
                                                    burst = true;
                                                    cycle = false;
                                                    action = Some(2);
                                                }
                                                if ewb_button(ui, "Step", false, 72.0).clicked() {
                                                    action = Some(1);
                                                }
                                                if ewb_button(ui, "Breakpoint", false, 72.0).clicked() {}
                                                if ewb_button(ui, "Pattern...", false, 72.0).clicked() {
                                                    action = Some(3);
                                                }
                                            });
                                        });
                                    });
                                    ui.add_space(2.0);
                                    ewb_group(ui, "Trigger", 284.0, |ui| {
                                        ui.horizontal(|ui| {
                                            if ewb_button(ui, "Internal", !external_trigger, 60.0).clicked() { external_trigger = false; }
                                            if ewb_button(ui, "External", external_trigger, 60.0).clicked() { external_trigger = true; }
                                            ewb_wave_button(ui, true);
                                            ewb_wave_button(ui, false);
                                            ewb_radio(ui, false);
                                        });
                                    });
                                    ui.add_space(2.0);
                                    ewb_group(ui, "Frequency", 284.0, |ui| {
                                        ui.horizontal(|ui| {
                                            if ewb_edit_field(ui, &mut freq, 56.0).changed() {
                                                freq = freq.chars().filter(|c| c.is_ascii_digit() || *c == '.').take(6).collect();
                                            }
                                            ui.add_space(30.0);
                                            ui.label(RichText::new("Data ready").size(11.0).color(Color32::BLACK));
                                            ewb_radio(ui, false);
                                        });
                                    });
                                    ui.add_space(2.0);
                                    let edit_word = word_at(address_edit, &data);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("ASCII").size(11.0).color(Color32::BLACK));
                                        ewb_static_field(ui, &format!("{:02X}", edit_word & 0xFF), 34.0);
                                        ui.add_space(18.0);
                                        ui.label(RichText::new("Binary").size(11.0).color(Color32::BLACK));
                                        let bstr = format!(
                                            "{:04b} {:04b} {:04b} {:04b}",
                                            (edit_word >> 12) & 0xF,
                                            (edit_word >> 8) & 0xF,
                                            (edit_word >> 4) & 0xF,
                                            edit_word & 0xF
                                        );
                                        ewb_static_field(ui, &bstr, 138.0);
                                    });
                                });
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.add_space(2.0);
                                let mut led_word = word_at(address_edit, &data);
                                for k in 0..16u16 {
                                    let on = (led_word >> k) & 1 == 1;
                                    if ewb_led(ui, on).clicked() {
                                        led_word ^= 1 << k;
                                        data.insert(address_edit, led_word);
                                    }
                                    ui.add_space(1.0);
                                }
                            });
                        });
                });
            });

        self.wordgen.open = open;
        self.wordgen.pos = pos;
        self.wordgen.address_edit = address_edit;
        self.wordgen.current_addr = current_addr;
        self.wordgen.initial = initial;
        self.wordgen.final_word = final_word;
        self.wordgen.edit_text = edit_text;
        self.wordgen.initial_text = initial_text;
        self.wordgen.final_text = final_text;
        self.wordgen.data = data;
        self.wordgen.freq = freq;
        self.wordgen.cycle = cycle;
        self.wordgen.burst = burst;
        self.wordgen.external_trigger = external_trigger;
        self.wordgen.auto_pos = auto_pos;

        match action {
            Some(1) => {
                self.wordgen_step();
                self.status = format!("Word Generator: step to {:04X}", self.wordgen.current_addr);
            }
            Some(2) => {
                self.logic_analyzer.history.clear();
                self.wordgen_burst();
                self.status = format!("Word Generator: burst {:04X}..{:04X}", self.wordgen.initial, self.wordgen.final_word);
            }
            Some(3) => {
                self.wordgen_pattern_reset();
            }
            Some(4) => {
                self.wordgen.cycle = true;
                self.wordgen.cycle_last = 0.0;
                self.logic_analyzer.history.clear();
                self.run_digital_silent();
            }
            _ => {}
        }
        if self.wordgen.cycle {
            let now = ctx.input(|i| i.time);
            if now - self.wordgen.cycle_last >= 0.20 {
                self.wordgen.cycle_last = now;
                self.wordgen_step();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }

    fn show_logic_analyzer(&mut self, ctx: &egui::Context) {
        if !self.logic_analyzer.open {
            return;
        }
        let mut open = self.logic_analyzer.open;
        let mut pos = self.logic_analyzer.pos;
        let history = self.logic_analyzer.history.clone();
        let mut auto_pos = self.logic_analyzer.auto_pos;
        let mut action: Option<u8> = None; // 1 stop, 2 reset, 3 run
        if auto_pos {
            let screen = ctx.input(|i| i.screen_rect());
            pos = Pos2::new(
                (screen.width() - 560.0)
                    .max(8.0)
                    .min((screen.width() - 550.0).max(8.0)),
                (screen.height() - 500.0)
                    .max(56.0)
                    .min((screen.height() - 470.0).max(56.0)),
            );
        }

        egui::Window::new("ewb_logic_analyzer")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .frame(
                Frame::default()
                    .fill(EWB_SILVER)
                    .stroke(Stroke::new(1.5_f32, EWB_DARK))
                    .corner_radius(0)
                    .inner_margin(Margin::same(0)),
            )
            .show(ctx, |ui| {
                classic_scope(ui, |ui| {
                    if ewb_titlebar(ui, "Logic Analyzer", &mut pos, &mut open) {
                        auto_pos = false;
                    }
                    Frame::default()
                        .fill(EWB_SILVER)
                        .inner_margin(Margin::symmetric(7, 6))
                        .show(ui, |ui| {
                            ui.set_width(520.0);
                            let (rect, _) = ui.allocate_exact_size(vec2(520.0, 286.0), Sense::hover());
                            let p = ui.painter_at(rect);
                            p.rect_filled(rect, 0.0, EWB_SILVER);
                            p.rect_stroke(rect, 0.0, Stroke::new(1.0_f32, EWB_DARK), StrokeKind::Inside);
                            let grid = Rect::from_min_max(
                                pos2(rect.left() + 32.0, rect.top() + 19.0),
                                pos2(rect.right() - 10.0, rect.bottom() - 8.0),
                            );
                            p.rect_filled(grid, 0.0, Color32::WHITE);
                            p.rect_stroke(grid, 0.0, Stroke::new(1.0_f32, Color32::BLACK), StrokeKind::Inside);
                            let row_h = grid.height() / 16.0;
                            for k in 0..16usize {
                                let y = grid.top() + (k as f32 + 0.5) * row_h;
                                let mut x = grid.left() + 8.0;
                                while x < grid.right() - 6.0 {
                                    p.line_segment(
                                        [pos2(x, y), pos2((x + 2.0).min(grid.right() - 4.0), y)],
                                        Stroke::new(1.0_f32, Color32::from_rgb(130, 130, 130)),
                                    );
                                    x += 5.0;
                                }
                                let c = pos2(rect.left() + 14.0, y);
                                p.circle(c, 6.0, Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK));
                            }
                            // Draw captured digital waveforms.
                            if !history.is_empty() {
                                let n = history.len();
                                let x0 = grid.left() + 8.0;
                                let usable = grid.width() - 16.0;
                                let sw = (usable / n as f32).clamp(1.0, 22.0);
                                let trace_col = Color32::BLACK;
                                for k in 0..16usize {
                                    let row_y = grid.top() + (k as f32 + 0.5) * row_h;
                                    let hi = row_y - row_h * 0.30;
                                    let lo = row_y + row_h * 0.30;
                                    let mut prev: Option<bool> = None;
                                    for i in 0..n {
                                        let Some(val) = history[i][k] else {
                                            prev = None;
                                            continue;
                                        };
                                        let xa = x0 + i as f32 * sw;
                                        let xb = xa + sw;
                                        let y = if val { hi } else { lo };
                                        p.line_segment([pos2(xa, y), pos2(xb, y)], Stroke::new(1.3_f32, trace_col));
                                        if let Some(pv) = prev {
                                            if pv != val {
                                                p.line_segment(
                                                    [pos2(xa, hi), pos2(xa, lo)],
                                                    Stroke::new(1.3_f32, trace_col),
                                                );
                                            }
                                        } else {
                                            p.line_segment(
                                                [pos2(xa, hi), pos2(xa, lo)],
                                                Stroke::new(1.3_f32, trace_col),
                                            );
                                        }
                                        prev = Some(val);
                                    }
                                }
                            }
                            // red / blue vertical cursors with triangle markers
                            let xr = grid.left() + 3.0;
                            let xb = grid.right() - 3.0;
                            p.line_segment([pos2(xr, grid.top()), pos2(xr, grid.bottom())], Stroke::new(1.4_f32, Color32::from_rgb(255, 0, 0)));
                            p.line_segment([pos2(xb, grid.top()), pos2(xb, grid.bottom())], Stroke::new(1.4_f32, Color32::from_rgb(0, 0, 255)));
                            for (x, col) in [(xr, Color32::from_rgb(255, 0, 0)), (xb, Color32::from_rgb(0, 0, 255))] {
                                p.add(Shape::convex_polygon(
                                    vec![pos2(x - 4.0, grid.top() - 8.0), pos2(x + 4.0, grid.top() - 8.0), pos2(x, grid.top() - 1.0)],
                                    col,
                                    Stroke::NONE,
                                ));
                            }
                            let sb = Rect::from_min_size(pos2(rect.left() + 4.0, rect.bottom() - 6.0), vec2(rect.width() - 8.0, 10.0));
                            p.rect_filled(sb, 0.0, Color32::WHITE);
                            p.rect_stroke(sb, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(100, 100, 100)), StrokeKind::Inside);
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    if ewb_button(ui, "Stop", false, 48.0).clicked() { action = Some(1); }
                                    if ewb_button(ui, "Reset", false, 48.0).clicked() { action = Some(2); }
                                    if ewb_button(ui, "Run", false, 48.0).clicked() { action = Some(3); }
                                });
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(4.0, 1.0);
                                    ui.horizontal(|ui| {
                                        ui.add_sized([28.0, 16.0], egui::Label::new(RichText::new("T1").size(11.0).color(Color32::BLACK)));
                                        ewb_static_field(ui, "0.0000 s", 78.0);
                                        ewb_static_field(ui, "0000", 46.0);
                                    });
                                    ui.horizontal(|ui| {
                                        ui.add_sized([28.0, 15.0], egui::Label::new(RichText::new("T2").size(10.5).color(Color32::BLACK)));
                                    });
                                    ui.horizontal(|ui| {
                                        ui.add_sized([28.0, 15.0], egui::Label::new(RichText::new("T2-T1").size(10.0).color(Color32::BLACK)));
                                    });
                                });
                                ui.add_space(6.0);
                                ewb_group(ui, "Clocks per division", 112.0, |ui| {
                                    ui.horizontal(|ui| {
                                        let mut v = "0".to_string();
                                        ewb_edit_field(ui, &mut v, 62.0);
                                        ui.label(RichText::new("↕").size(11.0).color(Color32::BLACK));
                                    });
                                });
                                ui.add_space(4.0);
                                ewb_group(ui, "Clock", 124.0, |ui| {
                                    ui.horizontal(|ui| {
                                        if ewb_button(ui, "Set...", false, 48.0).clicked() {}
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("External").size(10.5).color(Color32::BLACK));
                                        ewb_radio(ui, false);
                                        ui.label(RichText::new("Qualifier").size(10.5).color(Color32::BLACK));
                                        ewb_radio(ui, false);
                                    });
                                });
                                ui.add_space(4.0);
                                ewb_group(ui, "Trigger", 88.0, |ui| {
                                    if ewb_button(ui, "Set...", false, 48.0).clicked() {}
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Qualifier").size(10.5).color(Color32::BLACK));
                                        ewb_radio(ui, false);
                                    });
                                });
                            });
                            ui.add_space(5.0);
                        });
                });
            });
        self.logic_analyzer.open = open;
        self.logic_analyzer.pos = pos;
        self.logic_analyzer.auto_pos = auto_pos;
        match action {
            Some(1) => {
                self.wordgen.cycle = false;
            }
            Some(2) => {
                self.logic_analyzer.history.clear();
                self.wordgen.current_addr = self.wordgen.initial;
                self.run_digital_silent();
            }
            Some(3) => {
                self.logic_analyzer.history.clear();
                self.wordgen.cycle = false;
                if self.wordgen.element.is_some() {
                    self.wordgen_burst();
                } else {
                    // No Word Generator: capture a single snapshot.
                    self.sim.mode = SimMode::Digital;
                    if let Some(sch) = self.doc.as_ref().map(|d| d.schematic.clone()) {
                        run_simulation(&mut self.sim, Some(&sch));
                        self.capture_la_snapshot();
                    }
                }
                self.status = "Logic Analyzer: captured digital waveforms".into();
            }
            _ => {}
        }
    }

    fn show_component_props(&mut self, ctx: &egui::Context) {
        let Some(mut props) = self.component_props.take() else { return };
        let comp = match self.doc.as_ref().and_then(|d| d.schematic.element(props.comp_id).cloned()) {
            Some(c) => c,
            None => return,
        };
        let mut keep_open = true;
        let mut apply = false;
        egui::Window::new("Component properties")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · #{}",
                        comp.type_name(),
                        comp.id
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(4.0);
                egui::Grid::new("props_basic")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Reference:").color(MUTED));
                        ui.add(
                            egui::TextEdit::singleline(&mut props.ref_id).desired_width(150.0),
                        );
                        ui.end_row();
                        ui.label(RichText::new("Label:").color(MUTED));
                        ui.add(
                            egui::TextEdit::singleline(&mut props.label).desired_width(150.0),
                        );
                        ui.end_row();
                        if !matches!(comp.kind, ElementKind::Instrument(_)) {
                            ui.label(RichText::new("Model:").color(MUTED));
                            ui.add(
                                egui::TextEdit::singleline(&mut props.model_name)
                                    .desired_width(150.0),
                            );
                            ui.end_row();
                        }
                    });
                ui.separator();
                let mut shown = false;
                if let ElementKind::Builtin(pn) = comp.kind {
                    match pn {
                        1 => {
                            if props.values.is_empty() { props.values.push(1.0); }
                            if props.model_units.is_empty() { props.model_units.push(0); }
                            shown = true;
                            value_drag(ui, "Resistance:", &mut props.values[0]);
                            unit_combo(ui, "r_unit", &mut props.model_units[0], UNIT_R);
                        }
                        3 => {
                            if props.values.is_empty() { props.values.push(1.0); }
                            if props.model_units.is_empty() { props.model_units.push(2); }
                            shown = true;
                            value_drag(ui, "Capacitance:", &mut props.values[0]);
                            unit_combo(ui, "c_unit", &mut props.model_units[0], UNIT_C);
                        }
                        6 => {
                            if props.values.is_empty() { props.values.push(1.0); }
                            if props.model_units.is_empty() { props.model_units.push(0); }
                            shown = true;
                            value_drag(ui, "Inductance:", &mut props.values[0]);
                            unit_combo(ui, "l_unit", &mut props.model_units[0], UNIT_L);
                        }
                        2 => {
                            if props.values.is_empty() { props.values.push(12.0); }
                            if props.model_units.is_empty() { props.model_units.push(2); }
                            shown = true;
                            value_drag(ui, "Voltage:", &mut props.values[0]);
                            unit_combo(ui, "v_unit", &mut props.model_units[0], UNIT_V);
                        }
                        0 | 7 => {
                            while props.values.len() < 3 { props.values.push(0.0); }
                            while props.model_units.len() < 2 { props.model_units.push(0); }
                            shown = true;
                            if pn == 0 {
                                value_drag(ui, "Amplitude:", &mut props.values[0]);
                                unit_combo(ui, "acv_unit", &mut props.model_units[0], UNIT_V);
                            } else {
                                value_drag(ui, "Amplitude:", &mut props.values[0]);
                                unit_combo(ui, "aci_unit", &mut props.model_units[0], UNIT_I);
                            }
                            value_drag(ui, "Frequency:", &mut props.values[1]);
                            unit_combo(ui, "freq_unit", &mut props.model_units[1], UNIT_F);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Phase:").color(MUTED));
                                ui.add(egui::DragValue::new(&mut props.values[2]).speed(1.0));
                                ui.label("°");
                            });
                        }
                        10 => {
                            if props.values.is_empty() { props.values.push(0.001); }
                            if props.model_units.is_empty() { props.model_units.push(1); }
                            shown = true;
                            value_drag(ui, "Current:", &mut props.values[0]);
                            unit_combo(ui, "i_unit", &mut props.model_units[0], UNIT_I);
                        }
                        18 => {
                            while props.values.len() < 2 { props.values.push(0.0); }
                            shown = true;
                            value_drag(ui, "Rated voltage (V):", &mut props.values[0]);
                            value_drag(ui, "Power (W):", &mut props.values[1]);
                        }
                        8 | 9 | 38 | 39 => {}
                        _ => {
                            if !props.values.is_empty() {
                                shown = true;
                                for (i, v) in props.values.iter_mut().enumerate().take(4) {
                                    value_drag(ui, &format!("Value {}:", i + 1), v);
                                }
                            }
                        }
                    }
                } else if matches!(comp.kind, ElementKind::External { .. }) {
                    if !props.values.is_empty() {
                        shown = true;
                        for (i, v) in props.values.iter_mut().enumerate() {
                            value_drag(ui, &format!("Value {}:", i + 1), v);
                        }
                    }
                }
                if !shown {
                    ui.label(
                        RichText::new("No editable electrical value for this component.")
                            .size(11.5)
                            .color(MUTED),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("  Apply  ").color(Color32::from_rgb(8, 22, 36)),
                            )
                            .fill(ACCENT)
                            .stroke(Stroke::NONE)
                            .corner_radius(6),
                        )
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });
        if apply {
            if let Some(doc) = &mut self.doc {
                if props.comp_id < doc.schematic.components.len() {
                    self.undo_stack.push(doc.schematic.clone());
                    self.redo_stack.clear();
                    doc.modified = true;
                    if let Some(c) = doc.schematic.components.get_mut(props.comp_id) {
                        c.ref_id = props.ref_id.trim().to_string();
                        c.label = if props.label.trim().is_empty() {
                            None
                        } else {
                            Some(props.label.trim().to_string())
                        };
                        c.model_name = props.model_name.trim().to_string();
                        c.values = props.values.clone();
                        c.model_units = props.model_units.clone();
                    }
                    doc.nets = doc.schematic.nets();
                    let new_ref = doc
                        .schematic
                        .element(props.comp_id)
                        .map(|c| c.ref_id.clone())
                        .unwrap_or_default();
                    self.status = format!("Updated {new_ref}");
                }
            }
            keep_open = false;
        }
        if keep_open {
            self.component_props = Some(props);
        }
    }

    fn show_help(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let mut open = self.help_open;
        egui::Window::new("ElectricCraft — краткая справка")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([640.0, 600.0])
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(RichText::new("Редактор").size(15.0).strong().color(TEXT));
                    for line in [
                        "• Палитра сверху: выбери группу, затем компонент -> клик по листу ставит его (R — поворот призрака, Esc/ПКМ — выход).",
                        "• Select: клик — выбор, перетаскивание компонента — перемещение по сетке 10, стрелки — сдвиг на 10, R — поворот 90°, Del — удалить.",
                        "• Wire (W): клик по выводу первого компонента, затем по выводу второго.",
                        "• Двойной клик по компоненту в Select — свойства (Reference, номинал, единицы, Model).",
                        "• Двойной клик по Word Generator или Logic Analyzer открывает их приборные окна в стиле EWB: Initial..Final задают диапазон слов, Step/Burst/Cycle прогоняют последовательность, а Logic Analyzer (кнопка Run/Reset или шаги Word Generator) рисует временные диаграммы каналов; LED-биты и HEX правят слово по адресу Edit.",
                        "• Выделенный компонент подсвечивается красным контуром (без заливки), как в EWB; на листе скрыты служебные NODE-маркеры.",
                        "• Двойной клик по проводу — палитра цветов: 10 базовых + Custom (любой цвет).",
                        "• Ctrl+Z / Ctrl+Y — undo/redo; Ctrl+S — сохранить (.ecsch); Ctrl+E / Export .ewb — экспорт в формат EWB 5.12.",
                        "• Open (O) — диалог файлов; можно перетаскивать .ewb/.ecsch прямо в окно.",
                    ] { ui.label(RichText::new(line).size(12.5).color(MUTED)); }
                    ui.add_space(8.0);
                    ui.label(RichText::new("Симулятор").size(15.0).strong().color(TEXT));
                    for line in [
                        "• Кнопка Simulate: режимы DC operating point, Transient, Digital logic.",
                        "• Transient: задай dt и tstop, при необходимости UIC (нулевые начальные условия); трассы включаются галочками над графиком.",
                        "• Переключатели Switches замыкаются галочками; входы Word Generator в цифровом режиме задаются галочками.",
                        "• Поддерживаются: R, L, C, батареи/DC и синусоидальные источники, диоды/LED/стабилитроны, NPN/PNP, идеальные ОУ, лампы, предохранители, вольтметр/амперметр; цифровые NOT/NAND/AND/OR/NOR/XOR/XNOR, ProbeR/ProbeB/Volt, Logic Analyzer.",
                        "• Пока не моделируются: макроблоки ANALOG:* (555, макромодели ОУ), MOSFET/JFET, управляемые источники, последовательностные DIGITAL-ячейки (триггеры, сумматоры) — они дают предупреждение.",
                    ] { ui.label(RichText::new(line).size(12.5).color(MUTED)); }
                    ui.add_space(8.0);
                    ui.label(RichText::new("Что попробовать").size(15.0).strong().color(TEXT));
                    for line in [
                        "1) New -> поставь Battery, два Resistor и Ground, соедини Wire'ом, двойным кликом задай 10 В и 1 кОм -> Simulate -> DC: средний узел 5 В.",
                        "2) Открой samples/rc_lowpass.ecsch -> Simulate -> Transient (dt 1e-5, tstop 0.004) -> синус на входе и сглаженный на C.",
                        "3) Открой labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb -> Simulate -> Digital -> переключай входы Word Generator и смотри выходы.",
                        "4) Открой EWB512/CIRCUITS/555-1.ewb — посмотри импорт и цвета проводов (555 — макроблок, в аналоговом режиме будет предупреждение).",
                    ] { ui.label(RichText::new(line).size(12.5).color(MUTED)); }
                    ui.add_space(8.0);
                    ui.label(RichText::new("Масштаб — колесо мыши к курсору; панорама — перетаскивание пустого места или средней кнопкой; Fit/F — вписать, Grid/G — сетка, Browser/B — панель компонентов.").size(11.5).color(MUTED));
                });
            });
        self.help_open = open;
    }

    fn show_save_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut sd) = self.save_dialog.take() else { return };
        let mut keep_open = true;
        let mut save_clicked = false;
        egui::Window::new("Save schematic")
            .collapsible(false)
            .resizable(true)
            .default_size([640.0, 440.0])
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Format:").color(MUTED));
                    let old_format = sd.format;
                    ui.radio_value(&mut sd.format, SaveFormat::Ecsch, "ElectricCraft (.ecsch)");
                    ui.radio_value(&mut sd.format, SaveFormat::Ewb, "Electronics Workbench 5 (.ewb)");
                    if sd.format != old_format {
                        let new_ext = match sd.format {
                            SaveFormat::Ecsch => "ecsch",
                            SaveFormat::Ewb => "ewb",
                        };
                        let current = sd.filename.trim().to_string();
                        let stem = match current.rsplit_once('.') {
                            Some((s, ext))
                                if ext.eq_ignore_ascii_case("ewb")
                                    || ext.eq_ignore_ascii_case("ecsch") =>
                            {
                                s.to_string()
                            }
                            _ => current,
                        };
                        let stem = if stem.is_empty() { "schematic".to_string() } else { stem };
                        sd.filename = format!("{stem}.{new_ext}");
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Up").clicked() {
                        if let Some(parent) = sd.dir.parent() {
                            sd.dir = parent.to_path_buf();
                            sd.path_edit = sd.dir.display().to_string();
                            let (entries, err) = list_entries(&sd.dir);
                            sd.entries = entries;
                            sd.error = err;
                        }
                    }
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut sd.path_edit)
                            .desired_width(430.0)
                            .font(TextStyle::Monospace),
                    );
                    let go = ui.button("Go").clicked()
                        || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if go {
                        let p = PathBuf::from(sd.path_edit.trim());
                        if p.is_dir() {
                            sd.dir = p;
                            sd.path_edit = sd.dir.display().to_string();
                            let (entries, err) = list_entries(&sd.dir);
                            sd.entries = entries;
                            sd.error = err;
                        } else {
                            sd.error = Some(format!("No such directory: {}", p.display()));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("File:").color(MUTED));
                    ui.add(
                        egui::TextEdit::singleline(&mut sd.filename)
                            .desired_width(360.0)
                            .font(TextStyle::Monospace),
                    );
                });
                if let Some(err) = &sd.error {
                    ui.label(RichText::new(err).color(ERR_RED).size(12.0));
                }
                ui.separator();
                let mut nav: Option<PathBuf> = None;
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(230.0)
                    .show(ui, |ui| {
                        for (i, e) in sd.entries.iter().enumerate() {
                            if !e.is_dir {
                                continue;
                            }
                            let resp = ui
                                .push_id(i, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("DIR")
                                                .monospace()
                                                .size(10.5)
                                                .color(AMBER)
                                                .strong(),
                                        );
                                        ui.add(
                                            egui::Button::new(
                                                RichText::new(&e.name).size(13.0).color(TEXT),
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
                                nav = Some(e.path.clone());
                            }
                        }
                    });
                if let Some(dir) = nav {
                    sd.dir = dir;
                    sd.path_edit = sd.dir.display().to_string();
                    let (entries, err) = list_entries(&sd.dir);
                    sd.entries = entries;
                    sd.error = err;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let label = match sd.format {
                        SaveFormat::Ecsch => "Save project",
                        SaveFormat::Ewb => "Export .ewb",
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(format!("  {label}  ")).color(Color32::from_rgb(8, 22, 36)))
                                .fill(ACCENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(6),
                        )
                        .clicked()
                    {
                        save_clicked = true;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });
        if save_clicked {
            match self.perform_save(&sd) {
                Ok(path) => {
                    self.status = format!("Saved {}", path.display());
                    self.error = None;
                    keep_open = false;
                }
                Err(e) => {
                    sd.error = Some(e);
                }
            }
        }
        if keep_open {
            self.save_dialog = Some(sd);
        }
    }
}

// ───────────────────────────── helpers ─────────────────────────────

fn run_simulation(sim: &mut SimPanel, sch_opt: Option<&Schematic>) {
    let Some(sch) = sch_opt else {
        sim.result = Some(SimOutput::Error("No schematic loaded".into()));
        return;
    };
    let opts = sim.options();
    let circuit = build_circuit(sch, &opts);
    sim.switches = circuit.switches.clone();
    sim.input_pins = digital_input_pins(sch);
    for pin in &sim.input_pins {
        sim.digital_inputs
            .entry((pin.element, pin.pin))
            .or_insert(false);
    }
    sim.node_names = circuit.node_names.clone();
    let result: Result<SimOutput, String> = match sim.mode {
        SimMode::Dc => solve_dc(&circuit, &opts)
            .map(SimOutput::Dc)
            .map_err(|e| e.to_string()),
        SimMode::Tran => solve_transient(&circuit, &opts)
            .map(SimOutput::Tran)
            .map_err(|e| e.to_string()),
        SimMode::Digital => simulate_digital(sch, &opts)
            .map(SimOutput::Digital)
            .map_err(|e| e.to_string()),
    };
    match result {
        Ok(out) => {
            if let SimOutput::Tran(t) = &out {
                let mut show = vec![false; t.node_voltages.len()];
                let mut count = 0usize;
                for (n, trace) in t.node_voltages.iter().enumerate() {
                    if n == 0 {
                        continue;
                    }
                    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                    for &v in trace {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                    if (hi - lo).abs() > 1e-9 {
                        show[n] = true;
                        count += 1;
                        if count >= 8 {
                            break;
                        }
                    }
                }
                if count == 0 {
                    for f in show.iter_mut().skip(1).take(3) {
                        *f = true;
                    }
                }
                sim.show_traces = show;
            } else {
                sim.show_traces.clear();
            }
            sim.result = Some(out);
        }
        Err(e) => sim.result = Some(SimOutput::Error(e)),
    }
}

fn sim_warnings(ui: &mut Ui, warnings: &[String]) {
    Frame::default()
        .fill(Color32::from_rgba_unmultiplied(251, 191, 36, 18))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(251, 191, 36, 90)))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.label(RichText::new("Warnings").size(11.5).color(AMBER).strong());
            for w in warnings.iter().take(8) {
                ui.label(RichText::new(format!("• {w}")).size(11.0).color(MUTED));
            }
            if warnings.len() > 8 {
                ui.label(
                    RichText::new(format!("… and {} more", warnings.len() - 8))
                        .size(11.0)
                        .color(MUTED),
                );
            }
        });
    ui.add_space(4.0);
}

fn trace_color(n: usize) -> Color32 {
    const COLORS: [Color32; 9] = [
        Color32::from_rgb(56, 189, 248),
        Color32::from_rgb(248, 113, 113),
        Color32::from_rgb(52, 211, 153),
        Color32::from_rgb(251, 191, 36),
        Color32::from_rgb(244, 114, 182),
        Color32::from_rgb(167, 139, 250),
        Color32::from_rgb(251, 146, 60),
        Color32::from_rgb(45, 212, 191),
        Color32::from_rgb(250, 204, 21),
    ];
    COLORS[n % COLORS.len()]
}

fn draw_tran_panel(
    ui: &mut Ui,
    res: &TranResult,
    show: &mut Vec<bool>,
    names: &[String],
) {
    if show.len() != res.node_voltages.len() {
        show.resize(res.node_voltages.len(), false);
    }
    if !res.warnings.is_empty() {
        sim_warnings(ui, &res.warnings);
    }
    if res.node_voltages.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Traces:").size(11.5).color(MUTED));
            for n in 1..res.node_voltages.len() {
                let label = names.get(n).cloned().unwrap_or_else(|| format!("N{n}"));
                let col = trace_color(n);
                let color = if show[n] { col } else { MUTED };
                ui.checkbox(&mut show[n], RichText::new(label).size(11.5).color(color));
            }
        });
    } else {
        ui.label(RichText::new("No non-ground nodes.").color(MUTED));
    }
    ui.add_space(4.0);
    let height = 250.0f32;
    let width = ui.available_width().max(240.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(15, 20, 28));
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, BORDER),
        StrokeKind::Inside,
    );
    let plot = Rect::from_min_max(
        pos2(rect.left() + 58.0, rect.top() + 12.0),
        pos2(rect.right() - 12.0, rect.bottom() - 28.0),
    );
    let t_end = res.time.last().copied().unwrap_or(1.0).max(1e-30);
    let selected: Vec<usize> = (1..res.node_voltages.len())
        .filter(|&n| show[n])
        .collect();
    let (mut ymin, mut ymax) = (f64::INFINITY, f64::NEG_INFINITY);
    for &n in &selected {
        for &v in &res.node_voltages[n] {
            ymin = ymin.min(v);
            ymax = ymax.max(v);
        }
    }
    if !ymin.is_finite() {
        ymin = -1.0;
        ymax = 1.0;
    }
    if (ymax - ymin).abs() < 1e-12 {
        ymin -= 1.0;
        ymax += 1.0;
    } else {
        let pad = (ymax - ymin) * 0.08;
        ymin -= pad;
        ymax += pad;
    }
    let map = |t: f64, v: f64| -> Pos2 {
        let x = plot.left() + (t / t_end) as f32 * plot.width();
        let y = plot.bottom() - ((v - ymin) / (ymax - ymin)) as f32 * plot.height();
        pos2(x, y)
    };
    let grid_col = Color32::from_rgb(34, 43, 56);
    for i in 0..=4 {
        let frac = i as f64 / 4.0;
        let v = ymin + (ymax - ymin) * frac;
        let y = plot.bottom() - frac as f32 * plot.height();
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0_f32, grid_col),
        );
        painter.text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{v:.3}"),
            FontId::monospace(10.0),
            MUTED,
        );
        let t = t_end * frac;
        let x = plot.left() + frac as f32 * plot.width();
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0_f32, grid_col),
        );
        painter.text(
            pos2(x, plot.bottom() + 6.0),
            Align2::CENTER_TOP,
            format!("{t:.4}"),
            FontId::monospace(10.0),
            MUTED,
        );
    }
    // Zero line.
    if ymin < 0.0 && ymax > 0.0 {
        let y0 = map(0.0, 0.0).y;
        painter.line_segment(
            [pos2(plot.left(), y0), pos2(plot.right(), y0)],
            Stroke::new(1.0_f32, Color32::from_rgb(62, 76, 96)),
        );
    }
    for &n in &selected {
        let col = trace_color(n);
        let pts: Vec<Pos2> = res
            .time
            .iter()
            .zip(res.node_voltages[n].iter())
            .map(|(&t, &v)| map(t, v))
            .collect();
        if pts.len() >= 2 {
            painter.add(Shape::line(pts, Stroke::new(1.7_f32, col)));
        }
    }
    painter.text(
        pos2(rect.right() - 10.0, rect.bottom() - 6.0),
        Align2::RIGHT_BOTTOM,
        "t, s",
        FontId::monospace(10.0),
        MUTED,
    );
    painter.text(
        pos2(rect.left() + 8.0, rect.top() + 4.0),
        Align2::LEFT_TOP,
        "V",
        FontId::monospace(10.0),
        MUTED,
    );
    if selected.is_empty() {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Select a trace above",
            FontId::proportional(13.0),
            MUTED,
        );
    }
    ui.add_space(6.0);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height(130.0)
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "Transient: {} steps, max Newton iterations {}",
                    res.steps, res.iterations
                ))
                .size(11.5)
                .color(MUTED),
            );
            if !res.meters.is_empty() {
                for m in &res.meters {
                    let min = m.values.iter().cloned().fold(f64::INFINITY, f64::min);
                    let max = m.values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                    let unit = match m.kind {
                        ec_sim::MeterKind::Voltage => "V",
                        ec_sim::MeterKind::Current => "A",
                    };
                    ui.label(
                        RichText::new(format!(
                            "meter {}: min {:.5} {unit}, max {:.5} {unit}",
                            m.ref_id, min, max
                        ))
                        .monospace()
                        .size(11.0)
                        .color(MUTED),
                    );
                }
            }
        });
}

const UNIT_R: &[(&str, i64)] = &[("Ω", 0), ("kΩ", 1), ("MΩ", 2), ("mΩ", 3)];
const UNIT_C: &[(&str, i64)] = &[("pF", 0), ("nF", 1), ("µF", 2), ("mF", 3)];
const UNIT_L: &[(&str, i64)] = &[("µH", 0), ("mH", 1), ("H", 2), ("nH", 3)];
const UNIT_V: &[(&str, i64)] = &[("µV", 0), ("mV", 1), ("V", 2), ("kV", 3)];
const UNIT_I: &[(&str, i64)] = &[("µA", 0), ("mA", 1), ("A", 2), ("kA", 3)];
const UNIT_F: &[(&str, i64)] = &[("Hz", 0), ("kHz", 1), ("MHz", 2), ("GHz", 3)];

fn value_drag(ui: &mut Ui, label: &str, value: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(MUTED));
        ui.add(egui::DragValue::new(value).speed(0.01).max_decimals(6));
    });
}

fn unit_combo(ui: &mut Ui, id: &str, code: &mut i64, options: &[(&str, i64)]) {
    let current = options
        .iter()
        .find(|(_, c)| c == code)
        .map(|(n, _)| *n)
        .unwrap_or("?");
    ui.horizontal(|ui| {
        ui.label(RichText::new("Unit:").color(MUTED));
        egui::ComboBox::from_id_salt(id)
            .selected_text(current)
            .width(72.0)
            .show_ui(ui, |ui| {
                for (name, c) in options {
                    ui.selectable_value(code, *c, *name);
                }
            });
    });
}

fn classic_scope<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.override_text_color = Some(Color32::BLACK);
        v.extreme_bg_color = Color32::WHITE;
        v.panel_fill = EWB_SILVER;
        v.window_fill = EWB_SILVER;
        v.widgets.inactive.bg_fill = EWB_SILVER;
        v.widgets.inactive.weak_bg_fill = EWB_SILVER;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::BLACK);
        v.widgets.hovered.bg_fill = Color32::from_rgb(224, 224, 224);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(224, 224, 224);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::BLACK);
        v.widgets.active.bg_fill = Color32::from_rgb(150, 150, 150);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(150, 150, 150);
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::BLACK);
        v.selection.bg_fill = Color32::from_rgb(0, 0, 128);
        v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        v.window_stroke = Stroke::new(1.0_f32, EWB_DARK);
        v.window_corner_radius = CornerRadius::same(0);
        ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
        ui.spacing_mut().button_padding = vec2(4.0, 2.0);
        f(ui)
    })
    .inner
}

fn ewb_titlebar(ui: &mut Ui, title: &str, pos: &mut Pos2, open: &mut bool) -> bool {
    let width = (ui.available_width()).max(200.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click_and_drag());
    let drag_id = ui.id().with(("ewb_title_drag", title));
    let resp = ui.interact(rect, drag_id, Sense::click_and_drag());
    let dragged = resp.dragged();
    if dragged {
        let d = resp.drag_delta();
        pos.x += d.x;
        pos.y += d.y;
    }
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, EWB_GRAY);
    p.rect_filled(
        Rect::from_min_size(rect.min + vec2(6.0, 7.0), vec2(4.0, 6.0)),
        0.0,
        Color32::from_rgb(255, 0, 0),
    );
    p.rect_stroke(
        Rect::from_min_size(rect.min + vec2(5.0, 8.0), vec2(6.0, 7.0)),
        0.0,
        Stroke::new(1.0_f32, Color32::from_rgb(64, 64, 64)),
        StrokeKind::Inside,
    );
    p.text(
        rect.min + vec2(18.0, 3.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(13.0),
        Color32::WHITE,
    );
    let xr = Rect::from_min_size(pos2(rect.right() - 22.0, rect.top() + 3.0), vec2(17.0, 16.0));
    let xresp = ui.interact(xr, ui.id().with(("ewb_title_close", title)), Sense::click());
    p.rect_filled(xr, 0.0, EWB_SILVER);
    p.rect_stroke(
        xr,
        0.0,
        Stroke::new(1.0_f32, EWB_DARK),
        StrokeKind::Inside,
    );
    p.line_segment(
        [xr.min + vec2(4.0, 4.0), xr.max - vec2(4.0, 4.0)],
        Stroke::new(1.5_f32, Color32::BLACK),
    );
    p.line_segment(
        [pos2(xr.max.x - 4.0, xr.min.y + 4.0), pos2(xr.min.x + 4.0, xr.max.y - 4.0)],
        Stroke::new(1.5_f32, Color32::BLACK),
    );
    if xresp.clicked() {
        *open = false;
    }
    dragged
}

fn ewb_group<R>(ui: &mut Ui, title: &str, min_width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::default()
        .fill(EWB_SILVER)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(100, 100, 100)))
        .corner_radius(0)
        .inner_margin(Margin {
            left: 6,
            right: 6,
            top: 9,
            bottom: 5,
        });
    let resp = frame.show(ui, |ui| {
        ui.set_min_width(min_width);
        ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
        add(ui)
    });
    let r = resp.response.rect;
    let galley = ui
        .painter()
        .layout_no_wrap(title.to_string(), FontId::proportional(11.0), Color32::BLACK);
    let size = galley.size();
    let tr = Rect::from_min_size(pos2(r.left() + 7.0, r.top() - 7.0), size + vec2(4.0, 0.0));
    ui.painter().rect_filled(tr, 0.0, EWB_SILVER);
    ui.painter()
        .galley(tr.min + vec2(2.0, 0.0), galley, Color32::BLACK);
    resp.inner
}

fn ewb_button(ui: &mut Ui, label: &str, active: bool, width: f32) -> egui::Response {
    let (fill, text_col) = if active {
        (Color32::from_rgb(40, 40, 40), Color32::WHITE)
    } else {
        (EWB_SILVER, Color32::BLACK)
    };
    ui.add_sized(
        [width, 19.0],
        egui::Button::new(RichText::new(label).size(11.0).color(text_col))
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(70, 70, 70)))
            .corner_radius(0),
    )
}

fn ewb_static_field(ui: &mut Ui, text: &str, width: f32) -> egui::Response {
    Frame::default()
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(90, 90, 90)))
        .corner_radius(0)
        .inner_margin(Margin::symmetric(4, 1))
        .show(ui, |ui| {
            ui.add_sized(
                [width, 16.0],
                egui::Label::new(
                    RichText::new(text)
                        .monospace()
                        .size(11.5)
                        .color(Color32::BLACK),
                ),
            );
        })
        .response
}

fn ewb_edit_field(ui: &mut Ui, text: &mut String, width: f32) -> egui::Response {
    Frame::default()
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(90, 90, 90)))
        .corner_radius(0)
        .inner_margin(Margin::symmetric(3, 1))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .desired_width(width)
                    .font(FontId::monospace(12.0))
                    .frame(false)
                    .text_color(Color32::BLACK),
            )
        })
        .inner
}

fn ewb_wave_button(ui: &mut Ui, sine: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 19.0), Sense::click());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, EWB_SILVER);
    p.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0_f32, Color32::from_rgb(70, 70, 70)),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(4.0);
    let mut pts = Vec::new();
    for i in 0..=12 {
        let t = i as f32 / 12.0;
        let x = inner.left() + inner.width() * t;
        let y = if sine {
            inner.center().y - (t * std::f32::consts::TAU).sin() * inner.height() * 0.4
        } else if (i / 3) % 2 == 0 {
            inner.top() + 1.0
        } else {
            inner.bottom() - 1.0
        };
        pts.push(pos2(x, y));
    }
    p.add(Shape::line(pts, Stroke::new(1.0_f32, Color32::BLACK)));
    resp
}

fn ewb_led(ui: &mut Ui, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::click());
    let p = ui.painter_at(rect);
    let c = rect.center();
    p.circle(c, 5.8, if on { Color32::from_rgb(255, 40, 40) } else { Color32::WHITE }, Stroke::new(1.0_f32, Color32::BLACK));
    p.circle(rect.center() - vec2(1.6, 1.6), 1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 160), Stroke::NONE);
    resp
}

fn ewb_radio(ui: &mut Ui, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
    let p = ui.painter_at(rect);
    let c = rect.center();
    p.circle(c, 5.8, Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK));
    if on {
        p.circle(c, 2.8, Color32::BLACK, Stroke::NONE);
    } else {
        p.circle(c, 2.8, Color32::from_rgb(128, 128, 128), Stroke::NONE);
    }
    resp
}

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
        RichText::new("Open or create an Electronics Workbench schematic")
            .size(14.5)
            .color(Color32::from_rgb(80, 96, 118)),
    );
    child.add_space(6.0);
    child.label(
        RichText::new("Drop an .ewb / .ecsch file here, click Open, or press O")
            .size(12.5)
            .color(Color32::from_rgb(120, 134, 154)),
    );
    child.add_space(12.0);
    let btn = child.add(
        egui::Button::new(RichText::new("  Open file…  ").size(15.0).color(Color32::from_rgb(8, 22, 36)))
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
                    RichText::new(format!(
                        "{label}   ·   {}",
                        path.file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ))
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
        draw_grid_lines(painter, rect, xf, x0, x1, y0, y1, minor, GRID_MINOR, 1.0);
    }
    if major * xf.zoom >= 6.0 {
        draw_grid_lines(painter, rect, xf, x0, x1, y0, y1, major, GRID_MAJOR, 1.0);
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
) {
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

fn polyline_hit(pts: &[Point], w: Vec2, tol: f32) -> bool {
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

fn color_swatch(ui: &mut Ui, color: Color32, selected: bool, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let radius = CornerRadius::same(6);
    ui.painter().rect_filled(rect, radius, color);
    let border = if selected {
        ACCENT
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        BORDER
    };
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(if selected { 2.2_f32 } else { 1.0_f32 }, border),
        StrokeKind::Inside,
    );
    if selected {
        ui.painter().circle_filled(rect.center(), 3.2, Color32::WHITE);
    }
    resp.on_hover_text(tooltip)
}

fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26);
    Frame::default()
        .fill(fill)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110),
        ))
        .inner_margin(Margin::symmetric(6, 2))
        .corner_radius(10)
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(color).strong());
        });
}

fn palette_chip(
    ui: &mut Ui,
    label: &str,
    color: Color32,
    hint: &str,
    active: bool,
) -> egui::Response {
    let fill = if active { ACCENT_DIM } else { PANEL };
    let stroke = Stroke::new(1.0_f32, if active { ACCENT } else { BORDER });
    let resp = ui
        .add(
            egui::Button::new(
                RichText::new(format!("   {label}"))
                    .size(12.0)
                    .color(if active { TEXT } else { TEXT }),
            )
            .fill(fill)
            .stroke(stroke)
            .corner_radius(6),
        )
        .on_hover_text(hint);
    let r = resp.rect;
    ui.painter()
        .circle_filled(Pos2::new(r.left() + 12.0, r.center().y), 2.6, color);
    resp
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Event;

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        install_style(&ctx);
        ctx
    }

    fn sample_file() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../EWB512/CIRCUITS/555-1.ewb")
    }

    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>, modifiers: egui::Modifiers) {
        use std::cell::Cell;
        thread_local! {
            static TEST_TIME: Cell<f64> = const { Cell::new(0.0) };
        }
        let t = TEST_TIME.with(|c| {
            let v = c.get() + 0.02;
            c.set(v);
            v
        });
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
            events,
            modifiers,
            focused: true,
            time: Some(t),
            ..Default::default()
        };
        let _ = ctx.run(input, |c| app.draw_app(c));
    }

    fn frame_plain(ctx: &egui::Context, app: &mut App) {
        frame(ctx, app, vec![], egui::Modifiers::NONE);
    }

    fn pointer_btn(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn key_ev(key: egui::Key, modifiers: egui::Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn click(ctx: &egui::Context, app: &mut App, pos: Pos2) {
        frame(ctx, app, vec![Event::PointerMoved(pos)], egui::Modifiers::NONE);
        frame(ctx, app, vec![pointer_btn(pos, true)], egui::Modifiers::NONE);
        frame(ctx, app, vec![pointer_btn(pos, false)], egui::Modifiers::NONE);
        // Let the click settle, layout recompute, and advance past the
        // double-click window so subsequent separate clicks stay single.
        for _ in 0..20 {
            frame_plain(ctx, app);
        }
    }

    fn xf_of(app: &App) -> Xf {
        let rect = app.canvas_rect.expect("canvas rect captured");
        Xf {
            origin: rect.center(),
            center: app.view.center,
            zoom: app.view.zoom,
        }
    }

    fn loaded_app(ctx: &egui::Context) -> App {
        let mut app = App::fresh(None);
        let path = sample_file();
        if !path.is_file() {
            eprintln!("skipping UI test: sample {} missing", path.display());
        }
        app.load_path(&path);
        for _ in 0..3 {
            frame_plain(ctx, &mut app);
        }
        app
    }

    #[test]
    fn ui_place_component_and_undo_redo() {
        let path = sample_file();
        if !path.is_file() {
            return;
        }
        let ctx = test_ctx();
        let mut app = loaded_app(&ctx);
        let n0 = app.doc.as_ref().unwrap().schematic.components.len();
        assert_eq!(n0, 21);
        assert!(app.canvas_rect.is_some());

        app.tool = Tool::Place(PaletteItem::Builtin(1));
        app.place_rotation = 0;
        let rect = app.canvas_rect.unwrap();
        let pos = rect.center() + Vec2::new(160.0, -140.0);
        let xf = xf_of(&app);
        let w = xf.world(pos);
        let expected = snap_point(Point::new(w.x.round() as i32, w.y.round() as i32));
        click(&ctx, &mut app, pos);

        {
            let doc = app.doc.as_ref().unwrap();
            assert_eq!(doc.schematic.components.len(), n0 + 1);
            let c = doc.schematic.components.last().unwrap();
            assert_eq!(c.ref_id, "R3");
            assert_eq!(c.position, expected);
            assert!(matches!(c.kind, ElementKind::Builtin(1)));
            assert!(doc.modified);
            assert_eq!(app.undo_stack.len(), 1);
            assert_eq!(app.selection, Some(Selection::Component(n0)));
        }

        // Ctrl+Z undoes the placement.
        let mut ctrl = egui::Modifiers::NONE;
        ctrl.ctrl = true;
        ctrl.command = true;
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Z, ctrl)], ctrl);
        frame_plain(&ctx, &mut app);
        {
            let doc = app.doc.as_ref().unwrap();
            assert_eq!(doc.schematic.components.len(), n0);
            assert_eq!(app.undo_stack.len(), 0);
            assert_eq!(app.redo_stack.len(), 1);
        }
        // Ctrl+Y redoes it.
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Y, ctrl)], ctrl);
        frame_plain(&ctx, &mut app);
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), n0 + 1);
        // And undo again for clean state.
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Z, ctrl)], ctrl);
        frame_plain(&ctx, &mut app);
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), n0);
    }

    #[test]
    fn ui_wire_tool_connects_pins() {
        let path = sample_file();
        if !path.is_file() {
            return;
        }
        let ctx = test_ctx();
        let mut app = loaded_app(&ctx);
        let n_wires = app.doc.as_ref().unwrap().schematic.wires.len();
        assert_eq!(n_wires, 20);

        // Pick two known pins on different elements: R1 pin0 and R2 pin0.
        let (a, b) = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            let (r1, r2) = (15usize, 16usize);
            let pa = sch.pin_position(r1, 0).unwrap();
            let pb = sch.pin_position(r2, 0).unwrap();
            (pa, pb)
        };
        let xf = xf_of(&app);
        let sa = xf.p(a);
        let sb = xf.p(b);

        // Arm Wire tool via the W shortcut.
        frame(&ctx, &mut app, vec![key_ev(egui::Key::W, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        assert_eq!(app.tool, Tool::Wire);

        click(&ctx, &mut app, sa);
        assert_eq!(app.wire_start, Some(Endpoint { element: 15, pin: 0 }));
        click(&ctx, &mut app, sb);

        let doc = app.doc.as_ref().unwrap();
        assert_eq!(doc.schematic.wires.len(), n_wires + 1);
        let w = doc.schematic.wires.last().unwrap();
        assert_eq!(w.from, Endpoint { element: 15, pin: 0 });
        assert_eq!(w.to, Endpoint { element: 16, pin: 0 });
        assert!(w.segments.is_some());
        assert!(doc.modified);
        assert_eq!(app.wire_start, None);
        assert!(doc.nets.len() <= 20);
        assert!(doc
            .nets
            .iter()
            .any(|n| n.pins.contains(&w.from) && n.pins.contains(&w.to)));
    }

    #[test]
    fn ui_select_move_rotate_delete() {
        let path = sample_file();
        if !path.is_file() {
            return;
        }
        let ctx = test_ctx();
        let mut app = loaded_app(&ctx);

        // Select R1 by clicking its body anchor.
        let (r1_pos, r1_pin) = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            (sch.components[15].position, sch.pin_position(15, 1).unwrap())
        };
        let xf = xf_of(&app);
        let start = xf.p(r1_pin);
        click(&ctx, &mut app, start);
        assert_eq!(app.selection, Some(Selection::Component(15)));
        let _ = r1_pos;

        // Drag by a few screen pixels: converts to world grid steps.
        let xf = xf_of(&app);
        let zoom = xf.zoom;
        let drag_px = Vec2::new(18.0, 12.0);
        let end = start + drag_px;
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, true)], egui::Modifiers::NONE);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(start + drag_px * 0.5)],
            egui::Modifiers::NONE,
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(end, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);

        let new_pos = app.doc.as_ref().unwrap().schematic.components[15].position;
        let wd = xf.world(end) - xf.world(start);
        let (sdx, sdy) = snap_delta(wd.x.round() as i32, wd.y.round() as i32);
        let _ = zoom;
        assert_eq!(new_pos, r1_pos.offset(sdx, sdy), "component should move by snapped drag delta");
        assert!(sdx != 0 || sdy != 0);

        // Rotate with R: pins geometry changes.
        let pins_before = app.doc.as_ref().unwrap().schematic.components[15].effective_pins();
        let undo_before = app.undo_stack.len();
        frame(&ctx, &mut app, vec![key_ev(egui::Key::R, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        let pins_after = app.doc.as_ref().unwrap().schematic.components[15].effective_pins();
        assert_ne!(pins_before, pins_after);
        assert_eq!(app.undo_stack.len(), undo_before + 1);

        // Delete with Del.
        let n = app.doc.as_ref().unwrap().schematic.components.len();
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Delete, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), n - 1);
        assert_eq!(app.selection, None);
    }

    #[test]
    fn ui_save_ecsch_and_export_ewb_roundtrip() {
        let path = sample_file();
        if !path.is_file() {
            return;
        }
        let ctx = test_ctx();
        let mut app = loaded_app(&ctx);

        // Make a change so that "modified" is set.
        app.push_undo();
        app.doc.as_mut().unwrap().schematic.add_builtin(1, Point::new(100, 100), 0);
        app.mark_changed();
        assert!(app.doc.as_ref().unwrap().modified);

        let dir = std::env::temp_dir().join(format!("ec_app_save_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let entries = list_entries(&dir).0;

        let mut sd = SaveDialog {
            dir: dir.clone(),
            entries,
            path_edit: dir.display().to_string(),
            filename: "my_circuit".to_string(),
            format: SaveFormat::Ecsch,
            error: None,
        };
        let ecsch_path = app.perform_save(&sd).unwrap();
        assert_eq!(ecsch_path, dir.join("my_circuit.ecsch"));
        assert!(ecsch_path.is_file());
        assert!(!app.doc.as_ref().unwrap().modified);
        assert_eq!(app.doc.as_ref().unwrap().encryption_type, None);
        let ncomp = app.doc.as_ref().unwrap().schematic.components.len();
        assert_eq!(ncomp, 22);

        // Re-open the saved native project.
        app.load_path(&ecsch_path);
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), ncomp);
        assert_eq!(app.doc.as_ref().unwrap().encryption_type, None);

        // Export to .ewb and re-open it.
        sd.format = SaveFormat::Ewb;
        sd.filename = "my_circuit".to_string();
        let ewb_path = app.perform_save(&sd).unwrap();
        assert_eq!(ewb_path, dir.join("my_circuit.ewb"));
        assert!(ewb_path.is_file());
        let imp = import_file(&ewb_path).unwrap();
        assert_eq!(imp.decoded.checksum_valid, Some(true));
        assert_eq!(imp.schematic.components.len(), ncomp);
        assert_eq!(imp.schematic.wires.len(), 20);
        app.load_path(&ewb_path);
        let doc = app.doc.as_ref().unwrap();
        assert_eq!(doc.encryption_type, Some(2));
        assert_eq!(doc.schematic.components.len(), ncomp);
        // New resistor placed by the editor is present after export/import.
        assert!(doc.schematic.components.iter().any(|c| c.ref_id == "R3"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wire_palette_colors_and_custom_persistence() {
        use ec_core::{project, Point, Schematic};
        // 10 distinct basic colors.
        assert_eq!(symbols::BASIC_WIRE_COLORS.len(), 10);
        let mut seen = std::collections::HashSet::new();
        for (i, _) in symbols::BASIC_WIRE_COLORS.iter().enumerate() {
            let c = symbols::wire_color(i as u32);
            assert!(seen.insert((c.r(), c.g(), c.b())), "basic color {i} duplicates another");
        }
        // Legacy imported palette indices stay renderable.
        let _ = symbols::wire_color(11);
        let _ = symbols::wire_color(14);

        // Custom color overrides the palette index and survives .ecsch JSON.
        let mut sch = Schematic::default();
        let a = sch.add_builtin(1, Point::new(100, 100), 0);
        let b = sch.add_builtin(1, Point::new(200, 100), 0);
        let pa = sch.component_pins(a);
        let pb = sch.component_pins(b);
        let wi = sch.add_wire(
            Endpoint { element: a, pin: pa[0].0 },
            Endpoint { element: b, pin: pb[1].0 },
        );
        sch.wires[wi].color = 3; // basic Blue
        let c_blue = symbols::wire_display_color(&sch.wires[wi]);
        assert_eq!((c_blue.r(), c_blue.g(), c_blue.b()), (0, 0, 235));

        let custom = 0x12AB34u32;
        sch.wires[wi].custom_color = Some(custom);
        let c_custom = symbols::wire_display_color(&sch.wires[wi]);
        assert_eq!((c_custom.r(), c_custom.g(), c_custom.b()), (0x12, 0xAB, 0x34));
        assert_eq!(
            symbols::color_to_custom_rgb(symbols::custom_rgb_to_color(custom)),
            custom
        );

        let json = project::to_json(&sch, "wire color").unwrap();
        assert!(json.contains("custom_color"));
        let (sch2, _) = project::from_json(&json).unwrap();
        assert_eq!(sch2.wires[wi].custom_color, Some(custom));
        assert_eq!(
            symbols::wire_display_color(&sch2.wires[wi]),
            symbols::custom_rgb_to_color(custom)
        );

        // Clearing the custom color falls back to the basic palette index.
        sch.wires[wi].custom_color = None;
        sch.wires[wi].color = 1;
        let c_red = symbols::wire_display_color(&sch.wires[wi]);
        assert_eq!((c_red.r(), c_red.g(), c_red.b()), (230, 20, 20));
    }

    #[test]
    fn ui_wire_double_click_opens_color_palette() {
        let path = sample_file();
        if !path.is_file() {
            return;
        }
        let ctx = test_ctx();
        let mut app = loaded_app(&ctx);
        let (pts, ) = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            (sch.wire_points(&sch.wires[0]),)
        };
        assert!(pts.len() >= 2);
        let a = pts[0];
        let b = pts[1];
        let mid = Point::new((a.x + b.x) / 2, (a.y + b.y) / 2);
        let xf = xf_of(&app);
        let pos = xf.p(mid);

        // Move, press, release, press, release with tiny time increments.
        frame(&ctx, &mut app, vec![Event::PointerMoved(pos)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(pos, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(pos, false)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(pos, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(pos, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);

        assert_eq!(app.selection, Some(Selection::Wire(0)));
        let popup = app
            .wire_color_popup
            .as_ref()
            .expect("double click on wire should open the color palette");
        assert_eq!(popup.wire, 0);
        assert_eq!(popup.screen_pos, pos);

        // Esc closes the palette.
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(app.wire_color_popup.is_none());
    }

    #[test]
    fn simulation_panel_dc_tran_digital() {
        use ec_core::{Endpoint, Schematic};

        fn w(sch: &mut Schematic, a: (usize, u32), b: (usize, u32)) {
            sch.add_wire(
                Endpoint { element: a.0, pin: a.1 },
                Endpoint { element: b.0, pin: b.1 },
            );
        }

        // Divider: 10 V -> R1 1k -> mid -> R2 1k -> ground => 5 V.
        let mut sch = Schematic::default();
        let bat = sch.add_builtin(2, Point::new(100, 100), 0);
        sch.components[bat].values[0] = 10.0;
        let r1 = sch.add_builtin(1, Point::new(200, 100), 0);
        let r2 = sch.add_builtin(1, Point::new(300, 100), 0);
        let gnd = sch.add_builtin(8, Point::new(100, 300), 0);
        w(&mut sch, (bat, 0), (r1, 0));
        w(&mut sch, (r1, 1), (r2, 0));
        w(&mut sch, (r2, 1), (bat, 1));
        w(&mut sch, (bat, 1), (gnd, 0));

        let mut sim = SimPanel::default();
        sim.mode = SimMode::Dc;
        run_simulation(&mut sim, Some(&sch));
        match sim.result.as_ref().expect("dc result") {
            SimOutput::Dc(dc) => {
                // mid node voltage 5 V
                assert!(dc.node_voltages.iter().any(|v| (v - 5.0).abs() < 1e-4));
                assert_eq!(sim.node_names.len(), dc.node_voltages.len());
            }
            _ => panic!("expected DC result"),
        }

        // RC step response (UIC) for the transient plot.
        let mut rc = Schematic::default();
        let bat = rc.add_builtin(2, Point::new(100, 100), 0);
        rc.components[bat].values[0] = 5.0;
        let r = rc.add_builtin(1, Point::new(200, 100), 0);
        let c = rc.add_builtin(3, Point::new(300, 100), 0);
        let gnd = rc.add_builtin(8, Point::new(100, 300), 0);
        w(&mut rc, (bat, 0), (r, 0));
        w(&mut rc, (r, 1), (c, 0));
        w(&mut rc, (c, 1), (bat, 1));
        w(&mut rc, (bat, 1), (gnd, 0));
        sim.mode = SimMode::Tran;
        sim.dt = 1e-5;
        sim.tstop = 2e-3;
        sim.uic = true;
        run_simulation(&mut sim, Some(&rc));
        match sim.result.as_ref().expect("tran result") {
            SimOutput::Tran(t) => {
                assert_eq!(t.steps, 200);
                assert!(sim.show_traces.iter().skip(1).any(|&b| b));
                let max = t
                    .node_voltages
                    .iter()
                    .flatten()
                    .cloned()
                    .fold(f64::NEG_INFINITY, f64::max);
                assert!((max - 5.0).abs() < 1e-4, "source node voltage {max}");
                // Capacitor node after 2 tau: 5*(1-e^-2) ~= 4.32 V.
                assert!(
                    t.node_voltages.iter().any(|tr| {
                        let last = *tr.last().unwrap_or(&0.0);
                        last > 4.0 && last < 4.5
                    }),
                    "expected a charging capacitor node trace"
                );
            }
            _ => panic!("expected transient result"),
        }

        // Digital combinational And4 with Word Generator driven high.
        let ctx = test_ctx();
        let mut app = loaded_app(&ctx);
        let lab = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb");
        if lab.is_file() {
            app.load_path(&lab);
            app.sim.open = true;
            app.refresh_sim_targets();
            app.sim.mode = SimMode::Digital;
            assert!(!app.sim.input_pins.is_empty(), "WordGen pins discovered");
            for pin in &app.sim.input_pins {
                app.sim.digital_inputs.insert((pin.element, pin.pin), true);
            }
            let sch = app.doc.as_ref().unwrap().schematic.clone();
            run_simulation(&mut app.sim, Some(&sch));
            match app.sim.result.as_ref().expect("digital result") {
                SimOutput::Digital(d) => {
                    assert!(d.settled);
                    assert!(d.inputs.iter().all(|s| s.value));
                    assert!(!d.probes.is_empty());
                }
                _ => panic!("expected digital result"),
            }
            frame_plain(&ctx, &mut app);
        }
        // Exercise rendering of DC/Tran/Digital windows on the loaded app.
        let _ = &mut app;
    }

    #[test]
    fn ui_simulation_window_renders_all_modes() {
        let path = sample_file();
        if !path.is_file() {
            return;
        }
        let ctx = test_ctx();
        let mut app = loaded_app(&ctx);
        app.sim.open = true;
        app.refresh_sim_targets();
        let sch = app.doc.as_ref().unwrap().schematic.clone();
        for mode in [SimMode::Dc, SimMode::Tran, SimMode::Digital] {
            app.sim.mode = mode;
            app.sim.dt = 1e-4;
            app.sim.tstop = 2e-3;
            run_simulation(&mut app.sim, Some(&sch));
            frame_plain(&ctx, &mut app);
            let popup_open = app.sim.open;
            assert!(popup_open);
        }
        // Close via Esc.
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        let _ = app.sim.open;
    }

    #[test]
    fn ui_new_blank_and_digital_placement_and_props() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        assert!(app.doc.as_ref().unwrap().is_new);
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 0);
        frame_plain(&ctx, &mut app);
        let rect = app.canvas_rect.expect("canvas rect");
        let xf = Xf {
            origin: rect.center(),
            center: app.view.center,
            zoom: app.view.zoom,
        };

        // Place a DIGITAL:And2 gate from the Digital palette group.
        app.tool = Tool::Place(PaletteItem::Library("And2"));
        let p = rect.center() + Vec2::new(-80.0, -40.0);
        click(&ctx, &mut app, p);
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            assert_eq!(sch.components.len(), 1);
            let c = &sch.components[0];
            assert_eq!(c.ref_id, "U1");
            match &c.kind {
                ElementKind::External { library, name } => {
                    assert_eq!(library, "DIGITAL");
                    assert_eq!(name, "And2");
                }
                _ => panic!("expected external gate"),
            }
            assert_eq!(c.pins.as_ref().unwrap().len(), 3);
            assert_eq!(sch.component_pins(0).len(), 3);
        }
        // Place a ProbeR and a Word Generator instrument from the palette.
        app.tool = Tool::Place(PaletteItem::Library("ProbeR"));
        click(&ctx, &mut app, rect.center() + Vec2::new(120.0, 10.0));
        app.tool = Tool::Place(PaletteItem::Instrument(6));
        click(&ctx, &mut app, rect.center() + Vec2::new(-180.0, 60.0));
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 3);

        // Wire WordGen pin0 -> And2 input0, pin1 -> input1, And2 out -> ProbeR.
        {
            let doc = app.doc.as_mut().unwrap();
            let sch = &mut doc.schematic;
            let gate = 0usize;
            let probe = 1usize;
            let wg = 2usize;
            let _ = xf;
            let w = |sch: &mut Schematic, a: (usize, u32), b: (usize, u32)| {
                sch.add_wire(
                    Endpoint { element: a.0, pin: a.1 },
                    Endpoint { element: b.0, pin: b.1 },
                );
            };
            w(sch, (wg, 0), (gate, 0));
            w(sch, (wg, 1), (gate, 1));
            w(sch, (gate, 2), (probe, 0));
            doc.nets = sch.nets();
        }
        // Switch back to Select, then double click the gate to open properties.
        app.tool = Tool::Select;
        for _ in 0..20 {
            frame_plain(&ctx, &mut app);
        }
        let gate_pos_world = app.doc.as_ref().unwrap().schematic.components[0].position;
        let gate_screen = xf.p(gate_pos_world);
        frame(&ctx, &mut app, vec![Event::PointerMoved(gate_screen)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(gate_screen, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(gate_screen, false)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(gate_screen, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(gate_screen, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        let props = app.component_props.as_ref().expect("props should open on double click");
        assert_eq!(props.comp_id, 0);
        frame_plain(&ctx, &mut app);
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(app.component_props.is_none());

        // Run digital simulation on the editor-built gate circuit.
        app.sim.open = true;
        app.refresh_sim_targets();
        app.sim.mode = SimMode::Digital;
        assert_eq!(app.sim.input_pins.len(), 2, "two WordGen pins connected");
        for pin in &app.sim.input_pins {
            app.sim.digital_inputs.insert((pin.element, pin.pin), true);
        }
        let sch = app.doc.as_ref().unwrap().schematic.clone();
        run_simulation(&mut app.sim, Some(&sch));
        match app.sim.result.as_ref().unwrap() {
            SimOutput::Digital(d) => {
                assert!(d.settled);
                assert_eq!(d.inputs.len(), 2);
                assert_eq!(d.probes.len(), 1);
                assert!(d.probes[0].value, "AND2 of two high inputs is high");
            }
            _ => panic!("expected digital result"),
        }
        // Help window toggling.
        app.help_open = true;
        frame_plain(&ctx, &mut app);
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(!app.help_open);
        assert!(app.sim.open);
    }

    #[test]
    fn ui_ewb_instrument_windows_and_wordgen_sync() {
        let ctx = test_ctx();
        let lab = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb");
        if !lab.is_file() {
            return;
        }
        let mut app = App::fresh(None);
        app.load_path(&lab);
        assert!(app.wordgen.open, "Word Generator window auto-opens");
        assert!(app.logic_analyzer.open, "Logic Analyzer window auto-opens");
        assert!(matches!(app.sim.result, Some(SimOutput::Digital(_))));
        assert!(app.logic_analyzer.history.is_empty(), "LA captures only on Step/Burst/Run");
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        // Step advances Current and captures one logic-analyzer snapshot.
        let start = app.wordgen.current_addr;
        app.wordgen_step();
        assert_eq!(app.wordgen.current_addr, start + 1);
        assert_eq!(app.logic_analyzer.history.len(), 1);
        // Burst walks the whole Initial..Final range.
        app.logic_analyzer.history.clear();
        app.wordgen_burst();
        assert_eq!(app.wordgen.current_addr, app.wordgen.final_word);
        assert_eq!(app.logic_analyzer.history.len(), 4);
        // Last burst word (Initial..Final = 3 here) drives WordGen pins 0 and 1.
        let el = app.wordgen.element.unwrap();
        app.wordgen.current_addr = 3;
        app.sync_wordgen_inputs();
        assert_eq!(app.sim.digital_inputs.get(&(el, 0)), Some(&true));
        assert_eq!(app.sim.digital_inputs.get(&(el, 1)), Some(&true));
        assert_eq!(app.sim.digital_inputs.get(&(el, 2)), Some(&false));
        // Toggle a custom pattern word at address 2 and verify it is used.
        app.wordgen.address_edit = 2;
        app.wordgen.data.insert(2, 0x0022);
        app.wordgen.current_addr = 2;
        app.sync_wordgen_inputs();
        assert_eq!(app.sim.digital_inputs.get(&(el, 1)), Some(&true));
        assert_eq!(app.sim.digital_inputs.get(&(el, 5)), Some(&true));
        frame_plain(&ctx, &mut app);
        // Esc closes the instrument windows one by one.
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(!app.wordgen.open);
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(!app.logic_analyzer.open);
    }
}
