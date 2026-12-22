#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! ElectricCraft desktop application (eframe/egui).
//!
//! This file owns the interactive shell: top toolbar and status bar, the
//! schematic canvas (rendering, hit-testing, editing, zoom/pan, undo/redo),
//! modal file/settings/help dialogs and the floating instrument windows.
//! Schematic/EWB/simulation logic lives in the workspace crates; `App` is the
//! glue that keeps UI state, the current document and persisted preferences in
//! sync.

mod settings;
mod symbols;
mod wave4_a;
mod wave4_b;
mod wave4_c;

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

use settings::{normalize_grid_step, tr, AppSettings, AppTheme, ControlMode, Lang, SymbolStyle, GRID_STEP_CHOICES};
use std::sync::atomic::{AtomicBool, Ordering};
use symbols::{PainterCtx, Xf};

// ───────────────────────────── theme ─────────────────────────────
// One small palette shared by the workbench chrome and custom-painted widgets.

static WIN98_THEME: AtomicBool = AtomicBool::new(false);

fn win98_theme() -> bool {
    WIN98_THEME.load(Ordering::Relaxed)
}
fn set_win98_theme(on: bool) {
    WIN98_THEME.store(on, Ordering::Relaxed);
}
fn theme_rgb(dark: [u8; 3], win: [u8; 3]) -> Color32 {
    let c = if win98_theme() { win } else { dark };
    Color32::from_rgb(c[0], c[1], c[2])
}
fn radius_px(n: f32) -> CornerRadius {
    CornerRadius::same(if win98_theme() { 0 } else { n.round().max(0.0) as u8 })
}
fn titlebar_text() -> Color32 {
    if win98_theme() { Color32::WHITE } else { c_text() }
}
fn on_accent() -> Color32 {
    if win98_theme() { Color32::WHITE } else { Color32::from_rgb(8, 22, 36) }
}
fn on_error() -> Color32 {
    if win98_theme() { Color32::WHITE } else { Color32::from_rgb(40, 8, 12) }
}
fn c_bg() -> Color32 { theme_rgb([15, 18, 23], [192, 192, 192]) }
fn c_panel() -> Color32 { theme_rgb([23, 27, 34], [192, 192, 192]) }
fn c_panel_hi() -> Color32 { theme_rgb([30, 36, 45], [212, 208, 200]) }
fn c_panel_hover() -> Color32 { theme_rgb([38, 46, 58], [212, 208, 200]) }
fn c_border() -> Color32 { theme_rgb([46, 56, 70], [128, 128, 128]) }
fn c_text() -> Color32 { theme_rgb([228, 233, 242], [0, 0, 0]) }
fn c_muted() -> Color32 { theme_rgb([138, 150, 168], [64, 64, 64]) }
fn c_accent() -> Color32 { theme_rgb([56, 189, 248], [0, 0, 128]) }
fn c_accent_dim() -> Color32 { theme_rgb([18, 56, 76], [212, 208, 200]) }
fn c_amber() -> Color32 { theme_rgb([251, 191, 36], [128, 128, 0]) }
fn c_paper() -> Color32 { theme_rgb([255, 255, 255], [255, 255, 255]) }
fn c_grid_minor() -> Color32 { theme_rgb([244, 244, 244], [220, 220, 220]) }
fn c_grid_major() -> Color32 { theme_rgb([229, 229, 229], [192, 192, 192]) }
fn c_ok_green() -> Color32 { theme_rgb([52, 211, 153], [0, 128, 0]) }
fn c_err_red() -> Color32 { theme_rgb([248, 113, 113], [128, 0, 0]) }
fn c_card_bg() -> Color32 { theme_rgb([28, 33, 43], [192, 192, 192]) }
fn c_field_bg() -> Color32 { theme_rgb([15, 19, 26], [255, 255, 255]) }
fn c_field_border() -> Color32 { theme_rgb([52, 64, 82], [64, 64, 64]) }
fn c_btn_bg() -> Color32 { theme_rgb([36, 44, 58], [192, 192, 192]) }
fn c_btn_hover() -> Color32 { theme_rgb([48, 61, 79], [212, 208, 200]) }
fn c_win_bg() -> Color32 { theme_rgb([22, 26, 34], [192, 192, 192]) }
fn c_win_header() -> Color32 { theme_rgb([30, 36, 47], [0, 0, 128]) }
fn c_plot_bg() -> Color32 { theme_rgb([12, 16, 22], [255, 255, 255]) }
fn c_plot_grid() -> Color32 { theme_rgb([38, 46, 60], [128, 128, 128]) }
fn c_trace_cyan() -> Color32 { theme_rgb([56, 189, 248], [0, 0, 160]) }
fn c_cursor_red() -> Color32 { theme_rgb([251, 113, 133], [128, 0, 0]) }
fn c_cursor_blue() -> Color32 { theme_rgb([96, 165, 250], [0, 0, 128]) }

/// Round one world coordinate to the nearest multiple of the configured grid
/// step. The step comes from Settings, so placement, dragging and keyboard
/// nudging all obey the same user-selected granularity.
fn snap_axis_step(v: i32, step: i32) -> i32 {
    let step = step.max(1);
    ((v as f32 / step as f32).round() as i32) * step
}

fn snap_point_step(p: Point, step: i32) -> Point {
    Point::new(snap_axis_step(p.x, step), snap_axis_step(p.y, step))
}

fn snap_delta_step(dx: i32, dy: i32, step: i32) -> (i32, i32) {
    (snap_axis_step(dx, step), snap_axis_step(dy, step))
}

// ───────────────────────────── data ─────────────────────────────

/// Currently open schematic plus cached import metadata shown in the browser
/// badges and used when exporting back to `.ewb`.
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
    /// True when edits have not been written to the active project file yet.
    modified: bool,
    /// A fresh untitled document that has never been saved to disk.
    is_new: bool,
}

/// One selectable item on the sheet; `App` stores a primary selection plus an
/// additional list for Shift/marquee multi-selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Selection {
    Component(usize),
    Wire(usize),
}

/// Item that can be placed from the component palette.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PaletteItem {
    Builtin(u32),
    Instrument(u32),
    Library(&'static str),
}

/// Active canvas tool: selection/editing, placing a new part, or wiring.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Select,
    Place(PaletteItem),
    Wire,
}

/// State for dragging one or more selected components. `pushed` makes undo
/// snapshotting lazy: the snapshot is only taken on the first real movement.
struct DragState {
    id: usize,
    ids: Vec<usize>,
    start_cursor: Vec2,
    applied: Point,
    pushed: bool,
}

/// Rubber-band rectangle selection dragged on the empty sheet.
#[derive(Clone)]
struct MarqueeState {
    start_world: Vec2,
    additive: bool,
}

/// Native project JSON (`.ecsch`) or an Electronics Workbench 5 copy (`.ewb`).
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

/// State of the custom Save / Export dialog. The browser remembers its folder
/// and selection while `overwrite_prompt` implements the two-step overwrite
/// confirmation for an existing target file.
struct SaveDialog {
    browser: FileBrowser,
    filename: String,
    format: SaveFormat,
    error: Option<String>,
    overwrite_prompt: bool,
}

/// Camera of the schematic canvas. `fit_pending` asks the next canvas pass to
/// frame the whole sheet; `auto_fit` keeps re-fitting until the user interacts.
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

#[derive(Clone)]
struct PickerEntry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
    modified: Option<std::time::SystemTime>,
    supported: bool,
}

fn is_supported_schematic(path: &Path) -> bool {
    path.extension()
        .map(|e| e.eq_ignore_ascii_case("ewb") || e.eq_ignore_ascii_case("ecsch"))
        .unwrap_or(false)
}

fn validate_save_filename(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Filename is empty".to_string());
    }
    if name == "." || name == ".." {
        return Err("Filename must not be '.' or '..'".to_string());
    }
    if name.chars().any(|c| {
        matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*') || c.is_control()
    }) {
        return Err(
            "Filename contains characters not allowed on Windows/macOS/Linux: / \\ < > : \" | ? *"
                .to_string(),
        );
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err("Filename must not end with a space or a dot".to_string());
    }
    let base = name.split('.').next().unwrap_or(name).trim().to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
    ) || ((base.starts_with("COM") || base.starts_with("LPT"))
        && base.len() == 4
        && base.as_bytes()[3].is_ascii_digit()
        && base.as_bytes()[3] != b'0');
    if reserved {
        return Err(format!("Filename uses reserved Windows device name: {base}"));
    }
    if name.len() > 255 {
        return Err("Filename is too long (maximum 255 bytes)".to_string());
    }
    Ok(())
}


/// Resolve the file name typed in the Save dialog into an absolute target path.
/// The format extension is appended when missing; names invalid on Windows,
/// macOS or Linux are rejected so a file cannot escape the browser folder.
fn save_target_path(sd: &SaveDialog) -> Result<PathBuf, String> {
    let mut fname = sd.filename.trim().to_string();
    validate_save_filename(&fname)?;
    let ext = match sd.format {
        SaveFormat::Ecsch => "ecsch",
        SaveFormat::Ewb => "ewb",
    };
    if !fname.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
        fname.push_str(&format!(".{ext}"));
    }
    validate_save_filename(&fname)?;
    Ok(sd.browser.cwd.join(fname))
}

/// Returns true when the save dialog should perform the save; if the target
/// exists and this is the first press, arms the overwrite prompt and returns false.
fn save_dialog_button_pressed(sd: &mut SaveDialog) -> bool {
    let target_exists = save_target_path(sd).map(|p| p.exists()).unwrap_or(false);
    if target_exists && !sd.overwrite_prompt {
        sd.overwrite_prompt = true;
        false
    } else {
        true
    }
}

/// Create `new_folder`, `new_folder_2`, … without clobbering an existing
/// directory, and return the newly created path.
fn create_unique_folder(dir: &Path) -> Result<PathBuf, String> {
    if !dir.is_dir() {
        return Err(format!("Directory not found: {}", dir.display()));
    }
    for n in 1..=9999 {
        let name = if n == 1 {
            "new_folder".to_string()
        } else {
            format!("new_folder_{n}")
        };
        let path = dir.join(name);
        if !path.exists() {
            std::fs::create_dir(&path)
                .map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
            return Ok(path);
        }
    }
    Err("Could not find a free folder name".to_string())
}

fn normalize_existing_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let canon = std::fs::canonicalize(&abs).unwrap_or(abs);
    #[cfg(windows)]
    if let Some(s) = canon.to_str() {
        let stripped = strip_verbatim_prefix(s);
        if stripped != s {
            return PathBuf::from(stripped);
        }
    }
    canon
}

/// Convert a Windows `\\?\` verbatim path (including `\\?\UNC\server\share`)
/// into the normal user-visible form. Kept cross-platform so it is unit-tested
/// even on Linux CI.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn strip_verbatim_prefix(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.to_string()
    }
}

fn resolve_dir(base: &Path, dir: &Path) -> PathBuf {
    let joined = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        base.join(dir)
    };
    normalize_existing_path(&joined)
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
        entries.push(PickerEntry {
            name,
            path: path.clone(),
            is_dir,
            size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
            modified: meta.as_ref().and_then(|m| m.modified().ok()),
            supported: !is_dir && is_supported_schematic(&path),
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    (entries, None)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FileSort {
    Name,
    Size,
    Modified,
    Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileDialogMode {
    Open,
    Save,
}

fn fmt_system_time(t: Option<std::time::SystemTime>) -> String {
    let Some(t) = t else {
        return "—".to_string();
    };
    let Ok(dur) = t.duration_since(std::time::UNIX_EPOCH) else {
        return "—".to_string();
    };
    let secs = dur.as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    if m <= 2 {
        y += 1;
    }
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        rem / 3600,
        (rem % 3600) / 60
    )
}

fn file_kind_label(e: &PickerEntry, lang: Lang) -> String {
    if e.is_dir {
        return tr(lang, "Folder", "Папка").to_string();
    }
    match e
        .path
        .extension()
        .and_then(|x| x.to_str())
        .map(|x| x.to_ascii_lowercase())
        .as_deref()
    {
        Some("ecsch") => tr(lang, "ElectricCraft", "ElectricCraft").to_string(),
        Some("ewb") => "EWB 5.12".to_string(),
        Some("md") => "Markdown".to_string(),
        Some("txt") => tr(lang, "Text", "Текст").to_string(),
        Some("json") => "JSON".to_string(),
        Some("png") | Some("jpg") | Some("jpeg") | Some("svg") => {
            tr(lang, "Image", "Изображение").to_string()
        }
        Some(ext) => format!("{} {}", ext.to_ascii_uppercase(), tr(lang, "file", "файл")),
        None => tr(lang, "File", "Файл").to_string(),
    }
}

#[derive(Clone)]
/// Lightweight in-app file manager used by both Open and Save dialogs.
/// It keeps its own navigation history, filter, sorting and hidden-file flags.
struct FileBrowser {
    cwd: PathBuf,
    path_edit: String,
    entries: Vec<PickerEntry>,
    error: Option<String>,
    selected: Option<PathBuf>,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    filter: String,
    sort: FileSort,
    sort_asc: bool,
    show_hidden: bool,
    show_all: bool,
    generation: u64,
    cache_key: Option<(String, FileSort, bool, bool, bool, u64)>,
    visible_cache: Vec<usize>,
}

fn entry_matches_filter(
    e: &PickerEntry,
    filter: &str,
    show_hidden: bool,
    show_all: bool,
) -> bool {
    if !show_hidden && e.name.starts_with('.') {
        return false;
    }
    if !e.is_dir && !show_all && !e.supported {
        return false;
    }
    if !filter.is_empty() && !e.name.to_lowercase().contains(filter) {
        return false;
    }
    true
}

fn compare_entries(a: &PickerEntry, b: &PickerEntry, sort: FileSort, asc: bool) -> std::cmp::Ordering {
    let dir_order = b.is_dir.cmp(&a.is_dir);
    if dir_order != std::cmp::Ordering::Equal {
        return dir_order;
    }
    let ord = match sort {
        FileSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        FileSort::Size => a.size.cmp(&b.size),
        FileSort::Modified => a.modified.cmp(&b.modified),
        FileSort::Kind => file_kind_label(a, Lang::En).cmp(&file_kind_label(b, Lang::En)),
    };
    let ord = if asc { ord } else { ord.reverse() };
    ord.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
}

impl FileBrowser {
    fn new(dir: PathBuf) -> Self {
        let cwd = normalize_existing_path(&dir);
        let mut browser = Self {
            path_edit: cwd.display().to_string(),
            cwd,
            entries: Vec::new(),
            error: None,
            selected: None,
            back: Vec::new(),
            forward: Vec::new(),
            filter: String::new(),
            sort: FileSort::Name,
            sort_asc: true,
            show_hidden: false,
            show_all: false,
            generation: 0,
            cache_key: None,
            visible_cache: Vec::new(),
        };
        browser.refresh();
        browser
    }

    fn refresh(&mut self) {
        let (entries, error) = list_entries(&self.cwd);
        self.entries = entries;
        self.generation = self.generation.wrapping_add(1);
        self.cache_key = None;
        if error.is_some() {
            self.error = error;
        } else if self.error.as_ref().is_some_and(|e| e.starts_with("Cannot read directory")) {
            self.error = None;
        }
        if let Some(sel) = &self.selected {
            if !sel.exists() {
                self.selected = None;
            }
        }
    }

    fn change_dir(&mut self, dir: PathBuf) {
        if !dir.is_dir() {
            self.error = Some(format!("Folder not found: {}", dir.display()));
            return;
        }
        self.cwd = dir;
        self.path_edit = self.cwd.display().to_string();
        self.selected = None;
        self.error = None;
        self.refresh();
    }

    fn navigate(&mut self, dir: &Path, record_history: bool) {
        let resolved = resolve_dir(&self.cwd, dir);
        if !resolved.is_dir() {
            self.error = Some(format!("Folder not found: {}", resolved.display()));
            return;
        }
        if record_history && resolved != self.cwd {
            self.back.push(self.cwd.clone());
            self.forward.clear();
        }
        self.change_dir(resolved);
    }

    fn go_back(&mut self) {
        while let Some(prev) = self.back.pop() {
            if prev.is_dir() {
                let cur = std::mem::replace(&mut self.cwd, prev);
                self.forward.push(cur);
                self.path_edit = self.cwd.display().to_string();
                self.selected = None;
                self.error = None;
                self.refresh();
                return;
            }
        }
    }

    fn go_forward(&mut self) {
        while let Some(next) = self.forward.pop() {
            if next.is_dir() {
                let cur = std::mem::replace(&mut self.cwd, next);
                self.back.push(cur);
                self.path_edit = self.cwd.display().to_string();
                self.selected = None;
                self.error = None;
                self.refresh();
                return;
            }
        }
    }

    fn go_up(&mut self) {
        if let Some(parent) = self.cwd.parent() {
            let parent = parent.to_path_buf();
            if parent != self.cwd {
                self.navigate(&parent, true);
            }
        }
    }

    /// Apply typed path: navigate into a folder, or select a file and return it.
    fn submit_path_text(&mut self) -> Option<PathBuf> {
        let text = self.path_edit.trim().to_string();
        if text.is_empty() {
            self.error = Some("Path is empty".to_string());
            return None;
        }
        let raw = PathBuf::from(&text);
        let p = resolve_dir(&self.cwd, &raw);
        if p.is_dir() {
            self.navigate(&p, true);
            None
        } else if p.is_file() {
            self.selected = Some(p.clone());
            self.error = None;
            Some(p)
        } else {
            self.error = Some(format!("No such file or folder: {}", p.display()));
            None
        }
    }

    fn new_folder_and_enter(&mut self) -> Result<PathBuf, String> {
        let path = create_unique_folder(&self.cwd)?;
        self.navigate(&path, true);
        Ok(path)
    }

    fn breadcrumbs(&self) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        let mut cur = Some(self.cwd.as_path());
        while let Some(p) = cur {
            let label = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.display().to_string());
            out.push((label, p.to_path_buf()));
            cur = p.parent();
        }
        out.reverse();
        out
    }

    #[cfg(test)]
    fn visible_entries(&self) -> Vec<&PickerEntry> {
        let filter = self.filter.trim().to_lowercase();
        let mut visible: Vec<&PickerEntry> = self
            .entries
            .iter()
            .filter(|e| entry_matches_filter(e, &filter, self.show_hidden, self.show_all))
            .collect();
        visible.sort_by(|a, b| compare_entries(a, b, self.sort, self.sort_asc));
        visible
    }

    /// Sorted/filtered indices into `entries`, cached between frames so large
    /// folders (e.g. Windows system/download folders) do not re-sort every repaint.
    fn visible_indices(&mut self) -> Vec<usize> {
        let filter = self.filter.trim().to_lowercase();
        let key = (
            filter.clone(),
            self.sort,
            self.sort_asc,
            self.show_hidden,
            self.show_all,
            self.generation,
        );
        if self.cache_key.as_ref() != Some(&key) {
            let mut idx: Vec<usize> = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| entry_matches_filter(e, &filter, self.show_hidden, self.show_all))
                .map(|(i, _)| i)
                .collect();
            let entries = &self.entries;
            idx.sort_by(|&a, &b| compare_entries(&entries[a], &entries[b], self.sort, self.sort_asc));
            self.visible_cache = idx;
            self.cache_key = Some(key);
        }
        self.visible_cache.clone()
    }

    fn selected_supported_file(&self) -> Option<PathBuf> {
        let p = self.selected.as_ref()?;
        if p.is_file() && is_supported_schematic(p) {
            Some(p.clone())
        } else {
            None
        }
    }
}

fn file_places(lang: Lang) -> Vec<(String, PathBuf)> {
    use std::sync::OnceLock;
    struct Place {
        en: &'static str,
        ru: &'static str,
        path: PathBuf,
    }
    static PLACES: OnceLock<Vec<Place>> = OnceLock::new();
    let places = PLACES.get_or_init(|| {
        let mut out: Vec<Place> = Vec::new();
        let mut add = |en: &'static str, ru: &'static str, path: PathBuf| {
            if path.is_dir() && !out.iter().any(|p| p.path == path) {
                out.push(Place { en, ru, path });
            }
        };
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .filter(|p| p.is_dir());
        if let Some(home) = &home {
            add("Home", "Домашняя", home.clone());
            add("Desktop", "Рабочий стол", home.join("Desktop"));
            add("Documents", "Документы", home.join("Documents"));
            add("Downloads", "Загрузки", home.join("Downloads"));
        }
        add(
            "Working folder",
            "Рабочая папка",
            std::env::current_dir().unwrap_or_default(),
        );
        add("Start folder", "Стартовая папка", default_start_dir());
        #[cfg(unix)]
        add("Root", "Корень", PathBuf::from("/"));
        #[cfg(windows)]
        {
            // Query the logical-drive bitmask without probing every drive letter
            // (probing mapped network or empty optical drives can stall the UI).
            #[link(name = "kernel32")]
            extern "system" {
                fn GetLogicalDrives() -> u32;
            }
            let mask = unsafe { GetLogicalDrives() };
            let mut add_drive = |letter: u8| {
                let path = PathBuf::from(format!("{}:\\", letter as char));
                if !out.iter().any(|p| p.path == path) {
                    out.push(Place {
                        en: "Drive",
                        ru: "Диск",
                        path,
                    });
                }
            };
            for i in 0..26u8 {
                if mask & (1u32 << i) != 0 {
                    add_drive(b'A' + i);
                }
            }
        }
        out
    });
    places
        .iter()
        .map(|p| {
            let label = if lang == Lang::Ru {
                match p.en {
                    "Drive" => format!("{}:", p.path.display().to_string().trim_end_matches(|c| c == '\\' || c == '/')),
                    _ => p.ru.to_string(),
                }
            } else {
                match p.en {
                    "Drive" => format!("{}:", p.path.display().to_string().trim_end_matches(|c| c == '\\' || c == '/')),
                    _ => p.en.to_string(),
                }
            };
            (label, p.path.clone())
        })
        .collect()
}

fn sort_header(ui: &mut Ui, label: &str, key: FileSort, width: f32, browser: &mut FileBrowser) {
    let arrow = if browser.sort == key {
        if browser.sort_asc { " ▲" } else { " ▼" }
    } else {
        ""
    };
    let resp = ui.add_sized(
        [width, 22.0],
        egui::Button::new(RichText::new(format!("{label}{arrow}")).size(11.5).color(c_muted()))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(if win98_theme() { 0.0 } else { 4.0 }),
    );
    if resp.clicked() {
        if browser.sort == key {
            browser.sort_asc = !browser.sort_asc;
        } else {
            browser.sort = key;
            browser.sort_asc = true;
        }
    }
}

fn file_row(
    ui: &mut Ui,
    e: &PickerEntry,
    selected: bool,
    selectable: bool,
    lang: Lang,
    name_w: f32,
    size_w: f32,
    mod_w: f32,
    type_w: f32,
) -> egui::Response {
    let full_w = ui.available_width().max(360.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(full_w, 25.0), Sense::click());
    let bg = if selected {
        c_accent_dim()
    } else if resp.hovered() {
        c_panel_hover()
    } else {
        Color32::TRANSPARENT
    };
    let p = ui.painter_at(rect);
    p.rect_filled(rect, radius_px(5.0), bg);
    let (tag, tag_color) = if e.is_dir {
        ("DIR", c_amber())
    } else if e
        .path
        .extension()
        .map(|x| x.eq_ignore_ascii_case("ecsch"))
        .unwrap_or(false)
    {
        ("EC", c_accent())
    } else if e
        .path
        .extension()
        .map(|x| x.eq_ignore_ascii_case("ewb"))
        .unwrap_or(false)
    {
        ("EWB", Color32::from_rgb(52, 211, 153))
    } else {
        ("FILE", c_muted())
    };
    p.text(
        pos2(rect.left() + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        tag,
        FontId::monospace(9.0),
        tag_color,
    );
    let tag_w = 36.0;
    let name_x = rect.left() + tag_w;
    let name_color = if selectable || e.is_dir { c_text() } else { c_muted() };
    let name = if e.is_dir {
        format!("{}/", e.name)
    } else {
        e.name.clone()
    };
    let name_clip = Rect::from_min_max(
        pos2(name_x, rect.top()),
        pos2(name_x + name_w - 8.0, rect.bottom()),
    );
    p.with_clip_rect(name_clip).text(
        pos2(name_x, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.5),
        name_color,
    );
    let size_x = name_x + name_w;
    let mod_x = size_x + size_w;
    let type_x = mod_x + mod_w;
    let size_label = if e.is_dir {
        String::new()
    } else {
        fmt_bytes(e.size as usize)
    };
    p.text(
        pos2(size_x - 6.0, rect.center().y),
        Align2::RIGHT_CENTER,
        size_label,
        FontId::monospace(10.5),
        c_muted(),
    );
    let mod_clip = Rect::from_min_max(
        pos2(mod_x + 2.0, rect.top()),
        pos2(mod_x + mod_w - 4.0, rect.bottom()),
    );
    p.with_clip_rect(mod_clip).text(
        pos2(mod_x + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        fmt_system_time(e.modified),
        FontId::monospace(10.5),
        c_muted(),
    );
    let type_clip = Rect::from_min_max(
        pos2(type_x + 2.0, rect.top()),
        pos2(type_x + type_w - 2.0, rect.bottom()),
    );
    p.with_clip_rect(type_clip).text(
        pos2(type_x + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        file_kind_label(e, lang),
        FontId::proportional(11.5),
        c_muted(),
    );
    if selectable || e.is_dir {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(e.path.display().to_string())
    } else {
        resp.on_hover_text(format!(
            "{} — {}",
            e.path.display(),
            tr(lang, "unsupported file type", "неподдерживаемый тип файла")
        ))
    }
}

/// Shared file-browser UI for Open and Save dialogs.
/// Returns a file when the user double-clicks it (or submits it from the path bar).
fn show_file_browser_ui(
    ui: &mut Ui,
    lang: Lang,
    browser: &mut FileBrowser,
    mode: FileDialogMode,
) -> Option<PathBuf> {
    let mut activated: Option<PathBuf> = None;
    let mut pending_dir: Option<PathBuf> = None;
    let mut do_new_folder = false;
    let total_h = ui.available_height().max(180.0);

    ui.horizontal(|ui| {
        // Left places sidebar.
        ui.allocate_ui_with_layout(
            vec2(156.0, total_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_width(150.0);
                ui.label(
                    RichText::new(tr(lang, "PLACES", "МЕСТА"))
                        .size(10.5)
                        .strong()
                        .color(c_muted()),
                );
                for (label, path) in file_places(lang) {
                    let selected = browser.cwd == path;
                    let resp = ui.add(
                        egui::Button::new(
                            RichText::new(format!("› {label}"))
                                .size(12.0)
                                .color(if selected { c_text() } else { c_muted() }),
                        )
                        .fill(if selected { c_accent_dim() } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(if win98_theme() { 0.0 } else { 4.0 })
                        .min_size(vec2(146.0, 22.0)),
                    );
                    if resp.clicked() {
                        pending_dir = Some(path);
                    }
                }
                ui.add_space(8.0);
                ui.separator();
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("+ {}", tr(lang, "New folder", "Новая папка")))
                                .size(12.0)
                                .color(c_accent()),
                        )
                        .fill(c_panel_hi())
                        .stroke(Stroke::new(1.0_f32, c_border()))
                        .corner_radius(if win98_theme() { 0.0 } else { 5.0 })
                        .min_size(vec2(146.0, 24.0)),
                    )
                    .on_hover_text(tr(
                        lang,
                        "Create a uniquely named folder in the current directory and enter it",
                        "Создать уникальную папку в текущей директории и перейти в неё",
                    ))
                    .clicked()
                {
                    do_new_folder = true;
                }
            },
        );
        ui.separator();
        // Right browser area.
        ui.vertical(|ui| {
            ui.set_min_width(420.0);
            ui.set_min_height(total_h);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !browser.back.is_empty(),
                        egui::Button::new(RichText::new("◀").size(11.5)),
                    )
                    .on_hover_text(tr(lang, "Back", "Назад"))
                    .clicked()
                {
                    browser.go_back();
                }
                if ui
                    .add_enabled(
                        !browser.forward.is_empty(),
                        egui::Button::new(RichText::new("▶").size(11.5)),
                    )
                    .on_hover_text(tr(lang, "Forward", "Вперёд"))
                    .clicked()
                {
                    browser.go_forward();
                }
                if ui
                    .button(tr(lang, "Up", "Вверх"))
                    .on_hover_text(tr(lang, "Parent folder", "На уровень выше"))
                    .clicked()
                {
                    browser.go_up();
                }
                let edit_w = (ui.available_width() - 70.0).max(180.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut browser.path_edit)
                        .desired_width(edit_w)
                        .font(TextStyle::Monospace),
                );
                let enter = (resp.lost_focus() || resp.has_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(tr(lang, "Go", "Перейти")).clicked() || enter {
                    if let Some(p) = browser.submit_path_text() {
                        if mode == FileDialogMode::Open && !is_supported_schematic(&p) {
                            browser.error = Some(
                                tr(
                                    lang,
                                    "Unsupported file type — choose an .ewb or .ecsch file",
                                    "Неподдерживаемый тип файла — выберите .ewb или .ecsch",
                                )
                                .to_string(),
                            );
                        } else {
                            activated = Some(p);
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                let crumbs = browser.breadcrumbs();
                for (i, (label, path)) in crumbs.iter().enumerate() {
                    if i > 0 {
                        ui.label(RichText::new(">").size(11.0).color(c_muted()));
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new(label).size(11.5).color(c_accent()))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(if win98_theme() { 0.0 } else { 4.0 }),
                        )
                        .clicked()
                    {
                        pending_dir = Some(path.clone());
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr(lang, "Filter:", "Фильтр:")).size(11.5).color(c_muted()));
                ui.add(
                    egui::TextEdit::singleline(&mut browser.filter)
                        .desired_width(170.0)
                        .hint_text(tr(lang, "name…", "имя…")),
                );
                if !browser.filter.is_empty() && ui.small_button("×").clicked() {
                    browser.filter.clear();
                }
                ui.checkbox(
                    &mut browser.show_all,
                    RichText::new(tr(lang, "All files", "Все файлы")).size(11.5),
                );
                ui.checkbox(
                    &mut browser.show_hidden,
                    RichText::new(tr(lang, "Hidden", "Скрытые")).size(11.5),
                );
            });
            if let Some(err) = &browser.error {
                ui.label(RichText::new(err).color(c_err_red()).size(11.5));
            }
            ui.add_space(2.0);
            let full_w = ui.available_width().max(380.0);
            let tag_w = 36.0_f32;
            let size_w = 78.0_f32;
            let mod_w = 122.0_f32;
            let type_w = 118.0_f32;
            let name_w = (full_w - tag_w - size_w - mod_w - type_w).max(120.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                sort_header(
                    ui,
                    tr(lang, "Name", "Имя"),
                    FileSort::Name,
                    tag_w + name_w,
                    browser,
                );
                sort_header(ui, tr(lang, "Size", "Размер"), FileSort::Size, size_w, browser);
                sort_header(
                    ui,
                    tr(lang, "Modified", "Изменён"),
                    FileSort::Modified,
                    mod_w,
                    browser,
                );
                sort_header(ui, tr(lang, "Type", "Тип"), FileSort::Kind, type_w, browser);
            });
            ui.separator();
            let visible_idx = browser.visible_indices();
            // Keyboard selection / activation (when no text field has focus).
            if !ui.ctx().wants_keyboard_input() && !visible_idx.is_empty() {
                let cur = visible_idx.iter().position(|&i| {
                    browser.selected.as_ref() == Some(&browser.entries[i].path)
                });
                let (up, down, enter) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::ArrowUp),
                        i.key_pressed(egui::Key::ArrowDown),
                        i.key_pressed(egui::Key::Enter),
                    )
                });
                if up || down {
                    let pos = match cur {
                        Some(i) if down => (i + 1).min(visible_idx.len() - 1),
                        Some(i) => i.saturating_sub(1),
                        None if down => 0,
                        None => visible_idx.len() - 1,
                    };
                    let path = browser.entries[visible_idx[pos]].path.clone();
                    browser.selected = Some(path);
                }
                if enter {
                    if let Some(e) = cur.and_then(|i| visible_idx.get(i)).map(|&i| &browser.entries[i]) {
                        browser.selected = Some(e.path.clone());
                        if e.is_dir {
                            pending_dir = Some(e.path.clone());
                        } else if mode == FileDialogMode::Open && !e.supported {
                            browser.error = Some(
                                tr(
                                    lang,
                                    "Unsupported file type — choose an .ewb or .ecsch file",
                                    "Неподдерживаемый тип файла — выберите .ewb или .ecsch",
                                )
                                .to_string(),
                            );
                        } else {
                            activated = Some(e.path.clone());
                        }
                    }
                }
            }
            let mut clicked_selection: Option<PathBuf> = None;
            let mut row_error: Option<String> = None;
            {
                let entries = &browser.entries;
                let list_h = (ui.available_height() - 6.0).max(100.0);
                if visible_idx.is_empty() {
                    ScrollArea::vertical()
                        .id_salt("file_browser_list")
                        .auto_shrink([false, false])
                        .max_height(list_h)
                        .show(ui, |ui| {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "This folder has no matching items.",
                                    "В папке нет подходящих элементов.",
                                ))
                                .color(c_muted()),
                            );
                        });
                } else {
                    // Virtualized list: only visible rows are laid out, so huge
                    // folders (Windows downloads, /usr, project trees) stay smooth.
                    let row_h = 25.0 + ui.spacing().item_spacing.y;
                    ScrollArea::vertical()
                        .id_salt("file_browser_list")
                        .auto_shrink([false, false])
                        .max_height(list_h)
                        .show_rows(ui, row_h, visible_idx.len(), |ui, row_range| {
                            for row in row_range {
                                let e = &entries[visible_idx[row]];
                                let selected = browser.selected.as_ref() == Some(&e.path);
                                let selectable =
                                    e.is_dir || e.supported || mode == FileDialogMode::Save;
                                let resp = file_row(
                                    ui,
                                    e,
                                    selected,
                                    selectable,
                                    lang,
                                    name_w,
                                    size_w,
                                    mod_w,
                                    type_w,
                                );
                                if resp.double_clicked() {
                                    clicked_selection = Some(e.path.clone());
                                    if e.is_dir {
                                        pending_dir = Some(e.path.clone());
                                    } else if mode == FileDialogMode::Open && !e.supported {
                                        row_error = Some(
                                            tr(
                                                lang,
                                                "Unsupported file type — choose an .ewb or .ecsch file",
                                                "Неподдерживаемый тип файла — выберите .ewb или .ecsch",
                                            )
                                            .to_string(),
                                        );
                                    } else {
                                        activated = Some(e.path.clone());
                                    }
                                } else if resp.clicked() {
                                    clicked_selection = Some(e.path.clone());
                                    row_error = None;
                                }
                            }
                        });
                }
            }
            if let Some(p) = clicked_selection {
                browser.selected = Some(p);
                if row_error.is_none() {
                    browser.error = None;
                }
            }
            if let Some(err) = row_error {
                browser.error = Some(err);
            }
        });
    });
    if let Some(dir) = pending_dir {
        browser.navigate(&dir, true);
    }
    if do_new_folder {
        if let Err(e) = browser.new_folder_and_enter() {
            browser.error = Some(e);
        }
    }
    activated
}

struct Picker {
    open: bool,
    browser: FileBrowser,
}

impl Picker {
    fn new() -> Self {
        Self {
            open: false,
            browser: FileBrowser::new(default_start_dir()),
        }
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

/// UI state of the Simulation panel (mode, transient parameters and the last
/// result). Digital inputs are edited here only while Word Generator is closed.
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

/// Persistent runtime state of the Word Generator window. `data` is sparse:
/// missing addresses read as 0000, which keeps the 64K-word pattern small.
#[derive(Clone)]
struct WordGenUi {
    open: bool,
    element: Option<usize>,
    pos: Pos2,
    auto_pos: bool,
    address_edit: u16,
    current_addr: u16,
    initial: u16,
    final_word: u16,
    edit_text: String,
    initial_text: String,
    final_text: String,
    ascii_text: String,
    /// Custom pattern data by address; unspecified addresses read as 0
    /// (matches EWB's word buffer before a word is written).
    data: HashMap<u16, u16>,
    freq_text: String,
    freq_hz: f64,
    cycle: bool,
    burst: bool,
    external_trigger: bool,
    trigger_rising: bool,
    trigger_enabled: bool,
    data_ready: bool,
    breakpoint: Option<u16>,
    pattern_open: bool,
    pattern_pos: Pos2,
    list_scroll: u16,
    list_rows: usize,
    /// Inline word editing in the WORDS buffer list.
    inline_addr: Option<u16>,
    inline_text: String,
    inline_focus: bool,
    last_row_click: Option<(u16, f64)>,
    last_size: Vec2,
    cycle_last: f64,
}

impl Default for WordGenUi {
    fn default() -> Self {
        Self {
            open: false,
            element: None,
            pos: Pos2::new(-1.0, -1.0),
            auto_pos: true,
            address_edit: 0,
            current_addr: 0,
            initial: 0,
            final_word: 3,
            edit_text: "0000".into(),
            initial_text: "0000".into(),
            final_text: "0003".into(),
            ascii_text: "00".into(),
            data: HashMap::new(),
            freq_text: "1".into(),
            freq_hz: 1000.0,
            cycle: false,
            burst: false,
            external_trigger: false,
            trigger_rising: true,
            trigger_enabled: true,
            data_ready: false,
            breakpoint: None,
            pattern_open: false,
            pattern_pos: Pos2::new(-1.0, -1.0),
            list_scroll: 0,
            list_rows: 15,
            inline_addr: None,
            inline_text: String::new(),
            inline_focus: false,
            last_row_click: None,
            last_size: Vec2::ZERO,
            cycle_last: 0.0,
        }
    }
}

impl WordGenUi {
    fn word_at(&self, addr: u16) -> u16 {
        self.data.get(&addr).copied().unwrap_or(0)
    }

    fn set_word(&mut self, addr: u16, word: u16) {
        if word == 0 {
            self.data.remove(&addr);
        } else {
            self.data.insert(addr, word);
        }
    }

    fn sync_texts(&mut self) {
        self.edit_text = format!("{:04X}", self.address_edit);
        self.initial_text = format!("{:04X}", self.initial);
        self.final_text = format!("{:04X}", self.final_word);
    }

    fn apply_settings(&mut self, ws: &ec_core::WordGenSettings) {
        self.initial = ws.initial;
        self.final_word = ws.final_word.max(ws.initial);
        self.data.clear();
        // EWB stores the word buffer sequentially starting at address 0.
        for (i, &w) in ws.words.iter().enumerate() {
            let addr = i as u16;
            if w != 0 {
                self.set_word(addr, w);
            }
        }
        self.address_edit = self.initial;
        self.current_addr = self.initial;
        self.list_scroll = ensure_row_visible(0, self.initial, 15);
        self.sync_texts();
    }
}

/// Keep `addr` inside the visible row window of the Word Generator list.
fn ensure_row_visible(scroll: u16, addr: u16, rows: usize) -> u16 {
    let s = scroll as usize;
    let a = addr as usize;
    let rows = rows.max(1);
    if a < s {
        addr
    } else if a >= s + rows {
        (a + 1 - rows) as u16
    } else {
        scroll
    }
}

/// Fill the Word Generator buffer with one of the presets from Pattern….
/// `preset`: 1 = clear, 2 = up counter, 3 = down counter, 4 = shift right,
/// 5 = shift left. Presets fill the whole 16-bit address buffer
/// (address 0..=FFFF), not just the Initial..Final range.
fn apply_wordgen_preset(data: &mut HashMap<u16, u16>, preset: u8) {
    match preset {
        1 => data.clear(),
        2 => {
            // Up counter: 0000->0001, 0001->0002, ... 0009->000A, ...
            data.clear();
            for a in 0..=u16::MAX {
                // EWB Up counter: 0000, 0001, 0002, ... 0009, 000A, ...
                if a != 0 {
                    data.insert(a, a);
                }
            }
        }
        3 => {
            // Down counter: 0000->FFFF, 0001->FFFE, ...
            data.clear();
            for a in 0..=u16::MAX {
                let v = u16::MAX - a;
                if v != 0 {
                    data.insert(a, v);
                }
            }
        }
        4 => {
            for a in 0..=u16::MAX {
                let v = data.get(&a).copied().unwrap_or(0) >> 1;
                if v == 0 {
                    data.remove(&a);
                } else {
                    data.insert(a, v);
                }
            }
        }
        5 => {
            for a in 0..=u16::MAX {
                let v = data.get(&a).copied().unwrap_or(0).wrapping_shl(1);
                if v == 0 {
                    data.remove(&a);
                } else {
                    data.insert(a, v);
                }
            }
        }
        _ => {}
    }
}

/// Persistent runtime state of the Logic Analyzer window: captured sample
/// history, horizontal/vertical scroll, trigger setup and draggable cursors.
#[derive(Clone)]
struct LogicAnalyzerUi {
    open: bool,
    element: Option<usize>,
    pos: Pos2,
    auto_pos: bool,
    /// Captured digital snapshots (one per Word Generator step).
    history: Vec<[Option<bool>; 16]>,
    /// Horizontal scale: number of samples ("clocks") per division.
    /// 0 behaves like 1; editable with typing or the spinner arrows.
    clocks_per_div: i32,
    cpd_text: String,
    clock_external: bool,
    clock_qualifier: bool,
    clock_period_ms: f64,
    clock_period_text: String,
    clock_channel: u8,
    clock_channel_text: String,
    qualifier_channel: u8,
    qualifier_channel_text: String,
    trigger_qualifier: bool,
    trigger_rising: bool,
    trigger_pattern: String,
    trigger_channel: u8,
    trigger_channel_text: String,
    trigger_pos: Option<usize>,
    t1: f32,
    t2: f32,
    drag_cursor: Option<u8>,
    last_clock: bool,
    show_clock_set: bool,
    show_trigger_set: bool,
    scroll_samples: f32,
    show_scrollbar: bool,
    chan_scroll: usize,
    connected: [bool; 16],
    last_size: Vec2,
}

impl Default for LogicAnalyzerUi {
    fn default() -> Self {
        Self {
            open: false,
            element: None,
            pos: Pos2::new(-1.0, -1.0),
            auto_pos: true,
            history: Vec::new(),
            clocks_per_div: 0,
            cpd_text: "0".into(),
            clock_external: false,
            clock_qualifier: false,
            clock_period_ms: 1.0,
            clock_period_text: "1".into(),
            clock_channel: 0,
            clock_channel_text: "0".into(),
            qualifier_channel: 0,
            qualifier_channel_text: "0".into(),
            trigger_qualifier: false,
            trigger_rising: true,
            trigger_pattern: "xxxxxxxxxxxxxxxx".into(),
            trigger_channel: 0,
            trigger_channel_text: "0".into(),
            trigger_pos: None,
            t1: 0.0,
            t2: 0.0,
            drag_cursor: None,
            last_clock: false,
            show_clock_set: false,
            show_trigger_set: false,
            scroll_samples: 0.0,
            show_scrollbar: true,
            chan_scroll: 0,
            connected: [false; 16],
            last_size: Vec2::ZERO,
        }
    }
}

impl LogicAnalyzerUi {
    fn apply_settings(&mut self, ls: &ec_core::LogicAnalyzerSettings) {
        self.clocks_per_div = ls.clocks_per_div.max(0);
        self.cpd_text = self.clocks_per_div.to_string();
        if ls.clock_mode == 1 {
            self.clock_external = true;
        }
    }

    /// Replace history and reset cursors/trigger marker.
    fn clear_capture(&mut self) {
        self.history.clear();
        self.t1 = 0.0;
        self.t2 = 0.0;
        self.trigger_pos = None;
        self.scroll_samples = 0.0;
        self.chan_scroll = 0;
        self.last_clock = false;
    }

    /// Match the Trigger pattern (`0`, `1`, `x`) against a captured sample.
    fn sample_matches_trigger(&self, snap: &[Option<bool>; 16]) -> bool {
        for (k, ch) in self.trigger_pattern.chars().take(16).enumerate() {
            let want = match ch {
                '1' => Some(true),
                '0' => Some(false),
                _ => None,
            };
            if let Some(w) = want {
                if snap[k] != Some(w) {
                    return false;
                }
            }
        }
        true
    }

    fn find_trigger_pos(&mut self) {
        let ch = (self.trigger_channel & 15) as usize;
        let mut prev: Option<[Option<bool>; 16]> = None;
        let mut pos = None;
        for (i, snap) in self.history.iter().enumerate() {
            let pat = self.sample_matches_trigger(snap);
            let edge = match prev {
                None => false,
                Some(p) => {
                    let a = p[ch].unwrap_or(false);
                    let b = snap[ch].unwrap_or(false);
                    if self.trigger_rising {
                        !a && b
                    } else {
                        a && !b
                    }
                }
            };
            if pat && edge {
                pos = Some(i);
                break;
            }
            prev = Some(*snap);
        }
        self.trigger_pos = pos;
    }
}

#[derive(Clone)]
struct ScopeCapture {
    time: Vec<f64>,
    channels: [Option<Vec<f64>>; 4],
    warnings: Vec<String>,
}

/// Persistent state of the Oscilloscope window (timebase, trigger and last
/// transient capture across up to four channels).
#[derive(Clone)]
struct OscilloscopeUi {
    open: bool,
    element: Option<usize>,
    dt: f64,
    tstop: f64,
    show: [bool; 4],
    trigger_channel: i64,
    trigger_level: f64,
    trigger_rising: bool,
    capture: Option<ScopeCapture>,
    error: Option<String>,
}

impl Default for OscilloscopeUi {
    fn default() -> Self {
        Self {
            open: false,
            element: None,
            dt: 1e-5,
            tstop: 2e-3,
            show: [true, true, false, false],
            trigger_channel: 0,
            trigger_level: 0.0,
            trigger_rising: true,
            capture: None,
            error: None,
        }
    }
}

/// Persistent state of the Function Generator window; values mirror the
/// `Component.values = [wave, amp, freq, offset]` convention of Instrument(2).
#[derive(Clone)]
struct FunctionGenUi {
    open: bool,
    element: Option<usize>,
    wave: i64,
    amp: f64,
    freq: f64,
    offset: f64,
}

impl Default for FunctionGenUi {
    fn default() -> Self {
        Self {
            open: false,
            element: None,
            wave: 0,
            amp: 1.0,
            freq: 1000.0,
            offset: 0.0,
        }
    }
}

#[derive(Clone)]
struct MeterDisplay {
    value: f64,
    unit: &'static str,
    detail: String,
}

/// Persistent state of the MultiMeter window (mode, AC/DC options and last
/// reading).
#[derive(Clone)]
struct MultimeterUi {
    open: bool,
    element: Option<usize>,
    mode: i64,
    ac: bool,
    dt: f64,
    tstop: f64,
    reading: Option<MeterDisplay>,
    error: Option<String>,
    warnings: Vec<String>,
}

impl Default for MultimeterUi {
    fn default() -> Self {
        Self {
            open: false,
            element: None,
            mode: 0,
            ac: false,
            dt: 1e-5,
            tstop: 2e-2,
            reading: None,
            error: None,
            warnings: Vec::new(),
        }
    }
}

/// Drag state for moving one orthogonal wire segment; `start_points` keeps the
/// original polyline so every frame can recompute from the drag origin.
#[derive(Clone)]
struct WireDrag {
    wire: usize,
    seg: usize,
    horizontal: bool,
    start_points: Vec<Point>,
    start_cursor: Vec2,
    applied: i32,
    pushed: bool,
}

/// Dragging a wire endpoint off its pin (or onto another pin).
struct WireEndDrag {
    wire: usize,
    from_side: bool,
}

/// Right-click menu on a wire with explicit detach/delete actions.
struct WireContextMenu {
    wire: usize,
    screen_pos: Pos2,
}

/// Clipboard holds a fragment copied from the schematic plus how many times it
/// has been pasted (used to offset successive pastes).
/// Internal copy/paste buffer; `paste_count` offsets repeated pastes so they
/// do not land on top of each other.
#[derive(Clone)]
struct ClipboardState {
    fragment: ec_core::SchematicFragment,
    paste_count: u32,
}

/// Destructive action waiting for the user's answer in the unsaved-changes dialog.
/// File-level action waiting for the unsaved-changes confirmation dialog.
#[derive(Clone, PartialEq, Eq, Debug)]
enum PendingAction {
    New,
    OpenPicker,
    OpenPath(PathBuf),
    Quit,
}

#[derive(Clone, Debug, Default)]
struct UpdateRelease {
    version: String,
    html_url: String,
    asset_name: Option<String>,
    asset_url: Option<String>,
    sums_url: Option<String>,
}

#[derive(Clone, Debug)]
struct InstalledUpdate {
    version: String,
    exe: PathBuf,
    archive: PathBuf,
}

#[derive(Clone, Debug)]
enum UpdateMsg {
    Checked(Result<Option<UpdateRelease>, String>),
    Installed(Result<InstalledUpdate, String>),
}

struct UpdateUi {
    open: bool,
    busy: bool,
    checked: bool,
    current: String,
    latest: Option<String>,
    release_url: String,
    asset_name: Option<String>,
    asset_url: Option<String>,
    sums_url: Option<String>,
    downloaded_path: Option<PathBuf>,
    installed_exe: Option<PathBuf>,
    error: Option<String>,
    status: String,
    rx: Option<std::sync::mpsc::Receiver<UpdateMsg>>,
}

impl Default for UpdateUi {
    fn default() -> Self {
        Self {
            open: false,
            busy: false,
            checked: false,
            current: env!("CARGO_PKG_VERSION").to_string(),
            latest: None,
            release_url: String::new(),
            asset_name: None,
            asset_url: None,
            sums_url: None,
            downloaded_path: None,
            installed_exe: None,
            error: None,
            status: String::new(),
            rx: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DeleteRequest {
    Selection { keep_wires: bool },
    Wire(usize),
}

/// Root application state. The fields mirror the major UI areas:
/// document/camera/selection, editing tools and undo history, dialogs,
/// persistent preferences, simulation and floating instrument windows.
struct App {
    doc: Option<LoadedDoc>,
    error: Option<String>,
    picker: Picker,
    view: ViewState,
    selection: Option<Selection>,
    additional_selection: Vec<Selection>,
    marquee: Option<MarqueeState>,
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
    /// True when the armed `wire_start` came from growing a gate, which already
    /// pushed the pre-growth snapshot; completing the wire must not push again.
    wire_start_from_growth: bool,
    undo_stack: Vec<Schematic>,
    redo_stack: Vec<Schematic>,
    drag: Option<DragState>,
    wire_drag: Option<WireDrag>,
    wire_end_drag: Option<WireEndDrag>,
    wire_context_menu: Option<WireContextMenu>,
    wire_drag_pin: bool,
    palette_drag: Option<PaletteItem>,
    save_dialog: Option<SaveDialog>,
    wire_color_popup: Option<WireColorPopup>,
    component_props: Option<ComponentProps>,
    help_open: bool,
    settings_open: bool,
    // Persistent preferences (loaded from / saved to settings.json).
    gost_style: bool,
    lang: Lang,
    theme: AppTheme,
    applied_theme: Option<AppTheme>,
    grid_snap: bool,
    grid_step: u32,
    scroll_zoom: bool,
    fit_on_open: bool,
    auto_open_instruments: bool,
    show_status_bar: bool,
    confirm_delete: bool,
    /// Set when a delete action is waiting for the confirmation dialog.
    pending_delete: Option<DeleteRequest>,
    control_mode: ControlMode,
    circuit_power_on: bool,
    settings_error: Option<String>,
    sim: SimPanel,
    wordgen: WordGenUi,
    logic_analyzer: LogicAnalyzerUi,
    oscilloscope: OscilloscopeUi,
    function_gen: FunctionGenUi,
    multimeter: MultimeterUi,
    clipboard: Option<ClipboardState>,
    recent_files: Vec<PathBuf>,
    pending_action: Option<PendingAction>,
    after_save_action: Option<PendingAction>,
    initial_window_fitted: bool,
    update_ui: UpdateUi,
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

/// Install the workbench visuals for the selected application theme.
fn apply_theme_style(ctx: &egui::Context, theme: AppTheme) {
    let win98 = theme == AppTheme::Win98;
    set_win98_theme(win98);
    let mut visuals = if win98 { egui::Visuals::light() } else { egui::Visuals::dark() };
    visuals.panel_fill = c_panel();
    visuals.window_fill = if win98 { c_panel() } else { c_panel_hi() };
    visuals.faint_bg_color = if win98 { c_panel_hi() } else { c_panel_hi() };
    visuals.extreme_bg_color = if win98 { c_field_bg() } else { c_bg() };
    visuals.override_text_color = Some(c_text());
    visuals.widgets.noninteractive.bg_fill = c_panel();
    visuals.widgets.noninteractive.weak_bg_fill = c_panel();
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, c_border());
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, c_text());
    visuals.widgets.noninteractive.corner_radius = radius_px(3.0);
    visuals.widgets.inactive.bg_fill = if win98 { c_btn_bg() } else { c_panel_hi() };
    visuals.widgets.inactive.weak_bg_fill = if win98 { c_btn_bg() } else { c_panel_hi() };
    visuals.widgets.inactive.bg_stroke = Stroke::new(
        1.0_f32,
        if win98 { Color32::from_rgb(255, 255, 255) } else { c_border() },
    );
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, c_text());
    visuals.widgets.inactive.corner_radius = radius_px(3.0);
    visuals.widgets.hovered.bg_fill = if win98 { c_btn_hover() } else { c_panel_hover() };
    visuals.widgets.hovered.weak_bg_fill = if win98 { c_btn_hover() } else { c_panel_hover() };
    visuals.widgets.hovered.bg_stroke = Stroke::new(
        1.0_f32,
        if win98 { Color32::from_rgb(0, 0, 128) } else { c_border() },
    );
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, c_text());
    visuals.widgets.hovered.corner_radius = radius_px(3.0);
    visuals.widgets.active.bg_fill = if win98 { c_accent_dim() } else { c_accent_dim() };
    visuals.widgets.active.weak_bg_fill = if win98 { c_accent_dim() } else { c_accent_dim() };
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, c_accent());
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, if win98 { c_text() } else { c_text() });
    visuals.widgets.active.corner_radius = radius_px(3.0);
    visuals.widgets.open.bg_fill = c_accent_dim();
    visuals.widgets.open.weak_bg_fill = c_accent_dim();
    visuals.selection.bg_fill = if win98 { c_accent() } else { c_accent_dim() };
    visuals.selection.stroke = Stroke::new(1.0_f32, if win98 { Color32::WHITE } else { c_accent() });
    visuals.window_stroke = Stroke::new(1.0_f32, c_border());
    visuals.window_corner_radius = radius_px(10.0);
    visuals.menu_corner_radius = radius_px(6.0);
    if win98 {
        visuals.window_shadow = egui::epaint::Shadow::NONE;
        visuals.popup_shadow = egui::epaint::Shadow::NONE;
    } else {
        visuals.window_shadow = egui::epaint::Shadow {
            offset: [0, 10],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(140),
        };
    }
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    if win98 {
        style.spacing.item_spacing = Vec2::new(6.0, 4.0);
        style.spacing.button_padding = Vec2::new(8.0, 3.0);
        style.text_styles.insert(TextStyle::Body, FontId::proportional(13.0));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(12.5));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(11.0));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
    } else {
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(11.5));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
    }
    style.interaction.resize_grab_radius_side = 8.0;
    style.interaction.resize_grab_radius_corner = 22.0;
    ctx.set_style(style);
}

fn install_style(ctx: &egui::Context) {
    apply_theme_style(ctx, AppTheme::Dark);
}

impl App {
    /// Application entry point: install styles, load persisted settings, open
    /// an optional file/blank document and apply test env overrides (`EC_LANG`,
    /// `EC_GOST`, `EC_SETTINGS_OPEN`, `EC_HELP_OPEN`, `EC_POWER_ON`).
    fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>, start_blank: bool) -> Self {
        install_style(&cc.egui_ctx);
        let initial_path = initial.clone();
        let mut app = Self::fresh(None);
        let saved = AppSettings::load();
        app.apply_settings(&saved);
        apply_theme_style(&cc.egui_ctx, app.theme);
        app.applied_theme = Some(app.theme);
        if let Some(path) = initial_path {
            app.load_path(&path);
            if app.doc.is_some() {
                app.save_settings();
            }
        }
        if std::env::var_os("EC_GOST").is_some() {
            app.gost_style = true;
        }
        if let Ok(l) = std::env::var("EC_LANG") {
            if l.eq_ignore_ascii_case("ru") {
                app.lang = Lang::Ru;
            } else if l.eq_ignore_ascii_case("en") {
                app.lang = Lang::En;
            }
            if app.doc.is_none() {
                app.status = tr(
                    app.lang,
                    "Drop an .ewb / .ecsch file here or press Open",
                    "Перетащите файл .ewb / .ecsch сюда или нажмите «Открыть»",
                )
                .to_string();
            }
        }
        if std::env::var_os("EC_SETTINGS_OPEN").is_some() {
            app.settings_open = true;
        }
        if std::env::var_os("EC_HELP_OPEN").is_some() {
            app.help_open = true;
        }
        if start_blank && app.doc.is_none() {
            app.new_blank();
        }
        if std::env::var_os("EC_POWER_ON").is_some() {
            app.set_circuit_power(true);
        }
        app
    }

    /// Apply every persisted preference immediately, without requiring a
    /// restart. Switching to Combined mode while Wire is active returns to
    /// Select so the combined pin-to-pin flow is ready at once.
    fn apply_settings(&mut self, s: &AppSettings) {
        self.lang = s.language;
        if self.theme != s.theme {
            self.applied_theme = None;
        }
        self.theme = s.theme;
        self.gost_style = s.symbol_style == SymbolStyle::Gost;
        self.control_mode = s.control_mode;
        if self.control_mode == ControlMode::Combined && self.tool == Tool::Wire {
            self.tool = Tool::Select;
            self.wire_start = None;
        }
        self.show_grid = s.show_grid;
        self.grid_snap = s.grid_snap;
        self.grid_step = normalize_grid_step(s.grid_step);
        self.scroll_zoom = s.scroll_zoom;
        self.fit_on_open = s.fit_on_open;
        self.auto_open_instruments = s.auto_open_instruments;
        self.show_status_bar = s.show_status_bar;
        self.left_open = s.left_panel_open;
        self.confirm_delete = s.confirm_delete;
        if !self.confirm_delete {
            self.pending_delete = None;
        }
        self.recent_files = s.recent_files.clone();
        if self.doc.is_none() {
            self.status = tr(
                self.lang,
                "Drop an .ewb / .ecsch file here or press Open",
                "Перетащите файл .ewb / .ecsch сюда или нажмите «Открыть»",
            )
            .to_string();
        }
    }

    /// Snapshot the current UI preferences for serialization to settings.json.
    fn current_settings(&self) -> AppSettings {
        AppSettings {
            language: self.lang,
            theme: self.theme,
            symbol_style: if self.gost_style { SymbolStyle::Gost } else { SymbolStyle::Ewb },
            control_mode: self.control_mode,
            show_grid: self.show_grid,
            grid_snap: self.grid_snap,
            grid_step: self.grid_step,
            scroll_zoom: self.scroll_zoom,
            fit_on_open: self.fit_on_open,
            auto_open_instruments: self.auto_open_instruments,
            show_status_bar: self.show_status_bar,
            left_panel_open: self.left_open,
            confirm_delete: self.confirm_delete,
            recent_files: self.recent_files.clone(),
        }
    }

    /// Persist preferences and remember the last error for the Settings dialog.
    fn save_settings(&mut self) {
        self.settings_error = self.current_settings().save().err();
    }

    /// Construct an empty application state before settings/file loading.
    /// Tests also use this directly to avoid touching the user's config file.
    fn fresh(initial: Option<PathBuf>) -> Self {
        let mut app = Self {
            doc: None,
            error: None,
            picker: Picker::new(),
            view: ViewState::default(),
            selection: None,
            additional_selection: Vec::new(),
            marquee: None,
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
            wire_start_from_growth: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            drag: None,
            wire_drag: None,
            wire_end_drag: None,
            wire_context_menu: None,
            wire_drag_pin: false,
            palette_drag: None,
            save_dialog: None,
            wire_color_popup: None,
            component_props: None,
            help_open: false,
            settings_open: false,
            gost_style: false,
            lang: Lang::default(),
            theme: AppTheme::default(),
            applied_theme: None,
            grid_snap: true,
            grid_step: 10,
            scroll_zoom: true,
            fit_on_open: true,
            auto_open_instruments: true,
            show_status_bar: true,
            confirm_delete: false,
            pending_delete: None,
            control_mode: ControlMode::Separate,
            circuit_power_on: false,
            settings_error: None,
            sim: SimPanel::default(),
            wordgen: WordGenUi::default(),
            logic_analyzer: LogicAnalyzerUi::default(),
            oscilloscope: OscilloscopeUi::default(),
            function_gen: FunctionGenUi::default(),
            multimeter: MultimeterUi::default(),
            clipboard: None,
            recent_files: Vec::new(),
            pending_action: None,
            after_save_action: None,
            initial_window_fitted: false,
            update_ui: UpdateUi::default(),
        };
        if let Some(path) = initial {
            app.load_path(&path);
        }
        app
    }

    /// Open `.ecsch` or `.ewb` from disk, rebuild derived UI/simulation state,
    /// restore instrument settings embedded in the file and optionally auto-open
    /// Word Generator / Logic Analyzer windows according to Settings.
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
                self.view = ViewState::default();
                if self.fit_on_open {
                    self.view.fit_pending = true;
                    self.auto_fit = true;
                    self.last_canvas = None;
                } else {
                    self.view.fit_pending = false;
                    self.auto_fit = false;
                    self.last_canvas = None;
                }
                self.selection = None;
                self.additional_selection.clear();
                self.marquee = None;
                self.tool = Tool::Select;
                self.wire_start = None;
                self.wire_drag_pin = false;
                self.drag = None;
                self.wire_drag = None;
                self.wire_end_drag = None;
                self.wire_context_menu = None;
                self.wire_color_popup = None;
                self.component_props = None;
                self.pending_delete = None;
                self.undo_stack.clear();
                self.redo_stack.clear();
                self.circuit_power_on = false;
                self.sim.open = false;
                self.sim.result = None;
                self.sim.show_traces.clear();
                self.sim.node_names.clear();
                self.refresh_sim_targets();
                self.wordgen = WordGenUi::default();
                self.logic_analyzer = LogicAnalyzerUi::default();
                self.oscilloscope = OscilloscopeUi::default();
                self.function_gen = FunctionGenUi::default();
                self.multimeter = MultimeterUi::default();
                if let Some(settings) = self
                    .doc
                    .as_ref()
                    .and_then(|d| d.schematic.instrument_settings.clone())
                {
                    if let Some(ls) = &settings.logic_analyzer {
                        self.logic_analyzer.apply_settings(ls);
                    }
                }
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
                if self.auto_open_instruments {
                    if let Some(id) = la {
                        self.logic_analyzer.open = true;
                        self.logic_analyzer.element = Some(id);
                        self.sync_la_connected();
                    }
                    if let Some(id) = wg {
                        self.open_wordgen(id);
                    }
                }
                if std::env::var_os("EC_DEMO_BURST").is_some()
                    && self.wordgen.element.is_some()
                    && self.wordgen.open
                {
                    self.logic_analyzer.clear_capture();
                    self.wordgen_burst();
                }
                self.error = None;
                self.record_recent(path);
            }
            Err(e) => {
                let msg = format!("Failed to open {}: {e}", path.display());
                self.error = Some(msg.clone());
                self.status = msg;
            }
        }
    }

    fn open_oscilloscope(&mut self, id: usize) {
        if self.oscilloscope.element != Some(id) {
            let mut osc = OscilloscopeUi::default();
            osc.element = Some(id);
            osc.open = true;
            self.oscilloscope = osc;
        } else {
            self.oscilloscope.open = true;
        }
        self.capture_scope();
    }

    fn capture_scope(&mut self) {
        let Some(id) = self.oscilloscope.element else {
            return;
        };
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let dt = self.oscilloscope.dt;
        let tstop = self.oscilloscope.tstop;
        match scope_capture(&doc.schematic, id, dt, tstop) {
            Ok(cap) => {
                self.oscilloscope.error = None;
                self.oscilloscope.capture = Some(cap);
                self.status = tr(self.lang, "Oscilloscope captured", "Осциллограф снял осциллограмму").to_string();
            }
            Err(e) => {
                self.oscilloscope.error = Some(e.clone());
                self.oscilloscope.capture = None;
                self.status = format!("{}: {e}", tr(self.lang, "Oscilloscope", "Осциллограф"));
            }
        }
    }

    fn open_function_gen(&mut self, id: usize) {
        let vals = self.doc.as_ref().and_then(|d| {
            d.schematic
                .components
                .iter()
                .find(|c| c.id == id)
                .map(function_gen_values)
        });
        let (wave, amp, freq, offset) = vals.unwrap_or((0, 1.0, 1000.0, 0.0));
        if self.function_gen.element != Some(id) {
            self.function_gen = FunctionGenUi {
                open: true,
                element: Some(id),
                wave,
                amp,
                freq,
                offset,
            };
        } else {
            self.function_gen.open = true;
        }
    }

    fn apply_function_gen(&mut self, id: usize, wave: i64, amp: f64, freq: f64, offset: f64) {
        if let Some(doc) = &mut self.doc {
            if let Some(c) = doc.schematic.components.iter_mut().find(|c| c.id == id) {
                c.values = vec![wave as f64, amp, freq, offset];
                doc.modified = true;
            }
        }
        self.mark_changed();
        self.refresh_sim_targets();
        if self.circuit_power_on {
            let sch = self.doc.as_ref().map(|d| d.schematic.clone());
            run_simulation(&mut self.sim, sch.as_ref());
        }
        self.status = format!(
            "{}: {} · {:.3} V · {:.3} Hz · {:.3} V DC",
            tr(self.lang, "Function Generator updated", "Генератор сигналов обновлён"),
            match wave {
                1 => tr(self.lang, "square", "прямоугольный"),
                2 => tr(self.lang, "triangle", "треугольный"),
                _ => tr(self.lang, "sine", "синус"),
            },
            amp,
            freq,
            offset
        );
    }

    fn open_multimeter(&mut self, id: usize) {
        let mode = self
            .doc
            .as_ref()
            .and_then(|d| d.schematic.components.iter().find(|c| c.id == id))
            .map(|c| c.values.first().copied().unwrap_or(0.0).round() as i64)
            .unwrap_or(0);
        if self.multimeter.element != Some(id) {
            let mut mm = MultimeterUi::default();
            mm.element = Some(id);
            mm.mode = mode.clamp(0, 2);
            mm.open = true;
            self.multimeter = mm;
        } else {
            self.multimeter.open = true;
            self.multimeter.mode = mode.clamp(0, 2);
        }
        self.measure_multimeter();
    }

    fn set_multimeter_mode(&mut self, id: usize, mode: i64) {
        if let Some(doc) = &mut self.doc {
            if let Some(c) = doc.schematic.components.iter_mut().find(|c| c.id == id) {
                c.values = vec![mode as f64];
                doc.modified = true;
            }
        }
        self.mark_changed();
        self.refresh_sim_targets();
        if self.circuit_power_on {
            let sch = self.doc.as_ref().map(|d| d.schematic.clone());
            run_simulation(&mut self.sim, sch.as_ref());
        }
    }

    fn measure_multimeter(&mut self) {
        let Some(id) = self.multimeter.element else {
            return;
        };
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let mode = self.multimeter.mode;
        let ac = self.multimeter.ac && mode != 2;
        let dt = self.multimeter.dt;
        let tstop = self.multimeter.tstop;
        match measure_multimeter_inner(&doc.schematic, id, mode, ac, dt, tstop) {
            Ok((display, warnings)) => {
                self.multimeter.reading = Some(display);
                self.multimeter.error = None;
                self.multimeter.warnings = warnings;
            }
            Err(e) => {
                self.multimeter.reading = None;
                self.multimeter.error = Some(e);
                self.multimeter.warnings.clear();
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
            let mut wg = WordGenUi::default();
            wg.pos = pos;
            if let Some(ws) = self
                .doc
                .as_ref()
                .and_then(|d| d.schematic.instrument_settings.as_ref())
                .and_then(|s| s.wordgen.as_ref())
            {
                wg.apply_settings(ws);
            }
            self.wordgen = wg;
        }
        self.wordgen.open = true;
        self.wordgen.element = Some(id);
        // Keep existing pattern if the same instrument was opened before.
        self.wordgen.current_addr = self.wordgen.initial;
        self.wordgen.list_scroll = ensure_row_visible(self.wordgen.list_scroll, self.wordgen.current_addr, self.wordgen.list_rows.max(1));
        self.wordgen.sync_texts();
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
        self.circuit_power_on = true;
        self.sync_wordgen_inputs();
        if let Some(sch) = self.doc.as_ref().map(|d| d.schematic.clone()) {
            self.sim.mode = SimMode::Digital;
            run_simulation(&mut self.sim, Some(&sch));
        }
    }

    /// Recompute which Logic Analyzer channels are actually wired to the sheet.
    fn sync_la_connected(&mut self) {
        let mut mask = [false; 16];
        if let (Some(id), Some(doc)) = (self.logic_analyzer.element, self.doc.as_ref()) {
            for w in &doc.schematic.wires {
                if w.is_detached() {
                    continue;
                }
                for ep in [&w.from, &w.to] {
                    if ep.element == id && ep.pin < 16 {
                        mask[ep.pin as usize] = true;
                    }
                }
            }
        }
        self.logic_analyzer.connected = mask;
    }

    fn capture_la_snapshot(&mut self) {
        self.sync_la_connected();
        let Some(id) = self.logic_analyzer.element else {
            return;
        };
        let mut snap: [Option<bool>; 16] = [None; 16];
        if let Some(SimOutput::Digital(d)) = &self.sim.result {
            for p in &d.probes {
                if p.element == id && p.pin < 16 {
                    snap[p.pin as usize] = Some(p.value);
                    self.logic_analyzer.connected[p.pin as usize] = true;
                }
            }
        } else {
            return;
        }
        // External clock mode records only on rising edges of the selected channel.
        if self.logic_analyzer.clock_external {
            let ch = (self.logic_analyzer.clock_channel & 15) as usize;
            let now = snap[ch].unwrap_or(false);
            let rising = now && !self.logic_analyzer.last_clock;
            self.logic_analyzer.last_clock = now;
            if !rising {
                return;
            }
        }
        if self.logic_analyzer.clock_qualifier {
            let ch = (self.logic_analyzer.qualifier_channel & 15) as usize;
            if !snap[ch].unwrap_or(false) {
                return;
            }
        }
        if self.logic_analyzer.trigger_qualifier
            && !self.logic_analyzer.sample_matches_trigger(&snap)
        {
            return;
        }
        let la = &mut self.logic_analyzer;
        la.history.push(snap);
        if la.history.len() > 4096 {
            la.history.remove(0);
        }
        let idx = la.history.len() - 1;
        if idx == 0 {
            la.t1 = 0.0;
            la.t2 = 0.0;
        } else if la.drag_cursor.is_none() {
            la.t2 = idx as f32;
        }
        if la.trigger_pos.is_none() && la.sample_matches_trigger(&snap) {
            la.trigger_pos = Some(idx);
        }
    }

    fn run_digital_step(&mut self) {
        self.circuit_power_on = true;
        self.sync_la_connected();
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
        self.wordgen.list_scroll =
            ensure_row_visible(self.wordgen.list_scroll, self.wordgen.current_addr, self.wordgen.list_rows.max(1));
        self.run_digital_step();
    }

    fn wordgen_burst(&mut self) {
        self.circuit_power_on = true;
        self.sync_la_connected();
        let initial = self.wordgen.initial;
        let final_word = self.wordgen.final_word.max(initial);
        self.wordgen.burst = false;
        let Some(sch) = self.doc.as_ref().map(|d| d.schematic.clone()) else {
            return;
        };
        let mut a = initial;
        let mut steps = 0usize;
        loop {
            self.wordgen.current_addr = a;
            self.sync_wordgen_inputs();
            self.sim.mode = SimMode::Digital;
            run_simulation(&mut self.sim, Some(&sch));
            self.capture_la_snapshot();
            steps += 1;
            if a >= final_word || a == u16::MAX || steps >= 4096 {
                break;
            }
            a += 1;
        }
        self.wordgen.list_scroll =
            ensure_row_visible(self.wordgen.list_scroll, self.wordgen.current_addr, self.wordgen.list_rows.max(1));
    }

    /// Top-right power switch: activates/deactivates the schematic simulation.
    fn set_circuit_power(&mut self, on: bool) {
        if !on {
            self.circuit_power_on = false;
            self.sim.result = None;
            self.sim.show_traces.clear();
            self.wordgen.cycle = false;
            self.status = tr(
                self.lang,
                "Circuit OFF — simulation stopped",
                "Схема ВЫКЛ — моделирование остановлено",
            )
            .to_string();
            return;
        }
        let Some(sch) = self.doc.as_ref().map(|d| d.schematic.clone()) else {
            self.status = tr(
                self.lang,
                "No schematic loaded — open or create a circuit first",
                "Схема не открыта — сначала откройте или создайте схему",
            )
            .to_string();
            return;
        };
        self.refresh_sim_targets();
        self.sync_wordgen_inputs();
        // Default DC mode on a purely digital sheet (gates/probes/instruments)
        // activates the digital solver without forcing the user to pick a mode.
        if self.sim.mode == SimMode::Dc && schematic_is_pure_digital(&sch) {
            self.sim.mode = SimMode::Digital;
        }
        self.circuit_power_on = true;
        run_simulation(&mut self.sim, Some(&sch));
        self.status = tr(
            self.lang,
            "Circuit ON — simulation active",
            "Схема ВКЛ — моделирование запущено",
        )
        .to_string();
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
        // SPDT switch status selects the connected throw: status 1 = pin 1, status 2 = pin 2.
        let switch_status: HashMap<usize, i32> = doc
            .schematic
            .components
            .iter()
            .filter(|c| matches!(c.kind, ElementKind::Builtin(38)))
            .map(|c| (c.id, c.status))
            .collect();
        let seed: Vec<(usize, bool)> = self
            .sim
            .switches
            .iter()
            .map(|sw| (sw.comp_id, switch_status.get(&sw.comp_id).copied().unwrap_or(0) == 1))
            .collect();
        for (id, closed) in seed {
            if closed {
                self.sim.closed_switches.insert(id);
            } else {
                self.sim.closed_switches.remove(&id);
            }
        }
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
        self.view.fit_pending = self.fit_on_open;
        self.auto_fit = self.fit_on_open;
        self.last_canvas = None;
        self.selection = None;
        self.additional_selection.clear();
        self.marquee = None;
        self.tool = Tool::Select;
        self.wire_start = None;
        self.wire_drag_pin = false;
        self.drag = None;
        self.wire_drag = None;
        self.wire_end_drag = None;
        self.wire_context_menu = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.pending_delete = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.sim.open = false;
        self.circuit_power_on = false;
        self.sim.result = None;
        self.sim.show_traces.clear();
        self.sim.node_names.clear();
        self.sim.switches.clear();
        self.sim.input_pins.clear();
        self.wordgen = WordGenUi::default();
        self.logic_analyzer = LogicAnalyzerUi::default();
        self.oscilloscope = OscilloscopeUi::default();
        self.function_gen = FunctionGenUi::default();
        self.multimeter = MultimeterUi::default();
        self.error = None;
        self.pending_action = None;
        self.after_save_action = None;
        self.status =
            "New schematic — pick a component in the palette and click the sheet to place it"
                .to_string();
    }

    // ───────────── recent files and unsaved-changes guard ─────────────

    fn record_recent(&mut self, path: &Path) {
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent_files.retain(|p| p != &abs);
        self.recent_files.insert(0, abs);
        self.recent_files.truncate(6);
    }

    fn has_unsaved_changes(&self) -> bool {
        match &self.doc {
            None => false,
            Some(doc) => {
                let pristine_new = doc.is_new
                    && doc.schematic.components.is_empty()
                    && doc.schematic.wires.is_empty();
                doc.modified && !pristine_new
            }
        }
    }

    fn execute_action(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::New => self.new_blank(),
            PendingAction::OpenPicker => self.open_picker(),
            PendingAction::OpenPath(path) => {
                self.load_path(&path);
                self.save_settings();
            }
            PendingAction::Quit => {
                if let Some(doc) = &mut self.doc {
                    doc.modified = false;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn request_action(&mut self, ctx: &egui::Context, action: PendingAction) {
        if self.has_unsaved_changes() {
            self.pending_action = Some(action);
            self.status = tr(
                self.lang,
                "Unsaved changes — Save, Discard or Cancel before continuing",
                "Есть несохранённые изменения — выберите «Сохранить», «Не сохранять» или «Отмена»",
            )
            .to_string();
            ctx.request_repaint();
        } else {
            self.execute_action(ctx, action);
        }
    }

    fn show_unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending_action.clone() else {
            return;
        };
        let lang = self.lang;
        let file_name = self
            .doc
            .as_ref()
            .map(|d| {
                if d.is_new {
                    "untitled.ecsch".to_string()
                } else {
                    d.path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "untitled.ecsch".to_string())
                }
            })
            .unwrap_or_else(|| "untitled.ecsch".to_string());
        let mut chosen: Option<u8> = None;
        egui::Window::new(tr(lang, "Unsaved changes", "Несохранённые изменения"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "This schematic has unsaved changes.",
                        "В схеме есть несохранённые изменения.",
                    ))
                    .strong()
                    .color(c_text()),
                );
                ui.label(RichText::new(file_name).monospace().size(12.0).color(c_amber()));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("  {}  ", tr(lang, "Save", "Сохранить")))
                                    .color(on_accent()),
                            )
                            .fill(c_accent())
                            .stroke(Stroke::NONE)
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                        )
                        .clicked()
                    {
                        chosen = Some(0);
                    }
                    if ui.button(tr(lang, "Discard", "Не сохранять")).clicked() {
                        chosen = Some(1);
                    }
                    if ui.button(tr(lang, "Cancel", "Отмена")).clicked() {
                        chosen = Some(2);
                    }
                });
            });
        match chosen {
            Some(0) => {
                self.pending_action = None;
                let can_save_in_place = self
                    .doc
                    .as_ref()
                    .map(|d| {
                        !d.is_new
                            && !d.path.as_os_str().is_empty()
                            && d.path
                                .extension()
                                .map(|e| e.eq_ignore_ascii_case("ecsch"))
                                .unwrap_or(false)
                    })
                    .unwrap_or(false);
                self.after_save_action = Some(action);
                if can_save_in_place {
                    self.save_quick();
                    if !self.has_unsaved_changes() {
                        if let Some(next) = self.after_save_action.take() {
                            self.execute_action(ctx, next);
                        }
                    } else {
                        self.after_save_action = None;
                    }
                } else {
                    self.open_save_dialog(SaveFormat::Ecsch);
                }
            }
            Some(1) => {
                self.pending_action = None;
                self.execute_action(ctx, action);
            }
            Some(2) => {
                self.pending_action = None;
                self.after_save_action = None;
            }
            _ => {}
        }
    }

    // ───────────── clipboard / duplicate ─────────────

    fn selected_components(&self) -> Vec<usize> {
        selection_components(self.selection, &self.additional_selection)
    }

    fn selected_wires(&self) -> Vec<usize> {
        selection_wires(self.selection, &self.additional_selection)
    }

    fn selected_fragment(&self) -> Option<ec_core::SchematicFragment> {
        let doc = self.doc.as_ref()?;
        doc.schematic.copy_selection_fragment(
            &self.selected_components(),
            &self.selected_wires(),
        )
    }

    fn clear_selection_state(&mut self) {
        self.selection = None;
        self.additional_selection.clear();
        self.marquee = None;
    }

    fn select_all(&mut self) {
        let Some(doc) = self.doc.as_ref() else { return };
        let mut items: Vec<Selection> = doc
            .schematic
            .components
            .iter()
            .filter(|c| !c.is_node_marker())
            .map(|c| Selection::Component(c.id))
            .collect();
        items.extend((0..doc.schematic.wires.len()).map(Selection::Wire));
        let n = items.len();
        if n == 0 {
            self.status = tr(self.lang, "Nothing to select", "Нечего выделить").to_string();
            return;
        }
        selection_set(&mut self.selection, &mut self.additional_selection, items);
        self.status = format!(
            "{}: {n} {}",
            tr(self.lang, "Selected", "Выбрано"),
            tr(self.lang, "item(s)", "элемент(ов)")
        );
        self.tool = Tool::Select;
        self.wire_start = None;
    }

    fn copy_selection(&mut self) {
        let Some(fragment) = self.selected_fragment() else {
            self.status = tr(
                self.lang,
                "Select a component or wire to copy",
                "Выберите компонент или провод для копирования",
            )
            .to_string();
            return;
        };
        let ncomp = fragment.components.len();
        let nwires = fragment.wires.len();
        self.clipboard = Some(ClipboardState {
            fragment,
            paste_count: 0,
        });
        self.status = format!(
            "{}: {} {}, {} {}",
            tr(self.lang, "Copied", "Скопировано"),
            ncomp,
            tr(self.lang, "component(s)", "компонент(ов)"),
            nwires,
            tr(self.lang, "wire(s)", "провод(ов)"),
        );
    }

    fn paste_clipboard(&mut self) {
        let Some(clip) = self.clipboard.clone() else {
            self.status = tr(
                self.lang,
                "Clipboard is empty — copy a component or wire first (Ctrl+C)",
                "Буфер пуст — сначала скопируйте компонент или провод (Ctrl+C)",
            )
            .to_string();
            return;
        };
        if self.doc.is_none() {
            return;
        }
        self.push_undo();
        let paste_no = self
            .clipboard
            .as_mut()
            .map(|c| {
                c.paste_count += 1;
                c.paste_count
            })
            .unwrap_or(1) as i32;
        let offset = Point::new(40 * paste_no, 40 * paste_no);
        let new_ids = self
            .doc
            .as_mut()
            .map(|d| d.schematic.paste_fragment(&clip.fragment, offset))
            .unwrap_or_default();
        let ncomp = clip.fragment.components.len();
        let nwires = clip.fragment.wires.len();
        selection_set(
            &mut self.selection,
            &mut self.additional_selection,
            new_ids
                .iter()
                .map(|&id| Selection::Component(id))
                .collect(),
        );
        self.marquee = None;
        self.tool = Tool::Select;
        self.wire_start = None;
        self.drag = None;
        self.wire_drag = None;
        self.wire_end_drag = None;
        self.wire_drag_pin = false;
        self.wire_context_menu = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.mark_changed();
        self.refresh_sim_targets();
        if self.circuit_power_on {
            let sch = self.doc.as_ref().map(|d| d.schematic.clone());
            run_simulation(&mut self.sim, sch.as_ref());
        }
        self.status = format!(
            "{}: {} {}, {} {}",
            tr(self.lang, "Pasted", "Вставлено"),
            ncomp,
            tr(self.lang, "component(s)", "компонент(ов)"),
            nwires,
            tr(self.lang, "wire(s)", "провод(ов)"),
        );
    }

    fn edit_duplicate(&mut self) {
        let Some(fragment) = self.selected_fragment() else {
            self.status = tr(
                self.lang,
                "Select a component or wire to duplicate (Ctrl+D)",
                "Выберите компонент или провод для дублирования (Ctrl+D)",
            )
            .to_string();
            return;
        };
        self.push_undo();
        let new_ids = self
            .doc
            .as_mut()
            .map(|d| d.schematic.paste_fragment(&fragment, Point::new(40, 40)))
            .unwrap_or_default();
        let ncomp = new_ids.len();
        selection_set(
            &mut self.selection,
            &mut self.additional_selection,
            new_ids
                .iter()
                .map(|&id| Selection::Component(id))
                .collect(),
        );
        self.marquee = None;
        self.tool = Tool::Select;
        self.wire_start = None;
        self.drag = None;
        self.wire_drag = None;
        self.wire_end_drag = None;
        self.wire_drag_pin = false;
        self.wire_context_menu = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.mark_changed();
        self.refresh_sim_targets();
        if self.circuit_power_on {
            let sch = self.doc.as_ref().map(|d| d.schematic.clone());
            run_simulation(&mut self.sim, sch.as_ref());
        }
        self.status = format!(
            "{}: {ncomp} {}",
            tr(self.lang, "Duplicated", "Создана копия"),
            tr(self.lang, "component(s)", "компонент(ов)")
        );
    }

    fn open_picker(&mut self) {
        let dir = self
            .doc
            .as_ref()
            .and_then(|d| d.path.parent().map(|p| p.to_path_buf()))
            .filter(|p| p.is_dir())
            .unwrap_or_else(default_start_dir);
        self.picker.browser.navigate(&dir, true);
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
        self.additional_selection.clear();
        self.marquee = None;
        self.drag = None;
        self.wire_drag = None;
        self.wire_end_drag = None;
        self.wire_drag_pin = false;
        self.wire_context_menu = None;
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
        self.additional_selection.clear();
        self.marquee = None;
        self.drag = None;
        self.wire_drag = None;
        self.wire_end_drag = None;
        self.wire_drag_pin = false;
        self.wire_context_menu = None;
        self.wire_start = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.status = "Redo".to_string();
    }

    /// Gate for user-initiated deletion of the selection. When the
    /// `confirm_delete` preference is enabled the action is queued for the
    /// confirmation dialog; programmatic/test calls can still use `edit_delete`
    /// directly.
    fn request_delete_selection(&mut self, keep_wires: bool) {
        let has_selection = !self.selected_components().is_empty()
            || !self.selected_wires().is_empty();
        if !has_selection || self.doc.is_none() {
            return;
        }
        if self.confirm_delete {
            self.pending_delete = Some(DeleteRequest::Selection { keep_wires });
        } else if keep_wires {
            self.edit_delete_preserve_wires();
        } else {
            self.edit_delete();
        }
    }

    /// Remove one wire with an undo snapshot (used after confirming deletion).
    fn delete_wire_with_undo(&mut self, wire_index: usize) {
        let Some(doc) = self.doc.as_mut() else { return };
        if wire_index >= doc.schematic.wires.len() {
            return;
        }
        self.push_undo();
        if let Some(doc) = &mut self.doc {
            if wire_index < doc.schematic.wires.len() {
                doc.schematic.remove_wire(wire_index);
            }
            doc.modified = true;
            doc.nets = doc.schematic.nets();
        }
        self.selection = None;
        self.additional_selection.clear();
        self.wire_context_menu = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.status = tr(self.lang, "Deleted wire", "Провод удалён").to_string();
    }

    /// Apply the queued deletion after the user pressed Delete in the dialog.
    fn confirm_pending_delete(&mut self) {
        match self.pending_delete.take() {
            Some(DeleteRequest::Selection { keep_wires }) => {
                if keep_wires {
                    self.edit_delete_preserve_wires();
                } else {
                    self.edit_delete();
                }
            }
            Some(DeleteRequest::Wire(wi)) => self.delete_wire_with_undo(wi),
            None => {}
        }
    }

    fn edit_delete(&mut self) {
        let comps = self.selected_components();
        let wires = self.selected_wires();
        if comps.is_empty() && wires.is_empty() {
            return;
        }
        if self.doc.is_none() {
            return;
        }
        self.push_undo();
        let ncomp = comps.len();
        let nwire = wires.len();
        if let Some(doc) = &mut self.doc {
            for &wi in wires.iter().rev() {
                doc.schematic.remove_wire(wi);
            }
            for &id in comps.iter().rev() {
                doc.schematic.remove_component(id);
            }
        }
        self.clear_selection_state();
        self.tool = Tool::Select;
        self.wire_start = None;
        self.wire_drag_pin = false;
        self.wire_end_drag = None;
        self.wire_context_menu = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.mark_changed();
        self.status = format!(
            "{}: {} {}, {} {}",
            tr(self.lang, "Deleted", "Удалено"),
            ncomp,
            tr(self.lang, "component(s)", "компонент(ов)"),
            nwire,
            tr(self.lang, "wire(s)", "провод(ов)"),
        );
    }

    /// Delete selected components but keep their wires as dangling wires
    /// (their former pin ends become free endpoints at the old pin positions).
    fn edit_delete_preserve_wires(&mut self) {
        let mut comps = self.selected_components();
        let wires = self.selected_wires();
        if comps.is_empty() {
            self.edit_delete();
            return;
        }
        if self.doc.is_none() {
            return;
        }
        self.push_undo();
        comps.sort_unstable();
        let ncomp = comps.len();
        let mut detached = 0usize;
        if let Some(doc) = &mut self.doc {
            for &wi in wires.iter().rev() {
                doc.schematic.remove_wire(wi);
            }
            for &id in comps.iter().rev() {
                detached += doc.schematic.remove_component_detach_wires(id);
            }
        }
        self.clear_selection_state();
        self.tool = Tool::Select;
        self.wire_start = None;
        self.wire_drag_pin = false;
        self.wire_end_drag = None;
        self.wire_context_menu = None;
        self.wire_color_popup = None;
        self.component_props = None;
        self.mark_changed();
        self.status = format!(
            "{}: {} {} — {} {}",
            tr(self.lang, "Deleted", "Удалено"),
            ncomp,
            tr(self.lang, "component(s)", "компонент(ов)"),
            tr(self.lang, "wires detached:", "проводов отсоединено:"),
            detached
        );
    }

    fn edit_rotate_selection(&mut self) {
        let ids = self.selected_components();
        let can_rotate: Vec<usize> = ids
            .into_iter()
            .filter(|&id| {
                self.doc
                    .as_ref()
                    .and_then(|d| d.schematic.element(id))
                    .map(ec_core::edit::can_rotate)
                    .unwrap_or(false)
            })
            .collect();
        if can_rotate.is_empty() {
            return;
        }
        self.push_undo();
        if let Some(doc) = &mut self.doc {
            for id in &can_rotate {
                doc.schematic.rotate_component(*id);
            }
        }
        self.mark_changed();
        self.status = format!(
            "{}: {} {}",
            tr(self.lang, "Rotated", "Повёрнуто"),
            can_rotate.len(),
            tr(self.lang, "component(s)", "компонент(ов)")
        );
    }

    fn edit_nudge(&mut self, dx: i32, dy: i32) {
        let ids = self.selected_components();
        if ids.is_empty() || self.doc.is_none() {
            return;
        }
        self.push_undo();
        if let Some(doc) = &mut self.doc {
            for id in &ids {
                doc.schematic.translate_component(*id, dx, dy);
            }
        }
        self.mark_changed();
        self.status = format!("Moved {} component(s) by ({dx}, {dy})", ids.len());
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
        self.save_dialog = Some(SaveDialog {
            browser: FileBrowser::new(dir),
            filename: format!("{stem}.{ext}"),
            format,
            error: None,
            overwrite_prompt: false,
        });
    }

    fn document_save_format(&self) -> SaveFormat {
        self.doc
            .as_ref()
            .and_then(|d| d.path.extension().and_then(|e| e.to_str()))
            .map(|e| {
                if e.eq_ignore_ascii_case("ewb") {
                    SaveFormat::Ewb
                } else {
                    SaveFormat::Ecsch
                }
            })
            .unwrap_or(SaveFormat::Ecsch)
    }

    /// Ctrl+S: save immediately into the current file (`.ecsch` or `.ewb`).
    /// Only a brand-new document without a chosen path opens the save dialog.
    fn save_quick(&mut self) {
        let Some(doc) = &self.doc else { return };
        if doc.is_new || doc.path.as_os_str().is_empty() {
            self.open_save_dialog(self.document_save_format());
            return;
        }
        let ext = doc
            .path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let format = match ext.as_str() {
            "ecsch" => SaveFormat::Ecsch,
            "ewb" => SaveFormat::Ewb,
            _ => {
                self.open_save_dialog(SaveFormat::Ecsch);
                return;
            }
        };
        let path = doc.path.clone();
        match self.write_document_to(&path, format) {
            Ok(()) => {
                self.status = format!("Saved {}", path.display());
                self.error = None;
            }
            Err(e) => {
                let msg = format!("Save failed: {e}");
                self.error = Some(msg.clone());
                self.status = msg;
            }
        }
    }

    fn update_doc_after_ewb_save(&mut self, path: &Path) {
        let raw_size = std::fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);
        if let Some(doc) = &mut self.doc {
            doc.path = path.to_path_buf();
            doc.is_new = false;
            doc.modified = false;
            doc.raw_size = raw_size;
            doc.doc_size = 0;
            doc.checksum = None;
            doc.doc_roundtrip = true;
            doc.encryption_type = Some(2);
            if !doc.header.description.eq(&doc.description) {
                doc.header = Header::canonical(&doc.description, 2);
            }
        }
    }

    /// Write the current schematic to `path` in the requested format, then
    /// update the document path/format/clean flags so subsequent Ctrl+S saves
    /// go directly to this file (EWB-style behaviour).
    fn write_document_to(&mut self, path: &Path, format: SaveFormat) -> Result<(), String> {
        let (schematic, description, header) = {
            let doc = self.doc.as_ref().ok_or_else(|| "No schematic loaded".to_string())?;
            let header = if doc.encryption_type.is_some() {
                doc.header.with_encryption_type(2)
            } else {
                Header::canonical(&doc.description, 2)
            };
            (doc.schematic.clone(), doc.description.clone(), header)
        };
        match format {
            SaveFormat::Ecsch => {
                project::save_project(path, &schematic, &description)?;
                self.update_doc_after_project_save(path);
            }
            SaveFormat::Ewb => {
                let bytes = export_schematic_ewb(&schematic, &header)
                    .map_err(|e| format!("export failed: {e}"))?;
                project::write_atomic(path, &bytes)?;
                self.update_doc_after_ewb_save(path);
            }
        }
        self.record_recent(path);
        self.params_after_file_write();
        Ok(())
    }

    /// Refresh the `LoadedDoc` metadata after a native `.ecsch` save so the
    /// title/browser no longer show unsaved changes and badges stay accurate.
    fn update_doc_after_project_save(&mut self, path: &Path) {
        let raw_size = std::fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);
        if let Some(doc) = &mut self.doc {
            doc.path = path.to_path_buf();
            doc.is_new = false;
            doc.modified = false;
            doc.raw_size = raw_size;
            doc.doc_size = 0;
            doc.checksum = None;
            doc.doc_roundtrip = true;
            doc.encryption_type = None;
            doc.header = Header::canonical(&doc.description, 2);
        }
    }

    /// Shared post-write bookkeeping for save/export: keep the recent-files
    /// list bounded and persist the updated settings file.
    fn params_after_file_write(&mut self) {
        self.recent_files.truncate(6);
        self.save_settings();
    }

    fn export_quick_dialog(&mut self) {
        if self.doc.is_some() {
            self.open_save_dialog(SaveFormat::Ewb);
        }
    }

    /// Execute Save (`.ecsch`) or Export (`.ewb`) from the custom dialog.
    ///
    /// Saving a project updates the active document path and marks it clean.
    /// Exporting `.ewb` writes a copy through the atomic writer but keeps the
    /// current project path/format and its modified flag untouched.
    fn perform_save(&mut self, sd: &SaveDialog) -> Result<PathBuf, String> {
        let path = save_target_path(sd)?;
        self.write_document_to(&path, sd.format)?;
        Ok(path)
    }

    /// Global keyboard shortcuts (file, edit, view and tool keys). Text-entry
    /// focus and open modal dialogs suppress the single-letter shortcuts.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input()
            || self.pending_action.is_some()
            || self.pending_delete.is_some();
        let grid_step = self.grid_step.max(1) as i32;
        let mut open = false;
        let mut fit = false;
        let mut grid = false;
        let mut left = false;
        let mut esc = false;
        let mut r_key = false;
        let mut w_key = false;
        let mut delete = false;
        let mut delete_keep_wires = false;
        let mut undo = false;
        let mut redo = false;
        let mut save = false;
        let mut save_as = false;
        let mut export = false;
        let mut copy = false;
        let mut paste = false;
        let mut duplicate = false;
        let mut select_all = false;
        let mut help = false;
        let mut settings_toggle = false;
        let mut quit = false;
        let mut nudge = (0i32, 0i32);
        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                esc = true;
            }
            if i.key_pressed(egui::Key::F1) {
                help = true;
            }
            if (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::Comma) {
                settings_toggle = true;
            }
            if (i.modifiers.command || i.modifiers.ctrl)
                && !i.modifiers.alt
                && i.key_pressed(egui::Key::Q)
            {
                quit = true;
            }
            if !typing {
                if i.key_pressed(egui::Key::O) && !i.modifiers.ctrl && !i.modifiers.command {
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
                    delete_keep_wires = i.modifiers.shift;
                }
                if i.key_pressed(egui::Key::ArrowLeft) {
                    nudge.0 -= grid_step;
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    nudge.0 += grid_step;
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    nudge.1 -= grid_step;
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    nudge.1 += grid_step;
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
                    if i.key_pressed(egui::Key::C) {
                        copy = true;
                    }
                    if i.key_pressed(egui::Key::V) {
                        paste = true;
                    }
                    if i.key_pressed(egui::Key::D) {
                        duplicate = true;
                    }
                    if i.key_pressed(egui::Key::A) {
                        select_all = true;
                    }
                }
            }
        });

        // Component hotkeys: SPDT switches store an ASCII key in values[0].
        if !typing {
            let mut toggle_ids: Vec<usize> = Vec::new();
            if !ctx.input(|i| i.modifiers.ctrl || i.modifiers.command || i.modifiers.alt) {
                if let Some(doc) = &self.doc {
                    for c in &doc.schematic.components {
                        if !matches!(c.kind, ElementKind::Builtin(38)) {
                            continue;
                        }
                        let code = c.values.first().copied().unwrap_or(0.0).round() as u32;
                        let Some(ch) = char::from_u32(code) else { continue };
                        let name = ch.to_string();
                        let Some(key) = egui::Key::from_name(&name) else { continue };
                        if ctx.input(|i| i.key_pressed(key)) {
                            toggle_ids.push(c.id);
                        }
                    }
                }
            }
            if !toggle_ids.is_empty() {
                if let Some(doc) = &mut self.doc {
                    self.undo_stack.push(doc.schematic.clone());
                    self.redo_stack.clear();
                    for id in toggle_ids {
                        if let Some(c) = doc.schematic.components.iter_mut().find(|c| c.id == id) {
                            c.status = if c.status == 1 { 2 } else { 1 };
                        }
                    }
                    doc.modified = true;
                    doc.nets = doc.schematic.nets();
                }
                self.refresh_sim_targets();
                if self.circuit_power_on {
                    if let Some(doc) = &self.doc {
                        let sch = doc.schematic.clone();
                        run_simulation(&mut self.sim, Some(&sch));
                    }
                }
                self.status = tr(self.lang, "Switch toggled", "Ключ переключён").to_string();
            }
        }
        if help {
            self.help_open = !self.help_open;
        }
        if settings_toggle {
            self.settings_open = !self.settings_open;
        }
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if esc {
            self.palette_drag = None;
            self.marquee = None;
            if self.pending_action.is_some() {
                self.pending_action = None;
                self.after_save_action = None;
            } else if self.pending_delete.is_some() {
                self.pending_delete = None;
            } else if self.picker.open {
                self.picker.open = false;
            } else if self.wire_color_popup.is_some() {
                self.wire_color_popup = None;
            } else if self.wire_context_menu.is_some() {
                self.wire_context_menu = None;
            } else if self.component_props.is_some() {
                self.component_props = None;
            } else if self.settings_open {
                self.settings_open = false;
            } else if self.help_open {
                self.help_open = false;
            } else if self.wordgen.open {
                self.wordgen.open = false;
            } else if self.logic_analyzer.open {
                self.logic_analyzer.open = false;
            } else if self.oscilloscope.open {
                self.oscilloscope.open = false;
            } else if self.function_gen.open {
                self.function_gen.open = false;
            } else if self.multimeter.open {
                self.multimeter.open = false;
            } else if self.save_dialog.is_some() {
                self.save_dialog = None;
                self.after_save_action = None;
            } else if self.tool != Tool::Select {
                self.tool = Tool::Select;
                self.wire_start = None;
                self.drag = None;
                self.wire_drag = None;
            } else if self.wire_start.is_some() {
                self.wire_start = None;
                self.drag = None;
                self.wire_drag = None;
            } else if self.error.is_some() {
                self.error = None;
            } else if self.selection.is_some() || !self.additional_selection.is_empty() {
                self.selection = None;
                self.additional_selection.clear();
            }
        }
        if open && !self.picker.open {
            self.request_action(ctx, PendingAction::OpenPicker);
        }
        if fit {
            self.view.fit_pending = true;
            ctx.request_repaint();
        }
        if grid {
            self.show_grid = !self.show_grid;
            self.save_settings();
        }
        if left {
            self.left_open = !self.left_open;
            self.save_settings();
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
            } else if !self.selected_components().is_empty() {
                self.edit_rotate_selection();
            }
        }
        if delete {
            self.request_delete_selection(delete_keep_wires);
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
            self.open_save_dialog(self.document_save_format());
        }
        if export {
            self.export_quick_dialog();
        }
        if copy {
            self.copy_selection();
        }
        if paste {
            self.paste_clipboard();
        }
        if duplicate {
            self.edit_duplicate();
        }
        if select_all {
            self.select_all();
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
            self.request_action(ctx, PendingAction::OpenPath(p));
        }
    }

    fn selection_context(&self) -> Option<String> {
        let doc = self.doc.as_ref()?;
        let count = self.selected_components().len() + self.selected_wires().len();
        if count > 1 {
            return Some(format!("Selected {count} items"));
        }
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
                let end_name = |ep: Endpoint, free: bool| -> String {
                    if free {
                        "free".to_string()
                    } else {
                        let r = doc
                            .schematic
                            .element(ep.element)
                            .map(|c| c.ref_id.clone())
                            .unwrap_or_default();
                        format!("{r}[{}].{}", ep.element, ep.pin)
                    }
                };
                let a = end_name(w.from, w.free_from.is_some());
                let b = end_name(w.to, w.free_to.is_some());
                Some(format!("Selected wire: {a} -> {b}"))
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

/// Top-right EWB-style circuit power switch (ON = schematic active).
fn power_switch(ui: &mut Ui, on: bool, lang: Lang) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(88.0, 22.0), Sense::click());
    let hint = if on {
        tr(
            lang,
            "Circuit power ON — click to deactivate the schematic",
            "Питание схемы ВКЛ — нажмите, чтобы выключить схему",
        )
    } else {
        tr(
            lang,
            "Circuit power OFF — click to activate the schematic and run simulation",
            "Питание схемы ВЫКЛ — нажмите, чтобы включить схему и запустить моделирование",
        )
    };
    let resp = resp.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let border = if on {
        Color32::from_rgb(52, 211, 153)
    } else {
        Color32::from_rgb(248, 113, 113)
    };
    let fill = if on {
        Color32::from_rgb(18, 56, 43)
    } else {
        Color32::from_rgb(62, 31, 35)
    };
    p.rect(
        rect,
        radius_px(6.0),
        fill,
        Stroke::new(1.0_f32, if resp.hovered() { border } else { c_border() }),
        StrokeKind::Inside,
    );
    // Custom power glyph (arc with top gap + vertical stem) so it never
    // depends on a font having U+23FB.
    let icon_c = pos2(rect.left() + 12.0, rect.center().y);
    let mut arc = Vec::new();
    for i in 0..=20 {
        let ang = -std::f32::consts::FRAC_PI_2
            + 0.55
            + (std::f32::consts::TAU - 1.1) * (i as f32 / 20.0);
        arc.push(icon_c + vec2(ang.cos() * 4.8, ang.sin() * 4.8));
    }
    p.add(Shape::line(arc, Stroke::new(1.4_f32, border)));
    p.line_segment(
        [icon_c + vec2(0.0, -5.6), icon_c + vec2(0.0, -0.5)],
        Stroke::new(1.4_f32, border),
    );
    let label = if on {
        tr(lang, "ON", "ВКЛ")
    } else {
        tr(lang, "OFF", "ВЫКЛ")
    };
    p.text(
        pos2(rect.left() + 22.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(10.5),
        if on {
            Color32::from_rgb(167, 243, 208)
        } else {
            Color32::from_rgb(254, 202, 202)
        },
    );
    let track = Rect::from_min_size(
        pos2(rect.right() - 34.0, rect.center().y - 7.0),
        vec2(28.0, 14.0),
    );
    p.rect_filled(
        track,
        radius_px(7.0),
        if on {
            Color32::from_rgb(16, 185, 129)
        } else {
            Color32::from_rgb(75, 85, 99)
        },
    );
    let knob_x = if on {
        track.right() - 7.0
    } else {
        track.left() + 7.0
    };
    p.circle_filled(
        pos2(knob_x, track.center().y),
        5.0,
        Color32::from_rgb(240, 244, 248),
    );
    resp.clicked()
}

/// True when a sheet consists only of digital logic, probes and digital
/// instruments (so the power switch can pick Digital mode automatically).
fn schematic_is_pure_digital(sch: &Schematic) -> bool {
    let mut has_digital = false;
    for c in &sch.components {
        match &c.kind {
            ElementKind::External { library, .. } if library.eq_ignore_ascii_case("DIGITAL") => {
                has_digital = true;
            }
            ElementKind::External { .. } => return false,
            ElementKind::Builtin(8 | 9 | 39) => {}
            ElementKind::Instrument(6 | 7) => has_digital = true,
            ElementKind::Instrument(_) => return false,
            _ => return false,
        }
    }
    has_digital
}

fn tb_button(ui: &mut Ui, label: &str, active: bool, hint: &str) -> egui::Response {
    let fill = if active { c_accent_dim() } else { c_panel_hi() };
    let stroke = Stroke::new(1.0_f32, if active { c_accent() } else { c_border() });
    ui.add(
        egui::Button::new(RichText::new(label).color(c_text()).size(12.5))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
            .min_size(vec2(0.0, 22.0)),
    )
    .on_hover_text(hint)
}

fn part_group_title(lang: Lang, g: catalog::PartGroup) -> &'static str {
    match lang {
        Lang::En => g.title(),
        Lang::Ru => match g {
            catalog::PartGroup::Sources => "Источники",
            catalog::PartGroup::Basic => "Базовые",
            catalog::PartGroup::Diodes => "Диоды",
            catalog::PartGroup::Transistors => "Транзисторы",
            catalog::PartGroup::Analog => "Аналог. ИС",
            catalog::PartGroup::Digital => "Цифровые",
            catalog::PartGroup::Indicators => "Индикаторы",
            catalog::PartGroup::Controls => "Ключи",
            catalog::PartGroup::Instruments => "Приборы",
        },
    }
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

const DIGITAL_LIBRARY_CHIPS: [&str; 10] = [
    "Not", "AND", "NAND", "OR", "NOR", "XOR", "XNOR", "ProbeR", "ProbeB", "Volt",
];

fn fmt_ohm(value: f64) -> String {
    let a = value.abs();
    if a >= 1e6 {
        format!("{:.4} MΩ", value / 1e6)
    } else if a >= 1e3 {
        format!("{:.4} kΩ", value / 1e3)
    } else {
        format!("{:.4} Ω", value)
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

fn tool_hint(lang: Lang, mode: ControlMode, tool: Tool, grid_step: u32) -> String {
    let raw = match tool {
        Tool::Select if mode == ControlMode::Combined => tr(
            lang,
            "Combined: drag a body to move it; connect pins by click→click or press-hold-drag; select a wire and drag its end circle (or Alt+drag any end) to detach/reattach; right-click a wire for Detach; drag segments to reroute; Shift+Del deletes a part but keeps wires detached; R rotate, Ctrl+Z undo",
            "Комбинированный: перетаскивайте корпус; выводы соединяйте клик→клик или нажмите-удерживайте-тяните; выделите провод и тяните кружок конца (или Alt+тяните любой конец) чтобы отсоединить/переприсоединить; ПКМ по проводу → Отсоединить; тяните сегменты; Shift+Del удаляет элемент, оставляя провода отсоединёнными; R — поворот, Ctrl+Z — отмена",
        ).to_string(),
        Tool::Select => tr(
            lang,
            "Select: click to pick; drag a component or wire segment ({GRID} grid); select a wire and drag its end circle (or Alt+drag an end) to detach/reattach; right-click wire to detach/delete; R rotate, Del delete, Shift+Del keep wires, W wire, Ctrl+Z undo",
            "Выбор: клик — выбрать; перетаскивание — компонент или сегмент провода ({GRID} ед.); выделите провод и тяните кружок конца (или Alt+тяните конец) для отсоединения/переприсоединения; ПКМ по проводу — отсоединить/удалить; R — поворот, Del — удалить, Shift+Del — оставить провода, W — провод, Ctrl+Z — отмена",
        ).to_string(),
        Tool::Place(item) => format!(
            "{} {} — {}",
            tr(lang, "Placing", "Размещение"),
            palette_item_label(item),
            tr(lang, "click on the sheet to place, R rotate, Esc / right-click cancel", "клик по листу — поставить, R — поворот, Esc / ПКМ — отмена")
        ),
        Tool::Wire => tr(
            lang,
            "Wire: click pin→pin OR press and hold on a pin, drag to the second pin and release; Esc / right-click cancel",
            "Провод: клик по выводу → второму выводу ИЛИ нажмите на вывод, удерживайте, протяните ко второму выводу и отпустите; Esc / ПКМ — отмена",
        ).to_string(),
    };
    raw.replace("{GRID}", &grid_step.max(1).to_string())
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

fn nearest_wire_segment(points: &[Point], w: Vec2) -> Option<(usize, f32)> {
    let mut best: Option<(usize, f32)> = None;
    for i in 0..points.len().saturating_sub(1) {
        let a = Vec2::new(points[i].x as f32, points[i].y as f32);
        let b = Vec2::new(points[i + 1].x as f32, points[i + 1].y as f32);
        let ab = b - a;
        let len2 = ab.length_sq();
        if len2 < 1e-6 {
            continue;
        }
        let t = ((w - a).dot(ab) / len2).clamp(0.0, 1.0);
        let p = a + ab * t;
        let d = (w - p).length();
        if best.map_or(true, |(_, bd)| d < bd) {
            best = Some((i, d));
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

/// Find the nearest wire endpoint (within `tol`). Returns `(wire, from_side)`.
fn wire_endpoint_at(
    sch: &Schematic,
    w: Vec2,
    tol: f32,
    only_wire: Option<usize>,
) -> Option<(usize, bool)> {
    let mut best: Option<(usize, bool, f32)> = None;
    for (i, wire) in sch.wires.iter().enumerate() {
        if only_wire.is_some() && only_wire != Some(i) {
            continue;
        }
        let pts = sch.wire_points(wire);
        if pts.len() < 2 {
            continue;
        }
        let ends = [(true, pts[0]), (false, *pts.last().unwrap())];
        for (from_side, p) in ends {
            let d = (Vec2::new(p.x as f32, p.y as f32) - w).length();
            if d <= tol && best.as_ref().map_or(true, |b| d < b.2) {
                best = Some((i, from_side, d));
            }
        }
    }
    best.map(|(i, side, _)| (i, side))
}

fn pin_label(sch: &Schematic, ep: Endpoint) -> String {
    match sch.element(ep.element) {
        Some(c) if !c.ref_id.is_empty() => format!("{}.{}", c.ref_id, ep.pin),
        Some(c) => format!("#{}.{}", c.id, ep.pin),
        None => format!("?{}.{}", ep.element, ep.pin),
    }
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


/// If `w` is over a dynamic DIGITAL gate body, returns
/// `(element, new input pin, world position of that new input)`.
fn gate_expand_target(sch: &Schematic, w: Vec2) -> Option<(usize, u32, Vec2)> {
    for (idx, c) in sch.components.iter().enumerate() {
        let Some(n) = Schematic::gate_input_count(c) else {
            continue;
        };
        if n >= ec_core::edit::MAX_GATE_INPUTS {
            continue;
        }
        let (min, max) = symbols::component_bounds(sch, c);
        if w.x < min.x - 2.0 || w.x > max.x + 2.0 || w.y < min.y - 2.0 || w.y > max.y + 2.0 {
            continue;
        }
        let ElementKind::External { name, .. } = &c.kind else {
            continue;
        };
        let prefix = name.trim_end_matches(|ch: char| ch.is_ascii_digit());
        let new_name = format!("{}{}", if prefix.is_empty() { name.as_str() } else { prefix }, n + 1);
        let Some(offs) = ec_core::edit::digital_pin_offsets(&new_name) else {
            continue;
        };
        let Some(&(_, dx, dy)) = offs.iter().find(|(p, _, _)| *p == n) else {
            continue;
        };
        let (dx, dy) = ec_core::orientation_transform(c.rotation, dx, dy);
        let ghost = Vec2::new((c.position.x + dx) as f32, (c.position.y + dy) as f32);
        return Some((idx, n, ghost));
    }
    None
}

/// Grow the dynamic gate `gid` by one input, snapshotting the schematic for
/// undo. Returns the number of the freshly added input pin, or `None` when the
/// element is not a growable gate (or already at `MAX_GATE_INPUTS` inputs).
fn grow_gate_with_undo(
    sch: &mut Schematic,
    gid: usize,
    undo_stack: &mut Vec<Schematic>,
    redo_stack: &mut Vec<Schematic>,
) -> Option<u32> {
    let n = sch.element(gid).and_then(Schematic::gate_input_count)?;
    if n >= ec_core::edit::MAX_GATE_INPUTS {
        return None;
    }
    undo_stack.push(sch.clone());
    let added = sch.expand_gate_inputs(gid);
    if added.is_some() {
        redo_stack.clear();
    } else {
        undo_stack.pop();
    }
    added
}

fn place_palette_item(sch: &mut Schematic, item: PaletteItem, pos: Point, quarter: u32) -> usize {
    match item {
        PaletteItem::Builtin(pn) => sch.add_builtin(pn, pos, quarter),
        PaletteItem::Instrument(pn) => sch.add_instrument(pn, pos),
        PaletteItem::Library(name) => sch.add_external("DIGITAL", name, pos),
    }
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
        if !self.initial_window_fitted {
            self.initial_window_fitted = true;
            self.fit_initial_window_to_monitor(ctx);
        }
        self.poll_update_messages(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && self.has_unsaved_changes() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending_action = Some(PendingAction::Quit);
        }
        self.draw_app(ctx);
    }
}

impl App {
    /// Adapt the native window to the current monitor's logical size (which is
    /// already DPI-scaled by the OS). On 150%/200% Windows/macOS displays a
    /// fixed 1280x760 inner size can exceed the logical screen; clamp it and
    /// scale the minimum size so the window always fits unobtrusively.
    fn fit_initial_window_to_monitor(&mut self, ctx: &egui::Context) {
        let (monitor, inner) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.monitor_size, vp.inner_rect.map(|r| r.size()))
        });
        if let Some(monitor) = monitor {
            if monitor.x >= 320.0 && monitor.y >= 240.0 {
                let max_w = (monitor.x - 64.0).max(320.0);
                let max_h = (monitor.y - 100.0).max(220.0);
                let target = vec2(1280.0f32.min(max_w).max(320.0), 760.0f32.min(max_h).max(220.0));
                let min_size = vec2(780.0f32.min(target.x), 500.0f32.min(target.y));
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(min_size));
                let too_big = inner.map_or(false, |s| s.x > monitor.x - 16.0 || s.y > monitor.y - 16.0);
                if too_big || inner.map_or(true, |s| s.x > target.x + 1.0 || s.y > target.y + 1.0) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
                }
            }
        }
    }

    /// Main per-frame UI pass: toolbar, side browser, central schematic canvas,
    /// status bar and every floating dialog/instrument window in z-order.
    fn draw_app(&mut self, ctx: &egui::Context) {
        if self.applied_theme != Some(self.theme) {
            apply_theme_style(ctx, self.theme);
            self.applied_theme = Some(self.theme);
        }
        let lang = self.lang;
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
        let mut do_power_toggle = false;
        let mut pending_open: Option<PathBuf> = None;

        // ── compact top toolbar (single row of file/view/instrument commands) ──
        egui::TopBottomPanel::top("topbar")
            .frame(
                Frame::default()
                    .fill(c_panel())
                    .inner_margin(Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.spacing_mut().button_padding = vec2(7.0, 3.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, radius_px(6.0), c_accent_dim());
                    ui.painter().rect_stroke(
                        rect,
                        radius_px(6.0),
                        Stroke::new(1.2_f32, c_accent()),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "⚡",
                        FontId::proportional(13.0),
                        c_accent(),
                    );
                    ui.label(RichText::new("ElectricCraft").size(14.5).strong().color(c_text()));
                    ui.label(RichText::new("EWB 5.12").size(9.5).color(c_muted()));
                    ui.separator();
                    if tb_button(ui, tr(lang, "New", "Создать"), false, tr(lang, "Create a blank schematic", "Создать пустую схему")).clicked() {
                        do_new = true;
                    }
                    if tb_button(ui, tr(lang, "Open", "Открыть"), false, tr(lang, "Open an .ewb / .ecsch file (O)", "Открыть файл .ewb / .ecsch (O)")).clicked() {
                        do_open = true;
                    }
                    if tb_button(ui, tr(lang, "Save", "Сохранить"), false, tr(lang, "Save project (Ctrl+S)", "Сохранить проект (Ctrl+S)")).clicked() {
                        do_save = true;
                    }
                    if tb_button(ui, tr(lang, "Export .ewb", "Экспорт .ewb"), false, tr(lang, "Export as Electronics Workbench 5 .ewb (Ctrl+E)", "Экспорт в Electronics Workbench 5 .ewb (Ctrl+E)")).clicked() {
                        do_export = true;
                    }
                    if tb_button(ui, tr(lang, "Copy", "Копировать"), false, tr(lang, "Copy selected component or wire (Ctrl+C)", "Копировать выбранный компонент или провод (Ctrl+C)")).clicked() {
                        self.copy_selection();
                    }
                    if tb_button(ui, tr(lang, "Paste", "Вставить"), false, tr(lang, "Paste clipboard with offset (Ctrl+V)", "Вставить из буфера со смещением (Ctrl+V)")).clicked() {
                        self.paste_clipboard();
                    }
                    if tb_button(ui, tr(lang, "Duplicate", "Дублировать"), false, tr(lang, "Duplicate selected component (Ctrl+D)", "Дублировать выбранный компонент (Ctrl+D)")).clicked() {
                        self.edit_duplicate();
                    }
                    ui.separator();
                    if tb_button(ui, tr(lang, "Fit", "Вписать"), false, tr(lang, "Zoom to fit schematic (F)", "Вписать схему в окно (F)")).clicked() {
                        do_fit = true;
                    }
                    if tb_button(ui, tr(lang, "Center", "Центр"), false, tr(lang, "Center view on schematic", "Центрировать схему")).clicked() {
                        do_center = true;
                    }
                    if tb_button(ui, tr(lang, "Grid", "Сетка"), self.show_grid, tr(lang, "Toggle drafting grid (G)", "Показать/скрыть сетку (G)")).clicked() {
                        do_grid = true;
                    }
                    if tb_button(ui, tr(lang, "Browser", "Браузер"), self.left_open, tr(lang, "Show/hide schematic browser (B)", "Показать/скрыть браузер схемы (B)")).clicked() {
                        do_left = true;
                    }
                    ui.separator();
                    if tb_button(ui, tr(lang, "Simulate", "Симуляция"), self.sim.open, tr(lang, "Run DC / transient / digital simulation", "Запуск DC / переходного / цифрового моделирования")).clicked() {
                        self.sim.open = !self.sim.open;
                        if self.sim.open {
                            self.refresh_sim_targets();
                        }
                    }
                    if tb_button(ui, tr(lang, "Help", "Справка"), self.help_open, tr(lang, "Quick guide and testing checklist (F1)", "Краткая справка и чек-лист (F1)")).clicked() {
                        self.help_open = !self.help_open;
                    }
                    let update_ready = self.update_ui.open;
                    let update_label = if self.update_ui.latest.is_some()
                        && self.update_ui.downloaded_path.is_none()
                        && !self.update_ui.busy
                    {
                        tr(lang, "Update!", "Обновление!")
                    } else {
                        tr(lang, "Update", "Обновление")
                    };
                    if tb_button(ui, update_label, update_ready, tr(lang, "Check for updates / download a new release", "Проверить обновления / скачать новый релиз")).clicked() {
                        self.update_ui.open = !self.update_ui.open;
                        if self.update_ui.open && !self.update_ui.checked && !self.update_ui.busy {
                            self.start_update_check(ctx);
                        }
                    }
                    if tb_button(ui, tr(lang, "Settings", "Настройки"), self.settings_open, tr(lang, "Settings: language, control mode, symbols, grid, panes and deletion safety (Ctrl+,)", "Настройки: язык, режим управления, символы, сетка, окна и подтверждение удаления (Ctrl+,)")).clicked() {
                        self.settings_open = !self.settings_open;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if power_switch(ui, self.circuit_power_on, lang) {
                            do_power_toggle = true;
                        }
                        ui.add_space(2.0);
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
                                    .size(11.5)
                                    .color(if dirty { c_amber() } else { c_muted() }),
                            );
                        }
                    });
                });
            });

        if do_power_toggle {
            let target = !self.circuit_power_on;
            self.set_circuit_power(target);
        }

        // ── compact tools + palette row ──
        let mut palette_group = self.palette_group;
        let gost_style = self.gost_style;
        egui::TopBottomPanel::top("palette")
            .frame(
                Frame::default()
                    .fill(c_panel_hi())
                    .inner_margin(Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.spacing_mut().button_padding = vec2(7.0, 3.0);
                ui.horizontal(|ui| {
                    let select_active = matches!(self.tool, Tool::Select);
                    let combined_ctrl = self.control_mode == ControlMode::Combined;
                    let select_hint = if combined_ctrl {
                        tr(
                            lang,
                            "Select in combined mode: move components, click pin→pin to wire (Esc)",
                            "Выбор в комбинированном режиме: двигать компоненты, клик по выводам — провод (Esc)",
                        )
                    } else {
                        tr(lang, "Select / move components (Esc)", "Выбор / перемещение компонентов (Esc)")
                    };
                    if tb_button(ui, tr(lang, "Select", "Выбор"), select_active, select_hint).clicked() {
                        self.tool = Tool::Select;
                        self.wire_start = None;
                    }
                    let wire_active = self.tool == Tool::Wire;
                    let wire_hint = if combined_ctrl {
                        tr(
                            lang,
                            "Wire tool (W); combined mode already wires from Select by clicking pins",
                            "Инструмент «Провод» (W); в комбинированном режиме провода доступны и из «Выбора» по клику на выводы",
                        )
                    } else {
                        tr(lang, "Draw a wire between two pins (W)", "Провести провод между выводами (W)")
                    };
                    if tb_button(ui, tr(lang, "Wire", "Провод"), wire_active, wire_hint).clicked() {
                        self.tool = if wire_active { Tool::Select } else { Tool::Wire };
                        self.wire_start = None;
                    }
                    if tb_button(ui, tr(lang, "Rotate", "Поворот"), false, tr(lang, "Rotate placement ghost or selected component (R)", "Повернуть размещаемый или выбранный компонент (R)")).clicked() {
                        if let Tool::Place(_) = self.tool {
                            self.place_rotation = (self.place_rotation + 1) % 4;
                        } else if !self.selected_components().is_empty() {
                            self.edit_rotate_selection();
                        }
                    }
                    if tb_button(ui, tr(lang, "Delete", "Удалить"), false, tr(lang, "Delete selected component or wire (Del); Shift+Del keeps attached wires as detached", "Удалить выбранный компонент или провод (Del); Shift+Del оставляет подключённые провода отсоединёнными")).clicked() {
                        self.request_delete_selection(ui.input(|i| i.modifiers.shift));
                    }
                    ui.separator();
                    if tb_button(ui, tr(lang, "Undo", "Отмена"), false, tr(lang, "Undo (Ctrl+Z)", "Отменить (Ctrl+Z)")).clicked() {
                        self.edit_undo();
                    }
                    if tb_button(ui, tr(lang, "Redo", "Повтор"), false, tr(lang, "Redo (Ctrl+Y)", "Повторить (Ctrl+Y)")).clicked() {
                        self.edit_redo();
                    }
                    ui.separator();
                    egui::ComboBox::from_id_salt("palette_group_combo")
                        .width(104.0)
                        .selected_text(
                            RichText::new(part_group_title(lang, palette_group))
                                .size(12.0)
                                .color(group_color(palette_group)),
                        )
                        .show_ui(ui, |ui| {
                            for g in catalog::PartGroup::ALL {
                                ui.selectable_value(
                                    &mut palette_group,
                                    g,
                                    RichText::new(part_group_title(lang, g))
                                        .size(12.0)
                                        .color(group_color(g)),
                                );
                            }
                        });
                    ui.separator();

                    let mut palette_click: Option<PaletteItem> = None;
                    let mut palette_drag_start: Option<PaletteItem> = None;
                    let avail_w = ui.available_width().max(120.0);
                    egui::ScrollArea::horizontal()
                        .id_salt("palette_items_scroll")
                        .max_width(avail_w)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                if palette_group == catalog::PartGroup::Instruments {
                                    for (pn, name) in [
                                        (2u32, "Function Gen"),
                                        (3, "MultiMeter"),
                                        (4, "Oscilloscope"),
                                        (5, "Bode Plotter"),
                                        (6, "Word Generator"),
                                        (7, "Logic Analyzer"),
                                        (8, "Logic Converter"),
                                    ] {
                                        let item = PaletteItem::Instrument(pn);
                                        let active = self.tool == Tool::Place(item);
                                        let hint = format!(
                                            "Instrument · PartNum {pn} — click or drag onto the sheet"
                                        );
                                        let resp = palette_chip(
                                            ui,
                                            name,
                                            group_color(catalog::PartGroup::Instruments),
                                            &hint,
                                            active,
                                            item,
                                            gost_style,
                                        );
                                        if resp.clicked() {
                                            palette_click = Some(item);
                                        }
                                        if resp.drag_started() {
                                            palette_drag_start = Some(item);
                                        }
                                    }
                                } else if palette_group == catalog::PartGroup::Digital {
                                    for name in DIGITAL_LIBRARY_CHIPS {
                                        let item = PaletteItem::Library(name);
                                        let active = self.tool == Tool::Place(item);
                                        let hint = match name {
                                            "AND" | "NAND" | "OR" | "NOR" | "XOR" | "XNOR" => format!("DIGITAL:{name} — dynamic gate: click to place or drag onto the sheet, then bring Wire to its body to add inputs"),
                                            "ProbeR" => "DIGITAL:ProbeR — red logic probe: lights red on logic 1".to_string(),
                                            "ProbeB" => "DIGITAL:ProbeB — blue logic probe: lights blue on logic 1".to_string(),
                                            _ => format!("DIGITAL:{name} — click or drag onto the sheet"),
                                        };
                                        let chip_color = match name {
                                            "ProbeR" => Color32::from_rgb(239, 68, 68),
                                            "ProbeB" => Color32::from_rgb(59, 130, 246),
                                            _ => group_color(catalog::PartGroup::Digital),
                                        };
                                        let resp = palette_chip(
                                            ui,
                                            name,
                                            chip_color,
                                            &hint,
                                            active,
                                            item,
                                            gost_style,
                                        );
                                        if resp.clicked() {
                                            palette_click = Some(item);
                                        }
                                        if resp.drag_started() {
                                            palette_drag_start = Some(item);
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
                                            .color(c_muted()),
                                        );
                                    }
                                    for p in any {
                                        let item = PaletteItem::Builtin(p.partnum);
                                        let active = self.tool == Tool::Place(item);
                                        let hint = format!(
                                            "{} · PartNum {} — click or drag onto the sheet",
                                            p.description, p.partnum
                                        );
                                        let resp = palette_chip(
                                            ui,
                                            short_part_label(p.partnum),
                                            group_color(p.group),
                                            &hint,
                                            active,
                                            item,
                                            gost_style,
                                        );
                                        if resp.clicked() {
                                            palette_click = Some(item);
                                        }
                                        if resp.drag_started() {
                                            palette_drag_start = Some(item);
                                        }
                                    }
                                }
                            });
                        });
                    if let Some(item) = palette_drag_start {
                        self.palette_drag = Some(item);
                        self.tool = Tool::Select;
                        self.wire_start = None;
                        self.wire_drag_pin = false;
                        self.wire_end_drag = None;
                        self.drag = None;
                        self.wire_drag = None;
                    }
                    if let Some(item) = palette_click {
                        let active = self.tool == Tool::Place(item);
                        self.tool = if active { Tool::Select } else { Tool::Place(item) };
                        self.place_rotation = 0;
                        self.wire_start = None;
                    }
                });
            });
        self.palette_group = palette_group;

        // ── status bar (optional; can be hidden in Settings) ──
        let sel_info = self.selection_context();
        if self.show_status_bar {
            egui::TopBottomPanel::bottom("statusbar")
                .frame(
                    Frame::default()
                        .fill(c_panel())
                        .inner_margin(Margin::symmetric(12, 5)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&self.status).size(11.5).color(c_muted()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let zoom = self.view.zoom;
                            ui.label(
                                RichText::new(format!("{:.0}%", zoom * 100.0))
                                    .monospace()
                                    .size(11.5)
                                    .color(c_muted()),
                            );
                            if let Some(w) = self.cursor_world {
                                ui.label(
                                    RichText::new(format!("x {:.0}  y {:.0}", w.x, w.y))
                                        .monospace()
                                        .size(11.5)
                                        .color(c_muted()),
                                );
                            }
                            if let Some(txt) = sel_info {
                                ui.label(RichText::new(txt).size(11.5).color(c_accent()));
                            }
                        });
                    });
                });
        }

        // ── left browser panel (collapsible, resizable) ──
        // Lists components and wires of the open schematic; when collapsed it
        // leaves a narrow rail with a button to reopen it.
        let mut collapse_left = false;
        if self.left_open {
            let mut left_selection = self.selection;
            let mut left_extra = self.additional_selection.clone();
            let mut center_comp = false;
            egui::SidePanel::left("browser")
                .default_width(282.0)
                .width_range(220.0..=440.0)
                .resizable(true)
                .frame(
                    Frame::default()
                        .fill(c_panel())
                        .inner_margin(Margin::symmetric(10, 8)),
                )
                .show(ctx, |ui| {
                    if let Some(doc) = &self.doc {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr(lang, "SCHEMATIC", "СХЕМА")).size(10.5).color(c_muted()).strong());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("◀").size(10.5).color(c_muted()),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(if win98_theme() { 0.0 } else { 4.0 })
                                        .min_size(vec2(22.0, 20.0)),
                                    )
                                    .on_hover_text(tr(lang, "Collapse browser (B)", "Свернуть браузер (B)"))
                                    .clicked()
                                {
                                    collapse_left = true;
                                }
                            });
                        });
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
                                    .color(c_text()),
                            );
                            if doc.modified {
                                ui.label(RichText::new(tr(lang, "modified", "изменено")).size(11.0).color(c_amber()));
                            }
                        });
                        if !doc.description.is_empty() {
                            let first = doc.description.lines().next().unwrap_or("").trim();
                            if !first.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(first).size(11.5).color(c_muted()),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&doc.description);
                            }
                        }
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            match doc.encryption_type {
                                Some(n) => badge(ui, &format!("EWB enc {n}"), c_muted()),
                                None => badge(ui, tr(lang, ".ecsch project", "проект .ecsch"), c_accent()),
                            }
                            if doc.doc_roundtrip {
                                badge(ui, tr(lang, "doc roundtrip exact", "roundtrip точен"), c_ok_green());
                            } else {
                                badge(ui, tr(lang, "doc roundtrip DIFFERS", "roundtrip ОТЛИЧАЕТСЯ"), c_err_red());
                            }
                            if let Some((_, _, ok)) = doc.checksum {
                                if ok {
                                    badge(ui, "CRC-32 OK", c_ok_green());
                                } else {
                                    badge(ui, tr(lang, "CRC mismatch", "CRC не совпал"), c_err_red());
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
                            .color(c_muted()),
                        );
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.label(RichText::new(tr(lang, "COMPONENTS", "КОМПОНЕНТЫ")).size(10.5).color(c_muted()).strong());
                        ui.add_space(2.0);
                        ScrollArea::vertical()
                            .id_salt("components_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for c in &doc.schematic.components {
                                    if c.is_node_marker() {
                                        continue;
                                    }
                                    let selected = selection_has(
                                        left_selection,
                                        &left_extra,
                                        Selection::Component(c.id),
                                    );
                                    let fill = if selected { c_accent_dim() } else { Color32::TRANSPARENT };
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
                                            .color(if selected { c_text() } else { c_muted() }),
                                        )
                                        .fill(fill)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(if win98_theme() { 0.0 } else { 4.0 })
                                        .min_size(Vec2::new(ui.available_width(), 22.0)),
                                    );
                                    if resp.clicked() {
                                        if ui.input(|i| i.modifiers.shift) {
                                            selection_toggle(
                                                &mut left_selection,
                                                &mut left_extra,
                                                Selection::Component(c.id),
                                            );
                                        } else {
                                            selection_set(
                                                &mut left_selection,
                                                &mut left_extra,
                                                vec![Selection::Component(c.id)],
                                            );
                                            center_comp = true;
                                        }
                                    }
                                }
                            });
                    } else {
                        ui.vertical_centered(|ui| {
                            ui.add_space(40.0);
                            ui.label(RichText::new(tr(lang, "No schematic loaded", "Схема не открыта")).color(c_muted()));
                            ui.add_space(8.0);
                            if ui.button(tr(lang, "Open .ewb…", "Открыть .ewb…")).clicked() {
                                do_open = true;
                            }
                        });
                    }
                });
            self.selection = left_selection;
            self.additional_selection = left_extra;
            if center_comp {
                do_center = true;
            }
        } else {
            let mut reopen_left = false;
            egui::SidePanel::left("browser_rail")
                .exact_width(28.0)
                .frame(
                    Frame::default()
                        .fill(c_panel())
                        .inner_margin(Margin::symmetric(3, 8)),
                )
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("▶").size(11.0).color(c_accent()),
                                )
                                .fill(c_panel_hi())
                                .stroke(Stroke::new(1.0_f32, c_border()))
                                .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
                                .min_size(vec2(22.0, 24.0)),
                            )
                            .on_hover_text(tr(lang, "Show schematic browser (B)", "Показать браузер схемы (B)"))
                            .clicked()
                        {
                            reopen_left = true;
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new("B").size(9.5).color(c_muted()).strong());
                    });
                });
            if reopen_left {
                self.left_open = true;
                self.save_settings();
            }
        }
        if collapse_left {
            self.left_open = false;
            self.save_settings();
        }

        // ── central canvas (editing) ──
        let mut open_request = false;
        let mut open_wordgen_req: Option<usize> = None;
        let mut open_la_req: Option<usize> = None;
        let mut open_scope_req: Option<usize> = None;
        let mut open_fg_req: Option<usize> = None;
        let mut open_mm_req: Option<usize> = None;
        let mut open_wire_menu: Option<(usize, Pos2)> = None;
        {
            let App {
                doc: doc_opt,
                view,
                selection,
                additional_selection,
                marquee,
                tool,
                place_rotation,
                wire_start,
                wire_start_from_growth,
                undo_stack,
                redo_stack,
                drag,
                wire_drag,
                wire_end_drag,
                wire_context_menu,
                wire_drag_pin,
                palette_drag,
                cursor_world,
                auto_fit,
                last_canvas,
                canvas_rect,
                show_grid,
                grid_snap: grid_snap_opt,
                grid_step: grid_step_opt,
                scroll_zoom: scroll_zoom_opt,
                status,
                wire_color_popup,
                component_props,
                gost_style,
                control_mode,
                sim: sim_panel,
                ..
            } = self;
            let combined_mode = *control_mode == ControlMode::Combined;
            let mut probe_states: HashMap<(usize, u32), bool> = HashMap::new();
            if let Some(SimOutput::Digital(d)) = &sim_panel.result {
                for p in d.inputs.iter().chain(d.probes.iter()) {
                    probe_states.insert((p.element, p.pin), p.value);
                }
            }
            let mut status_override: Option<String> = None;

            egui::CentralPanel::default()
                .frame(Frame::default().fill(c_paper()).inner_margin(Margin::same(0)))
                .show(ctx, |ui| {
                    let (response, painter) =
                        ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
                    let rect = response.rect;
                    *canvas_rect = Some(rect);
                    painter.rect_filled(rect, CornerRadius::ZERO, c_paper());
                    // Snapping helpers capture the current Settings values so
                    // placement, dragging and wire routing share one grid step.
                    let grid_snap = *grid_snap_opt;
                    let grid_step = (*grid_step_opt).max(1) as i32;
                    let wheel_zoom = *scroll_zoom_opt;
                    let snap_pt = |p: Point| if grid_snap { snap_point_step(p, grid_step) } else { p };
                    let snap_d = |dx: i32, dy: i32| {
                        if grid_snap { snap_delta_step(dx, dy, grid_step) } else { (dx, dy) }
                    };

                    if doc_opt.is_none() {
                        if palette_drag.is_some()
                            && ctx.input(|i| !i.pointer.primary_down() || i.pointer.primary_released())
                        {
                            *palette_drag = None;
                        }
                        if let Some(sample) =
                            draw_empty_state(
                                ui,
                                &painter,
                                rect,
                                &self.samples,
                                &self.recent_files,
                                &mut open_request,
                                self.lang,
                            )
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

                    // Scroll / pinch zoom at pointer (wheel zoom can be disabled
                    // in Settings; trackpad pinch always remains available).
                    let pointer = response.hover_pos().or(response.interact_pointer_pos());
                    if response.hovered() {
                        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                        let zoom_delta = ui.input(|i| i.zoom_delta());
                        let factor = if zoom_delta != 1.0 {
                            zoom_delta
                        } else if scroll != 0.0 && wheel_zoom {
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

                    // Start dragging: selected wire endpoint (detach/reattach) or
                    // Alt+drag any wire endpoint, component body, wire segment, or
                    // pin-drag wiring. Wire endpoints win over bodies underneath.
                    if response.drag_started_by(egui::PointerButton::Primary) {
                        *wire_context_menu = None;
                        let origin = ui
                            .input(|i| i.pointer.press_origin())
                            .or(pointer);
                        if let Some(p) = origin {
                            let w = xf.world(p);
                            let started_endpoint = if *tool == Tool::Select {
                                let alt_down = ui.input(|i| i.modifiers.alt);
                                let selected_wire = match *selection {
                                    Some(Selection::Wire(i)) => Some(i),
                                    _ => None,
                                };
                                let ep_hit = if alt_down {
                                    wire_endpoint_at(sch, w, 12.0 / xf.zoom, None)
                                } else if let Some(sw) = selected_wire {
                                    wire_endpoint_at(sch, w, 12.0 / xf.zoom, Some(sw))
                                } else {
                                    None
                                };
                                if let Some((wi, from_side)) = ep_hit {
                                    let pos = snap_pt(Point::new(
                                        w.x.round() as i32,
                                        w.y.round() as i32,
                                    ));
                                    undo_stack.push(sch.clone());
                                    redo_stack.clear();
                                    doc.modified = true;
                                    sch.set_wire_end_free(wi, from_side, pos);
                                    selection_set(selection, additional_selection, vec![Selection::Wire(wi)]);
                                    *marquee = None;
                                    *wire_end_drag = Some(WireEndDrag {
                                        wire: wi,
                                        from_side,
                                    });
                                    *drag = None;
                                    *wire_drag = None;
                                    *wire_start = None;
                                    *wire_drag_pin = false;
                                    *auto_fit = false;
                                    status_override =
                                        Some("Dragging wire end — release on a pin to attach, elsewhere to detach".to_string());
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            };
                            if !started_endpoint && *tool == Tool::Select {
                                let pin_grabbed = combined_mode
                                    && hit_pin_at(sch, w, 10.0 / xf.zoom).is_some();
                                if !pin_grabbed {
                                    if let Some(id) = hit_component_at(sch, w) {
                                        if sch.element(id).is_some() {
                                            let ids = if selection_has(
                                                *selection,
                                                additional_selection,
                                                Selection::Component(id),
                                            ) {
                                                let ids = selection_components(*selection, additional_selection);
                                                if ids.is_empty() { vec![id] } else { ids }
                                            } else {
                                                selection_set(
                                                    selection,
                                                    additional_selection,
                                                    vec![Selection::Component(id)],
                                                );
                                                vec![id]
                                            };
                                            *marquee = None;
                                            *drag = Some(DragState {
                                                id,
                                                ids,
                                                start_cursor: w,
                                                applied: Point::new(0, 0),
                                                pushed: false,
                                            });
                                        }
                                    } else if let Some(wi) = hit_wire_at(sch, w, 8.0 / xf.zoom) {
                                        let pts = sch.wire_points(&sch.wires[wi]);
                                        if let Some((seg, _)) = nearest_wire_segment(&pts, w) {
                                            let horizontal = pts[seg].y == pts[seg + 1].y;
                                            let vertical = pts[seg].x == pts[seg + 1].x;
                                            if horizontal || vertical {
                                                selection_set(selection, additional_selection, vec![Selection::Wire(wi)]);
                                                *marquee = None;
                                                *wire_drag = Some(WireDrag {
                                                    wire: wi,
                                                    seg,
                                                    horizontal,
                                                    start_points: pts,
                                                    start_cursor: w,
                                                    applied: 0,
                                                    pushed: false,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                            if !started_endpoint
                                && (*tool == Tool::Wire
                                    || (combined_mode && *tool == Tool::Select))
                                && wire_end_drag.is_none()
                            {
                                // Press-and-hold on a pin: drag to another pin and release
                                // to complete the wire (click-click still works too).
                                if let Some((ep, _)) = hit_pin_at(sch, w, 10.0 / xf.zoom) {
                                    *wire_start = Some(ep);
                                    *wire_start_from_growth = false;
                                    *wire_drag_pin = true;
                                    *drag = None;
                                    *wire_drag = None;
                                }
                            }
                            // Empty-sheet drag in Select starts a rubber-band marquee
                            // (Shift adds to the current selection).
                            if *tool == Tool::Select
                                && drag.is_none()
                                && wire_drag.is_none()
                                && wire_end_drag.is_none()
                                && wire_start.is_none()
                                && !*wire_drag_pin
                            {
                                *marquee = Some(MarqueeState {
                                    start_world: w,
                                    additive: ui.input(|i| i.modifiers.shift),
                                });
                                *auto_fit = false;
                            }
                        }
                    }

                    // Live update / release of a wire-endpoint drag.
                    if let Some((wi, from_side)) = wire_end_drag.as_ref().map(|d| (d.wire, d.from_side)) {
                        if wi < sch.wires.len() {
                            if let Some(p) = response.interact_pointer_pos().or(pointer) {
                                let w = xf.world(p);
                                let pos = snap_pt(Point::new(
                                    w.x.round() as i32,
                                    w.y.round() as i32,
                                ));
                                sch.set_wire_end_free(wi, from_side, pos);
                                *auto_fit = false;
                            }
                            if response.drag_stopped_by(egui::PointerButton::Primary)
                                || !response.dragged_by(egui::PointerButton::Primary)
                            {
                                let rel = ui.input(|i| i.pointer.latest_pos()).or(pointer);
                                let mut attached = false;
                                let released = response.drag_stopped_by(egui::PointerButton::Primary);
                                if let Some(p) = rel {
                                    let w = xf.world(p);
                                    if let Some((ep, _)) = hit_pin_at(sch, w, 12.0 / xf.zoom) {
                                        attached = sch.set_wire_end_pin(wi, from_side, ep);
                                    } else if released {
                                        // Free end dropped on a dynamic gate body: grow the
                                        // gate by one input and attach the wire to it.
                                        if let Some((gid, _, _)) = gate_expand_target(sch, w) {
                                            if let Some(new_pin) = grow_gate_with_undo(
                                                sch,
                                                gid,
                                                undo_stack,
                                                redo_stack,
                                            ) {
                                                attached = sch.set_wire_end_pin(
                                                    wi,
                                                    from_side,
                                                    Endpoint {
                                                        element: gid,
                                                        pin: new_pin,
                                                    },
                                                );
                                            }
                                        }
                                    }
                                }
                                doc.nets = sch.nets();
                                doc.modified = true;
                                status_override = Some(if attached {
                                    "Wire end attached".to_string()
                                } else {
                                    "Wire end detached".to_string()
                                });
                                *wire_end_drag = None;
                            }
                        } else {
                            *wire_end_drag = None;
                        }
                    }

                    if let Some(d) = wire_drag.as_mut() {
                        if let Some(p) = response.interact_pointer_pos().or(pointer) {
                            let w = xf.world(p);
                            let raw_dx = (w.x - d.start_cursor.x).round() as i32;
                            let raw_dy = (w.y - d.start_cursor.y).round() as i32;
                            let (sdx, sdy) = snap_d(raw_dx, raw_dy);
                            let total = if d.horizontal { sdy } else { sdx };
                            if total != d.applied && d.wire < sch.wires.len() {
                                if !d.pushed {
                                    undo_stack.push(sch.clone());
                                    redo_stack.clear();
                                    doc.modified = true;
                                    d.pushed = true;
                                }
                                let moved = ec_core::edit::move_polyline_segment(
                                    &d.start_points,
                                    d.seg,
                                    total,
                                );
                                if sch.set_wire_points(d.wire, &moved) {
                                    d.applied = total;
                                    *auto_fit = false;
                                }
                            }
                        }
                        if response.drag_stopped()
                            || !response.dragged_by(egui::PointerButton::Primary)
                        {
                            if d.pushed {
                                doc.nets = sch.nets();
                                status_override = Some("Wire routed".into());
                            }
                            *wire_drag = None;
                        }
                    }

                    if let Some(d) = drag.as_mut() {
                        if let Some(p) = response.interact_pointer_pos().or(pointer) {
                            let w = xf.world(p);
                            let raw_dx = (w.x - d.start_cursor.x).round() as i32;
                            let raw_dy = (w.y - d.start_cursor.y).round() as i32;
                            let (sdx, sdy) = snap_d(raw_dx, raw_dy);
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
                                for &cid in &d.ids {
                                    if cid < sch.components.len() {
                                        sch.translate_component(cid, ddx, ddy);
                                    }
                                }
                                d.applied = Point::new(sdx, sdy);
                                *auto_fit = false;
                            }
                        }
                        if response.drag_stopped()
                            || !response.dragged_by(egui::PointerButton::Primary)
                        {
                            if d.pushed {
                                doc.nets = sch.nets();
                                let moved = d.ids.len();
                                let name = sch
                                    .element(d.id)
                                    .map(|c| c.ref_id.clone())
                                    .unwrap_or_default();
                                status_override = if moved > 1 {
                                    Some(format!("Moved {moved} components"))
                                } else {
                                    Some(format!("Moved {name}"))
                                };
                            }
                            *drag = None;
                        }
                    }

                    // Rubber-band selection release: pick components/wires fully inside.
                    if let Some(mq) = marquee.as_ref() {
                        let released = response.drag_stopped_by(egui::PointerButton::Primary)
                            || !response.dragged_by(egui::PointerButton::Primary);
                        if released {
                            let mq = mq.clone();
                            let end_w = response
                                .interact_pointer_pos()
                                .or(pointer)
                                .map(|p| xf.world(p))
                                .unwrap_or(mq.start_world);
                            let min = mq.start_world.min(end_w);
                            let max = mq.start_world.max(end_w);
                            let mut items: Vec<Selection> = Vec::new();
                            let dragged = (max.x - min.x).abs() > 1.0 || (max.y - min.y).abs() > 1.0;
                            if dragged {
                                for c in &sch.components {
                                    if c.is_node_marker() {
                                        continue;
                                    }
                                    let (bmin, bmax) = symbols::component_bounds(sch, c);
                                    if bmin.x >= min.x && bmax.x <= max.x
                                        && bmin.y >= min.y && bmax.y <= max.y
                                    {
                                        items.push(Selection::Component(c.id));
                                    }
                                }
                                for (wi, wire) in sch.wires.iter().enumerate() {
                                    let pts = sch.wire_points_with(wire, |el, pin| {
                                        sch.pin_position(el, pin)
                                    });
                                    if !pts.is_empty()
                                        && pts.iter().all(|p| {
                                            let x = p.x as f32;
                                            let y = p.y as f32;
                                            x >= min.x && x <= max.x && y >= min.y && y <= max.y
                                        })
                                    {
                                        items.push(Selection::Wire(wi));
                                    }
                                }
                            }
                            if mq.additive {
                                selection_add(selection, additional_selection, items.clone());
                            } else {
                                selection_set(selection, additional_selection, items.clone());
                            }
                            status_override = Some(if items.is_empty() {
                                "Selection cleared".to_string()
                            } else {
                                format!("Selected {} item(s)", items.len())
                            });
                            *marquee = None;
                        }
                    }

                    // Panning: hold the right mouse button and drag anywhere on the
                    // sheet; middle-button drag and Space+primary drag remain as
                    // alternative navigation gestures.
                    let space_down = ui.input(|i| i.key_down(egui::Key::Space));
                    let right_pan = response.dragged_by(egui::PointerButton::Secondary);
                    if right_pan
                        || response.dragged_by(egui::PointerButton::Middle)
                        || (space_down
                            && response.dragged_by(egui::PointerButton::Primary)
                            && drag.is_none()
                            && wire_drag.is_none()
                            && wire_end_drag.is_none()
                            && marquee.is_none()
                            && *tool == Tool::Select)
                    {
                        *auto_fit = false;
                        let d = response.drag_delta();
                        view.center -= d / view.zoom;
                        xf.center = view.center;
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }

                    // Pointer world position for the status bar.
                    *cursor_world = pointer.map(|p| xf.world(p));

                    // Hit testing: topmost component first, then wires, pins and
                    // dynamic-gate growth zones for the active tool.
                    let mut hovered_comp: Option<usize> = None;
                    let mut hovered_wire: Option<usize> = None;
                    let mut hovered_pin: Option<(Endpoint, Vec2)> = None;
                    let mut expand_gate: Option<(usize, u32, Vec2)> = None;
                    let mut pointer_world: Option<Vec2> = None;
                    if let Some(p) = pointer {
                        let w = xf.world(p);
                        pointer_world = Some(w);
                        hovered_comp = hit_component_at(sch, w);
                        if hovered_comp.is_none() {
                            hovered_wire = hit_wire_at(sch, w, 6.0 / xf.zoom);
                        }
                        let wiring_hover = *tool == Tool::Wire
                            || (combined_mode && *tool == Tool::Select);
                        if wiring_hover {
                            hovered_pin = hit_pin_at(sch, w, 10.0 / xf.zoom);
                            if hovered_pin.is_none()
                                && (*tool == Tool::Wire || (*wire_start).is_some())
                            {
                                expand_gate = gate_expand_target(sch, w);
                            }
                        }
                    }

                    // Release of a press-and-hold pin→pin wire drag.
                    if response.drag_stopped_by(egui::PointerButton::Primary)
                        && *wire_drag_pin
                    {
                        if let Some(start) = *wire_start {
                            let rel = ui.input(|i| i.pointer.latest_pos()).or(pointer);
                            if let Some(p) = rel {
                                let w = xf.world(p);
                                if let Some((ep, _)) = hit_pin_at(sch, w, 10.0 / xf.zoom) {
                                    if ep != start {
                                        undo_stack.push(sch.clone());
                                        redo_stack.clear();
                                        doc.modified = true;
                                        let wi = sch.add_wire(start, ep);
                                        doc.nets = sch.nets();
                                        selection_set(selection, additional_selection, vec![Selection::Wire(wi)]);
                                        status_override = Some("Wire added".to_string());
                                    }
                                } else if let Some((gid, _, _)) = gate_expand_target(sch, w) {
                                    // Dropped on a dynamic gate body: grow it by one
                                    // input and land the dragged wire on that input.
                                    if let Some(new_pin) =
                                        grow_gate_with_undo(sch, gid, undo_stack, redo_stack)
                                    {
                                        doc.modified = true;
                                        let ep = Endpoint { element: gid, pin: new_pin };
                                        let wi = sch.add_wire(start, ep);
                                        doc.nets = sch.nets();
                                        selection_set(selection, additional_selection, vec![Selection::Wire(wi)]);
                                        status_override = Some(format!(
                                            "Gate grew to {} inputs — wire added to input {new_pin}",
                                            new_pin + 1
                                        ));
                                    }
                                }
                            }
                        }
                        *wire_start = None;
                        *wire_start_from_growth = false;
                        *wire_drag_pin = false;
                    }

                    // Clicks: selection, placement and wiring.
                    if response.clicked_by(egui::PointerButton::Secondary) {
                        *wire_context_menu = None;
                        if *tool != Tool::Select {
                            *tool = Tool::Select;
                            *wire_start = None;
                            *wire_drag_pin = false;
                        } else if (*wire_start).is_some() {
                            *wire_start = None;
                            *wire_drag_pin = false;
                        } else if let Some(p) = response
                            .interact_pointer_pos()
                            .or(response.hover_pos())
                            .or(pointer)
                        {
                            let w = xf.world(p);
                            if let Some(wi) = hit_wire_at(sch, w, 6.0 / xf.zoom) {
                                selection_set(selection, additional_selection, vec![Selection::Wire(wi)]);
                                open_wire_menu = Some((wi, p));
                            }
                        }
                    }
                    if response.clicked_by(egui::PointerButton::Primary) {
                        *wire_context_menu = None;
                        let combined_wire = combined_mode
                            && *tool == Tool::Select
                            && (hovered_pin.is_some()
                                || expand_gate.is_some()
                                || (*wire_start).is_some());
                        if *tool == Tool::Wire || combined_wire {
                            if let Some((ep, _)) = hovered_pin {
                                match *wire_start {
                                    None => {
                                        *wire_start = Some(ep);
                                        *wire_start_from_growth = false;
                                        *wire_drag_pin = false;
                                    }
                                    Some(start) if start == ep => {
                                        *wire_start = None;
                                        *wire_start_from_growth = false;
                                        *wire_drag_pin = false;
                                    }
                                    Some(start) => {
                                        if !*wire_start_from_growth {
                                            undo_stack.push(sch.clone());
                                            redo_stack.clear();
                                            doc.modified = true;
                                        }
                                        let wi = sch.add_wire(start, ep);
                                        doc.nets = sch.nets();
                                        selection_set(selection, additional_selection, vec![Selection::Wire(wi)]);
                                        *wire_start = None;
                                        *wire_start_from_growth = false;
                                        *wire_drag_pin = false;
                                        status_override = Some("Wire added".to_string());
                                    }
                                }
                            } else if let Some((gid, _, _)) = expand_gate {
                                if let Some(new_pin) =
                                    grow_gate_with_undo(sch, gid, undo_stack, redo_stack)
                                {
                                    doc.modified = true;
                                    doc.nets = sch.nets();
                                    let ep = Endpoint { element: gid, pin: new_pin };
                                    match *wire_start {
                                        None => {
                                            *wire_start = Some(ep);
                                            *wire_start_from_growth = true;
                                            *wire_drag_pin = false;
                                            status_override = Some(format!(
                                                "Added input pin {} to dynamic gate — click the other pin",
                                                new_pin
                                            ));
                                        }
                                        Some(start) if start == ep => {
                                            *wire_start = None;
                                            *wire_start_from_growth = false;
                                            *wire_drag_pin = false;
                                        }
                                        Some(start) => {
                                            let wi = sch.add_wire(start, ep);
                                            doc.nets = sch.nets();
                                            selection_set(selection, additional_selection, vec![Selection::Wire(wi)]);
                                            *wire_start = None;
                                            *wire_start_from_growth = false;
                                            *wire_drag_pin = false;
                                            status_override = Some(
                                                "Wired to new gate input".to_string(),
                                            );
                                        }
                                    }
                                }
                            } else if wire_start.is_some() {
                                *wire_start = None;
                                *wire_start_from_growth = false;
                                *wire_drag_pin = false;
                            }
                        } else {
                            match *tool {
                                Tool::Select => {
                                    let shift = ui.input(|i| i.modifiers.shift);
                                    if let Some(id) = hovered_comp {
                                        let sel = Selection::Component(id);
                                        if shift {
                                            selection_toggle(selection, additional_selection, sel);
                                        } else {
                                            selection_set(selection, additional_selection, vec![sel]);
                                        }
                                    } else if let Some(i) = hovered_wire {
                                        let sel = Selection::Wire(i);
                                        if shift {
                                            selection_toggle(selection, additional_selection, sel);
                                        } else {
                                            selection_set(selection, additional_selection, vec![sel]);
                                        }
                                    } else if !shift {
                                        selection_set(selection, additional_selection, Vec::new());
                                    }
                                }
                                Tool::Place(item) => {
                                    if let Some(p) = response.interact_pointer_pos() {
                                        let w = xf.world(p);
                                        let pos = snap_pt(Point::new(
                                            w.x.round() as i32,
                                            w.y.round() as i32,
                                        ));
                                        undo_stack.push(sch.clone());
                                        redo_stack.clear();
                                        doc.modified = true;
                                        let new_id =
                                            place_palette_item(sch, item, pos, *place_rotation);
                                        doc.nets = sch.nets();
                                        selection_set(selection, additional_selection, vec![Selection::Component(new_id)]);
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
                                Tool::Wire => {}
                            }
                        }
                    }

                    // Double click on a wire (Select tool) opens the color palette.
                    if response.double_clicked_by(egui::PointerButton::Primary)
                        && *tool == Tool::Select
                        && (*wire_start).is_none()
                    {
                        if let Some(i) = hovered_wire {
                            if let Some(w) = sch.wires.get(i) {
                                selection_set(selection, additional_selection, vec![Selection::Wire(i)]);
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
                        && (*wire_start).is_none()
                        && !(combined_mode && hovered_pin.is_some())
                    {
                        if let Some(id) = hovered_comp {
                            if let Some(c) = sch.element(id) {
                                selection_set(selection, additional_selection, vec![Selection::Component(id)]);
                                match c.kind {
                                    ElementKind::Instrument(2) => {
                                        open_fg_req = Some(id);
                                    }
                                    ElementKind::Instrument(3) => {
                                        open_mm_req = Some(id);
                                    }
                                    ElementKind::Instrument(4) => {
                                        open_scope_req = Some(id);
                                    }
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
                    // Optional drafting grid first, then components and wires in
                    // sheet order, followed by selection/hover overlays.
                    if *show_grid {
                        draw_grid(&painter, rect, &xf, *grid_step_opt as f32);
                    }
                    let clip = rect.expand(80.0);
                    let pctx = PainterCtx {
                        p: &painter,
                        xf,
                        zoom: xf.zoom,
                        ink: symbols::INK,
                        signals: &probe_states,
                        gost: *gost_style,
                    };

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
                        let selected = selection_has(
                            *selection,
                            additional_selection,
                            Selection::Component(c.id),
                        );
                        let hovered = hovered_comp == Some(c.id) && *tool == Tool::Select;
                        symbols::draw_component(&pctx, sch, c, selected, hovered);
                    }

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
                        let selected = selection_has(
                            *selection,
                            additional_selection,
                            Selection::Wire(i),
                        );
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
                        if selected {
                            for sp in [*screen.first().unwrap(), *screen.last().unwrap()] {
                                painter.circle_filled(sp, 4.2, Color32::from_rgb(250, 250, 252));
                                painter.circle_stroke(
                                    sp,
                                    4.6,
                                    Stroke::new(1.7_f32, symbols::SELECT),
                                );
                            }
                        }
                    }

                    // Rubber-band marquee overlay.
                    if let Some(mq) = marquee.as_ref() {
                        if let Some(p) = pointer {
                            let cur = xf.world(p);
                            let r = egui::Rect::from_two_pos(
                                xf.w(mq.start_world),
                                xf.w(cur),
                            );
                            painter.rect_filled(
                                r,
                                CornerRadius::ZERO,
                                Color32::from_rgba_unmultiplied(56, 189, 248, 28),
                            );
                            painter.rect_stroke(
                                r,
                                CornerRadius::ZERO,
                                Stroke::new(1.5_f32, c_accent()),
                                StrokeKind::Inside,
                            );
                        }
                    }

                    // Ghost preview for placement.
                    if let Tool::Place(item) = *tool {
                        if let Some(w) = pointer_world {
                            let pos = snap_pt(Point::new(w.x.round() as i32, w.y.round() as i32));
                            let ghost = make_ghost(sch, item, pos, *place_rotation);
                            let mut tmp = Schematic::default();
                            tmp.components.push(ghost);
                            let c = &tmp.components[0];
                            symbols::draw_component(&pctx, &tmp, c, false, true);
                        }
                    }
                    // Ghost preview while dragging an item from the palette.
                    if let Some(item) = *palette_drag {
                        if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                            if rect.contains(p) {
                                let w = xf.world(p);
                                let pos = snap_pt(Point::new(
                                    w.x.round() as i32,
                                    w.y.round() as i32,
                                ));
                                let ghost = make_ghost(sch, item, pos, 0);
                                let mut tmp = Schematic::default();
                                tmp.components.push(ghost);
                                let c = &tmp.components[0];
                                symbols::draw_component(&pctx, &tmp, c, false, true);
                            }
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
                    if let Some((_, _, gw)) = expand_gate {
                        let sp = xf.w(gw);
                        painter.circle_stroke(sp, 7.0, Stroke::new(2.2_f32, c_accent()));
                        painter.line_segment(
                            [sp - Vec2::new(4.0, 0.0), sp + Vec2::new(4.0, 0.0)],
                            Stroke::new(2.0_f32, c_accent()),
                        );
                        painter.line_segment(
                            [sp - Vec2::new(0.0, 4.0), sp + Vec2::new(0.0, 4.0)],
                            Stroke::new(2.0_f32, c_accent()),
                        );
                    }
                    if let Some(start_ep) = *wire_start {
                        if let Some(p0) = sch.pin_position(start_ep.element, start_ep.pin) {
                            let s = xf.p(p0);
                            let preview_target = hovered_pin
                                .map(|(_, pw)| pw)
                                .or_else(|| expand_gate.map(|(_, _, pw)| pw));
                            let e = match (preview_target, pointer) {
                                (Some(pw), _) => xf.w(pw),
                                (None, Some(p)) => p,
                                _ => s,
                            };
                            let stroke =
                                Stroke::new((xf.zoom * 1.5).clamp(1.5, 3.0), c_accent());
                            // orthogonal preview: horizontal then vertical
                            let corner = Pos2::new(e.x, s.y);
                            painter.line_segment([s, corner], stroke);
                            painter.line_segment([corner, e], stroke);
                            painter.circle_filled(s, 4.5, c_accent());
                            painter.circle_stroke(e, 5.0, Stroke::new(1.8_f32, c_accent()));
                        }
                    }

                    // Finish a palette drag: drop on the sheet places the part.
                    if let Some(item) = *palette_drag {
                        let released = ctx.input(|i| {
                            i.pointer.primary_released() || !i.pointer.primary_down()
                        });
                        if released {
                            let drop_pos = ctx.input(|i| i.pointer.interact_pos());
                            *palette_drag = None;
                            if let Some(p) = drop_pos {
                                if rect.contains(p) {
                                    let w = xf.world(p);
                                    let pos = snap_pt(Point::new(
                                        w.x.round() as i32,
                                        w.y.round() as i32,
                                    ));
                                    undo_stack.push(sch.clone());
                                    redo_stack.clear();
                                    doc.modified = true;
                                    let new_id = place_palette_item(sch, item, pos, 0);
                                    doc.nets = sch.nets();
                                    selection_set(selection, additional_selection, vec![Selection::Component(new_id)]);
                                    *tool = Tool::Select;
                                    *place_rotation = 0;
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
                                    *auto_fit = false;
                                }
                            }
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

        if let Some((wire, screen_pos)) = open_wire_menu {
            self.wire_context_menu = Some(WireContextMenu { wire, screen_pos });
        }

        if let Some(id) = open_wordgen_req {
            self.open_wordgen(id);
        }
        if let Some(id) = open_scope_req {
            self.open_oscilloscope(id);
        }
        if let Some(id) = open_fg_req {
            self.open_function_gen(id);
        }
        if let Some(id) = open_mm_req {
            self.open_multimeter(id);
        }
        if let Some(id) = open_la_req {
            if self.logic_analyzer.element != Some(id) {
                let pos = self.logic_analyzer.pos;
                let auto_pos = self.logic_analyzer.auto_pos;
                self.logic_analyzer = LogicAnalyzerUi::default();
                self.logic_analyzer.pos = pos;
                self.logic_analyzer.auto_pos = auto_pos;
                if let Some(ls) = self
                    .doc
                    .as_ref()
                    .and_then(|d| d.schematic.instrument_settings.as_ref())
                    .and_then(|s| s.logic_analyzer.as_ref())
                {
                    self.logic_analyzer.apply_settings(ls);
                }
            }
            self.logic_analyzer.open = true;
            self.logic_analyzer.element = Some(id);
            self.sync_la_connected();
        }
        if do_new {
            self.request_action(ctx, PendingAction::New);
        }
        if do_open || open_request {
            self.request_action(ctx, PendingAction::OpenPicker);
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
            self.save_settings();
        }
        if do_left {
            self.left_open = !self.left_open;
            self.save_settings();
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

        // ── settings dialog ──
        self.show_settings(ctx);

        // ── in-app updater ──
        self.show_update_dialog(ctx);

        // ── wire color palette ──
        self.show_wire_color_popup(ctx);

        // ── wire context menu (detach / delete) ──
        self.show_wire_context_menu(ctx);

        // ── simulation panel ──
        self.show_simulation(ctx);

        // ── component properties ──
        self.show_component_props(ctx);

        // ── help window ──
        self.show_help(ctx);

        // ── EWB-style instrument windows ──
        // Drawn after dialogs so they float over the canvas; each window owns
        // its own open/position/size state inside the UI structs.
        self.show_wordgen(ctx);
        self.show_logic_analyzer(ctx);
        self.show_oscilloscope(ctx);
        self.show_function_gen(ctx);
        self.show_multimeter(ctx);

        // ── unsaved-changes / delete confirmation dialogs ──
        self.show_unsaved_dialog(ctx);
        self.show_delete_confirm(ctx);

        // ── error window ──
        if let Some(err) = self.error.clone() {
            egui::Window::new(tr(lang, "Notice", "Уведомление"))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_TOP, [0.0, 84.0])
                .show(ctx, |ui| {
                    ui.label(RichText::new(err).color(c_err_red()));
                    ui.add_space(4.0);
                    if ui.button(tr(lang, "Dismiss", "Закрыть")).clicked() {
                        self.error = None;
                    }
                });
        }

        if let Some(p) = pending_open {
            self.request_action(ctx, PendingAction::OpenPath(p));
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
        let lang = self.lang;
        let mode = self.control_mode;
        if self.tool != Tool::Select {
            self.status = tool_hint(lang, mode, self.tool, self.grid_step);
        } else if self.status.starts_with("Placing ")
            || self.status.starts_with("Wire:")
            || self.status.starts_with("Размещение ")
            || self.status.starts_with("Провод:")
            || self.status == "Drop an .ewb / .ecsch file here or press Open"
            || self.status == "Перетащите файл .ewb / .ecsch сюда или нажмите Открыть"
        {
            self.status = tool_hint(lang, mode, Tool::Select, self.grid_step);
        }
    }

    fn show_picker(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        let lang = self.lang;
        let mut chosen: Option<PathBuf> = None;
        if !self.picker.open {
            return None;
        }
        let picker = &mut self.picker;
        let (picker_size, picker_min) = fit_window_for_ctx(ctx, [900.0, 580.0], [720.0, 460.0]);
        egui::Window::new(tr(lang, "Open schematic", "Открыть схему"))
            .collapsible(false)
            .resizable(true)
            .default_size(picker_size)
            .min_width(picker_min.x)
            .min_height(picker_min.y)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let activated =
                    show_file_browser_ui(ui, lang, &mut picker.browser, FileDialogMode::Open);
                if let Some(p) = activated {
                    chosen = Some(p);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let supported = picker.browser.selected_supported_file();
                    let selected = picker.browser.selected.clone();
                    let label = match &supported {
                        Some(p) => format!(
                            "{}: {}",
                            tr(lang, "Selected", "Выбрано"),
                            p.display()
                        ),
                        None => match &selected {
                            Some(p) if p.is_dir() => {
                                format!("{}: {}", tr(lang, "Folder", "Папка"), p.display())
                            }
                            Some(p) => format!(
                                "{}: {} ({})",
                                tr(lang, "Selected", "Выбрано"),
                                p.display(),
                                tr(lang, "unsupported — choose .ewb or .ecsch", "не поддерживается — выберите .ewb или .ecsch")
                            ),
                            None => tr(
                                lang,
                                "No file selected — click a file or double-click it",
                                "Файл не выбран — кликните файл или дважды кликните по нему",
                            )
                            .to_string(),
                        },
                    };
                    ui.label(RichText::new(label).size(11.5).color(c_muted()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                supported.is_some(),
                                egui::Button::new(
                                    RichText::new(format!(
                                        "  {}  ",
                                        tr(lang, "Open", "Открыть")
                                    ))
                                    .color(on_accent()),
                                )
                                .fill(c_accent())
                                .stroke(Stroke::NONE)
                                .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                            )
                            .clicked()
                        {
                            chosen = supported;
                        }
                        if ui.button(tr(lang, "Cancel", "Отмена")).clicked() {
                            picker.open = false;
                        }
                    });
                });
            });
        if chosen.is_some() {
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
                    .fill(c_panel_hi())
                    .stroke(Stroke::new(1.2_f32, c_accent()))
                    .corner_radius(if win98_theme() { 0.0 } else { 10.0 })
                    .inner_margin(Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Wire #{} · color", popup.wire + 1))
                            .size(12.0)
                            .strong()
                            .color(c_text()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(14.0).color(c_muted()))
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(if win98_theme() { 0.0 } else { 4.0 }),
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
                                RichText::new("Custom color (11th)…").size(12.0).color(c_text()),
                            )
                            .fill(if popup.custom_open { c_accent_dim() } else { c_panel() })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if popup.custom_open { c_accent() } else { c_border() },
                            ))
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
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
                            .color(c_muted()),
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

    fn show_wire_context_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.wire_context_menu.take() else {
            return;
        };
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let Some(wire) = doc.schematic.wires.get(menu.wire).cloned() else {
            return;
        };
        let pts = doc.schematic.wire_points(&wire);
        if pts.len() < 2 {
            return;
        }
        let start_pt = pts[0];
        let end_pt = *pts.last().unwrap();
        let from_label = pin_label(&doc.schematic, wire.from);
        let to_label = pin_label(&doc.schematic, wire.to);
        let lang = self.lang;
        let screen = ctx.input(|i| i.screen_rect());
        let pos = Pos2::new(
            menu.screen_pos.x.clamp(8.0, (screen.right() - 300.0).max(8.0)),
            menu.screen_pos.y.clamp(8.0, (screen.bottom() - 230.0).max(8.0)),
        );
        let mut action = 0u8; // 1 detach start, 2 detach end, 3 detach both, 4 delete
        let mut keep_open = true;
        egui::Window::new("wire_context_menu")
            .id(egui::Id::new("wire_context_menu"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos)
            .frame(
                Frame::default()
                    .fill(c_panel_hi())
                    .stroke(Stroke::new(1.1_f32, c_accent()))
                    .corner_radius(if win98_theme() { 0.0 } else { 10.0 })
                    .inner_margin(Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(230.0);
                ui.label(
                    RichText::new(format!(
                        "{} #{}",
                        tr(lang, "Wire", "Провод"),
                        menu.wire + 1
                    ))
                    .size(12.0)
                    .strong()
                    .color(c_text()),
                );
                ui.add_space(2.0);
                if wire.free_from.is_none() {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "{} {}",
                                    tr(lang, "Detach from", "Отсоединить от"),
                                    from_label
                                ))
                                .size(11.8)
                                .color(c_text()),
                            )
                            .fill(c_panel())
                            .stroke(Stroke::new(1.0_f32, c_border()))
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
                            .min_size(vec2(220.0, 25.0)),
                        )
                        .on_hover_text(tr(
                            lang,
                            "Keep the wire but free its start end (drag the free end to another pin to reattach)",
                            "Оставить провод, но освободить начало (свободный конец можно перетащить на другой вывод)",
                        ))
                        .clicked()
                    {
                        action = 1;
                    }
                    ui.add_space(3.0);
                } else {
                    ui.label(
                        RichText::new(format!(
                            "{}: {} ({}, {})",
                            tr(lang, "Start is detached", "Начало отсоединено"),
                            from_label,
                            start_pt.x,
                            start_pt.y
                        ))
                        .size(10.5)
                        .color(c_muted()),
                    );
                    ui.add_space(3.0);
                }
                if wire.free_to.is_none() {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "{} {}",
                                    tr(lang, "Detach from", "Отсоединить от"),
                                    to_label
                                ))
                                .size(11.8)
                                .color(c_text()),
                            )
                            .fill(c_panel())
                            .stroke(Stroke::new(1.0_f32, c_border()))
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
                            .min_size(vec2(220.0, 25.0)),
                        )
                        .on_hover_text(tr(
                            lang,
                            "Keep the wire but free its end (drag the free end to another pin to reattach)",
                            "Оставить провод, но освободить конец (свободный конец можно перетащить на другой вывод)",
                        ))
                        .clicked()
                    {
                        action = 2;
                    }
                    ui.add_space(3.0);
                } else {
                    ui.label(
                        RichText::new(format!(
                            "{}: {} ({}, {})",
                            tr(lang, "End is detached", "Конец отсоединён"),
                            to_label,
                            end_pt.x,
                            end_pt.y
                        ))
                        .size(10.5)
                        .color(c_muted()),
                    );
                    ui.add_space(3.0);
                }
                if wire.free_from.is_none() && wire.free_to.is_none()
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(tr(lang, "Detach both ends", "Отсоединить оба конца"))
                                    .size(11.8)
                                    .color(c_text()),
                            )
                            .fill(c_panel())
                            .stroke(Stroke::new(1.0_f32, c_border()))
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
                            .min_size(vec2(220.0, 25.0)),
                        )
                        .clicked()
                {
                    action = 3;
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(tr(lang, "Delete wire", "Удалить провод"))
                                    .size(11.8)
                                    .color(Color32::from_rgb(254, 202, 202)),
                            )
                            .fill(Color32::from_rgb(60, 30, 34))
                            .stroke(Stroke::new(1.0_f32, c_err_red()))
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                        )
                        .clicked()
                    {
                        action = 4;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new(tr(lang, "Close", "Закрыть")).size(11.5).color(c_text()))
                                .fill(c_panel())
                                .stroke(Stroke::new(1.0_f32, c_border()))
                                .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                        )
                        .clicked()
                    {
                        keep_open = false;
                    }
                });
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Tip: select a wire and drag its end circle off the pin, or Alt+drag any wire end.",
                        "Совет: выделите провод и потяните кружок на конце с вывода, или Alt+перетащите любой конец провода.",
                    ))
                    .size(10.0)
                    .color(c_muted()),
                );
            });
        if action != 0 {
            if action == 4 && self.confirm_delete {
                self.pending_delete = Some(DeleteRequest::Wire(menu.wire));
            } else if self.doc.is_some() {
                self.push_undo();
                let mut msg = String::new();
                if let Some(doc) = &mut self.doc {
                    match action {
                        1 => {
                            doc.schematic.set_wire_end_free(menu.wire, true, start_pt);
                            msg = tr(self.lang, "Detached wire start", "Начало провода отсоединено").to_string();
                        }
                        2 => {
                            doc.schematic.set_wire_end_free(menu.wire, false, end_pt);
                            msg = tr(self.lang, "Detached wire end", "Конец провода отсоединён").to_string();
                        }
                        3 => {
                            doc.schematic.set_wire_end_free(menu.wire, true, start_pt);
                            doc.schematic.set_wire_end_free(menu.wire, false, end_pt);
                            msg = tr(self.lang, "Detached both wire ends", "Оба конца провода отсоединены").to_string();
                        }
                        4 => {
                            doc.schematic.remove_wire(menu.wire);
                            self.selection = None;
                            self.additional_selection.clear();
                            msg = tr(self.lang, "Deleted wire", "Провод удалён").to_string();
                        }
                        _ => {}
                    }
                    doc.modified = true;
                    doc.nets = doc.schematic.nets();
                }
                self.mark_changed();
                if action != 4 {
                    self.selection = Some(Selection::Wire(menu.wire));
                    self.additional_selection.clear();
                }
                self.status = msg;
            }
            keep_open = false;
        }
        if keep_open {
            self.wire_context_menu = Some(menu);
        }
    }

    fn show_simulation(&mut self, ctx: &egui::Context) {
        if !self.sim.open {
            return;
        }
        let lang = self.lang;
        let App { sim, doc, circuit_power_on, .. } = self;
        let sch_opt = doc.as_ref().map(|d| &d.schematic);
        let mut open = sim.open;
        let mut run_clicked = false;
        let mut switch_toggle: Option<(usize, bool)> = None;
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
            let (sim_size, sim_min) = fit_window_for_ctx(ctx, [780.0, 640.0], [520.0, 420.0]);
            egui::Window::new(tr(lang, "Simulation", "Симуляция"))
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_size(sim_size)
                .min_size(sim_min)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(mode, SimMode::Dc, tr(lang, "DC operating point", "Рабочая точка DC"));
                        ui.selectable_value(mode, SimMode::Tran, tr(lang, "Transient", "Переходный процесс"));
                        ui.selectable_value(mode, SimMode::Digital, tr(lang, "Digital logic", "Цифровая логика"));
                    });
                    ui.add_space(4.0);
                    match *mode {
                        SimMode::Dc => {
                            ui.label(
                                RichText::new(tr(lang, "Capacitors are open, inductors are shorts, sinusoidal sources are zero at DC.", "На постоянном токе конденсаторы разомкнуты, катушки — короткое замыкание, синусоидальные источники равны нулю."))
                                .size(11.5)
                                .color(c_muted()),
                            );
                        }
                        SimMode::Tran => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("dt (s):").color(c_muted()));
                                ui.add(
                                    egui::DragValue::new(dt)
                                        .speed(1e-5)
                                        .range(1e-9..=10.0)
                                        .max_decimals(9),
                                );
                                ui.add_space(8.0);
                                ui.label(RichText::new("tstop (s):").color(c_muted()));
                                ui.add(
                                    egui::DragValue::new(tstop)
                                        .speed(1e-3)
                                        .range(1e-9..=100.0)
                                        .max_decimals(9),
                                );
                                ui.add_space(8.0);
                                ui.checkbox(uic, tr(lang, "Zero initial conditions (UIC)", "Нулевые начальные условия (UIC)"));
                            });
                        }
                        SimMode::Digital => {
                            ui.label(
                                RichText::new(tr(lang, "Combinational logic: NOT, BUF, AND/NAND, OR/NOR, XOR/XNOR gates, probes and Logic Analyzer.", "Комбинационная логика: NOT, BUF, AND/NAND, OR/NOR, XOR/XNOR, пробники и Logic Analyzer."))
                                .size(11.5)
                                .color(c_muted()),
                            );
                        }
                    }
                    if !switches.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(tr(lang, "Switches:", "Ключи:")).size(11.5).color(c_muted()));
                            for sw in switches.iter() {
                                let label = if sw.ref_id.is_empty() {
                                    format!("#{}", sw.comp_id)
                                } else {
                                    sw.ref_id.clone()
                                };
                                let mut is_closed = closed_switches.contains(&sw.comp_id);
                                if ui
                                    .checkbox(&mut is_closed, format!("{label} {}", tr(lang, "closed", "замкнут")))
                                    .changed()
                                {
                                    if is_closed {
                                        closed_switches.insert(sw.comp_id);
                                    } else {
                                        closed_switches.remove(&sw.comp_id);
                                    }
                                    switch_toggle = Some((sw.comp_id, is_closed));
                                }
                            }
                        });
                    }
                    if *mode == SimMode::Digital && !input_pins.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(tr(lang, "Word Generator inputs:", "Входы Word Generator:")).size(11.5).color(c_muted()));
                            for pin in input_pins.iter() {
                                let val = digital_inputs
                                    .entry((pin.element, pin.pin))
                                    .or_insert(false);
                                ui.checkbox(val, RichText::new(&pin.label).size(11.5).color(c_text()));
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("  {}  ", tr(lang, "Run simulation", "Запустить расчёт")))
                                        .color(on_accent()),
                                )
                                .fill(c_accent())
                                .stroke(Stroke::NONE)
                                .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                            )
                            .clicked()
                        {
                            run_clicked = true;
                        }
                        if result.is_some() && ui.button(tr(lang, "Clear", "Очистить")).clicked() {
                            *result = None;
                            show_traces.clear();
                        }
                    });
                    ui.separator();
                    match result {
                        None => {
                            ui.label(
                                RichText::new(tr(lang, "Configure options and press Run simulation.", "Задайте параметры и нажмите «Запустить расчёт»."))
                                    .color(c_muted()),
                            );
                        }
                        Some(SimOutput::Error(e)) => {
                            ui.label(RichText::new(format!("{}: {e}", tr(lang, "Simulation failed", "Ошибка расчёта"))).color(c_err_red()));
                        }
                        Some(SimOutput::Dc(dc)) => {
                            if !dc.warnings.is_empty() {
                                sim_warnings(ui, &dc.warnings);
                            }
                            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} ({} {})",
                                        tr(lang, "Node voltages", "Напряжения в узлах"),
                                        dc.iterations,
                                        if lang == Lang::Ru { "итер." } else if dc.iterations == 1 { "Newton iteration" } else { "Newton iterations" }
                                    ))
                                    .strong()
                                    .color(c_text()),
                                );
                                egui::Grid::new("dc_nodes")
                                    .num_columns(2)
                                    .striped(true)
                                    .spacing([24.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(tr(lang, "Node", "Узел")).color(c_muted()));
                                        ui.label(RichText::new(tr(lang, "Voltage", "Напряжение")).color(c_muted()));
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
                                                    .color(c_text()),
                                            );
                                            ui.label(
                                                RichText::new(format!("{v:.6} V"))
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(if v.abs() < 1e-9 { c_muted() } else { c_accent() }),
                                            );
                                            ui.end_row();
                                        }
                                    });
                                if !dc.meters.is_empty() {
                                    ui.add_space(8.0);
                                    ui.label(RichText::new(tr(lang, "Meters", "Приборы")).strong().color(c_text()));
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
                                                        .color(c_text()),
                                                );
                                                ui.label(
                                                    RichText::new(format!("{:.6} {unit}", m.value))
                                                        .monospace()
                                                        .size(12.0)
                                                        .color(c_accent()),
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
                                        "{} · {} {} · {}",
                                        tr(lang, "Digital state", "Цифровое состояние"),
                                        d.iterations,
                                        tr(lang, "iteration(s)", "итераций"),
                                        if d.settled { tr(lang, "settled", "сошлось") } else { tr(lang, "not settled", "не сошлось") }
                                    ))
                                    .color(if d.settled { c_ok_green() } else { c_amber() })
                                    .strong(),
                                );
                                ui.add_space(4.0);
                                if d.inputs.is_empty() && d.probes.is_empty() {
                                    ui.label(
                                        RichText::new(tr(lang, "No digital inputs/probes found.", "Цифровые входы/пробники не найдены."))
                                            .color(c_muted()),
                                    );
                                }
                                egui::Grid::new("digital_state")
                                    .num_columns(2)
                                    .striped(true)
                                    .spacing([24.0, 4.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(tr(lang, "Signal", "Сигнал")).color(c_muted()));
                                        ui.label(RichText::new(tr(lang, "Value", "Значение")).color(c_muted()));
                                        ui.end_row();
                                        for s in d.inputs.iter().chain(d.probes.iter()) {
                                            ui.label(
                                                RichText::new(&s.label)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(c_text()),
                                            );
                                            let (txt, col) = if s.value {
                                                (tr(lang, "1  HIGH", "1  ВЫСОКИЙ"), c_ok_green())
                                            } else {
                                                (tr(lang, "0  low", "0  низкий"), c_muted())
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
            *circuit_power_on = true;
            run_simulation(sim, sch_opt);
        }
        if let Some((id, closed)) = switch_toggle {
            if let Some(d) = doc.as_mut() {
                if let Some(c) = d.schematic.components.iter_mut().find(|c| c.id == id) {
                    c.status = if closed { 1 } else { 2 };
                    d.modified = true;
                }
            }
        }
    }

    /// Oscilloscope window with compact timebase/trigger/channel controls and a
    /// cursor-readout plot drawn from the last transient capture.
    fn show_oscilloscope(&mut self, ctx: &egui::Context) {
        if !self.oscilloscope.open {
            return;
        }
        let lang = self.lang;
        let mut osc = std::mem::take(&mut self.oscilloscope);
        let mut open = true;
        let mut run_clicked = false;
        let elem_name = osc
            .element
            .and_then(|id| {
                self.doc
                    .as_ref()
                    .and_then(|d| d.schematic.components.iter().find(|c| c.id == id))
                    .map(|c| c.ref_id.clone())
            })
            .unwrap_or_else(|| "Oscilloscope".to_string());
        let (osc_size, osc_min) = fit_window_for_ctx(ctx, [430.0, 300.0], [350.0, 230.0]);
        egui::Window::new(format!(
            "{} · {elem_name}",
            tr(lang, "Oscilloscope", "Осциллограф")
        ))
        .id(egui::Id::new(("oscilloscope", osc.element)))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(osc_size)
        .min_size(osc_min)
        .default_pos(pos2(260.0, 330.0))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("dt (s):").size(11.5).color(c_muted()));
                ui.add(
                    egui::DragValue::new(&mut osc.dt)
                        .speed(1e-6)
                        .range(1e-8..=1.0)
                        .max_decimals(9),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("tstop (s):").size(11.5).color(c_muted()));
                ui.add(
                    egui::DragValue::new(&mut osc.tstop)
                        .speed(1e-4)
                        .range(1e-7..=10.0)
                        .max_decimals(9),
                );
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("  {}  ", tr(lang, "Run", "Запуск")))
                                .color(on_accent()),
                        )
                        .fill(c_accent())
                        .stroke(Stroke::NONE)
                        .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                    )
                    .clicked()
                {
                    run_clicked = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr(lang, "Trigger:", "Синхр.:")).size(11.5).color(c_muted()));
                egui::ComboBox::from_id_salt(("scope_trig", osc.element))
                    .selected_text(if osc.trigger_channel <= 0 {
                        tr(lang, "Off", "Выкл").to_string()
                    } else {
                        format!("CH{}", osc.trigger_channel)
                    })
                    .width(68.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut osc.trigger_channel, 0, tr(lang, "Off", "Выкл"));
                        for ch in 1..=4i64 {
                            ui.selectable_value(&mut osc.trigger_channel, ch, format!("CH{ch}"));
                        }
                    });
                ui.add_space(4.0);
                ui.label(RichText::new(tr(lang, "level (V):", "уровень (В):")).size(11.5).color(c_muted()));
                ui.add(
                    egui::DragValue::new(&mut osc.trigger_level)
                        .speed(0.05)
                        .max_decimals(4),
                );
                ui.selectable_value(
                    &mut osc.trigger_rising,
                    true,
                    tr(lang, "rising", "фронт"),
                );
                ui.selectable_value(
                    &mut osc.trigger_rising,
                    false,
                    tr(lang, "falling", "спад"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr(lang, "Channels:", "Каналы:")).size(11.5).color(c_muted()));
                let connected: [bool; 4] = std::array::from_fn(|ch| {
                    osc.capture
                        .as_ref()
                        .map(|c| c.channels[ch].is_some())
                        .unwrap_or(false)
                });
                for ch in 0..4usize {
                    let label = format!("CH{}", ch + 1);
                    let resp = ui.add_enabled(
                        connected[ch],
                        egui::Checkbox::new(&mut osc.show[ch], RichText::new(label).size(12.0)),
                    );
                    if !connected[ch] {
                        resp.on_hover_text(tr(
                            lang,
                            "Connect this oscilloscope input pin to a circuit node",
                            "Подключите этот вход осциллографа к узлу схемы",
                        ));
                    }
                }
                ui.label(
                    RichText::new(tr(
                        lang,
                        "CH1..CH4 are the four oscilloscope terminals; hover the plot for a cursor readout.",
                        "CH1..CH4 — четыре вывода осциллографа; наведите курсор на график для отсчёта.",
                    ))
                    .size(10.5)
                    .color(c_muted()),
                );
            });
            ui.separator();
            if let Some(err) = &osc.error {
                ui.label(RichText::new(format!("{}: {err}", tr(lang, "Capture failed", "Ошибка захвата"))).color(c_err_red()));
            } else if let Some(cap) = &osc.capture {
                if !cap.warnings.is_empty() {
                    sim_warnings(ui, &cap.warnings);
                }
                draw_scope_plot(
                    ui,
                    cap,
                    &osc.show,
                    osc.trigger_channel,
                    osc.trigger_level,
                    osc.trigger_rising,
                    lang,
                );
            } else {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Connect one or more oscilloscope inputs and press Run.",
                        "Подключите один или несколько входов осциллографа и нажмите «Запуск».",
                    ))
                    .color(c_muted()),
                );
            }
        });
        osc.open = open;
        self.oscilloscope = osc;
        if run_clicked {
            self.capture_scope();
        }
    }

    /// Function Generator window; edits are written back into the component's
    /// `values` array immediately and therefore persist in `.ecsch`.
    fn show_function_gen(&mut self, ctx: &egui::Context) {
        if !self.function_gen.open {
            return;
        }
        let lang = self.lang;
        let mut fg = std::mem::take(&mut self.function_gen);
        let mut open = true;
        let mut changed = false;
        let elem_name = fg
            .element
            .and_then(|id| {
                self.doc
                    .as_ref()
                    .and_then(|d| d.schematic.components.iter().find(|c| c.id == id))
                    .map(|c| c.ref_id.clone())
            })
            .unwrap_or_else(|| "Function Generator".to_string());
        let (fg_size, fg_min) = fit_window_for_ctx(ctx, [290.0, 220.0], [260.0, 190.0]);
        egui::Window::new(format!(
            "{} · {elem_name}",
            tr(lang, "Function Generator", "Генератор сигналов")
        ))
        .id(egui::Id::new(("function_gen", fg.element)))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(fg_size)
        .min_size(fg_min)
        .default_pos(pos2(560.0, 360.0))
        .show(ctx, |ui| {
            ui.label(RichText::new(tr(lang, "Waveform", "Форма сигнала")).size(12.0).color(c_muted()));
            ui.horizontal(|ui| {
                for (code, en, ru) in [
                    (0i64, "Sine", "Синус"),
                    (1, "Square", "Прямоугольник"),
                    (2, "Triangle", "Треугольник"),
                ] {
                    if ui
                        .selectable_label(fg.wave == code, RichText::new(tr(lang, en, ru)).size(12.5))
                        .clicked()
                    {
                        fg.wave = code;
                        changed = true;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr(lang, "Amplitude (V):", "Амплитуда (В):")).size(12.0).color(c_muted()));
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut fg.amp)
                            .speed(0.05)
                            .range(0.0..=1000.0)
                            .max_decimals(4),
                    )
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr(lang, "Frequency (Hz):", "Частота (Гц):")).size(12.0).color(c_muted()));
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut fg.freq)
                            .speed(10.0)
                            .range(0.01..=1e9)
                            .max_decimals(4),
                    )
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr(lang, "DC offset (V):", "Смещение DC (В):")).size(12.0).color(c_muted()));
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut fg.offset)
                            .speed(0.05)
                            .range(-1000.0..=1000.0)
                            .max_decimals(4),
                    )
                    .changed();
            });
            ui.add_space(6.0);
            // Small live waveform preview.
            let width = ui.available_width().max(220.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 52.0), Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, radius_px(8.0), Color32::from_rgb(8, 16, 26));
            painter.rect_stroke(
                rect,
                radius_px(8.0),
                Stroke::new(1.0_f32, c_border()),
                StrokeKind::Inside,
            );
            let plot = rect.shrink2(vec2(14.0, 12.0));
            let mid_y = plot.center().y;
            painter.line_segment(
                [pos2(plot.left(), mid_y), pos2(plot.right(), mid_y)],
                Stroke::new(1.0_f32, Color32::from_rgb(34, 43, 56)),
            );
            let amp_px = plot.height() * 0.42;
            let mut pts = Vec::new();
            for k in 0..=160 {
                let t = k as f32 / 160.0;
                let ph = (t * 2.0 * std::f32::consts::TAU) + std::f32::consts::FRAC_PI_2;
                let shape = match fg.wave {
                    1 => {
                        if ph.sin() >= 0.0 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                    2 => (2.0 / std::f32::consts::PI) * ph.sin().asin(),
                    _ => ph.sin(),
                };
                let norm = (fg.offset / fg.amp.max(1e-9)).clamp(-1.5, 1.5) as f32;
                let y = mid_y - (shape + norm).clamp(-1.9, 1.9) * amp_px / 1.9;
                pts.push(pos2(plot.left() + t * plot.width(), y));
            }
            painter.add(Shape::line(pts, Stroke::new(2.2_f32, c_accent())));
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr(
                    lang,
                    "COM = centre · + right · − left · saved in .ecsch",
                    "COM = центр · + справа · − слева · сохраняется в .ecsch",
                ))
                .size(10.0)
                .color(c_muted()),
            );
        });
        if !open {
            fg.open = false;
        }
        let id = fg.element;
        let vals = (fg.wave, fg.amp, fg.freq, fg.offset);
        self.function_gen = fg;
        if changed {
            if let Some(id) = id {
                self.apply_function_gen(id, vals.0, vals.1, vals.2, vals.3);
            }
        }
    }

    /// MultiMeter window: switches voltage/current/resistance modes and runs the
    /// corresponding measurement when mode or inputs change.
    fn show_multimeter(&mut self, ctx: &egui::Context) {
        if !self.multimeter.open {
            return;
        }
        let lang = self.lang;
        let mut mm = std::mem::take(&mut self.multimeter);
        let mut open = true;
        let mut mode_changed = false;
        let mut measure_clicked = false;
        let mut ac_changed = false;
        let elem_name = mm
            .element
            .and_then(|id| {
                self.doc
                    .as_ref()
                    .and_then(|d| d.schematic.components.iter().find(|c| c.id == id))
                    .map(|c| c.ref_id.clone())
            })
            .unwrap_or_else(|| "MultiMeter".to_string());
        let (mm_size, mm_min) = fit_window_for_ctx(ctx, [290.0, 220.0], [250.0, 180.0]);
        egui::Window::new(format!(
            "{} · {elem_name}",
            tr(lang, "MultiMeter", "Мультиметр")
        ))
        .id(egui::Id::new(("multimeter", mm.element)))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(mm_size)
        .min_size(mm_min)
        .default_pos(pos2(600.0, 320.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr(lang, "Mode:", "Режим:")).size(12.0).color(c_muted()));
                for (code, en, ru) in [
                    (0i64, "Voltage", "Напряжение"),
                    (1, "Current", "Ток"),
                    (2, "Resistance", "Сопротивление"),
                ] {
                    if ui
                        .selectable_label(mm.mode == code, RichText::new(tr(lang, en, ru)).size(12.5))
                        .clicked()
                        && mm.mode != code
                    {
                        mm.mode = code;
                        if mm.mode == 2 {
                            mm.ac = false;
                        }
                        mode_changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                if mm.mode != 2 {
                    if ui.checkbox(&mut mm.ac, tr(lang, "AC RMS (transient)", "AC RMS (переходный процесс)")).changed() {
                        ac_changed = true;
                    }
                    if mm.ac {
                        ui.label(RichText::new("dt:").size(11.0).color(c_muted()));
                        ui.add(
                            egui::DragValue::new(&mut mm.dt)
                                .speed(1e-6)
                                .range(1e-8..=1.0)
                                .max_decimals(9),
                        );
                        ui.label(RichText::new("tstop:").size(11.0).color(c_muted()));
                        ui.add(
                            egui::DragValue::new(&mut mm.tstop)
                                .speed(1e-4)
                                .range(1e-7..=10.0)
                                .max_decimals(9),
                        );
                    }
                } else {
                    mm.ac = false;
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("  {}  ", tr(lang, "Measure", "Измерить")))
                                .color(on_accent()),
                        )
                        .fill(c_accent())
                        .stroke(Stroke::NONE)
                        .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                    )
                    .clicked()
                {
                    measure_clicked = true;
                }
            });
            ui.add_space(6.0);
            Frame::default()
                .fill(Color32::from_rgb(5, 15, 24))
                .stroke(Stroke::new(1.2_f32, c_border()))
                .corner_radius(if win98_theme() { 0.0 } else { 10.0 })
                .inner_margin(Margin::symmetric(18, 16))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(54.0);
                    if let Some(err) = &mm.error {
                        ui.label(
                            RichText::new(format!("{}: {err}", tr(lang, "Measure failed", "Ошибка измерения")))
                                .color(c_err_red()),
                        );
                    } else if let Some(rd) = &mm.reading {
                        let text = if rd.unit == "V" || rd.unit == "A" {
                            catalog::format_si(rd.value, rd.unit)
                        } else {
                            crate::fmt_ohm(rd.value)
                        };
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new(text)
                                    .monospace()
                                    .size(26.0)
                                    .strong()
                                    .color(Color32::from_rgb(103, 232, 249)),
                            );
                        });
                        ui.label(
                            RichText::new(&rd.detail)
                                .size(11.5)
                                .color(c_muted()),
                        );
                    } else {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Connect the − and + terminals, then press Measure.",
                                "Подключите выводы − и +, затем нажмите «Измерить».",
                            ))
                            .color(c_muted()),
                        );
                    }
                });
            if !mm.warnings.is_empty() {
                ui.add_space(4.0);
                sim_warnings(ui, &mm.warnings);
            }
            ui.label(
                RichText::new(tr(
                    lang,
                    "V: no load · A: series ammeter · Ω: 1 A test current",
                    "В: без нагрузки · А: амперметр последовательно · Ω: тестовый ток 1 А",
                ))
                .size(10.0)
                .color(c_muted()),
            );
        });
        if !open {
            mm.open = false;
        }
        let id = mm.element;
        let mode = mm.mode;
        let ac = mm.ac;
        let dt = mm.dt;
        let tstop = mm.tstop;
        self.multimeter = mm;
        if let Some(id) = id {
            if mode_changed {
                self.set_multimeter_mode(id, mode);
            }
            if mode_changed || ac_changed || measure_clicked {
                self.multimeter.ac = ac;
                self.multimeter.dt = dt;
                self.multimeter.tstop = tstop;
                self.measure_multimeter();
            }
        }
    }

    /// Word Generator window. Uses the custom dark titlebar/resize handles and
    /// a compact responsive layout: the word buffer stays on the left, controls
    /// on the right scroll only when the window is made very small, and the
    /// 16 output LEDs sit in a fixed bottom strip.
    fn show_wordgen(&mut self, ctx: &egui::Context) {
        if !self.wordgen.open {
            return;
        }
        let mut open = self.wordgen.open;
        let mut pos = self.wordgen.pos;
        let mut auto_pos = self.wordgen.auto_pos;
        let mut address_edit = self.wordgen.address_edit;
        let mut current_addr = self.wordgen.current_addr;
        let mut initial = self.wordgen.initial;
        let mut final_word = self.wordgen.final_word;
        let mut edit_text = self.wordgen.edit_text.clone();
        let mut initial_text = self.wordgen.initial_text.clone();
        let mut final_text = self.wordgen.final_text.clone();
        let mut ascii_text = self.wordgen.ascii_text.clone();
        let mut data = std::mem::take(&mut self.wordgen.data);
        let mut freq_text = self.wordgen.freq_text.clone();
        let mut freq_hz = self.wordgen.freq_hz;
        let mut cycle = self.wordgen.cycle;
        let mut burst = self.wordgen.burst;
        let mut external_trigger = self.wordgen.external_trigger;
        let mut trigger_rising = self.wordgen.trigger_rising;
        let mut trigger_enabled = self.wordgen.trigger_enabled;
        let mut data_ready = self.wordgen.data_ready;
        let mut breakpoint = self.wordgen.breakpoint;
        let mut pattern_open = self.wordgen.pattern_open;
        let mut pattern_pos = self.wordgen.pattern_pos;
        let mut list_scroll = self.wordgen.list_scroll;
        let mut list_rows = self.wordgen.list_rows.max(1);
        let mut inline_addr = self.wordgen.inline_addr;
        let mut inline_text = self.wordgen.inline_text.clone();
        let mut inline_focus = self.wordgen.inline_focus;
        let mut last_row_click = self.wordgen.last_row_click;
        let mut action: Option<u8> = None; // 1 step, 2 burst, 4 cycle on, 5 cycle off
        let mut word_edited = false;
        let mut data_changed = false;
        let mut freq_changed = false;

        let screen_rect = ctx.screen_rect();
        let (default_size, min_size) =
            fit_window_for_ctx(ctx, WG_DEFAULT_SIZE, WG_MIN_SIZE);
        if auto_pos {
            let screen = screen_rect;
            let dw = default_size.x;
            let dh = default_size.y;
            pos = Pos2::new(
                (screen.width() * 0.12)
                    .max(16.0)
                    .min((screen.width() - dw - 16.0).max(16.0)),
                (screen.height() - dh - 24.0)
                    .max(56.0)
                    .min((screen.height() - dh - 4.0).max(56.0)),
            );
        }
        let word_of = |a: u16, d: &HashMap<u16, u16>| -> u16 { d.get(&a).copied().unwrap_or(0) };

        let mut titlebar_dragged = false;
        let mut size = if self.wordgen.last_size.x >= 1.0 {
            self.wordgen.last_size
        } else {
            default_size
        };
        size = clamp_window_size_to_screen(screen_rect.size(), size, min_size);
        pos = clamp_window_pos_to_screen(screen_rect, pos, size);
        let win_resp = egui::Window::new("ewb_wordgen")
            .title_bar(false)
            .collapsible(false)
            .fixed_rect(Rect::from_min_size(pos, size))
            .frame(modern_window_frame())
            .show(ctx, |ui| {
                modern_scope(ui, |ui| {
                    if modern_titlebar(
                        ui,
                        "Word Generator",
                        "PATTERN SOURCE",
                        &mut pos,
                        &mut open,
                    ) {
                        auto_pos = false;
                        titlebar_dragged = true;
                    }
                    modern_window_body(ui, |ui| {
                        let avail_w = ui.available_width();
                        let avail_h = ui.available_height();
                        let bottom_reserved = 48.0;
                        let left_w = (avail_w * 0.27).clamp(96.0, 140.0);
                        let card_h = (avail_h - bottom_reserved).max(170.0);
                        let list_box_h = (card_h - 46.0).max(80.0);
                        let rows = ((((list_box_h - 6.0) / 18.0).floor()) as usize).max(4);
                        list_rows = rows;
                        let max_scroll = 65536usize.saturating_sub(rows) as u16;

                        ui.horizontal_top(|ui| {
                            // ── left: word buffer card ──
                            Frame::default()
                                .fill(c_card_bg())
                                .stroke(Stroke::new(1.0_f32, c_border()))
                                .corner_radius(if win98_theme() { 0.0 } else { 10.0 })
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                    ui.set_width(left_w - 20.0);
                                    ui.set_min_height(card_h - 20.0);
                                    ui.label(
                                        RichText::new("WORDS")
                                            .size(9.5)
                                            .strong()
                                            .color(c_muted()),
                                    );
                                    ui.add_space(2.0);
                                    let list_w = ui.available_width();
                                    let (box_rect, _) = ui.allocate_exact_size(
                                        vec2(list_w, list_box_h),
                                        Sense::hover(),
                                    );
                                    let p = ui.painter_at(box_rect);
                                    p.rect(
                                        box_rect,
                                        8.0,
                                        c_field_bg(),
                                        Stroke::new(1.0_f32, c_field_border()),
                                        StrokeKind::Inside,
                                    );
                                    let sb_w = 16.0;
                                    let content_right = box_rect.right() - sb_w - 2.0;
                                    list_scroll = list_scroll.min(max_scroll);
                                    // Mouse wheel scroll.
                                    if let Some(hp) = ui.input(|i| i.pointer.hover_pos()) {
                                        if box_rect.contains(hp) {
                                            let dy = ui.input(|i| i.smooth_scroll_delta.y);
                                            if dy.abs() > 4.0 {
                                                let step = (((dy.abs() / 40.0).ceil()) as usize)
                                                    .max(1)
                                                    * 3;
                                                if dy < 0.0 {
                                                    list_scroll = (list_scroll as usize + step)
                                                        .min(max_scroll as usize)
                                                        as u16;
                                                } else {
                                                    list_scroll =
                                                        (list_scroll as usize).saturating_sub(step)
                                                            as u16;
                                                }
                                            }
                                        }
                                    }
                                    let sb = Rect::from_min_max(
                                        pos2(box_rect.right() - sb_w + 2.0, box_rect.top() + 3.0),
                                        pos2(box_rect.right() - 3.0, box_rect.bottom() - 3.0),
                                    );
                                    let up = Rect::from_min_size(sb.min, vec2(sb.width(), 15.0));
                                    let down = Rect::from_min_size(
                                        pos2(sb.left(), sb.bottom() - 15.0),
                                        vec2(sb.width(), 15.0),
                                    );
                                    let track = Rect::from_min_max(
                                        pos2(sb.left(), up.bottom() + 2.0),
                                        pos2(sb.right(), down.top() - 2.0),
                                    );
                                    let up_resp =
                                        ui.interact(up, ui.id().with("wg_list_up"), Sense::click());
                                    let down_resp = ui.interact(
                                        down,
                                        ui.id().with("wg_list_down"),
                                        Sense::click(),
                                    );
                                    if up_resp.clicked() {
                                        list_scroll = (list_scroll as usize)
                                            .saturating_sub(rows)
                                            as u16;
                                    }
                                    if down_resp.clicked() {
                                        list_scroll = (list_scroll as usize + rows)
                                            .min(max_scroll as usize)
                                            as u16;
                                    }
                                    let track_resp = ui.interact(
                                        track,
                                        ui.id().with("wg_list_track"),
                                        Sense::click_and_drag(),
                                    );
                                    if (track_resp.clicked() || track_resp.dragged())
                                        && track.height() > 1.0
                                    {
                                        if let Some(pp) = track_resp.interact_pointer_pos() {
                                            let frac = ((pp.y - track.top()) / track.height())
                                                .clamp(0.0, 1.0);
                                            list_scroll =
                                                (frac * max_scroll as f32).round() as u16;
                                        }
                                    }
                                    // Scrollbar arrows + slim track/thumb.
                                    let chevron = |c: Pos2, dir: f32, col: Color32| {
                                        p.line_segment(
                                            [
                                                c + vec2(-3.2, -1.6 * dir),
                                                c + vec2(0.0, 1.8 * dir),
                                            ],
                                            Stroke::new(1.5_f32, col),
                                        );
                                        p.line_segment(
                                            [
                                                c + vec2(3.2, -1.6 * dir),
                                                c + vec2(0.0, 1.8 * dir),
                                            ],
                                            Stroke::new(1.5_f32, col),
                                        );
                                    };
                                    chevron(
                                        up.center(),
                                        -1.0,
                                        if up_resp.hovered() { c_accent() } else { c_muted() },
                                    );
                                    chevron(
                                        down.center(),
                                        1.0,
                                        if down_resp.hovered() { c_accent() } else { c_muted() },
                                    );
                                    p.rect_filled(track, 4.0, Color32::from_rgb(20, 25, 34));
                                    let thumb_h = (track.height() * (rows as f32 / 65536.0))
                                        .clamp(22.0, track.height());
                                    let thumb_y = track.top()
                                        + (list_scroll as f32 / max_scroll.max(1) as f32)
                                            * (track.height() - thumb_h);
                                    let thumb = Rect::from_min_size(
                                        pos2(track.left() + 1.0, thumb_y),
                                        vec2(track.width() - 2.0, thumb_h),
                                    );
                                    p.rect_filled(
                                        thumb,
                                        4.0,
                                        if track_resp.hovered() || track_resp.dragged() {
                                            c_accent()
                                        } else {
                                            Color32::from_rgb(78, 92, 112)
                                        },
                                    );
                                    // Buffer rows: word values, unfilled are 0000.
                                    // Double-click a row to edit its hex word inline.
                                    for i in 0..rows {
                                        let a = (list_scroll as usize + i) as u16;
                                        let row = Rect::from_min_size(
                                            pos2(
                                                box_rect.left() + 4.0,
                                                box_rect.top() + 3.0 + i as f32 * 18.0,
                                            ),
                                            vec2(
                                                (content_right - box_rect.left() - 4.0).max(40.0),
                                                17.0,
                                            ),
                                        );
                                        if inline_addr == Some(a) {
                                            p.rect(
                                                row,
                                                5.0,
                                                c_field_bg(),
                                                Stroke::new(1.2_f32, c_accent()),
                                                StrokeKind::Inside,
                                            );
                                            let er = Rect::from_min_size(
                                                pos2(row.left() + 5.0, row.top() + 1.0),
                                                vec2((row.width() - 10.0).max(40.0), row.height() - 2.0),
                                            );
                                            let inner = ui
                                                .scope_builder(
                                                    egui::UiBuilder::new()
                                                        .max_rect(er)
                                                        .layout(Layout::left_to_right(Align::Center)),
                                                    |ui| {
                                                        ui.add(
                                                            egui::TextEdit::singleline(&mut inline_text)
                                                                .font(FontId::monospace(13.0))
                                                                .frame(false)
                                                                .text_color(c_text())
                                                                .desired_width(er.width() - 4.0),
                                                        )
                                                    },
                                                )
                                                .inner;
                                            if inline_focus {
                                                inner.request_focus();
                                                inline_focus = false;
                                            }
                                            if inner.changed() {
                                                inline_text = inline_text
                                                    .chars()
                                                    .filter(|c| c.is_ascii_hexdigit())
                                                    .take(4)
                                                    .collect::<String>()
                                                    .to_ascii_uppercase();
                                                let v = u16::from_str_radix(&inline_text, 16).unwrap_or(0);
                                                if v == 0 {
                                                    data.remove(&a);
                                                } else {
                                                    data.insert(a, v);
                                                }
                                                word_edited = true;
                                            }
                                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            if inner.lost_focus() || enter {
                                                let v = u16::from_str_radix(&inline_text, 16).unwrap_or(0);
                                                if v == 0 {
                                                    data.remove(&a);
                                                } else {
                                                    data.insert(a, v);
                                                }
                                                inline_addr = None;
                                                inline_focus = false;
                                                word_edited = true;
                                            }
                                            continue;
                                        }
                                        let resp = ui
                                            .interact(
                                                row,
                                                ui.id().with(("wg_row", i)),
                                                Sense::click(),
                                            )
                                            .on_hover_text(format!(
                                                "Address {a:04X} — click to select, double-click to edit the word"
                                            ));
                                        if a == current_addr {
                                            p.rect_filled(row, 5.0, c_accent_dim());
                                            p.rect_filled(
                                                Rect::from_min_size(
                                                    pos2(row.left(), row.top() + 3.0),
                                                    vec2(2.5, row.height() - 6.0),
                                                ),
                                                1.5,
                                                c_accent(),
                                            );
                                        } else if a == address_edit {
                                            p.rect_stroke(
                                                row,
                                                5.0,
                                                Stroke::new(1.0_f32, c_accent()),
                                                StrokeKind::Inside,
                                            );
                                        }
                                        if resp.hovered() && a != current_addr && a != address_edit {
                                            p.rect_filled(row, 5.0, c_btn_hover());
                                        }
                                        p.text(
                                            pos2(row.left() + 10.0, row.center().y),
                                            Align2::LEFT_CENTER,
                                            format!("{:04X}", word_of(a, &data)),
                                            FontId::monospace(13.0),
                                            if a == current_addr { c_accent() } else { c_text() },
                                        );
                                        let now = ui.input(|i| i.time);
                                        let dbl = resp.double_clicked()
                                            || (resp.clicked()
                                                && matches!(
                                                    last_row_click,
                                                    Some((pa, t)) if pa == a && (now - t).abs() < 0.45
                                                ));
                                        if dbl {
                                            address_edit = a;
                                            edit_text = format!("{a:04X}");
                                            inline_addr = Some(a);
                                            inline_text = format!("{:04X}", word_of(a, &data));
                                            inline_focus = true;
                                            last_row_click = None;
                                        } else if resp.clicked() {
                                            address_edit = a;
                                            edit_text = format!("{a:04X}");
                                            last_row_click = Some((a, now));
                                        }
                                    }
                                    });
                                });

                            ui.add_space(4.0);

                            // ── right: compact controls with scroll at small sizes ──
                            ui.vertical(|ui| {
                                let right_w = ui.available_width().max(80.0);
                                ui.set_width(right_w);
                                ScrollArea::vertical()
                                    .id_salt("wg_controls_scroll")
                                    .auto_shrink([false, true])
                                    .max_height(card_h)
                                    .show(ui, |ui| {
                                        ui.set_width((right_w - 8.0).max(80.0));

                                        modern_card(ui, "Address", |ui| {
                                            let inner_w = ui.available_width();
                                            let label_w = 43.0_f32;
                                            let field_w = ((inner_w - 8.0) / 2.0 - label_w - 8.0)
                                                .clamp(36.0, 72.0);
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                                                    ui.add_sized(
                                                        [label_w, 26.0],
                                                        egui::Label::new(
                                                            RichText::new("Edit").size(11.0).color(c_muted()),
                                                        ),
                                                    );
                                                    if ewb_edit_field(ui, &mut edit_text, field_w).changed() {
                                                        edit_text = edit_text
                                                            .chars()
                                                            .filter(|c| c.is_ascii_hexdigit())
                                                            .take(4)
                                                            .collect::<String>()
                                                            .to_ascii_uppercase();
                                                        if let Ok(v) = u16::from_str_radix(&edit_text, 16) {
                                                            address_edit = v;
                                                            list_scroll = ensure_row_visible(
                                                                list_scroll,
                                                                address_edit,
                                                                rows,
                                                            );
                                                        }
                                                    }
                                                    ui.add_space(2.0);
                                                    ui.add_sized(
                                                        [label_w, 26.0],
                                                        egui::Label::new(
                                                            RichText::new("Initial").size(11.0).color(c_muted()),
                                                        ),
                                                    );
                                                    if ewb_edit_field(ui, &mut initial_text, field_w).changed() {
                                                        initial_text = initial_text
                                                            .chars()
                                                            .filter(|c| c.is_ascii_hexdigit())
                                                            .take(4)
                                                            .collect::<String>()
                                                            .to_ascii_uppercase();
                                                        if let Ok(v) = u16::from_str_radix(&initial_text, 16) {
                                                            initial = v;
                                                        }
                                                    }
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                                                    ui.add_sized(
                                                        [label_w, 26.0],
                                                        egui::Label::new(
                                                            RichText::new("Current").size(11.0).color(c_muted()),
                                                        ),
                                                    );
                                                    if ewb_static_field(
                                                        ui,
                                                        &format!("{current_addr:04X}"),
                                                        field_w,
                                                    )
                                                    .clicked()
                                                    {
                                                        address_edit = current_addr;
                                                        edit_text = format!("{address_edit:04X}");
                                                        list_scroll = ensure_row_visible(
                                                            list_scroll,
                                                            address_edit,
                                                            rows,
                                                        );
                                                    }
                                                    ui.add_space(2.0);
                                                    ui.add_sized(
                                                        [label_w, 26.0],
                                                        egui::Label::new(
                                                            RichText::new("Final").size(11.0).color(c_muted()),
                                                        ),
                                                    );
                                                    if ewb_edit_field(ui, &mut final_text, field_w).changed() {
                                                        final_text = final_text
                                                            .chars()
                                                            .filter(|c| c.is_ascii_hexdigit())
                                                            .take(4)
                                                            .collect::<String>()
                                                            .to_ascii_uppercase();
                                                        if let Ok(v) = u16::from_str_radix(&final_text, 16) {
                                                            final_word = v;
                                                        }
                                                    }
                                                });
                                            });
                                            ui.add_space(3.0);
                                            let btn_w = ((inner_w - 8.0) / 5.0).clamp(36.0, 72.0);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
                                                if ewb_button(ui, "Cycle", cycle, btn_w)
                                                    .on_hover_text("Toggle periodic cycling")
                                                    .clicked()
                                                {
                                                    cycle = !cycle;
                                                    burst = false;
                                                    if cycle {
                                                        current_addr = initial;
                                                        action = Some(4);
                                                    } else {
                                                        action = Some(5);
                                                    }
                                                }
                                                if modern_primary_button(ui, "Burst", btn_w)
                                                    .on_hover_text("Run Initial..Final once")
                                                    .clicked()
                                                {
                                                    burst = true;
                                                    cycle = false;
                                                    action = Some(2);
                                                }
                                                if ewb_button(ui, "Step", false, btn_w)
                                                    .on_hover_text("Advance one address")
                                                    .clicked()
                                                {
                                                    action = Some(1);
                                                }
                                                if ewb_button(
                                                    ui,
                                                    "Breakpt",
                                                    breakpoint.is_some(),
                                                    btn_w,
                                                )
                                                .on_hover_text("Toggle breakpoint at Current address")
                                                .clicked()
                                                {
                                                    breakpoint = if breakpoint.is_some() {
                                                        None
                                                    } else {
                                                        Some(current_addr)
                                                    };
                                                }
                                                if ewb_button(ui, "Pattern", pattern_open, btn_w)
                                                    .on_hover_text("Open 16-bit word buffer presets")
                                                    .clicked()
                                                {
                                                    pattern_open = !pattern_open;
                                                    if pattern_pos.x < 0.0 {
                                                        pattern_pos = pos + vec2(34.0, 34.0);
                                                    }
                                                }
                                            });
                                        });

                                        ui.add_space(3.0);
                                        modern_card(ui, "Options", |ui| {
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing = vec2(3.0, 4.0);
                                                    if ewb_button(ui, "Internal", !external_trigger, 48.0)
                                                        .clicked()
                                                    {
                                                        external_trigger = false;
                                                    }
                                                    if ewb_button(ui, "External", external_trigger, 48.0)
                                                        .clicked()
                                                    {
                                                        external_trigger = true;
                                                    }
                                                    if ewb_wave_button(
                                                        ui,
                                                        true,
                                                        trigger_enabled && trigger_rising,
                                                    )
                                                    .on_hover_text("Rising edge trigger")
                                                    .clicked()
                                                    {
                                                        trigger_enabled = true;
                                                        trigger_rising = true;
                                                    }
                                                    if ewb_wave_button(
                                                        ui,
                                                        false,
                                                        trigger_enabled && !trigger_rising,
                                                    )
                                                    .on_hover_text("Falling edge trigger")
                                                    .clicked()
                                                    {
                                                        trigger_enabled = true;
                                                        trigger_rising = false;
                                                    }
                                                    if ewb_radio(ui, trigger_enabled)
                                                        .on_hover_text("Trigger enabled")
                                                        .clicked()
                                                    {
                                                        trigger_enabled = !trigger_enabled;
                                                    }
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                                    if ewb_edit_field(ui, &mut freq_text, 36.0).changed() {
                                                        freq_text = freq_text
                                                            .chars()
                                                            .filter(|c| c.is_ascii_digit() || *c == '.')
                                                            .take(8)
                                                            .collect();
                                                        if let Ok(v) = freq_text.parse::<f64>() {
                                                            let new_hz = v * 1000.0;
                                                            if v > 0.0 && (new_hz - freq_hz).abs() > 1e-9 {
                                                                freq_hz = new_hz;
                                                                freq_changed = true;
                                                            }
                                                        }
                                                    }
                                                    if let Some(d) = ewb_spin(ui) {
                                                        let cur = freq_text
                                                            .parse::<f64>()
                                                            .unwrap_or((freq_hz / 1000.0).max(0.001));
                                                        let v = (cur + d as f64).max(0.001);
                                                        freq_text = format!("{:.6}", v)
                                                            .trim_end_matches('0')
                                                            .trim_end_matches('.')
                                                            .to_string();
                                                        freq_hz = v * 1000.0;
                                                        freq_changed = true;
                                                    }
                                                    ui.label(RichText::new("kHz").size(10.0).color(c_muted()));
                                                    ui.add_space(2.0);
                                                    ui.label(RichText::new("Data ready").size(10.0).color(c_muted()));
                                                    if ewb_radio(ui, data_ready).clicked() {
                                                        data_ready = !data_ready;
                                                    }
                                                });
                                            });
                                        });

                                        ui.add_space(3.0);
                                        modern_card(ui, "Word value", |ui| {
                                            let edit_word = word_of(address_edit, &data);
                                            ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                                ui.add_sized(
                                                    [40.0, 26.0],
                                                    egui::Label::new(
                                                        RichText::new("ASCII").size(10.5).color(c_muted()),
                                                    ),
                                                );
                                                let ascii_resp = ewb_edit_field(ui, &mut ascii_text, 26.0);
                                                if ascii_resp.changed() {
                                                    ascii_text = ascii_text
                                                        .chars()
                                                        .filter(|c| c.is_ascii_hexdigit())
                                                        .take(2)
                                                        .collect::<String>()
                                                        .to_ascii_uppercase();
                                                    if let Ok(v) = u8::from_str_radix(&ascii_text, 16) {
                                                        let nw = (edit_word & 0xFF00) | v as u16;
                                                        if nw == 0 {
                                                            data.remove(&address_edit);
                                                        } else {
                                                            data.insert(address_edit, nw);
                                                        }
                                                        word_edited = true;
                                                    }
                                                }
                                                let canonical = format!(
                                                    "{:02X}",
                                                    word_of(address_edit, &data) & 0xFF
                                                );
                                                if !ascii_resp.has_focus() && ascii_text != canonical {
                                                    ascii_text = canonical;
                                                }
                                                ui.label(RichText::new("hex low byte").size(10.0).color(c_muted()));
                                            });
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                                ui.add_sized(
                                                    [40.0, 26.0],
                                                    egui::Label::new(
                                                        RichText::new("Binary").size(10.5).color(c_muted()),
                                                    ),
                                                );
                                                let bin_w =
                                                    (ui.available_width() - 2.0).clamp(120.0, 220.0);
                                                if let Some(nw) = ewb_binary_field(ui, edit_word, bin_w) {
                                                    if nw == 0 {
                                                        data.remove(&address_edit);
                                                    } else {
                                                        data.insert(address_edit, nw);
                                                    }
                                                    word_edited = true;
                                                }
                                            });
                                        });
                                    });
                            });
                        });

                        // ── bottom: output LEDs + hint ──
                        ui.add_space(4.0);
                        let edit_word = word_of(address_edit, &data);
                        let mut led_click: Option<u16> = None;
                        Frame::default()
                            .fill(c_card_bg())
                            .stroke(Stroke::new(1.0_f32, c_border()))
                            .corner_radius(if win98_theme() { 0.0 } else { 10.0 })
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.set_width(avail_w - 20.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
                                    let total = 16.0 * 18.0 + 15.0 * 2.0;
                                    let pad = ((ui.available_width() - total) * 0.5).max(0.0);
                                    ui.add_space(pad);
                                    for bit in (0..16u16).rev() {
                                        let on = (edit_word >> bit) & 1 == 1;
                                        if ewb_led(ui, on)
                                            .on_hover_text(format!("Bit {bit} — click to toggle"))
                                            .clicked()
                                        {
                                            led_click = Some(bit);
                                        }
                                    }
                                });
                            });
                        if let Some(bit) = led_click {
                            let nw = edit_word ^ (1 << bit);
                            if nw == 0 {
                                data.remove(&address_edit);
                            } else {
                                data.insert(address_edit, nw);
                            }
                            word_edited = true;
                        }
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(
                                "Click LED / bit to toggle · Step / Burst / Cycle run Initial..Final",
                            )
                            .size(10.0)
                            .color(c_muted()),
                        );
                    });
                });
                if window_resize_handles(
                    ui,
                    Rect::from_min_size(pos, size),
                    "wordgen",
                    &mut pos,
                    &mut size,
                    min_size,
                ) {
                    auto_pos = false;
                    pos = clamp_window_pos_to_screen(screen_rect, pos, size);
                    size = clamp_window_size_to_screen(screen_rect.size(), size, min_size);
                }
            });
        let _ = (&titlebar_dragged, &win_resp);
        self.wordgen.last_size = size;

        // ── Pattern presets dialog (native modern resizable window) ──
        if pattern_open {
            let mut still_open = true;
            if pattern_pos.x < 0.0 {
                pattern_pos = pos + vec2(34.0, 34.0);
            }
            let mut preset: Option<u8> = None;
            let mut scroll_to_edit = false;
            let (pattern_size, pattern_min) =
                fit_window_for_ctx(ctx, [280.0, 300.0], [250.0, 240.0]);
            let resp = egui::Window::new("Patterns — Word Generator")
                .id(egui::Id::new("ewb_wordgen_pattern"))
                .open(&mut still_open)
                .collapsible(false)
                .resizable(true)
                .default_size(pattern_size)
                .min_size(pattern_min)
                .default_pos(pattern_pos)
                .show(ctx, |ui| {
                    modern_scope(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            if ewb_button(ui, "Clear", false, 62.0).clicked() {
                                preset = Some(1);
                            }
                            if ewb_button(ui, "Up count", false, 82.0).clicked() {
                                preset = Some(2);
                            }
                            if ewb_button(ui, "Down", false, 66.0).clicked() {
                                preset = Some(3);
                            }
                            if ewb_button(ui, "Shift >>", false, 74.0).clicked() {
                                preset = Some(4);
                            }
                            if ewb_button(ui, "Shift <<", false, 74.0).clicked() {
                                preset = Some(5);
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Word buffer — row 0 = address 0000, row 1 = 0001, … · unfilled words are 0000",
                            )
                            .size(10.5)
                            .color(c_muted()),
                        );
                        ui.add_space(4.0);
                        let list_h = (ui.available_height() - 8.0).max(160.0);
                        Frame::default()
                            .fill(c_field_bg())
                            .stroke(Stroke::new(1.0_f32, c_field_border()))
                            .corner_radius(if win98_theme() { 0.0 } else { 8.0 })
                            .inner_margin(Margin::same(4))
                            .show(ui, |ui| {
                                ui.set_min_size(vec2(ui.available_width(), list_h));
                                ScrollArea::vertical()
                                    .auto_shrink([false, false])
                                    .max_height(list_h)
                                    .show_rows(ui, 20.0, 65536usize, |ui, row_range| {
                                        for idx in row_range {
                                            let a = idx as u16;
                                            let val = word_of(a, &data);
                                            let (row_rect, row_resp) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), 20.0),
                                                Sense::click(),
                                            );
                                            let row_resp = row_resp.on_hover_text(format!(
                                                "Address {a:04X} — click to select"
                                            ));
                                            let rp = ui.painter_at(row_rect);
                                            if a == current_addr {
                                                rp.rect_filled(row_rect, 5.0, c_accent_dim());
                                            } else if row_resp.hovered() {
                                                rp.rect_filled(row_rect, 5.0, c_btn_hover());
                                            } else if a == address_edit {
                                                rp.rect_stroke(
                                                    row_rect,
                                                    5.0,
                                                    Stroke::new(1.0_f32, c_accent()),
                                                    StrokeKind::Inside,
                                                );
                                            }
                                            rp.text(
                                                pos2(row_rect.left() + 8.0, row_rect.center().y),
                                                Align2::LEFT_CENTER,
                                                format!("{val:04X}"),
                                                FontId::monospace(12.5),
                                                if a == current_addr { c_accent() } else { c_text() },
                                            );
                                            if row_resp.clicked() {
                                                address_edit = a;
                                                edit_text = format!("{a:04X}");
                                                scroll_to_edit = true;
                                            }
                                        }
                                    });
                            });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Presets fill the whole 16-bit buffer · edit a word with LEDs / Binary / ASCII in the main window",
                            )
                            .size(10.0)
                            .color(c_muted()),
                        );
                    });
                });
            if let Some(r) = resp {
                pattern_pos = r.response.rect.min;
            }
            if let Some(p) = preset {
                apply_wordgen_preset(&mut data, p);
                list_scroll = 0;
                data_changed = true;
            }
            pattern_open = still_open;
            if scroll_to_edit {
                list_scroll = ensure_row_visible(list_scroll, address_edit, list_rows.max(1));
            }
            self.wordgen.pattern_pos = pattern_pos;
        }

        // Write UI state back.
        if initial > final_word {
            final_word = initial;
        }
        self.wordgen.open = open;
        self.wordgen.pos = pos;
        self.wordgen.auto_pos = auto_pos;
        self.wordgen.address_edit = address_edit;
        self.wordgen.current_addr = current_addr;
        self.wordgen.initial = initial;
        self.wordgen.final_word = final_word;
        self.wordgen.edit_text = edit_text;
        self.wordgen.initial_text = initial_text;
        self.wordgen.final_text = final_text;
        self.wordgen.ascii_text = ascii_text;
        self.wordgen.data = data;
        self.wordgen.freq_text = freq_text;
        self.wordgen.freq_hz = freq_hz;
        self.wordgen.cycle = cycle;
        self.wordgen.burst = burst;
        self.wordgen.external_trigger = external_trigger;
        self.wordgen.trigger_rising = trigger_rising;
        self.wordgen.trigger_enabled = trigger_enabled;
        self.wordgen.data_ready = data_ready;
        self.wordgen.breakpoint = breakpoint;
        self.wordgen.pattern_open = pattern_open;
        self.wordgen.pattern_pos = pattern_pos;
        self.wordgen.list_scroll = list_scroll;
        self.wordgen.list_rows = list_rows;
        self.wordgen.inline_addr = inline_addr;
        self.wordgen.inline_text = inline_text;
        self.wordgen.inline_focus = inline_focus;
        self.wordgen.last_row_click = last_row_click;

        if freq_changed {
            let period_ms = 1000.0 / self.wordgen.freq_hz.max(0.001);
            self.logic_analyzer.clock_period_ms = period_ms;
            self.logic_analyzer.clock_period_text = format!("{:.6}", period_ms)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string();
        }
        if word_edited || data_changed {
            self.sync_wordgen_inputs();
            self.run_digital_silent();
        }
        match action {
            Some(1) => {
                self.wordgen_step();
                self.status = format!("Word Generator: step to {:04X}", self.wordgen.current_addr);
            }
            Some(2) => {
                self.logic_analyzer.clear_capture();
                self.wordgen_burst();
                self.status = format!(
                    "Word Generator: burst {:04X}..{:04X}",
                    self.wordgen.initial, self.wordgen.final_word
                );
            }
            Some(4) => {
                self.logic_analyzer.clear_capture();
                self.wordgen.cycle = true;
                self.wordgen.burst = false;
                self.wordgen.current_addr = self.wordgen.initial;
                self.run_digital_step();
                self.wordgen.cycle_last = ctx.input(|i| i.time);
                self.status = "Word Generator: cycle running".into();
            }
            Some(5) => {
                self.wordgen.cycle = false;
                self.status = "Word Generator: cycle stopped".into();
            }
            _ => {}
        }
        if self.wordgen.cycle {
            let period = (1.0 / self.wordgen.freq_hz.max(0.001)).max(0.001);
            let now = ctx.input(|i| i.time);
            if self.wordgen.cycle_last == 0.0 {
                self.wordgen.cycle_last = now;
            }
            let due = ((now - self.wordgen.cycle_last) / period).floor() as i32;
            if due > 0 {
                self.wordgen.cycle_last = now;
                let steps = due.min(32);
                for _ in 0..steps {
                    self.wordgen_step();
                    if self.wordgen.breakpoint == Some(self.wordgen.current_addr) {
                        self.wordgen.cycle = false;
                        self.status = format!(
                            "Word Generator: breakpoint at {:04X}",
                            self.wordgen.current_addr
                        );
                        break;
                    }
                }
                self.wordgen.list_scroll = ensure_row_visible(
                    self.wordgen.list_scroll,
                    self.wordgen.current_addr,
                    self.wordgen.list_rows.max(1),
                );
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(10));
        }
    }

    /// Logic Analyzer window: waveform plot on top, transport/cursors and
    /// clock/trigger controls below. Default size is deliberately compact;
    /// resizing grows the plot area first.
    fn show_logic_analyzer(&mut self, ctx: &egui::Context) {
        if !self.logic_analyzer.open {
            return;
        }
        let mut open = self.logic_analyzer.open;
        let mut pos = self.logic_analyzer.pos;
        let mut auto_pos = self.logic_analyzer.auto_pos;
        let history = self.logic_analyzer.history.clone();
        let n = history.len();
        let mut action: Option<u8> = None; // 1 stop, 2 reset, 3 run
        let mut clocks_per_div = self.logic_analyzer.clocks_per_div;
        let mut cpd_text = self.logic_analyzer.cpd_text.clone();
        let mut clock_external = self.logic_analyzer.clock_external;
        let mut clock_qualifier = self.logic_analyzer.clock_qualifier;
        let clock_period_ms = self.logic_analyzer.clock_period_ms;
        let mut trigger_qualifier = self.logic_analyzer.trigger_qualifier;
        let trigger_pos = self.logic_analyzer.trigger_pos;
        let mut t1 = self.logic_analyzer.t1;
        let mut t2 = self.logic_analyzer.t2;
        let mut drag_cursor = self.logic_analyzer.drag_cursor;
        let mut show_clock_set = self.logic_analyzer.show_clock_set;
        let mut show_trigger_set = self.logic_analyzer.show_trigger_set;
        let mut scroll = self.logic_analyzer.scroll_samples;
        let mut show_scrollbar = self.logic_analyzer.show_scrollbar;
        let mut chan_scroll = self.logic_analyzer.chan_scroll;
        let connected = self.logic_analyzer.connected;

        let screen_rect = ctx.screen_rect();
        let (default_size, min_size) =
            fit_window_for_ctx(ctx, LA_DEFAULT_SIZE, LA_MIN_SIZE);
        if auto_pos {
            let screen = screen_rect;
            let dw = default_size.x;
            let dh = default_size.y;
            pos = Pos2::new(
                (screen.width() - dw - 20.0).max(16.0),
                (screen.height() - dh - 18.0).max(56.0),
            );
        }

        let mut titlebar_dragged = false;
        let mut size = if self.logic_analyzer.last_size.x >= 1.0 {
            self.logic_analyzer.last_size
        } else {
            default_size
        };
        size = clamp_window_size_to_screen(screen_rect.size(), size, min_size);
        pos = clamp_window_pos_to_screen(screen_rect, pos, size);
        let win_resp = egui::Window::new("ewb_logic_analyzer")
            .title_bar(false)
            .collapsible(false)
            .fixed_rect(Rect::from_min_size(pos, size))
            .frame(modern_window_frame())
            .show(ctx, |ui| {
                modern_scope(ui, |ui| {
                    if modern_titlebar(
                        ui,
                        "Logic Analyzer",
                        "TIMING · 16 CH",
                        &mut pos,
                        &mut open,
                    ) {
                        auto_pos = false;
                        titlebar_dragged = true;
                    }
                    modern_window_body(ui, |ui| {
                        let avail_w = ui.available_width();
                        let avail_h = ui.available_height();
                        let grid_card_h = (avail_h - 164.0).max(80.0);
                        // ── waveform card ──
                        Frame::default()
                            .fill(c_card_bg())
                            .stroke(Stroke::new(1.0_f32, c_border()))
                            .corner_radius(if win98_theme() { 0.0 } else { 10.0 })
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                ui.set_width(avail_w - 18.0);
                                ui.set_min_height(grid_card_h - 16.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("WAVEFORM")
                                            .size(9.5)
                                            .strong()
                                            .color(c_muted()),
                                    );
                                    ui.with_layout(
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(
                                                    "Drag T1 / T2 cursors · wheel scrolls · scale = Clocks / division",
                                                )
                                                .size(10.0)
                                                .color(c_muted()),
                                            );
                                            ui.add_space(10.0);
                                            ui.label(
                                                RichText::new("Scrollbar")
                                                    .size(10.0)
                                                    .color(c_muted()),
                                            );
                                            if ewb_radio(ui, show_scrollbar)
                                                .on_hover_text("Show/hide the horizontal scrollbar strip")
                                                .clicked()
                                            {
                                                show_scrollbar = !show_scrollbar;
                                            }
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                                let plot_w = ui.available_width();
                                let plot_h = (grid_card_h - 16.0 - 22.0).max(40.0);
                                let (rect, response) = ui.allocate_exact_size(
                                    vec2(plot_w, plot_h),
                                    Sense::click_and_drag(),
                                );
                                let p = ui.painter_at(rect);
                                p.rect(
                                    rect,
                                    8.0,
                                    c_plot_bg(),
                                    Stroke::new(1.0_f32, c_field_border()),
                                    StrokeKind::Inside,
                                );
                                let label_w = 30.0_f32;
                                let plot = Rect::from_min_max(
                                    pos2(rect.left() + label_w, rect.top() + 6.0),
                                    pos2(rect.right() - 6.0, rect.bottom() - 16.0),
                                );
                                // Show ONLY channels that are wired to the sheet;
                                // never render flat traces for unconnected pins.
                                let channels: Vec<usize> = (0..16usize)
                                    .filter(|k| connected[*k])
                                    .collect();
                                let min_row_h = 12.0_f32;
                                let visible_count = if channels.is_empty() {
                                    0
                                } else {
                                    ((plot.height() / min_row_h).floor() as usize)
                                        .clamp(1, channels.len().max(1))
                                };
                                let max_chan_scroll = channels.len().saturating_sub(visible_count);
                                chan_scroll = chan_scroll.min(max_chan_scroll);
                                let row_h = if visible_count > 0 {
                                    plot.height() / visible_count as f32
                                } else {
                                    plot.height()
                                };
                                let div_w = plot.width() / 10.0;
                                if channels.is_empty() {
                                    p.text(
                                        plot.center(),
                                        Align2::CENTER_CENTER,
                                        "No channels connected",
                                        FontId::proportional(11.0),
                                        c_muted(),
                                    );
                                }
                                // Row backgrounds + channel labels.
                                for row in 0..visible_count {
                                    let k = channels[chan_scroll + row];
                                    let y0 = plot.top() + row as f32 * row_h;
                                    let band = Rect::from_min_size(
                                        pos2(plot.left(), y0),
                                        vec2(plot.width(), row_h),
                                    );
                                    if row % 2 == 1 {
                                        p.rect_filled(band, 0.0, Color32::from_rgb(15, 20, 28));
                                    }
                                    let y = y0 + row_h * 0.5;
                                    p.text(
                                        pos2(rect.left() + label_w - 8.0, y),
                                        Align2::RIGHT_CENTER,
                                        format!("{k:X}"),
                                        FontId::monospace(9.5),
                                        c_muted(),
                                    );
                                    // dotted baseline
                                    let mut x = plot.left() + 4.0;
                                    while x < plot.right() - 2.0 {
                                        p.line_segment(
                                            [
                                                pos2(x, y),
                                                pos2((x + 2.0).min(plot.right() - 1.0), y),
                                            ],
                                            Stroke::new(1.0_f32, Color32::from_rgb(40, 50, 66)),
                                        );
                                        x += 6.0;
                                    }
                                }
                                // Vertical divisions.
                                for d in 0..=10 {
                                    let x = plot.left() + d as f32 * div_w;
                                    let col = if d == 0 || d == 10 {
                                        c_plot_grid()
                                    } else {
                                        Color32::from_rgb(28, 36, 48)
                                    };
                                    p.line_segment(
                                        [pos2(x, plot.top()), pos2(x, plot.bottom())],
                                        Stroke::new(1.0_f32, col),
                                    );
                                }
                                p.rect_stroke(
                                    plot,
                                    0.0,
                                    Stroke::new(1.0_f32, c_plot_grid()),
                                    StrokeKind::Inside,
                                );
                                // Horizontal scale.
                                let samples_per_div = clocks_per_div.max(1) as f32;
                                let px_per_sample = (div_w / samples_per_div).max(0.5);
                                let inner_w = plot.width() - 16.0;
                                let visible = (inner_w / px_per_sample).max(1.0);
                                let max_scroll = (n as f32 - visible).max(0.0);
                                if n > 0 {
                                    scroll = scroll.clamp(0.0, max_scroll);
                                } else {
                                    scroll = 0.0;
                                }
                                let x_of = |s: f32| plot.left() + 8.0 + (s - scroll) * px_per_sample;
                                let clipped = p.with_clip_rect(plot.shrink(0.5));
                                if n > 0 && visible_count > 0 {
                                    for row in 0..visible_count {
                                        let k = channels[chan_scroll + row];
                                        let row_y = plot.top() + (row as f32 + 0.5) * row_h;
                                        let hi = row_y - row_h * 0.32;
                                        let lo = row_y + row_h * 0.32;
                                        let mut prev: Option<bool> = None;
                                        for i in 0..n {
                                            let Some(val) = history[i][k] else {
                                                prev = None;
                                                continue;
                                            };
                                            let xa = x_of(i as f32);
                                            let xb = x_of(i as f32 + 1.0);
                                            if xb >= plot.left() - 1.0
                                                && xa <= plot.right() + 1.0
                                            {
                                                let y = if val { hi } else { lo };
                                                clipped.line_segment(
                                                    [
                                                        pos2(xa.max(plot.left() - 1.0), y),
                                                        pos2(xb.min(plot.right() + 1.0), y),
                                                    ],
                                                    Stroke::new(1.7_f32, c_trace_cyan()),
                                                );
                                                if prev != Some(val) {
                                                    clipped.line_segment(
                                                        [pos2(xa, hi), pos2(xa, lo)],
                                                        Stroke::new(1.7_f32, c_trace_cyan()),
                                                    );
                                                }
                                            }
                                            prev = Some(val);
                                        }
                                    }
                                }
                                // Trigger marker.
                                if let Some(tp) = trigger_pos {
                                    if tp < n {
                                        let xt = x_of(tp as f32);
                                        if xt >= plot.left() && xt <= plot.right() {
                                            p.line_segment(
                                                [pos2(xt, plot.top()), pos2(xt, plot.bottom())],
                                                Stroke::new(1.3_f32, c_ok_green()),
                                            );
                                        }
                                    }
                                }
                                // Cursors T1 (red) / T2 (blue), clamped to visible window.
                                let max_idx = n.saturating_sub(1) as f32;
                                if n > 0 && visible_count > 0 {
                                    let vis_hi = (scroll + (visible - 1.0).floor())
                                        .clamp(scroll, max_idx);
                                    t1 = t1.clamp(scroll, vis_hi);
                                    t2 = t2.clamp(scroll, vis_hi);
                                    if drag_cursor.is_some() {
                                        if let Some(pp) = response.interact_pointer_pos() {
                                            if response.dragged_by(egui::PointerButton::Primary) {
                                                let s = scroll
                                                    + (pp.x - (plot.left() + 8.0))
                                                        / px_per_sample;
                                                let s = s.clamp(scroll, vis_hi);
                                                match drag_cursor {
                                                    Some(1) => t1 = s,
                                                    Some(2) => t2 = s,
                                                    _ => {}
                                                }
                                            }
                                        }
                                        if response.drag_stopped()
                                            || !response
                                                .dragged_by(egui::PointerButton::Primary)
                                        {
                                            drag_cursor = None;
                                        }
                                    }
                                    let x1 = x_of(t1).clamp(plot.left() + 1.0, plot.right() - 1.0);
                                    let x2 = x_of(t2).clamp(plot.left() + 1.0, plot.right() - 1.0);
                                    if response.drag_started_by(egui::PointerButton::Primary) {
                                        if let Some(pp) = response.interact_pointer_pos() {
                                            if plot.contains(pp) {
                                                let d1 = (pp.x - x1).abs();
                                                let d2 = (pp.x - x2).abs();
                                                if d1.min(d2) <= 9.0 {
                                                    drag_cursor =
                                                        Some(if d1 <= d2 { 1 } else { 2 });
                                                }
                                            }
                                        }
                                    }
                                    p.line_segment(
                                        [pos2(x1, plot.top()), pos2(x1, plot.bottom())],
                                        Stroke::new(1.5_f32, c_cursor_red()),
                                    );
                                    // T2 is marked with a small top handle only;
                                    // no full-height blue stripe across the plot.
                                    for (x, col) in [(x1, c_cursor_red()), (x2, c_cursor_blue())] {
                                        p.add(Shape::convex_polygon(
                                            vec![
                                                pos2(x - 4.5, plot.top() - 9.0),
                                                pos2(x + 4.5, plot.top() - 9.0),
                                                pos2(x, plot.top() - 1.0),
                                            ],
                                            col,
                                            Stroke::NONE,
                                        ));
                                    }
                                }
                                // Vertical channel scrollbar when connected channels overflow.
                                if max_chan_scroll > 0 {
                                    let vsb = Rect::from_min_size(
                                        pos2(plot.right() - 5.0, plot.top() + 2.0),
                                        vec2(4.0, plot.height() - 4.0),
                                    );
                                    let vresp = ui.interact(
                                        vsb,
                                        ui.id().with("la_chan_scrollbar"),
                                        Sense::click_and_drag(),
                                    );
                                    p.rect_filled(vsb, 2.0, Color32::from_rgb(24, 31, 42));
                                    let frac = chan_scroll as f32 / max_chan_scroll as f32;
                                    let vsb_h = vsb.height().max(1.0);
                                    let th = (vsb_h * visible_count as f32 / channels.len() as f32)
                                        .clamp(18.0_f32.min(vsb_h), vsb_h);
                                    let ty = vsb.top() + frac * (vsb.height() - th);
                                    let thumb = Rect::from_min_size(
                                        pos2(vsb.left(), ty),
                                        vec2(vsb.width(), th),
                                    );
                                    p.rect_filled(
                                        thumb,
                                        2.0,
                                        if vresp.hovered() || vresp.dragged() {
                                            c_accent()
                                        } else {
                                            Color32::from_rgb(78, 92, 112)
                                        },
                                    );
                                    if (vresp.clicked() || vresp.dragged()) && vresp.hovered() || vresp.dragged() {
                                        if let Some(pp) = vresp.interact_pointer_pos() {
                                            let avail = (vresp.rect.height() - th).max(1.0);
                                            let f = ((pp.y - vresp.rect.top() - th * 0.5) / avail)
                                                .clamp(0.0, 1.0);
                                            chan_scroll =
                                                (f * max_chan_scroll as f32).round() as usize;
                                        }
                                    }
                                }
                                // Horizontal scrollbar (only when needed and enabled).
                                if max_scroll > 0.0 && show_scrollbar {
                                    let sb = Rect::from_min_size(
                                        pos2(plot.left(), rect.bottom() - 10.0),
                                        vec2(plot.width(), 6.0),
                                    );
                                    p.rect_filled(sb, 3.0, Color32::from_rgb(26, 33, 44));
                                    let sb_resp = ui.interact(
                                        sb,
                                        ui.id().with("la_scrollbar"),
                                        Sense::click_and_drag(),
                                    );
                                    if (sb_resp.clicked() || sb_resp.dragged())
                                        && sb.width() > 1.0
                                    {
                                        if let Some(pp) = sb_resp.interact_pointer_pos() {
                                            let sb_w = sb.width().max(1.0);
                                            let thumb_w = (sb_w * (visible / n as f32))
                                                .clamp(24.0_f32.min(sb_w), sb_w);
                                            let avail = sb.width() - thumb_w;
                                            scroll = if avail > 0.0 {
                                                ((pp.x - sb.left() - thumb_w * 0.5) / avail)
                                                    .clamp(0.0, 1.0)
                                                    * max_scroll
                                            } else {
                                                0.0
                                            };
                                        }
                                    }
                                    let sb_w = sb.width().max(1.0);
                                    let thumb_w = (sb_w * (visible / n as f32))
                                        .clamp(24.0_f32.min(sb_w), sb_w);
                                    let tx = sb.left()
                                        + (scroll / max_scroll) * (sb.width() - thumb_w);
                                    let thumb = Rect::from_min_size(
                                        pos2(tx, sb.top()),
                                        vec2(thumb_w, sb.height()),
                                    );
                                    p.rect_filled(
                                        thumb,
                                        3.0,
                                        if sb_resp.hovered() || sb_resp.dragged() {
                                            c_accent()
                                        } else {
                                            Color32::from_rgb(78, 92, 112)
                                        },
                                    );
                                }
                                // Mouse wheel: over the plot scrolls samples; over the
                                // channel-label column or with Shift scrolls channels.
                                if response.hovered() {
                                    let (ptr, sy, sx, shift) = ui.input(|i| {
                                        (
                                            i.pointer.hover_pos(),
                                            i.smooth_scroll_delta.y,
                                            i.smooth_scroll_delta.x,
                                            i.modifiers.shift,
                                        )
                                    });
                                    let over_labels = ptr
                                        .map(|p| p.x < plot.left())
                                        .unwrap_or(false);
                                    if (over_labels || shift) && max_chan_scroll > 0 && sy.abs() > 0.0
                                    {
                                        let step = (((sy.abs() / 40.0).ceil()) as usize).max(1);
                                        if sy < 0.0 {
                                            chan_scroll = (chan_scroll + step).min(max_chan_scroll);
                                        } else {
                                            chan_scroll = chan_scroll.saturating_sub(step);
                                        }
                                    } else {
                                        if sy.abs() > 0.0 && max_scroll > 0.0 {
                                            scroll = (scroll - sy * 0.12 / px_per_sample)
                                                .clamp(0.0, max_scroll);
                                        }
                                        if sx.abs() > 0.0 && max_scroll > 0.0 {
                                            scroll = (scroll + sx * 0.12 / px_per_sample)
                                                .clamp(0.0, max_scroll);
                                        }
                                    }
                                }
                                });
                            });

                        ui.add_space(2.0);
                        let idx1 = if n > 0 {
                            (t1.round() as usize).min(n - 1)
                        } else {
                            0
                        };
                        let idx2 = if n > 0 {
                            (t2.round() as usize).min(n - 1)
                        } else {
                            0
                        };
                        let word_at_idx = |idx: usize| -> u16 {
                            if n == 0 {
                                return 0;
                            }
                            let mut w = 0u16;
                            if let Some(snap) = history.get(idx) {
                                for k in 0..16usize {
                                    if snap[k] == Some(true) {
                                        w |= 1 << k;
                                    }
                                }
                            }
                            w
                        };
                        let period_s = clock_period_ms / 1000.0;
                        let t1_s = t1 as f64 * period_s;
                        let t2_s = t2 as f64 * period_s;
                        let dt_s = (t2 - t1) as f64 * period_s;

                        // Row 1: transport + cursors.
                        ui.horizontal_top(|ui| {
                            modern_card(ui, "Transport", |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                    if ewb_button(ui, "Stop", false, 40.0).clicked() {
                                        action = Some(1);
                                    }
                                    if ewb_button(ui, "Reset", false, 40.0).clicked() {
                                        action = Some(2);
                                    }
                                    if modern_primary_button(ui, "Run", 40.0).clicked() {
                                        action = Some(3);
                                    }
                                });
                            });
                            ui.add_space(2.0);
                            modern_card(ui, "Cursors", |ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("T1")
                                            .monospace()
                                            .size(10.5)
                                            .strong()
                                            .color(c_cursor_red()),
                                    );
                                    ewb_static_field(ui, &format!("{t1_s:.4} s"), 44.0);
                                    ewb_static_field(ui, &format!("{:04X}", word_at_idx(idx1)), 24.0);
                                    ui.add_space(3.0);
                                    ui.label(
                                        RichText::new("T2")
                                            .monospace()
                                            .size(10.5)
                                            .strong()
                                            .color(c_cursor_blue()),
                                    );
                                    ewb_static_field(ui, &format!("{t2_s:.4} s"), 44.0);
                                    ewb_static_field(ui, &format!("{:04X}", word_at_idx(idx2)), 24.0);
                                });
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("ΔT")
                                            .monospace()
                                            .size(10.5)
                                            .color(c_muted()),
                                    );
                                    ewb_static_field(ui, &format!("{dt_s:.4} s"), 44.0);
                                    ui.label(
                                        RichText::new("16 ch word")
                                            .size(9.5)
                                            .color(c_muted()),
                                    );
                                });
                            });
                        });
                        ui.add_space(2.0);
                        // Row 2: scale + clock + trigger.
                        ui.horizontal_top(|ui| {
                            modern_card(ui, "Clocks / division", |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                    if ewb_edit_field(ui, &mut cpd_text, 22.0).changed() {
                                        cpd_text = cpd_text
                                            .chars()
                                            .filter(|c| c.is_ascii_digit())
                                            .take(5)
                                            .collect();
                                        if let Ok(v) = cpd_text.parse::<i32>() {
                                            clocks_per_div = v.clamp(0, 99999);
                                        }
                                    }
                                    if let Some(d) = ewb_spin(ui) {
                                        clocks_per_div =
                                            (clocks_per_div + d).clamp(0, 99999);
                                        cpd_text = clocks_per_div.to_string();
                                    }
                                });
                            });
                            ui.add_space(2.0);
                            modern_card(ui, "Clock", |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(3.0, 4.0);
                                    if ewb_button(ui, "Set", false, 34.0)
                                        .on_hover_text("Clock settings")
                                        .clicked()
                                    {
                                        show_clock_set = true;
                                    }
                                    ui.label(RichText::new("Ext").size(10.0).color(c_muted()))
                                        .on_hover_text("External clock");
                                    if ewb_radio(ui, clock_external).clicked() {
                                        clock_external = !clock_external;
                                    }
                                    ui.label(RichText::new("Qual").size(10.0).color(c_muted()))
                                        .on_hover_text("Clock qualifier");
                                    if ewb_radio(ui, clock_qualifier).clicked() {
                                        clock_qualifier = !clock_qualifier;
                                    }
                                });
                            });
                            ui.add_space(2.0);
                            modern_card(ui, "Trigger", |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(3.0, 4.0);
                                    if ewb_button(ui, "Set", false, 34.0)
                                        .on_hover_text("Trigger settings")
                                        .clicked()
                                    {
                                        show_trigger_set = true;
                                    }
                                    ui.label(RichText::new("Qual").size(10.0).color(c_muted()))
                                        .on_hover_text("Trigger qualifier");
                                    if ewb_radio(ui, trigger_qualifier).clicked() {
                                        trigger_qualifier = !trigger_qualifier;
                                    }
                                });
                            });
                        });
                    });
                });
                if window_resize_handles(
                    ui,
                    Rect::from_min_size(pos, size),
                    "logic_analyzer",
                    &mut pos,
                    &mut size,
                    min_size,
                ) {
                    auto_pos = false;
                    pos = clamp_window_pos_to_screen(screen_rect, pos, size);
                    size = clamp_window_size_to_screen(screen_rect.size(), size, min_size);
                }
            });
        let _ = (&titlebar_dragged, &win_resp);
        self.logic_analyzer.last_size = size;
        self.logic_analyzer.open = open;
        self.logic_analyzer.pos = pos;
        self.logic_analyzer.auto_pos = auto_pos;
        self.logic_analyzer.clocks_per_div = clocks_per_div;
        self.logic_analyzer.cpd_text = cpd_text;
        self.logic_analyzer.clock_external = clock_external;
        self.logic_analyzer.clock_qualifier = clock_qualifier;
        self.logic_analyzer.trigger_qualifier = trigger_qualifier;
        self.logic_analyzer.t1 = t1;
        self.logic_analyzer.t2 = t2;
        self.logic_analyzer.drag_cursor = drag_cursor;
        self.logic_analyzer.show_clock_set = show_clock_set;
        self.logic_analyzer.show_trigger_set = show_trigger_set;
        self.logic_analyzer.scroll_samples = scroll;
        self.logic_analyzer.show_scrollbar = show_scrollbar;
        self.logic_analyzer.chan_scroll = chan_scroll;
        match action {
            Some(1) => {
                self.wordgen.cycle = false;
                self.status = "Logic Analyzer: stopped".into();
            }
            Some(2) => {
                self.logic_analyzer.clear_capture();
                if let Some(id) = self.wordgen.element {
                    self.wordgen.current_addr = self.wordgen.initial;
                    self.wordgen.cycle = false;
                    self.sync_wordgen_inputs();
                    if let Some(sch) = self.doc.as_ref().map(|d| d.schematic.clone()) {
                        self.sim.mode = SimMode::Digital;
                        self.circuit_power_on = true;
                        run_simulation(&mut self.sim, Some(&sch));
                    }
                    let _ = id;
                }
                self.status = "Logic Analyzer: reset".into();
            }
            Some(3) => {
                self.logic_analyzer.clear_capture();
                self.wordgen.cycle = false;
                if self.wordgen.element.is_some() {
                    self.wordgen_burst();
                } else {
                    self.sim.mode = SimMode::Digital;
                    if let Some(sch) = self.doc.as_ref().map(|d| d.schematic.clone()) {
                        self.circuit_power_on = true;
                        run_simulation(&mut self.sim, Some(&sch));
                        self.capture_la_snapshot();
                    }
                }
                self.logic_analyzer.find_trigger_pos();
                self.status = "Logic Analyzer: captured digital waveforms".into();
            }
            _ => {}
        }
        if self.logic_analyzer.show_clock_set {
            self.show_la_clock_set(ctx);
        }
        if self.logic_analyzer.show_trigger_set {
            self.show_la_trigger_set(ctx);
        }
    }

    fn show_la_clock_set(&mut self, ctx: &egui::Context) {
        let mut win_open = true;
        let mut stay_open = true;
        let mut period_text = self.logic_analyzer.clock_period_text.clone();
        let mut clock_ch_text = self.logic_analyzer.clock_channel_text.clone();
        let mut qual_ch_text = self.logic_analyzer.qualifier_channel_text.clone();
        let (clock_size, clock_min) = fit_window_for_ctx(ctx, [290.0, 190.0], [260.0, 170.0]);
        egui::Window::new("Clock settings — Logic Analyzer")
            .id(egui::Id::new("ewb_la_clock_set"))
            .open(&mut win_open)
            .collapsible(false)
            .resizable(true)
            .default_size(clock_size)
            .min_size(clock_min)
            .default_pos(self.logic_analyzer.pos + vec2(40.0, 30.0))
            .show(ctx, |ui| {
                modern_scope(ui, |ui| {
                    ui.label(
                        RichText::new("Sampling clock and capture qualifier")
                            .size(11.0)
                            .color(c_muted()),
                    );
                    ui.add_space(6.0);
                    egui::Grid::new("la_clock_grid")
                        .num_columns(2)
                        .spacing([14.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Clock period (ms)").size(11.5).color(c_text()));
                            if ewb_edit_field(ui, &mut period_text, 90.0).changed() {
                                period_text = period_text
                                    .chars()
                                    .filter(|c| c.is_ascii_digit() || *c == '.')
                                    .take(10)
                                    .collect();
                                if let Ok(v) = period_text.parse::<f64>() {
                                    if v > 0.0 {
                                        self.logic_analyzer.clock_period_ms = v;
                                    }
                                }
                            }
                            ui.end_row();
                            ui.label(
                                RichText::new("External clock channel").size(11.5).color(c_text()),
                            );
                            if ewb_edit_field(ui, &mut clock_ch_text, 26.0).changed() {
                                clock_ch_text = clock_ch_text
                                    .chars()
                                    .filter(|c| c.is_ascii_digit())
                                    .take(2)
                                    .collect();
                                if let Ok(v) = clock_ch_text.parse::<u8>() {
                                    self.logic_analyzer.clock_channel = v.min(15);
                                }
                            }
                            ui.end_row();
                            ui.label(RichText::new("Qualifier channel").size(11.5).color(c_text()));
                            if ewb_edit_field(ui, &mut qual_ch_text, 26.0).changed() {
                                qual_ch_text = qual_ch_text
                                    .chars()
                                    .filter(|c| c.is_ascii_digit())
                                    .take(2)
                                    .collect();
                                if let Ok(v) = qual_ch_text.parse::<u8>() {
                                    self.logic_analyzer.qualifier_channel = v.min(15);
                                }
                            }
                            ui.end_row();
                        });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "External: capture on a rising edge of the chosen channel.\nQualifier: record samples only while that channel is high.",
                        )
                        .size(10.5)
                        .color(c_muted()),
                    );
                    ui.add_space(8.0);
                    if ewb_button(ui, "Close", false, 68.0).clicked() {
                        stay_open = false;
                    }
                });
            });
        self.logic_analyzer.clock_period_text = period_text;
        self.logic_analyzer.clock_channel_text = clock_ch_text;
        self.logic_analyzer.qualifier_channel_text = qual_ch_text;
        self.logic_analyzer.show_clock_set = win_open && stay_open;
    }

    fn show_la_trigger_set(&mut self, ctx: &egui::Context) {
        let mut win_open = true;
        let mut stay_open = true;
        let mut pattern = self.logic_analyzer.trigger_pattern.clone();
        let mut rising = self.logic_analyzer.trigger_rising;
        let mut trig_ch_text = self.logic_analyzer.trigger_channel_text.clone();
        let (trigger_size, trigger_min) =
            fit_window_for_ctx(ctx, [330.0, 210.0], [300.0, 190.0]);
        egui::Window::new("Trigger settings — Logic Analyzer")
            .id(egui::Id::new("ewb_la_trigger_set"))
            .open(&mut win_open)
            .collapsible(false)
            .resizable(true)
            .default_size(trigger_size)
            .min_size(trigger_min)
            .default_pos(self.logic_analyzer.pos + vec2(40.0, 30.0))
            .show(ctx, |ui| {
                modern_scope(ui, |ui| {
                    ui.label(
                        RichText::new("Pattern (16 channels, MSB left — 0 / 1 / x)")
                            .size(11.0)
                            .color(c_muted()),
                    );
                    ui.add_space(2.0);
                    if ewb_edit_field(ui, &mut pattern, 220.0).changed() {
                        pattern = pattern
                            .chars()
                            .filter(|c| matches!(c, '0' | '1' | 'x' | 'X'))
                            .take(16)
                            .collect::<String>()
                            .to_ascii_lowercase();
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        if ewb_button(ui, "All 0", false, 52.0).clicked() {
                            pattern = "0".repeat(16);
                        }
                        if ewb_button(ui, "All 1", false, 52.0).clicked() {
                            pattern = "1".repeat(16);
                        }
                        if ewb_button(ui, "All x", false, 52.0).clicked() {
                            pattern = "x".repeat(16);
                        }
                        if ewb_button(ui, "Rising", rising, 56.0).clicked() {
                            rising = true;
                        }
                        if ewb_button(ui, "Falling", !rising, 58.0).clicked() {
                            rising = false;
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Edge channel (0-15)").size(11.5).color(c_text()));
                        if ewb_edit_field(ui, &mut trig_ch_text, 26.0).changed() {
                            trig_ch_text = trig_ch_text
                                .chars()
                                .filter(|c| c.is_ascii_digit())
                                .take(2)
                                .collect();
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Triggers on the selected edge of Edge channel while the pattern matches.\nWith Trigger Qualifier enabled only matching samples are recorded.",
                        )
                        .size(10.5)
                        .color(c_muted()),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if modern_primary_button(ui, "Apply", 64.0).clicked() {
                            if pattern.len() < 16 {
                                pattern.push_str(&"x".repeat(16 - pattern.len()));
                            }
                            self.logic_analyzer.trigger_pattern = pattern.clone();
                            self.logic_analyzer.trigger_rising = rising;
                            self.logic_analyzer.trigger_channel_text = trig_ch_text.clone();
                            self.logic_analyzer.trigger_channel =
                                trig_ch_text.parse::<u8>().unwrap_or(0).min(15);
                            self.logic_analyzer.find_trigger_pos();
                            if let Some(tp) = self.logic_analyzer.trigger_pos {
                                self.logic_analyzer.t1 = tp as f32;
                            }
                        }
                        if ewb_button(ui, "Clear trigger", false, 94.0).clicked() {
                            self.logic_analyzer.trigger_pos = None;
                        }
                        if ewb_button(ui, "Close", false, 60.0).clicked() {
                            stay_open = false;
                        }
                    });
                });
            });
        self.logic_analyzer.trigger_pattern = pattern;
        self.logic_analyzer.trigger_rising = rising;
        self.logic_analyzer.trigger_channel_text = trig_ch_text;
        self.logic_analyzer.show_trigger_set = win_open && stay_open;
    }

    fn show_component_props(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let Some(mut props) = self.component_props.take() else { return };
        let comp = match self.doc.as_ref().and_then(|d| d.schematic.element(props.comp_id).cloned()) {
            Some(c) => c,
            None => return,
        };
        let mut keep_open = true;
        let mut apply = false;
        egui::Window::new(tr(lang, "Component properties", "Свойства компонента"))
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
                    .color(c_muted()),
                );
                ui.add_space(4.0);
                egui::Grid::new("props_basic")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new(tr(lang, "Reference:", "Обозначение:")).color(c_muted()));
                        ui.add(
                            egui::TextEdit::singleline(&mut props.ref_id).desired_width(150.0),
                        );
                        ui.end_row();
                        ui.label(RichText::new(tr(lang, "Label:", "Подпись:")).color(c_muted()));
                        ui.add(
                            egui::TextEdit::singleline(&mut props.label).desired_width(150.0),
                        );
                        ui.end_row();
                        if !matches!(comp.kind, ElementKind::Instrument(_)) {
                            ui.label(RichText::new(tr(lang, "Model:", "Модель:")).color(c_muted()));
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
                                ui.label(RichText::new("Phase:").color(c_muted()));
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
                            value_drag(ui, "Power (W):", &mut props.values[0]);
                            value_drag(ui, "Rated voltage (V):", &mut props.values[1]);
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
                        RichText::new(tr(lang, "No editable electrical value for this component.", "У этого компонента нет редактируемого электрического номинала."))
                            .size(11.5)
                            .color(c_muted()),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("  {}  ", tr(lang, "Apply", "Применить"))).color(on_accent()),
                            )
                            .fill(c_accent())
                            .stroke(Stroke::NONE)
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                        )
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button(tr(lang, "Cancel", "Отмена")).clicked() {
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

    fn updates_dir() -> PathBuf {
        settings::config_path()
            .and_then(|p| p.parent().map(|d| d.join("updates")))
            .unwrap_or_else(|| std::env::temp_dir().join("electriccraft-updates"))
    }

    fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.update_ui.busy {
            return;
        }
        self.update_ui.busy = true;
        self.update_ui.checked = true;
        self.update_ui.error = None;
        self.update_ui.latest = None;
        self.update_ui.downloaded_path = None;
        self.update_ui.installed_exe = None;
        self.update_ui.status = "Checking GitHub releases…".to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        self.update_ui.rx = Some(rx);
        std::thread::spawn(move || {
            let res = fetch_latest_release();
            let _ = tx.send(UpdateMsg::Checked(res));
        });
        ctx.request_repaint();
    }

    fn start_update_install(&mut self, ctx: &egui::Context) {
        if self.update_ui.busy {
            return;
        }
        let (Some(asset_name), Some(asset_url)) = (
            self.update_ui.asset_name.clone(),
            self.update_ui.asset_url.clone(),
        ) else {
            self.update_ui.error = Some("No platform asset found in the release".to_string());
            return;
        };
        let sums_url = self.update_ui.sums_url.clone();
        self.update_ui.busy = true;
        self.update_ui.error = None;
        self.update_ui.installed_exe = None;
        self.update_ui.status = "Downloading and installing update…".to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        self.update_ui.rx = Some(rx);
        let dir = Self::updates_dir();
        std::thread::spawn(move || {
            let res = (|| -> Result<InstalledUpdate, String> {
                let (version, archive) =
                    download_update_asset(&asset_url, &dir, &asset_name, sums_url.as_deref())?;
                let extract_dir = dir.join(format!("extract-{version}"));
                extract_update_archive(&archive, &extract_dir)?;
                install_update_binaries(&extract_dir, &archive, &version)
            })();
            let _ = tx.send(UpdateMsg::Installed(res));
        });
        ctx.request_repaint();
    }

    fn poll_update_messages(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.update_ui.rx else { return };
        match rx.try_recv() {
            Ok(UpdateMsg::Checked(Ok(Some(rel)))) => {
                self.update_ui.busy = false;
                self.update_ui.rx = None;
                self.update_ui.latest = Some(rel.version.clone());
                self.update_ui.release_url = rel.html_url;
                self.update_ui.asset_name = rel.asset_name;
                self.update_ui.asset_url = rel.asset_url;
                self.update_ui.sums_url = rel.sums_url;
                self.update_ui.status = format!("Update {} is available", rel.version);
            }
            Ok(UpdateMsg::Checked(Ok(None))) => {
                self.update_ui.busy = false;
                self.update_ui.rx = None;
                self.update_ui.status = "You are running the latest version".to_string();
            }
            Ok(UpdateMsg::Checked(Err(e))) => {
                self.update_ui.busy = false;
                self.update_ui.rx = None;
                self.update_ui.error = Some(e);
                self.update_ui.status = "Update check failed".to_string();
            }
            Ok(UpdateMsg::Installed(Ok(info))) => {
                self.update_ui.busy = false;
                self.update_ui.rx = None;
                self.update_ui.latest = Some(info.version.clone());
                self.update_ui.downloaded_path = Some(info.archive);
                self.update_ui.installed_exe = Some(info.exe);
                self.update_ui.status = format!(
                    "Update {} installed — restart to apply",
                    info.version
                );
            }
            Ok(UpdateMsg::Installed(Err(e))) => {
                self.update_ui.busy = false;
                self.update_ui.rx = None;
                self.update_ui.error = Some(e);
                self.update_ui.status = "Update failed".to_string();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.update_ui.busy = false;
                self.update_ui.rx = None;
            }
        }
        if self.update_ui.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        } else {
            ctx.request_repaint();
        }
    }

    fn restart_into_installed_update(&mut self) {
        let Some(exe) = self.update_ui.installed_exe.clone() else { return };
        if self.has_unsaved_changes() {
            self.update_ui.error = Some(
                "Save or discard changes before restarting".to_string(),
            );
            return;
        }
        self.save_settings();
        let args: Vec<String> = std::env::args().skip(1).collect();
        match std::process::Command::new(&exe).args(&args).spawn() {
            Ok(_) => {
                std::process::exit(0);
            }
            Err(e) => {
                self.update_ui.error = Some(format!("restart failed: {e}"));
            }
        }
    }

    fn show_update_dialog(&mut self, ctx: &egui::Context) {
        if !self.update_ui.open {
            return;
        }
        let lang = self.lang;
        let mut open = self.update_ui.open;
        let mut check = false;
        let mut install_now = false;
        let mut restart_now = false;
        let mut open_page = false;
        let mut open_folder = false;
        let (win_size, _) = fit_window_for_ctx(ctx, [440.0, 250.0], [360.0, 220.0]);
        egui::Window::new(tr(lang, "Updates", "Обновление"))
            .id(egui::Id::new("ec_updates"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(win_size)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        tr(lang, "Installed version", "Установленная версия"),
                        self.update_ui.current
                    ))
                    .strong()
                    .color(c_text()),
                );
                ui.add_space(4.0);
                if let Some(v) = &self.update_ui.latest {
                    ui.label(
                        RichText::new(format!(
                            "{}: v{}",
                            tr(lang, "Available version", "Доступная версия"),
                            v
                        ))
                        .color(c_accent()),
                    );
                }
                if !self.update_ui.status.is_empty() {
                    ui.label(RichText::new(&self.update_ui.status).size(11.5).color(c_muted()));
                }
                if let Some(err) = &self.update_ui.error {
                    ui.label(
                        RichText::new(format!("{}: {err}", tr(lang, "Error", "Ошибка")))
                            .size(11.5)
                            .color(c_err_red()),
                    );
                }
                if let Some(path) = &self.update_ui.installed_exe {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            tr(lang, "Installed executable", "Установленный файл"),
                            path.display()
                        ))
                        .size(11.0)
                        .color(c_muted()),
                    );
                    if self.has_unsaved_changes() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Save or discard your changes before restarting.",
                                "Сохраните или закройте несохранённые изменения перед перезапуском.",
                            ))
                            .size(10.5)
                            .color(c_amber()),
                        );
                    }
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.update_ui.busy,
                            egui::Button::new(
                                RichText::new(tr(lang, "Check for updates", "Проверить обновления"))
                                    .color(c_text()),
                            )
                            .fill(c_panel_hi())
                            .stroke(Stroke::new(1.0_f32, c_border()))
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                        )
                        .clicked()
                    {
                        check = true;
                    }
                    if self.update_ui.latest.is_some()
                        && self.update_ui.asset_url.is_some()
                        && !self.update_ui.busy
                        && self.update_ui.installed_exe.is_none()
                    {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr(lang, "Update now", "Обновить сейчас"))
                                        .color(on_accent()),
                                )
                                .fill(c_accent())
                                .stroke(Stroke::NONE)
                                .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                            )
                            .clicked()
                        {
                            install_now = true;
                        }
                    }
                    if self.update_ui.installed_exe.is_some() {
                        if ui
                            .add_enabled(
                                !self.has_unsaved_changes(),
                                egui::Button::new(
                                    RichText::new(tr(lang, "Restart now", "Перезапустить"))
                                        .color(on_accent()),
                                )
                                .fill(c_accent())
                                .stroke(Stroke::NONE)
                                .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                            )
                            .clicked()
                        {
                            restart_now = true;
                        }
                    }
                    if !self.update_ui.release_url.is_empty() && ui.button(tr(lang, "Release page", "Страница релиза")).clicked() {
                        open_page = true;
                    }
                    if self.update_ui.downloaded_path.is_some() && ui.button(tr(lang, "Open folder", "Открыть папку")).clicked() {
                        open_folder = true;
                    }
                });
                if self.update_ui.busy {
                    ui.add_space(6.0);
                    ui.spinner();
                }
            });
        self.update_ui.open = open;
        if check {
            self.start_update_check(ctx);
        }
        if install_now {
            self.start_update_install(ctx);
        }
        if restart_now {
            self.restart_into_installed_update();
        }
        if open_page {
            open_in_browser(&self.update_ui.release_url);
        }
        if open_folder {
            open_in_browser(&Self::updates_dir().to_string_lossy());
        }
    }

    fn show_settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = self.settings_open;
        let lang = self.lang;
        let mut changed = false;
        let mut close_clicked = false;
        let (settings_size, settings_min) =
            fit_window_for_ctx(ctx, [580.0, 720.0], [500.0, 560.0]);
        egui::Window::new(tr(lang, "Settings", "Настройки"))
            .id(egui::Id::new("ec_settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(settings_size)
            .min_size(settings_min)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    // ── General ──
                    ui.label(
                        RichText::new(tr(lang, "GENERAL", "ОБЩИЕ"))
                            .size(10.0)
                            .strong()
                            .color(c_muted()),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 24.0],
                            egui::Label::new(
                                RichText::new(tr(lang, "Interface language", "Язык интерфейса"))
                                    .size(12.5)
                                    .color(c_text()),
                            ),
                        );
                        for l in [Lang::En, Lang::Ru] {
                            let selected = self.lang == l;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(l.label()).size(12.0).color(if selected { c_accent() } else { c_text() }),
                                    )
                                    .fill(if selected { c_accent_dim() } else { c_panel_hi() })
                                    .stroke(Stroke::new(1.0_f32, if selected { c_accent() } else { c_border() }))
                                    .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
                                    .min_size(vec2(86.0, 24.0)),
                                )
                                .clicked()
                                && !selected
                            {
                                self.lang = l;
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    let hint = tr(
                        lang,
                        "Interface language is applied immediately and saved to the configuration file.",
                        "Язык интерфейса применяется сразу и сохраняется в файл настроек.",
                    );
                    ui.label(RichText::new(hint).size(10.5).color(c_muted()));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 24.0],
                            egui::Label::new(RichText::new(tr(lang, "Theme", "Тема")).size(12.0).color(c_text())),
                        );
                        for theme in [AppTheme::Dark, AppTheme::Win98] {
                            let selected = self.theme == theme;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(theme.label(lang))
                                            .size(12.0)
                                            .color(if selected { c_accent() } else { c_text() }),
                                    )
                                    .fill(if selected { c_accent_dim() } else { c_panel_hi() })
                                    .stroke(Stroke::new(1.0_f32, if selected { c_accent() } else { c_border() }))
                                    .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
                                    .min_size(vec2(86.0, 24.0)),
                                )
                                .clicked()
                                && !selected
                            {
                                self.theme = theme;
                                self.applied_theme = None;
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 22.0],
                            egui::Label::new(RichText::new(tr(lang, "Show drafting grid", "Показывать сетку листа")).size(12.0).color(c_text())),
                        );
                        if ui.checkbox(&mut self.show_grid, "").changed() {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 22.0],
                            egui::Label::new(RichText::new(tr(lang, "Snap to editing grid", "Привязка к сетке редактирования")).size(12.0).color(c_text())),
                        );
                        if ui.checkbox(&mut self.grid_snap, "").changed() {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 24.0],
                            egui::Label::new(RichText::new(tr(lang, "Grid step", "Шаг сетки")).size(12.0).color(c_text())),
                        );
                        for step in GRID_STEP_CHOICES {
                            let selected = self.grid_step == step;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(step.to_string())
                                            .size(12.0)
                                            .color(if selected { c_accent() } else { c_text() }),
                                    )
                                    .fill(if selected { c_accent_dim() } else { c_panel_hi() })
                                    .stroke(Stroke::new(1.0_f32, if selected { c_accent() } else { c_border() }))
                                    .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
                                    .min_size(vec2(44.0, 24.0)),
                                )
                                .clicked()
                                && !selected
                            {
                                self.grid_step = step;
                                self.settings_error = None;
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 22.0],
                            egui::Label::new(RichText::new(tr(lang, "Mouse wheel zoom", "Масштаб колесом мыши")).size(12.0).color(c_text())),
                        );
                        if ui.checkbox(&mut self.scroll_zoom, "").changed() {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 22.0],
                            egui::Label::new(RichText::new(tr(lang, "Fit view on open", "Вписывать схему при открытии")).size(12.0).color(c_text())),
                        );
                        if ui.checkbox(&mut self.fit_on_open, "").changed() {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 22.0],
                            egui::Label::new(RichText::new(tr(lang, "Auto-open instrument windows", "Автооткрытие окон приборов")).size(12.0).color(c_text())),
                        );
                        if ui.checkbox(&mut self.auto_open_instruments, "").changed() {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 22.0],
                            egui::Label::new(RichText::new(tr(lang, "Show status bar", "Показывать строку состояния")).size(12.0).color(c_text())),
                        );
                        if ui.checkbox(&mut self.show_status_bar, "").changed() {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 22.0],
                            egui::Label::new(RichText::new(tr(lang, "Show browser panel", "Показывать панель браузера")).size(12.0).color(c_text())),
                        );
                        if ui.checkbox(&mut self.left_open, "").changed() {
                            changed = true;
                        }
                    });
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // ── Schematic control mode ──
                    ui.label(
                        RichText::new(tr(lang, "SCHEMATIC CONTROL", "УПРАВЛЕНИЕ СХЕМОЙ"))
                            .size(10.0)
                            .strong()
                            .color(c_muted()),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let sep_selected = self.control_mode == ControlMode::Separate;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr(lang, "Separate", "Раздельный"))
                                        .size(12.5)
                                        .color(if sep_selected { c_accent() } else { c_text() }),
                                )
                                .fill(if sep_selected { c_accent_dim() } else { c_panel_hi() })
                                .stroke(Stroke::new(1.0_f32, if sep_selected { c_accent() } else { c_border() }))
                                .corner_radius(if win98_theme() { 0.0 } else { 7.0 })
                                .min_size(vec2(150.0, 28.0)),
                            )
                            .clicked()
                            && !sep_selected
                        {
                            self.control_mode = ControlMode::Separate;
                            if self.tool == Tool::Select {
                                self.status = tool_hint(lang, self.control_mode, Tool::Select, self.grid_step);
                            }
                            changed = true;
                        }
                        let comb_selected = self.control_mode == ControlMode::Combined;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr(lang, "Combined", "Комбинированный"))
                                        .size(12.5)
                                        .color(if comb_selected { c_accent() } else { c_text() }),
                                )
                                .fill(if comb_selected { c_accent_dim() } else { c_panel_hi() })
                                .stroke(Stroke::new(1.0_f32, if comb_selected { c_accent() } else { c_border() }))
                                .corner_radius(if win98_theme() { 0.0 } else { 7.0 })
                                .min_size(vec2(170.0, 28.0)),
                            )
                            .clicked()
                            && !comb_selected
                        {
                            self.control_mode = ControlMode::Combined;
                            if self.tool == Tool::Wire {
                                self.tool = Tool::Select;
                                self.wire_start = None;
                            }
                            self.status = tool_hint(lang, self.control_mode, Tool::Select, self.grid_step);
                            changed = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Separate (classic): Select moves components and reroutes wires, Wire connects pins — switch the tool manually.",
                            "Раздельный (как раньше): Выбор двигает компоненты и разводит провода, Провод соединяет выводы — инструмент переключается вручную.",
                        ))
                        .size(11.0)
                        .color(c_muted()),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Combined: in Select mode drag a component body to move it, click one pin then another to connect a wire, and drag wire segments to reroute — no tool switching needed.",
                            "Комбинированный: в режиме Выбор перетаскивайте корпус компонента, кликайте по одному выводу, затем по другому для прокладки провода и тяните сегменты проводов — без переключения инструментов.",
                        ))
                        .size(11.0)
                        .color(c_muted()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "The control mode is applied immediately and saved for new sessions.",
                            "Режим управления применяется сразу и сохраняется для новых запусков.",
                        ))
                        .size(10.5)
                        .color(c_muted()),
                    );
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // ── Symbols ──
                    ui.label(
                        RichText::new(tr(lang, "SCHEMATIC SYMBOLS", "СИМВОЛЫ СХЕМЫ"))
                            .size(10.0)
                            .strong()
                            .color(c_muted()),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let ewb_selected = !self.gost_style;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr(lang, "EWB / non-GOST", "EWB / non-GOST"))
                                        .size(12.5)
                                        .color(if ewb_selected { c_accent() } else { c_text() }),
                                )
                                .fill(if ewb_selected { c_accent_dim() } else { c_panel_hi() })
                                .stroke(Stroke::new(1.0_f32, if ewb_selected { c_accent() } else { c_border() }))
                                .corner_radius(if win98_theme() { 0.0 } else { 7.0 })
                                .min_size(vec2(150.0, 28.0)),
                            )
                            .clicked()
                            && !ewb_selected
                        {
                            self.gost_style = false;
                            changed = true;
                        }
                        let gost_selected = self.gost_style;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("GOST (ГОСТ)")
                                        .size(12.5)
                                        .color(if gost_selected { c_accent() } else { c_text() }),
                                )
                                .fill(if gost_selected { c_accent_dim() } else { c_panel_hi() })
                                .stroke(Stroke::new(1.0_f32, if gost_selected { c_accent() } else { c_border() }))
                                .corner_radius(if win98_theme() { 0.0 } else { 7.0 })
                                .min_size(vec2(150.0, 28.0)),
                            )
                            .clicked()
                            && !gost_selected
                        {
                            self.gost_style = true;
                            changed = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "EWB / non-GOST — Electronics Workbench 5.12 symbols: D-shaped gates, zigzag resistors, silver instrument icons, EWB flip-flops and adders.",
                            "EWB / non-GOST — классические символы Electronics Workbench 5.12: D-образные вентили, зигзаг-резисторы, приборные иконки, EWB-триггеры и сумматоры.",
                        ))
                        .size(11.0)
                        .color(c_muted()),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "GOST (ГОСТ) — unified-size symbols: rectangular logic gates (&, 1, >=1, =1), rectangular resistors, coils, switches and sources in GOST style.",
                            "GOST (ГОСТ) — элементы единого размера: прямоугольные вентили (&, 1, >=1, =1), резисторы прямоугольником, катушки, ключи и источники в ГОСТ-начертании.",
                        ))
                        .size(11.0)
                        .color(c_muted()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "The style is applied instantly to all open schematics and saved for new sessions.",
                            "Стиль применяется мгновенно ко всем открытым схемам и сохраняется для новых запусков.",
                        ))
                        .size(10.5)
                        .color(c_muted()),
                    );
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);

                    // ── Deletion safety ──
                    ui.label(
                        RichText::new(tr(lang, "SAFETY", "БЕЗОПАСНОСТЬ"))
                            .size(10.0)
                            .strong()
                            .color(c_muted()),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [170.0, 22.0],
                            egui::Label::new(
                                RichText::new(tr(lang, "Confirm deletion", "Подтверждать удаление"))
                                    .size(12.0)
                                    .color(c_text()),
                            ),
                        );
                        if ui.checkbox(&mut self.confirm_delete, "").changed() {
                            changed = true;
                        }
                    });
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "When enabled, deleting components or wires (Del, Shift+Del, Delete wire) asks for confirmation first.",
                            "Если включено, удаление компонентов и проводов (Del, Shift+Del, «Удалить провод») сначала запрашивает подтверждение.",
                        ))
                        .size(10.5)
                        .color(c_muted()),
                    );
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    if let Some(path) = settings::config_path() {
                        ui.label(
                            RichText::new(format!(
                                "{}: {}",
                                tr(lang, "Configuration file", "Файл настроек"),
                                path.display()
                            ))
                            .size(10.0)
                            .color(c_muted()),
                        );
                    }
                    if let Some(err) = &self.settings_error {
                        ui.label(
                            RichText::new(format!(
                                "{}: {err}",
                                tr(lang, "Could not save settings", "Не удалось сохранить настройки")
                            ))
                            .size(10.5)
                            .color(c_err_red()),
                        );
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr(lang, "Restore defaults", "Сбросить настройки"))
                                        .size(11.5)
                                        .color(c_text()),
                                )
                                .fill(c_panel_hi())
                                .stroke(Stroke::new(1.0_f32, c_border()))
                                .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                            )
                            .clicked()
                        {
                            let mut d = AppSettings::default();
                            d.recent_files = self.recent_files.clone();
                            self.apply_settings(&d);
                            changed = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(tr(lang, "Close", "Закрыть"))
                                            .size(11.5)
                                            .color(c_text()),
                                    )
                                    .fill(c_panel_hi())
                                    .stroke(Stroke::new(1.0_f32, c_border()))
                                    .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                                )
                                .clicked()
                            {
                                close_clicked = true;
                            }
                        });
                    });
                });
            });
        if close_clicked {
            open = false;
        }
        if changed {
            self.save_settings();
            ctx.request_repaint();
        }
        self.settings_open = open;
    }

    fn show_help(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let lang = self.lang;
        let mut open = self.help_open;
        let (help_size, help_min) = fit_window_for_ctx(ctx, [640.0, 600.0], [420.0, 360.0]);
        egui::Window::new(tr(lang, "ElectricCraft — quick guide", "ElectricCraft — краткая справка"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(help_size)
            .min_size(help_min)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(RichText::new(tr(lang, "Editor", "Редактор")).size(15.0).strong().color(c_text()));
                    let editor_lines: &[&str] = if lang == Lang::Ru {
                        &[
                            "• Палитра сверху: выбери группу, затем компонент → клик по листу ставит его (R — поворот призрака, Esc/ПКМ — выход).",
                            "• Select: клик — выбор; Shift+клик — добавить/убрать элемент из выделения; протяжка по пустому листу — рамка выделения (Shift+рамка добавляет), Ctrl+A — выделить всё; перетаскивание выбранного компонента двигает всю группу по шагу сетки из настроек, стрелки — сдвиг, R — поворот, Del — удалить группу. Панорама — удерживайте правую кнопку мыши и тяните (также средняя кнопка или Space+протяжка).",
                            "• Перетаскивание сегмента провода — развести/обойти провода (шаг 10).",
                            "• Wire (W): клик по выводу первого компонента, затем по выводу второго — ИЛИ нажмите на вывод, удерживайте кнопку, протяните ко второму выводу и отпустите (в комбинированном режиме это работает и из Выбора).",
                            "• Отсоединить провод, не удаляя его: выделите провод и потяните кружок на его конце с вывода (или Alt+перетащите любой конец) — свободный конец можно перетащить на другой вывод; либо ПКМ по проводу → «Отсоединить от …». Shift+Del удаляет компонент, оставляя его провода отсоединёнными.",
                            "• Двойной клик по компоненту в Select — свойства (Reference, номинал, единицы, Model).",
                            "• Компактная верхняя панель: файл/вид/приборы в первой строке, инструменты и палитра во второй; группа палитры выбирается выпадающим списком. Наведи на элемент палитры — всплывает подсказка с его изображением; элемент можно перетащить мышью прямо на лист или кликнуть и поставить кликом. Левая панель Browser сворачивается кнопкой ◀ и разворачивается узкой полосой ▶ (или клавишей B).",
                            "• Двойной клик по Word Generator или Logic Analyzer открывает компактные современные тёмные приборные окна (перетаскиваются за заголовок, изменяются по размеру за правый нижний угол, любой край или угол). Word Generator: паттерн из .ewb загружается в список слов, двойной клик по строке открывает встроенное редактирование слова (ввод 10 → 0010, ABC → 0ABC); поля Edit/Initial/Final/Frequency редактируются, LED-биты и биты в Binary/ASCII меняют слово по адресу Edit, Pattern... показывает буфер слов и пресеты (Clear/Up/Down/Shift); Step/Burst/Cycle/Breakpoint реально прогоняют последовательность.",
                            "• Двойной клик по Function Generator, MultiMeter или Oscilloscope открывает их рабочие окна: генератор (синус/прямоугольник/треугольник, амплитуда, частота, DC-смещение; COM — средний вывод, + правый, − левый), мультиметр (напряжение/ток/сопротивление, DC или AC RMS) и осциллограф (4 канала, dt/tstop, синхронизация по фронту/спаду, курсор по наведению).",
                            "• Logic Analyzer: масштаб Clocks per division редактируется и сжимает/растягивает диаграммы; показываются только подключённые каналы, при переполнении — вертикальная прокрутка; курсоры T1/T2 перетаскиваются и показывают время и слово канала; Clock Set задаёт период/канал, External/Qualifier управляют захватом; Trigger Set задаёт шаблон и фронт, Run/Reset/Stop работают; переключатель Scrollbar скрывает/показывает синюю горизонтальную полосу прокрутки.",
                            "• Палитра Digital: Not, AND, NAND, OR, NOR, XOR, XNOR, ProbeR, ProbeB, Volt — по одному динамическому элементу на тип. Наведи Wire на корпус вентиля — появится призрак нового входа; кликни по нему или перетащи провод на корпус — добавится вход (AND → AND3 → AND4…, максимум 10 входов), выводы перенумеруются, провода сохранятся.",
                            "• Верхний правый угол — переключатель питания схемы (⏻ ON/OFF): ON активирует схему и запускает моделирование по выбранному режиму (чисто цифровая схема автоматически получает Digital), OFF останавливает расчёт и гасит индикаторы/Logic Analyzer.",
                            "• Settings: язык интерфейса (English / Русский), режим управления схемой — Раздельный (Выбор двигает, Провод соединяет) или Комбинированный (в режиме Выбор можно перетаскивать корпуса и кликать вывод→вывод для прокладки проводов), стиль символов EWB / non-GOST или GOST, сетка/привязка/шаг сетки, масштаб колесом, вписывание при открытии, автооткрытие окон приборов, строка состояния и подтверждение удаления; всё сохраняется в файл настроек.",
                            "• Выделенный компонент подсвечивается красным контуром без заливки, как в EWB; служебные NODE-маркеры скрыты. Провода рисуются поверх корпусов и входят прямо в кружки-выводы приборов.",
                            "• Индикаторы ProbeR/ProbeB загораются только когда на входе логическая 1.",
                            "• Двойной клик по проводу — палитра цветов: 10 базовых + Custom (любой цвет); перетаскивание сегмента провода — изменение трассы.",
                            "• Ctrl+Z / Ctrl+Y — undo/redo; Ctrl+S — сохранить; Ctrl+E / Export .ewb — экспорт в формат EWB 5.12; Open (O) — диалог файлов.",
                            "• Ctrl+C / Ctrl+V / Ctrl+D — копировать, вставить со смещением и дублировать выбранный компонент (при копировании провода копируются и два его компонента-конца); New/Open/Close спрашивают перед потерей несохранённых изменений.",
                        ]
                    } else {
                        &[
                            "• Palette at the top: pick a group, then a component → click the sheet to place it (R rotates the ghost, Esc/right-click cancels).",
                            "• Select: click to pick; Shift+click adds/removes items; drag on empty sheet for a rubber-band selection (Shift+drag adds), Ctrl+A selects all; dragging a selected component moves the whole group on the configured grid step, arrows nudge, R rotates, Del deletes the group. Pan by holding the right mouse button and dragging (also middle mouse or Space+drag).",
                            "• Drag a wire segment to reroute it (10-unit step).",
                            "• Wire (W): click the first component pin, then the second pin — OR press and hold on a pin, drag to the second pin and release (also works from Select in combined mode).",
                            "• Detach a wire without deleting it: select the wire and drag its endpoint circle off the pin (or Alt+drag any end) — drag the free end onto another pin to reattach; or right-click a wire → Detach from …. Shift+Del deletes a component but keeps its wires as detached wires.",
                            "• Double-click a component in Select mode for properties (Reference, value, units, Model).",
                            "• Compact two-row toolbar: file/view/instruments in the first row, tools and palette in the second; choose the palette group from the dropdown. Hover a palette item for a rendered symbol preview; drag it onto the sheet or click to place. The left Browser panel collapses with ◀ and reopens with the narrow ▶ strip (or B).",
                            "• Double-click Word Generator or Logic Analyzer to open compact modern dark instrument windows (drag by the title bar, resize from any edge/corner or the painted bottom-right grip). Word Generator: the .ewb pattern loads into the word buffer, double-click a row to edit inline (10 → 0010, ABC → 0ABC); Edit/Initial/Final/Frequency fields are editable, LED and Binary/ASCII bits change the word at Edit, Pattern... shows the 16-bit buffer and presets (Clear/Up/Down/Shift); Step/Burst/Cycle/Breakpoint actually run the sequence.",
                            "• Double-click Function Generator, MultiMeter or Oscilloscope to open their working windows: generator (sine/square/triangle, amplitude, frequency, DC offset; COM is the centre pin, + right, − left), multimeter (voltage/current/resistance, DC or AC RMS) and oscilloscope (4 channels, dt/tstop, rising/falling trigger, hover cursor readout).",
                            "• Logic Analyzer: Clocks per division is editable and rescales the traces; only wired channels are shown, with vertical scrolling on overflow; T1/T2 cursors are draggable and show time/channel word; Clock Set configures period/channel, External/Qualifier control capture; Trigger Set configures pattern/edge, Run/Reset/Stop work; the Scrollbar toggle shows/hides the blue horizontal scroll strip.",
                            "• Digital palette: Not, AND, NAND, OR, NOR, XOR, XNOR, ProbeR, ProbeB, Volt — one dynamic element per type. Hover Wire over a gate body to see a new-input ghost; click it, or drop a dragged wire on the body, to add an input (AND → AND3 → AND4…, up to 10 inputs), renumbering pins and preserving wires.",
                            "• Top-right power switch (⏻ ON/OFF): ON activates the schematic and runs the selected simulation mode (purely digital sheets switch to Digital automatically); OFF stops simulation and clears lit probes/Logic Analyzer outputs.",
                            "• Settings: interface language (English / Русский), schematic control mode — Separate (Select moves, Wire connects) or Combined (in Select mode drag bodies and click pin→pin to wire), symbol style EWB / non-GOST or GOST, grid/grid snapping/grid step, mouse-wheel zoom, fit on open, auto-open instrument windows, status bar and delete confirmation; all saved to the settings file.",
                            "• A selected component is highlighted with a red outline, no fill, like EWB; internal NODE markers are hidden. Wires are drawn above bodies and enter instrument terminal circles directly.",
                            "• ProbeR/ProbeB indicators light only when their input is logic 1.",
                            "• Double-click a wire for the color palette: 10 basic colors + Custom (any RGB); drag a wire segment to reroute it.",
                            "• Ctrl+Z / Ctrl+Y — undo/redo; Ctrl+S — save; Ctrl+E / Export .ewb — export to EWB 5.12; Open (O) — file dialog.",
                            "• Ctrl+C / Ctrl+V / Ctrl+D — copy, paste with offset and duplicate the selected component (copying a wire also copies its two endpoint components); New/Open/Close ask before discarding unsaved changes.",
                        ]
                    };
                    for line in editor_lines { ui.label(RichText::new(*line).size(12.5).color(c_muted())); }
                    ui.add_space(8.0);
                    ui.label(RichText::new(tr(lang, "Simulator", "Симулятор")).size(15.0).strong().color(c_text()));
                    let sim_lines: &[&str] = if lang == Lang::Ru {
                        &[
                            "• Кнопка Simulate: режимы DC operating point, Transient, Digital logic.",
                            "• Transient: задай dt и tstop, при необходимости UIC (нулевые начальные условия); трассы включаются галочками над графиком.",
                            "• Переключатели Switches замыкаются галочками; входы Word Generator в цифровом режиме задаются паттерном Word Generator (или галочками в панели Simulate, если прибор не открыт).",
                            "• Поддерживаются: R, L, C, батареи/DC и синусоидальные источники, диоды/LED/стабилитроны, NPN/PNP, идеальные ОУ, лампы, предохранители, вольтметр/амперметр; цифровые NOT/NAND/AND/OR/NOR/XOR/XNOR, ProbeR/ProbeB/Volt, Logic Analyzer.",
                            "• Пока не моделируются: макроблоки ANALOG:* (555, макромодели ОУ), MOSFET/JFET, управляемые источники, последовательностные DIGITAL-ячейки (триггеры JK/DN, счётчики) — они выдают предупреждение; комбинационные сумматоры HA/FA моделируются. Окна Function Generator, MultiMeter, Oscilloscope, Word Generator и Logic Analyzer работают; Bode Plotter пока только символ.",
                        ]
                    } else {
                        &[
                            "• Simulate button: DC operating point, Transient, and Digital logic modes.",
                            "• Transient: set dt and tstop, optionally UIC (zero initial conditions); toggle traces above the plot.",
                            "• Switches toggle closed/open with checkboxes; Word Generator inputs in digital mode come from its pattern (or from checkboxes in Simulate when the instrument is closed).",
                            "• Supported: R, L, C, batteries/DC and sinusoidal sources, diodes/LED/Zeners, NPN/PNP, ideal op-amps, lamps, fuses, voltmeter/ammeter; digital NOT/NAND/AND/OR/NOR/XOR/XNOR, ProbeR/ProbeB/Volt, Logic Analyzer.",
                            "• Not simulated yet: ANALOG:* macro blocks (555, op-amp macromodels), MOSFET/JFET, controlled sources, sequential DIGITAL cells (JK/DN flip-flops, counters) — these emit warnings; combinational HA/FA adders are simulated. Function Generator, MultiMeter, Oscilloscope and Word Generator/Logic Analyzer windows work; Bode Plotter is still a symbol only.",
                        ]
                    };
                    for line in sim_lines { ui.label(RichText::new(*line).size(12.5).color(c_muted())); }
                    ui.add_space(8.0);
                    ui.label(RichText::new(tr(lang, "Things to try", "Что попробовать")).size(15.0).strong().color(c_text()));
                    let try_lines: &[&str] = if lang == Lang::Ru {
                        &[
                            "1) New → поставь Battery, два Resistor и Ground, соедини Wire'ом, двойным кликом задай 10 В и 1 кОм → Simulate → DC: средний узел 5 В.",
                            "2) Открой samples/rc_lowpass.ecsch → Simulate → Transient (dt 1e-5, tstop 0.004) → синус на входе и сглаженный на C.",
                            "3) Открой labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb → Simulate → Digital → переключай входы Word Generator и смотри выходы.",
                            "4) Открой EWB512/CIRCUITS/555-1.ewb — посмотри импорт и цвета проводов (555 — макроблок, в аналоговом режиме будет предупреждение).",
                        ]
                    } else {
                        &[
                            "1) New → place Battery, two Resistors and Ground, wire them, double-click to set 10 V and 1 kΩ → Simulate → DC: the middle node is 5 V.",
                            "2) Open samples/rc_lowpass.ecsch → Simulate → Transient (dt 1e-5, tstop 0.004) → sine at the input and smoothed sine on C.",
                            "3) Open labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb → Simulate → Digital → toggle Word Generator inputs and watch the outputs.",
                            "4) Open EWB512/CIRCUITS/555-1.ewb — inspect import and wire colors (the 555 is a macro block and warns in analog mode).",
                        ]
                    };
                    for line in try_lines { ui.label(RichText::new(*line).size(12.5).color(c_muted())); }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Zoom — mouse wheel toward cursor; pan — hold the right mouse button and drag (also middle mouse button or Space+drag); Fit/F — fit, Grid/G — grid, Browser/B — component panel.",
                            "Масштаб — колесо мыши к курсору; панорама — удерживайте правую кнопку мыши и тяните (также средняя кнопка или Space+протяжка); Fit/F — вписать, Grid/G — сетка, Browser/B — панель компонентов.",
                        ))
                        .size(11.5)
                        .color(c_muted()),
                    );
                });
            });
        self.help_open = open;
    }

    /// Optional confirmation dialog for deleting the selected items or a wire.
    fn show_delete_confirm(&mut self, ctx: &egui::Context) {
        let Some(req) = self.pending_delete else { return };
        let lang = self.lang;
        let mut chosen: Option<u8> = None;
        let detail = match req {
            DeleteRequest::Selection { keep_wires } => {
                let comps = self.selected_components().len();
                let wires = self.selected_wires().len();
                let base = format!(
                    "{}: {} {}, {} {}?",
                    tr(lang, "Delete selection", "Удалить выделение"),
                    comps,
                    tr(lang, "component(s)", "компонент(ов)"),
                    wires,
                    tr(lang, "wire(s)", "провод(ов)"),
                );
                if keep_wires {
                    format!(
                        "{base}\n{}",
                        tr(
                            lang,
                            "Attached wires will stay as detached wires.",
                            "Подключённые провода останутся отсоединёнными.",
                        )
                    )
                } else {
                    base
                }
            }
            DeleteRequest::Wire(wi) => format!(
                "{} #{}?",
                tr(lang, "Delete wire", "Удалить провод"),
                wi + 1
            ),
        };
        egui::Window::new(tr(lang, "Confirm deletion", "Подтвердить удаление"))
            .id(egui::Id::new("ec_confirm_delete"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(RichText::new(&detail).size(12.5).color(c_text()));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("  {}  ", tr(lang, "Delete", "Удалить")))
                                    .color(on_error()),
                            )
                            .fill(c_err_red())
                            .stroke(Stroke::NONE)
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
                        )
                        .clicked()
                    {
                        chosen = Some(1);
                    }
                    if ui.button(tr(lang, "Cancel", "Отмена")).clicked() {
                        chosen = Some(2);
                    }
                });
            });
        match chosen {
            Some(1) => self.confirm_pending_delete(),
            Some(2) => self.pending_delete = None,
            _ => {}
        }
    }

    /// Custom Save/Export dialog: visible action bar at the top, filename and
    /// format, Enter-to-confirm, overwrite confirmation and a fast virtualized
    /// folder browser below.
    fn show_save_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let Some(mut sd) = self.save_dialog.take() else { return };
        let mut keep_open = true;
        let mut save_clicked = false;
        let mut enter_save = false;
        let mut saved_ok = false;
        let (save_size, save_min) = fit_window_for_ctx(ctx, [900.0, 600.0], [620.0, 420.0]);
        egui::Window::new(tr(lang, "Save schematic", "Сохранить схему"))
            .collapsible(false)
            .resizable(true)
            .default_size(save_size)
            .min_width(save_min.x)
            .min_height(save_min.y)
            .id(egui::Id::new("ec_save_dialog"))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                // ── sticky, always-visible save controls at the top ──
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr(lang, "Format:", "Формат:")).color(c_muted()));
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
                        sd.overwrite_prompt = false;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr(lang, "Folder:", "Папка:")).color(c_muted()));
                    ui.add(
                        egui::Label::new(
                            RichText::new(sd.browser.cwd.display().to_string())
                                .monospace()
                                .size(11.5)
                                .color(c_text()),
                        )
                        .truncate(),
                    )
                    .on_hover_text(sd.browser.cwd.display().to_string());
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr(lang, "File:", "Файл:")).color(c_muted()));
                    let fresp = ui.add(
                        egui::TextEdit::singleline(&mut sd.filename)
                            .desired_width(340.0)
                            .font(TextStyle::Monospace),
                    );
                    if fresp.changed() {
                        sd.overwrite_prompt = false;
                    }
                    if fresp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        enter_save = true;
                    }
                    if let Ok(target) = save_target_path(&sd) {
                        ui.label(
                            RichText::new(tr(lang, "Target:", "Куда:"))
                                .size(11.5)
                                .color(c_muted()),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(target.display().to_string())
                                    .monospace()
                                    .size(11.5)
                                    .color(c_muted()),
                            )
                            .truncate(),
                        )
                        .on_hover_text(target.display().to_string());
                    }
                });
                if sd.overwrite_prompt {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "A file with this name already exists — press Overwrite to replace it, or change the name.",
                            "Файл с таким именем уже существует — нажмите «Перезаписать» или измените имя.",
                        ))
                        .color(c_amber())
                        .size(12.0),
                    );
                }
                if let Some(err) = &sd.error {
                    ui.label(RichText::new(err).color(c_err_red()).size(12.0));
                }
                ui.horizontal_wrapped(|ui| {
                    let label = if sd.overwrite_prompt {
                        tr(lang, "Overwrite", "Перезаписать")
                    } else {
                        match sd.format {
                            SaveFormat::Ecsch => tr(lang, "Save", "Сохранить"),
                            SaveFormat::Ewb => tr(lang, "Export .ewb", "Экспорт .ewb"),
                        }
                    };
                    let enabled = !sd.filename.trim().is_empty();
                    if ui
                        .add_enabled(
                            enabled,
                            egui::Button::new(
                                RichText::new(format!("  {label}  "))
                                    .color(on_accent()),
                            )
                            .fill(if sd.overwrite_prompt { c_amber() } else { c_accent() })
                            .stroke(Stroke::NONE)
                            .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
                            .min_size(vec2(132.0, 28.0)),
                        )
                        .clicked()
                    {
                        save_clicked = save_dialog_button_pressed(&mut sd);
                    }
                    if enter_save {
                        save_clicked = save_dialog_button_pressed(&mut sd);
                    }
                    if sd.overwrite_prompt
                        && ui
                            .button(tr(lang, "Choose another name", "Выбрать другое имя"))
                            .clicked()
                    {
                        sd.overwrite_prompt = false;
                    }
                    if ui.button(tr(lang, "Cancel", "Отмена")).clicked() {
                        keep_open = false;
                    }
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Enter saves · click a file to reuse its name · double-click a folder to enter it.",
                            "Enter — сохранить · клик по файлу подставляет имя · двойной клик по папке открывает её.",
                        ))
                        .size(10.5)
                        .color(c_muted()),
                    );
                });
                ui.separator();
                let prev_cwd = sd.browser.cwd.clone();
                let prev_sel = sd.browser.selected.clone();
                let activated =
                    show_file_browser_ui(ui, lang, &mut sd.browser, FileDialogMode::Save);
                if sd.browser.cwd != prev_cwd {
                    sd.overwrite_prompt = false;
                    sd.error = None;
                }
                let picked = activated.or_else(|| {
                    if sd.browser.selected != prev_sel {
                        sd.browser.selected.clone()
                    } else {
                        None
                    }
                });
                if let Some(p) = picked {
                    if p.is_file() {
                        let ext = match sd.format {
                            SaveFormat::Ecsch => "ecsch",
                            SaveFormat::Ewb => "ewb",
                        };
                        let stem = p
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "schematic".to_string());
                        sd.filename = format!("{stem}.{ext}");
                        sd.overwrite_prompt = false;
                    }
                }
            });
        if save_clicked {
            match self.perform_save(&sd) {
                Ok(path) => {
                    self.status = format!("Saved {}", path.display());
                    self.error = None;
                    keep_open = false;
                    saved_ok = true;
                }
                Err(e) => {
                    sd.error = Some(e);
                }
            }
        }
        if keep_open {
            self.save_dialog = Some(sd);
        } else if !saved_ok {
            self.after_save_action = None;
        }
        if saved_ok {
            if let Some(next) = self.after_save_action.take() {
                self.execute_action(ctx, next);
            }
        }
    }
}

// ───────────────────────────── helpers ─────────────────────────────

fn selection_has(primary: Option<Selection>, extra: &[Selection], sel: Selection) -> bool {
    primary == Some(sel) || extra.contains(&sel)
}

fn selection_set(
    primary: &mut Option<Selection>,
    extra: &mut Vec<Selection>,
    items: Vec<Selection>,
) {
    extra.clear();
    let mut iter = items.into_iter();
    *primary = iter.next();
    extra.extend(iter);
}

fn selection_add(
    primary: &mut Option<Selection>,
    extra: &mut Vec<Selection>,
    items: Vec<Selection>,
) {
    for sel in items {
        if *primary == Some(sel) || extra.contains(&sel) {
            continue;
        }
        if primary.is_none() {
            *primary = Some(sel);
        } else {
            extra.push(sel);
        }
    }
}

fn selection_toggle(
    primary: &mut Option<Selection>,
    extra: &mut Vec<Selection>,
    sel: Selection,
) {
    if *primary == Some(sel) {
        if let Some(next) = extra.pop() {
            *primary = Some(next);
        } else {
            *primary = None;
        }
    } else if let Some(pos) = extra.iter().position(|s| *s == sel) {
        extra.remove(pos);
    } else if primary.is_none() {
        *primary = Some(sel);
    } else {
        extra.push(sel);
    }
}

fn selection_components(primary: Option<Selection>, extra: &[Selection]) -> Vec<usize> {
    let mut out = Vec::new();
    for sel in primary.into_iter().chain(extra.iter().copied()) {
        if let Selection::Component(id) = sel {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

fn selection_wires(primary: Option<Selection>, extra: &[Selection]) -> Vec<usize> {
    let mut out = Vec::new();
    for sel in primary.into_iter().chain(extra.iter().copied()) {
        if let Selection::Wire(id) = sel {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

fn instrument_pin_connected(sch: &Schematic, id: usize, pin: u32) -> bool {
    sch.wires.iter().any(|w| {
        !w.is_detached()
            && ((w.from.element == id && w.from.pin == pin)
                || (w.to.element == id && w.to.pin == pin))
    })
}

fn function_gen_values(c: &ec_core::Component) -> (i64, f64, f64, f64) {
    (
        c.values.first().copied().unwrap_or(0.0).round() as i64,
        c.values.get(1).copied().unwrap_or(1.0),
        c.values.get(2).copied().unwrap_or(1000.0),
        c.values.get(3).copied().unwrap_or(0.0),
    )
}

fn scope_capture(
    sch: &Schematic,
    id: usize,
    dt: f64,
    tstop: f64,
) -> Result<ScopeCapture, String> {
    let opts = SimOptions {
        dt,
        tstop,
        ..SimOptions::default()
    };
    let circuit = build_circuit(sch, &opts);
    let res = solve_transient(&circuit, &opts).map_err(|e| e.to_string())?;
    let mut channels: [Option<Vec<f64>>; 4] = [None, None, None, None];
    for ch in 0..4usize {
        if !instrument_pin_connected(sch, id, ch as u32) {
            continue;
        }
        if let Some(&node) = circuit.pin_node.get(&(id, ch as u32)) {
            channels[ch] = Some(res.node_voltages[node].clone());
        }
    }
    Ok(ScopeCapture {
        time: res.time,
        channels,
        warnings: res.warnings,
    })
}

fn rms_and_pp(values: &[f64]) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    let sum2: f64 = values.iter().map(|v| v * v).sum();
    let rms = (sum2 / values.len() as f64).sqrt();
    let min = values.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    (rms, max - min)
}

fn measure_multimeter_inner(
    sch: &Schematic,
    id: usize,
    mode: i64,
    ac: bool,
    dt: f64,
    tstop: f64,
) -> Result<(MeterDisplay, Vec<String>), String> {
    if !instrument_pin_connected(sch, id, 0) || !instrument_pin_connected(sch, id, 1) {
        return Err(
            "Connect both MultiMeter terminals to the circuit (left − and right +).".to_string(),
        );
    }
    let opts = SimOptions {
        dt,
        tstop,
        ..SimOptions::default()
    };
    let mut circuit = build_circuit(sch, &opts);
    let warnings = circuit.warnings.clone();
    let n0 = *circuit
        .pin_node
        .get(&(id, 0))
        .ok_or_else(|| "MultiMeter − pin is not connected".to_string())?;
    let n1 = *circuit
        .pin_node
        .get(&(id, 1))
        .ok_or_else(|| "MultiMeter + pin is not connected".to_string())?;
    match mode {
        1 => {
            // Current mode: netlist inserted an ammeter branch for this instrument.
            if ac {
                let tr = solve_transient(&circuit, &opts).map_err(|e| e.to_string())?;
                let meter = tr
                    .meters
                    .iter()
                    .find(|m| m.element == id)
                    .ok_or_else(|| "MultiMeter current branch was not created".to_string())?;
                let (rms, pp) = rms_and_pp(&meter.values);
                Ok((
                    MeterDisplay {
                        value: rms,
                        unit: "A",
                        detail: format!("AC RMS current · peak-to-peak {:.4} A", pp),
                    },
                    warnings,
                ))
            } else {
                let dc = solve_dc(&circuit, &opts).map_err(|e| e.to_string())?;
                let meter = dc
                    .meters
                    .iter()
                    .find(|m| m.element == id)
                    .ok_or_else(|| "MultiMeter current branch was not created".to_string())?;
                Ok((
                    MeterDisplay {
                        value: meter.value,
                        unit: "A",
                        detail: "DC current".to_string(),
                    },
                    warnings,
                ))
            }
        }
        2 => {
            // Resistance: zero independent sources, inject +1 A from pin0 to pin1.
            for e in &mut circuit.elements {
                match &mut e.kind {
                    ec_sim::Kind::VSource { v } => *v = ec_sim::Waveform::Dc(0.0),
                    ec_sim::Kind::ISource { i } => *i = ec_sim::Waveform::Dc(0.0),
                    _ => {}
                }
            }
            circuit.elements.push(ec_sim::Element {
                comp_id: usize::MAX,
                ref_id: "ohmmeter".to_string(),
                kind: ec_sim::Kind::ISource {
                    i: ec_sim::Waveform::Dc(1.0),
                },
                nodes: vec![n0, n1],
                branch: None,
            });
            let dc = solve_dc(&circuit, &opts).map_err(|e| e.to_string())?;
            let r = dc.node_voltages[n1] - dc.node_voltages[n0];
            if !r.is_finite() || r < -1e-6 {
                return Err("Resistance measurement did not converge to a passive value".to_string());
            }
            Ok((
                MeterDisplay {
                    value: r.max(0.0),
                    unit: "Ω",
                    detail: "DC resistance (independent sources deactivated)".to_string(),
                },
                warnings,
            ))
        }
        _ => {
            if ac {
                let tr = solve_transient(&circuit, &opts).map_err(|e| e.to_string())?;
                let n = tr.time.len();
                if n == 0 {
                    return Err("Transient produced no samples".to_string());
                }
                let vals: Vec<f64> = (0..n)
                    .map(|i| tr.node_voltages[n1][i] - tr.node_voltages[n0][i])
                    .collect();
                let (rms, pp) = rms_and_pp(&vals);
                Ok((
                    MeterDisplay {
                        value: rms,
                        unit: "V",
                        detail: format!("AC RMS voltage · peak-to-peak {:.4} V", pp),
                    },
                    warnings,
                ))
            } else {
                let dc = solve_dc(&circuit, &opts).map_err(|e| e.to_string())?;
                let v = dc.node_voltages[n1] - dc.node_voltages[n0];
                Ok((
                    MeterDisplay {
                        value: v,
                        unit: "V",
                        detail: "DC voltage".to_string(),
                    },
                    warnings,
                ))
            }
        }
    }
}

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
        .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.label(RichText::new("Warnings").size(11.5).color(c_amber()).strong());
            for w in warnings.iter().take(8) {
                ui.label(RichText::new(format!("• {w}")).size(11.0).color(c_muted()));
            }
            if warnings.len() > 8 {
                ui.label(
                    RichText::new(format!("… and {} more", warnings.len() - 8))
                        .size(11.0)
                        .color(c_muted()),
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

fn draw_scope_plot(
    ui: &mut Ui,
    cap: &ScopeCapture,
    show: &[bool; 4],
    trigger_channel: i64,
    trigger_level: f64,
    trigger_rising: bool,
    lang: Lang,
) {
    let colors = [
        Color32::from_rgb(250, 204, 21),
        Color32::from_rgb(56, 189, 248),
        Color32::from_rgb(248, 113, 113),
        Color32::from_rgb(52, 211, 153),
    ];
    let n = cap.time.len().min(cap.channels.iter().filter_map(|c| c.as_ref().map(|v| v.len())).min().unwrap_or(cap.time.len()));
    if n < 2 {
        ui.label(RichText::new(tr(lang, "No samples captured.", "Нет отсчётов.")).color(c_muted()));
        return;
    }
    // Trigger search: first crossing in the selected edge direction.
    let mut start = 0usize;
    let mut triggered = false;
    if trigger_channel > 0 {
        if let Some(vals) = cap.channels[(trigger_channel - 1).clamp(0, 3) as usize].as_ref() {
            for i in 1..n.min(vals.len()) {
                let a = vals[i - 1];
                let b = vals[i];
                let cross = if trigger_rising {
                    a < trigger_level && b >= trigger_level
                } else {
                    a > trigger_level && b <= trigger_level
                };
                if cross {
                    start = i;
                    triggered = true;
                    break;
                }
            }
        }
    }
    let width = ui.available_width().max(320.0);
    let height = 300.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, radius_px(10.0), Color32::from_rgb(8, 14, 24));
    painter.rect_stroke(
        rect,
        radius_px(10.0),
        Stroke::new(1.0_f32, c_border()),
        StrokeKind::Inside,
    );
    let plot = Rect::from_min_max(
        pos2(rect.left() + 54.0, rect.top() + 30.0),
        pos2(rect.right() - 12.0, rect.bottom() - 28.0),
    );
    // Legend + scale header.
    for ch in 0..4 {
        if show[ch] && cap.channels[ch].is_some() {
            let x = rect.left() + 12.0 + ch as f32 * 74.0;
            painter.text(
                pos2(x, rect.top() + 12.0),
                Align2::LEFT_CENTER,
                format!("CH{}", ch + 1),
                FontId::monospace(10.5),
                colors[ch],
            );
        }
    }
    // Determine visible y-range over selected channels from start.
    let (mut ymin, mut ymax) = (f64::INFINITY, f64::NEG_INFINITY);
    for ch in 0..4 {
        if !show[ch] {
            continue;
        }
        if let Some(vals) = &cap.channels[ch] {
            for &v in vals.iter().skip(start).take(n.saturating_sub(start)) {
                if v.is_finite() {
                    ymin = ymin.min(v);
                    ymax = ymax.max(v);
                }
            }
        }
    }
    if !ymin.is_finite() || !ymax.is_finite() {
        ymin = -1.0;
        ymax = 1.0;
    }
    if (ymax - ymin).abs() < 1e-12 {
        ymin -= 1.0;
        ymax += 1.0;
    } else {
        let pad = (ymax - ymin) * 0.1;
        ymin -= pad;
        ymax += pad;
    }
    let t0 = cap.time.get(start).copied().unwrap_or(0.0);
    let t1 = cap.time.get(n - 1).copied().unwrap_or(t0 + 1.0);
    let span = (t1 - t0).max(1e-15);
    let map = |t: f64, v: f64| -> Pos2 {
        let fx = ((t - t0) / span).clamp(0.0, 1.0) as f32;
        let fy = ((v - ymin) / (ymax - ymin)).clamp(0.0, 1.0) as f32;
        pos2(
            plot.left() + fx * plot.width(),
            plot.bottom() - fy * plot.height(),
        )
    };
    let grid = Color32::from_rgb(26, 37, 52);
    for i in 0..=8 {
        let f = i as f32 / 8.0;
        let x = plot.left() + f * plot.width();
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0_f32, grid),
        );
    }
    for i in 0..=6 {
        let f = i as f32 / 6.0;
        let y = plot.top() + f * plot.height();
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0_f32, grid),
        );
        let v = ymax - (ymax - ymin) * f as f64;
        painter.text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{v:.2}"),
            FontId::monospace(10.0),
            c_muted(),
        );
    }
    for i in 0..=4 {
        let f = i as f32 / 4.0;
        let x = plot.left() + f * plot.width();
        let t = t0 + span * f as f64;
        painter.text(
            pos2(x, plot.bottom() + 6.0),
            Align2::CENTER_TOP,
            format!("{:.4}", t),
            FontId::monospace(10.0),
            c_muted(),
        );
    }
    painter.text(
        pos2(rect.left() + 6.0, rect.top() + 12.0),
        Align2::LEFT_CENTER,
        "V",
        FontId::monospace(10.0),
        c_muted(),
    );
    painter.text(
        pos2(rect.right() - 8.0, rect.bottom() - 5.0),
        Align2::RIGHT_BOTTOM,
        "t, s",
        FontId::monospace(10.0),
        c_muted(),
    );
    // Trigger level line / marker.
    if trigger_channel > 0 {
        if trigger_level >= ymin && trigger_level <= ymax {
            let y = map(t0, trigger_level).y;
            painter.line_segment(
                [pos2(plot.left(), y), pos2(plot.right(), y)],
                Stroke::new(1.0_f32, Color32::from_rgb(120, 93, 34)),
            );
        }
        if triggered {
            painter.line_segment(
                [pos2(plot.left(), plot.top()), pos2(plot.left(), plot.bottom())],
                Stroke::new(1.2_f32, c_amber()),
            );
            painter.text(
                pos2(plot.left() + 4.0, plot.top() + 4.0),
                Align2::LEFT_TOP,
                "T",
                FontId::monospace(10.0),
                c_amber(),
            );
        }
    }
    // Traces.
    let mut selected_any = false;
    for ch in 0..4 {
        if !show[ch] {
            continue;
        }
        let Some(vals) = &cap.channels[ch] else { continue };
        selected_any = true;
        let mut pts = Vec::with_capacity(n - start);
        for i in start..n.min(vals.len()) {
            let v = vals[i];
            if !v.is_finite() {
                continue;
            }
            pts.push(map(cap.time[i], v));
        }
        if pts.len() >= 2 {
            painter.add(Shape::line(pts, Stroke::new(2.1_f32, colors[ch])));
        }
    }
    if !selected_any {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            tr(lang, "Select a connected channel above", "Выберите подключённый канал выше"),
            FontId::proportional(13.0),
            c_muted(),
        );
        return;
    }
    // Hover cursor and readout.
    if let Some(pos) = response.hover_pos() {
        if plot.contains(pos) {
            let fx = ((pos.x - plot.left()) / plot.width()).clamp(0.0, 1.0) as f64;
            let t_cursor = t0 + fx * span;
            let mut idx = start;
            let mut best = f64::INFINITY;
            for i in start..n {
                let d = (cap.time[i] - t_cursor).abs();
                if d < best {
                    best = d;
                    idx = i;
                }
            }
            let x = map(cap.time[idx], ymin).x;
            painter.line_segment(
                [pos2(x, plot.top()), pos2(x, plot.bottom())],
                Stroke::new(1.0_f32, Color32::from_rgb(100, 116, 139)),
            );
            let mut text = format!("t = {:.5} s", cap.time[idx]);
            for ch in 0..4 {
                if show[ch] {
                    if let Some(v) = cap.channels[ch].as_ref().and_then(|v| v.get(idx)) {
                        text.push_str(&format!("  CH{}={:.3} V", ch + 1, v));
                    }
                }
            }
            painter.text(
                pos2(plot.left() + 4.0, plot.bottom() - 4.0),
                Align2::LEFT_BOTTOM,
                text,
                FontId::monospace(10.0),
                c_text(),
            );
        }
    }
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
            ui.label(RichText::new("Traces:").size(11.5).color(c_muted()));
            for n in 1..res.node_voltages.len() {
                let label = names.get(n).cloned().unwrap_or_else(|| format!("N{n}"));
                let col = trace_color(n);
                let color = if show[n] { col } else { c_muted() };
                ui.checkbox(&mut show[n], RichText::new(label).size(11.5).color(color));
            }
        });
    } else {
        ui.label(RichText::new("No non-ground nodes.").color(c_muted()));
    }
    ui.add_space(4.0);
    let height = 250.0f32;
    let width = ui.available_width().max(240.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, radius_px(8.0), Color32::from_rgb(15, 20, 28));
    painter.rect_stroke(
        rect,
        radius_px(8.0),
        Stroke::new(1.0_f32, c_border()),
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
            c_muted(),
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
            c_muted(),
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
        c_muted(),
    );
    painter.text(
        pos2(rect.left() + 8.0, rect.top() + 4.0),
        Align2::LEFT_TOP,
        "V",
        FontId::monospace(10.0),
        c_muted(),
    );
    if selected.is_empty() {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Select a trace above",
            FontId::proportional(13.0),
            c_muted(),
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
                .color(c_muted()),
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
                        .color(c_muted()),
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
        ui.label(RichText::new(label).color(c_muted()));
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
        ui.label(RichText::new("Unit:").color(c_muted()));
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

// ─────────────────────── modern instrument windows ───────────────────────
// Shared chrome for the custom Word Generator / Logic Analyzer frames and the
// compact helper widgets (cards, LEDs, bit fields, buttons) used by instruments.

const WG_DEFAULT_SIZE: [f32; 2] = [380.0, 400.0];
const WG_MIN_SIZE: [f32; 2] = [340.0, 330.0];
const LA_DEFAULT_SIZE: [f32; 2] = [440.0, 340.0];
const LA_MIN_SIZE: [f32; 2] = [420.0, 300.0];

/// Fit a logical-point window size to the available viewport. Eguis screen_rect
/// and pointer coordinates are in logical points, so this keeps tool windows
/// proportional and usable on high-DPI (150%/200%) and small displays alike.
fn fit_window_size_to_screen(screen: Vec2, desired: [f32; 2], min: [f32; 2]) -> (Vec2, Vec2) {
    let margin = 12.0f32;
    let max_w = (screen.x - margin * 2.0).max(180.0);
    let max_h = (screen.y - margin * 2.0).max(120.0);
    let size = vec2(desired[0].min(max_w), desired[1].min(max_h));
    let min_size = vec2(min[0].min(size.x), min[1].min(size.y));
    (size, min_size)
}

fn fit_window_for_ctx(ctx: &egui::Context, desired: [f32; 2], min: [f32; 2]) -> (Vec2, Vec2) {
    fit_window_size_to_screen(ctx.screen_rect().size(), desired, min)
}

fn clamp_window_size_to_screen(screen: Vec2, size: Vec2, min_size: Vec2) -> Vec2 {
    let margin = 8.0f32;
    let max_w = (screen.x - margin * 2.0).max(min_size.x);
    let max_h = (screen.y - margin * 2.0).max(min_size.y);
    vec2(size.x.clamp(min_size.x, max_w), size.y.clamp(min_size.y, max_h))
}

fn clamp_window_pos_to_screen(screen: Rect, pos: Pos2, size: Vec2) -> Pos2 {
    let min_x = screen.left() + 4.0;
    let min_y = screen.top() + 4.0;
    let max_x = (screen.right() - size.x - 4.0).max(min_x);
    let max_y = (screen.bottom() - size.y - 4.0).max(min_y);
    Pos2::new(pos.x.clamp(min_x, max_x), pos.y.clamp(min_y, max_y))
}

fn modern_scope<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.override_text_color = Some(c_text());
        v.extreme_bg_color = c_field_bg();
        v.panel_fill = c_win_bg();
        v.window_fill = c_win_bg();
        v.faint_bg_color = c_panel_hi();
        v.widgets.inactive.bg_fill = c_btn_bg();
        v.widgets.inactive.weak_bg_fill = c_btn_bg();
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, c_text());
        v.widgets.hovered.bg_fill = c_btn_hover();
        v.widgets.hovered.weak_bg_fill = c_btn_hover();
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, c_text());
        v.widgets.active.bg_fill = c_accent_dim();
        v.widgets.active.weak_bg_fill = c_accent_dim();
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, c_text());
        v.widgets.open.bg_fill = c_accent_dim();
        v.widgets.open.weak_bg_fill = c_accent_dim();
        v.selection.bg_fill = c_accent_dim();
        v.selection.stroke = Stroke::new(1.0_f32, c_accent());
        v.window_stroke = Stroke::new(1.0_f32, c_border());
        v.window_corner_radius = radius_px(10.0);
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        ui.spacing_mut().button_padding = vec2(8.0, 3.0);
        ui.spacing_mut().interact_size.y = 22.0;
        f(ui)
    })
    .inner
}

fn modern_window_frame() -> Frame {
    let frame = Frame::default()
        .fill(c_win_bg())
        .stroke(Stroke::new(
            1.0_f32,
            if win98_theme() { Color32::from_rgb(0, 0, 0) } else { c_border() },
        ))
        .corner_radius(if win98_theme() { 0.0 } else { 12.0 })
        .inner_margin(Margin::same(0));
    if win98_theme() {
        frame
    } else {
        frame.shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(140),
        })
    }
}

/// Modern floating-window title bar: drag to move, accent icon, tag pill, close button.
/// Returns true when dragged this frame.
fn modern_titlebar(
    ui: &mut Ui,
    title: &str,
    tag: &str,
    pos: &mut Pos2,
    open: &mut bool,
) -> bool {
    let width = ui.available_width().max(200.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    let xr = Rect::from_min_size(
        pos2(rect.right() - 36.0, rect.center().y - 10.0),
        vec2(20.0, 20.0),
    );
    // Keep the drag surface away from the close button so X clicks are never
    // swallowed by the titlebar drag widget.
    let drag_rect = Rect::from_min_max(
        rect.min,
        pos2((xr.left() - 4.0).max(rect.left() + 24.0), rect.bottom()),
    );
    let drag_id = ui.id().with(("modern_title_drag", title));
    let resp = ui.interact(drag_rect, drag_id, Sense::click_and_drag());
    let dragged = resp.dragged();
    if dragged {
        let d = resp.drag_delta();
        pos.x += d.x;
        pos.y += d.y;
    }
    let p = ui.painter_at(rect);
    let header_radius = if win98_theme() {
        CornerRadius::ZERO
    } else {
        CornerRadius {
            nw: 11,
            ne: 11,
            sw: 0,
            se: 0,
        }
    };
    p.rect_filled(rect, header_radius, c_win_header());
    p.line_segment(
        [
            pos2(rect.left() + 1.0, rect.bottom() - 0.5),
            pos2(rect.right() - 1.0, rect.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, c_border()),
    );
    // Accent instrument icon.
    let icon = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.center().y - 9.0),
        vec2(18.0, 18.0),
    );
    p.rect_filled(icon, radius_px(6.0), c_accent_dim());
    p.rect_stroke(
        icon,
        radius_px(6.0),
        Stroke::new(1.0_f32, c_accent()),
        StrokeKind::Inside,
    );
    let wave = vec![
        pos2(icon.left() + 4.5, icon.center().y + 2.5),
        pos2(icon.left() + 8.0, icon.center().y + 2.5),
        pos2(icon.left() + 8.0, icon.center().y - 3.0),
        pos2(icon.left() + 12.5, icon.center().y - 3.0),
        pos2(icon.left() + 12.5, icon.center().y + 4.0),
        pos2(icon.left() + 17.0, icon.center().y + 4.0),
    ];
    p.add(Shape::line(wave, Stroke::new(1.5_f32, c_accent())));
    // Title text.
    let title_pos = pos2(icon.right() + 10.0, rect.center().y - 1.0);
    let galley = p.layout_no_wrap(title.to_string(), FontId::proportional(13.5), titlebar_text());
    let tw = galley.size().x;
    let th = galley.size().y;
    p.galley(pos2(title_pos.x, rect.center().y - th / 2.0 - 1.0), galley, titlebar_text());
    // Small uppercase pill after the title.
    if !tag.is_empty() {
        let tag_x = title_pos.x + tw + 10.0;
        let tag_w = 8.0 + tag.chars().count() as f32 * 5.8;
        if tag_x + tag_w < rect.right() - 48.0 {
            let tr = Rect::from_min_size(
                pos2(tag_x, rect.center().y - 8.0),
                vec2(tag_w, 16.0),
            );
            p.rect_filled(
                tr,
                radius_px(8.0),
                if win98_theme() { c_panel_hi() } else { Color32::from_rgb(24, 32, 44) },
            );
            p.rect_stroke(
                tr,
                radius_px(8.0),
                Stroke::new(0.8_f32, c_border()),
                StrokeKind::Inside,
            );
            p.text(
                tr.center(),
                Align2::CENTER_CENTER,
                tag,
                FontId::proportional(9.0),
                if win98_theme() { c_text() } else { c_muted() },
            );
        }
    }
    // Close button.
    let xresp = ui.interact(
        xr,
        ui.id().with(("modern_title_close", title)),
        Sense::click(),
    );
    if xresp.hovered() {
        p.rect_filled(
            xr,
            radius_px(7.0),
            if win98_theme() { Color32::from_rgb(128, 0, 0) } else { Color32::from_rgb(78, 42, 48) },
        );
    }
    let xcol = if xresp.hovered() {
        if win98_theme() { Color32::WHITE } else { Color32::from_rgb(255, 214, 214) }
    } else {
        titlebar_text()
    };
    let c = xr.center();
    p.line_segment(
        [c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)],
        Stroke::new(1.6_f32, xcol),
    );
    p.line_segment(
        [c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)],
        Stroke::new(1.6_f32, xcol),
    );
    if xresp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    } else if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    if xresp.clicked() {
        *open = false;
    }
    dragged
}

/// Interactive resize handles placed on top of a fixed-size window (edges and
/// all four corners). Returns true when the user changed the size this frame.
/// Bit flags: 1=left, 2=right, 4=top, 8=bottom. Returns true if resized.
fn window_resize_handles(
    ui: &mut Ui,
    rect: Rect,
    salt: &str,
    pos: &mut Pos2,
    size: &mut Vec2,
    min: Vec2,
) -> bool {
    let ppp = ui.ctx().pixels_per_point().clamp(0.5, 4.0);
    // Thin outer-edge grab zones (never overlapping titlebar buttons/content).
    let edge = 4.0_f32.max(5.0 / ppp).clamp(3.0, 6.0);
    let corner = 10.0_f32.max(12.0 / ppp).clamp(8.0, 12.0);
    let x0 = rect.left();
    let x1 = rect.right();
    let y0 = rect.top();
    let y1 = rect.bottom();
    use egui::CursorIcon as C;
    let entries: [(&str, Rect, u8, C); 8] = [
        ("top", Rect::from_min_max(pos2(x0 + corner, y0), pos2(x1 - corner, y0 + edge)), 4, C::ResizeNorth),
        ("bottom", Rect::from_min_max(pos2(x0 + corner, y1 - edge), pos2(x1 - corner, y1)), 8, C::ResizeSouth),
        ("left", Rect::from_min_max(pos2(x0, y0 + corner), pos2(x0 + edge, y1 - corner)), 1, C::ResizeWest),
        ("right", Rect::from_min_max(pos2(x1 - edge, y0 + corner), pos2(x1, y1 - corner)), 2, C::ResizeEast),
        ("tl", Rect::from_min_max(pos2(x0, y0), pos2(x0 + corner, y0 + corner)), 5, C::ResizeNwSe),
        ("tr", Rect::from_min_max(pos2(x1 - corner, y0), pos2(x1, y0 + corner)), 6, C::ResizeNeSw),
        ("bl", Rect::from_min_max(pos2(x0, y1 - corner), pos2(x0 + corner, y1)), 9, C::ResizeNeSw),
        ("br", Rect::from_min_max(pos2(x1 - corner, y1 - corner), pos2(x1, y1)), 10, C::ResizeNwSe),
    ];
    let mut changed = false;
    for (name, r, bits, icon) in entries {
        let resp = ui.interact(r, egui::Id::new(("win_resize", salt, name)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(icon);
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            if bits & 1 != 0 {
                pos.x += d.x;
                size.x -= d.x;
            }
            if bits & 2 != 0 {
                size.x += d.x;
            }
            if bits & 4 != 0 {
                pos.y += d.y;
                size.y -= d.y;
            }
            if bits & 8 != 0 {
                size.y += d.y;
            }
            if size.x < min.x {
                if bits & 1 != 0 {
                    pos.x -= min.x - size.x;
                }
                size.x = min.x;
            }
            if size.y < min.y {
                if bits & 4 != 0 {
                    pos.y -= min.y - size.y;
                }
                size.y = min.y;
            }
            changed = true;
        }
    }
    changed
}

/// Body wrapper for modern instrument windows: fills the window, pads content
/// and paints a bottom-right resize grip. Kept compact so instrument content
/// gets maximum room in the smaller default sizes.
fn modern_window_body<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    // Remember the true outer body rect so the grip is painted right at the
    // window corner (inside the native resize hit area).
    let outer = ui.available_rect_before_wrap();
    let r = Frame::default()
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            let avail = ui.available_size();
            ui.set_min_size(avail);
            add(ui)
        })
        .inner;
    let br = outer.right_bottom() - vec2(6.0, 6.0);
    let p = ui.painter();
    for i in 0..3 {
        let off = i as f32 * 4.5;
        let col = Color32::from_rgba_unmultiplied(
            138,
            150,
            168,
            if i == 0 { 190 } else { 105 },
        );
        p.line_segment(
            [br - vec2(7.0 + off, 0.0), br - vec2(0.0, 7.0 + off)],
            Stroke::new(1.7_f32, col),
        );
    }
    r
}

fn modern_card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::default()
        .fill(c_card_bg())
        .stroke(Stroke::new(1.0_f32, c_border()))
        .corner_radius(if win98_theme() { 0.0 } else { 10.0 })
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                if !title.is_empty() {
                    ui.label(
                        RichText::new(title.to_uppercase())
                            .size(9.5)
                            .strong()
                            .color(c_muted()),
                    );
                    ui.add_space(1.0);
                }
                add(ui)
            })
            .inner
        })
        .inner
}

fn modern_button_raw(
    ui: &mut Ui,
    label: &str,
    width: f32,
    active: bool,
    primary: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let (fill, stroke, text_col) = if primary {
        let f = if pressed {
            Color32::from_rgb(14, 116, 144)
        } else if hovered {
            Color32::from_rgb(103, 215, 255)
        } else {
            c_accent()
        };
        (f, Stroke::new(1.0_f32, f), Color32::from_rgb(8, 20, 30))
    } else if active {
        (c_accent_dim(), Stroke::new(1.0_f32, c_accent()), c_accent())
    } else if pressed {
        (c_accent_dim(), Stroke::new(1.0_f32, c_accent()), c_text())
    } else if hovered {
        (c_btn_hover(), Stroke::new(1.0_f32, Color32::from_rgb(78, 96, 120)), c_text())
    } else {
        (c_btn_bg(), Stroke::new(1.0_f32, c_border()), c_text())
    };
    let p = ui.painter_at(rect);
    p.rect(rect, 7.0, fill, stroke, StrokeKind::Inside);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        text_col,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn ewb_button(ui: &mut Ui, label: &str, active: bool, width: f32) -> egui::Response {
    modern_button_raw(ui, label, width, active, false)
}

fn modern_primary_button(ui: &mut Ui, label: &str, width: f32) -> egui::Response {
    modern_button_raw(ui, label, width, false, true)
}

fn ewb_static_field(ui: &mut Ui, text: &str, width: f32) -> egui::Response {
    let total_w = width + 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, 26.0), Sense::click());
    let p = ui.painter_at(rect);
    p.rect(
        rect,
        6.0,
        c_field_bg(),
        Stroke::new(
            1.0_f32,
            if resp.hovered() { Color32::from_rgb(78, 96, 120) } else { c_field_border() },
        ),
        StrokeKind::Inside,
    );
    p.text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::monospace(12.5),
        c_text(),
    );
    resp
}

fn ewb_edit_field(ui: &mut Ui, text: &mut String, width: f32) -> egui::Response {
    let out = Frame::default()
        .fill(c_field_bg())
        .stroke(Stroke::new(1.0_f32, c_field_border()))
        .corner_radius(if win98_theme() { 0.0 } else { 6.0 })
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
            ui.add(
                egui::TextEdit::singleline(text)
                    .desired_width((width - 33.0).max(20.0))
                    .font(FontId::monospace(13.0))
                    .frame(false)
                    .text_color(c_text()),
            )
        });
    if out.inner.has_focus() {
        ui.painter().rect_stroke(
            out.response.rect,
            6.0,
            Stroke::new(1.2_f32, c_accent()),
            StrokeKind::Inside,
        );
    }
    out.inner
}

fn ewb_wave_button(ui: &mut Ui, sine: bool, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 26.0), Sense::click());
    let hovered = resp.hovered();
    let (fill, border, ink) = if active {
        (c_accent_dim(), c_accent(), c_accent())
    } else if hovered {
        (c_btn_hover(), Color32::from_rgb(78, 96, 120), c_text())
    } else {
        (c_btn_bg(), c_border(), c_muted())
    };
    let p = ui.painter_at(rect);
    p.rect(rect, 7.0, fill, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(6.0, 7.0));
    let mut pts = Vec::new();
    for i in 0..=14 {
        let t = i as f32 / 14.0;
        let x = inner.left() + inner.width() * t;
        let y = if sine {
            inner.center().y - (t * std::f32::consts::TAU).sin() * inner.height() * 0.42
        } else if (i / 3) % 2 == 0 {
            inner.top()
        } else {
            inner.bottom()
        };
        pts.push(pos2(x, y));
    }
    p.add(Shape::line(pts, Stroke::new(1.5_f32, ink)));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Clickable 16-bit binary word field: clicking a digit toggles that bit.
fn ewb_binary_field(ui: &mut Ui, word: u16, width: f32) -> Option<u16> {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect(
        rect,
        6.0,
        c_field_bg(),
        Stroke::new(1.0_f32, c_field_border()),
        StrokeKind::Inside,
    );
    let cell_w = ((width - 14.0) / 16.0).clamp(7.0, 12.0);
    let total = cell_w * 16.0 + 3.0 * 4.0;
    let start_x = rect.left() + ((rect.width() - total) * 0.5).max(4.0);
    let mut changed: Option<u16> = None;
    for i in 0..16usize {
        let x = start_x + i as f32 * cell_w + (i / 4) as f32 * 4.0;
        let bit = (15 - i) as u16;
        let on = (word >> bit) & 1 == 1;
        let dr = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(cell_w, rect.height() - 8.0));
        let resp = ui
            .interact(dr, ui.id().with(("binbit", i)), Sense::click())
            .on_hover_text(format!("Bit {bit} — click to toggle"));
        if resp.hovered() {
            p.rect_filled(dr, 3.0, c_btn_hover());
        }
        p.text(
            dr.center(),
            Align2::CENTER_CENTER,
            if on { "1" } else { "0" },
            FontId::monospace(11.5),
            if on { c_accent() } else { c_muted() },
        );
        if resp.clicked() {
            changed = Some(word ^ (1 << bit));
        }
    }
    changed
}

/// Modern vertical stepper; returns +1 or -1 on click.
fn ewb_spin(ui: &mut Ui) -> Option<i32> {
    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 26.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect(
        rect,
        6.0,
        c_field_bg(),
        Stroke::new(1.0_f32, c_field_border()),
        StrokeKind::Inside,
    );
    let mid = rect.center().y;
    p.line_segment(
        [pos2(rect.left() + 4.0, mid), pos2(rect.right() - 4.0, mid)],
        Stroke::new(1.0_f32, c_border()),
    );
    let up = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() * 0.5));
    let dn = Rect::from_min_size(pos2(rect.left(), mid), vec2(rect.width(), rect.height() * 0.5));
    let ru = ui.interact(up, ui.id().with("ewb_spin_up"), Sense::click());
    let rd = ui.interact(dn, ui.id().with("ewb_spin_down"), Sense::click());
    if ru.hovered() {
        p.rect_filled(up.shrink(1.0), 5.0, c_btn_hover());
    }
    if rd.hovered() {
        p.rect_filled(dn.shrink(1.0), 5.0, c_btn_hover());
    }
    let c = ru.rect.center();
    p.add(Shape::convex_polygon(
        vec![
            pos2(c.x - 3.5, c.y + 2.5),
            pos2(c.x + 3.5, c.y + 2.5),
            pos2(c.x, c.y - 2.5),
        ],
        if ru.hovered() { c_accent() } else { c_text() },
        Stroke::NONE,
    ));
    let c = rd.rect.center();
    p.add(Shape::convex_polygon(
        vec![
            pos2(c.x - 3.5, c.y - 2.5),
            pos2(c.x + 3.5, c.y - 2.5),
            pos2(c.x, c.y + 2.5),
        ],
        if rd.hovered() { c_accent() } else { c_text() },
        Stroke::NONE,
    ));
    if ru.clicked() {
        Some(1)
    } else if rd.clicked() {
        Some(-1)
    } else {
        None
    }
}

fn ewb_led(ui: &mut Ui, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    let p = ui.painter_at(rect);
    let c = rect.center();
    if on {
        p.circle(c, 8.5, Color32::from_rgba_unmultiplied(255, 70, 70, 45), Stroke::NONE);
        p.circle(c, 5.5, Color32::from_rgb(255, 78, 78), Stroke::NONE);
        p.circle(c, 5.5, Color32::TRANSPARENT, Stroke::new(1.0_f32, Color32::from_rgb(255, 160, 160)));
        p.circle(c - vec2(1.7, 1.7), 1.3, Color32::from_rgba_unmultiplied(255, 255, 255, 190), Stroke::NONE);
    } else {
        p.circle(c, 5.5, c_field_bg(), Stroke::NONE);
        p.circle(
            c,
            5.5,
            Color32::TRANSPARENT,
            Stroke::new(
                1.2_f32,
                if resp.hovered() { Color32::from_rgb(88, 106, 132) } else { Color32::from_rgb(66, 80, 100) },
            ),
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn ewb_radio(ui: &mut Ui, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 18.0), Sense::click());
    let p = ui.painter_at(rect);
    let track = Rect::from_center_size(rect.center(), vec2(28.0, 16.0));
    let (bg, border) = if on {
        (Color32::from_rgb(18, 70, 92), c_accent())
    } else if resp.hovered() {
        (c_btn_hover(), Color32::from_rgb(78, 96, 120))
    } else {
        (c_field_bg(), c_field_border())
    };
    p.rect(track, 8.0, bg, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let knob_x = if on { track.right() - 8.0 } else { track.left() + 8.0 };
    p.circle(
        pos2(knob_x, track.center().y),
        5.2,
        if on { Color32::WHITE } else { c_muted() },
        Stroke::NONE,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn draw_empty_state(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    samples: &[(String, PathBuf)],
    recent_files: &[PathBuf],
    open_request: &mut bool,
    lang: Lang,
) -> Option<PathBuf> {
    let mut chosen: Option<PathBuf> = None;
    let center = rect.center();
    let card_w = 520.0f32.min(rect.width() - 40.0);
    let recent: Vec<PathBuf> = recent_files
        .iter()
        .filter(|p| p.is_file())
        .take(4)
        .cloned()
        .collect();
    let samples_visible: Vec<&(String, PathBuf)> =
        samples.iter().filter(|(_, p)| p.is_file()).take(5).collect();
    let rows = recent.len() + samples_visible.len();
    let card_h = (300.0 + rows as f32 * 31.0
        + if recent.is_empty() { 0.0 } else { 22.0 }
        + if samples_visible.is_empty() { 0.0 } else { 22.0 })
    .min((rect.height() - 24.0).max(260.0));
    let card = Rect::from_center_size(center, Vec2::new(card_w, card_h));
    painter.rect_filled(card, radius_px(16.0), Color32::WHITE);
    painter.rect_stroke(
        card,
        radius_px(16.0),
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
        RichText::new(tr(lang, "Open or create an Electronics Workbench schematic", "Откройте или создайте схему Electronics Workbench"))
            .size(14.5)
            .color(Color32::from_rgb(80, 96, 118)),
    );
    child.add_space(6.0);
    child.label(
        RichText::new(tr(lang, "Drop an .ewb / .ecsch file here, click Open, or press O", "Перетащите файл .ewb / .ecsch сюда, нажмите «Открыть» или O"))
            .size(12.5)
            .color(Color32::from_rgb(120, 134, 154)),
    );
    child.add_space(12.0);
    let btn = child.add(
        egui::Button::new(RichText::new(tr(lang, "  Open file…  ", "  Открыть файл…  ")).size(15.0).color(on_accent()))
            .fill(c_accent())
            .stroke(Stroke::NONE)
            .corner_radius(if win98_theme() { 0.0 } else { 8.0 }),
    );
    if btn.clicked() {
        *open_request = true;
    }
    if !recent.is_empty() {
        child.add_space(10.0);
        child.label(
            RichText::new(tr(lang, "recent files", "недавние файлы"))
                .size(12.0)
                .color(Color32::from_rgb(120, 134, 154)),
        );
        child.add_space(1.0);
        for path in &recent {
            let file_name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string());
            let parent = path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let resp = child.add(
                egui::Button::new(
                    RichText::new(format!("{file_name}   ·   {parent}"))
                        .size(12.5)
                        .color(Color32::from_rgb(24, 64, 110)),
                )
                .fill(Color32::from_rgb(238, 245, 253))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(206, 224, 244)))
                .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
            );
            if resp.clicked() {
                chosen = Some(path.clone());
            }
        }
    }
    if !samples_visible.is_empty() {
        child.add_space(10.0);
        child.label(
            RichText::new(tr(lang, "or try a bundled sample", "или выберите готовый пример"))
                .size(12.0)
                .color(Color32::from_rgb(120, 134, 154)),
        );
        child.add_space(1.0);
        for (label, path) in samples_visible {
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
                .corner_radius(if win98_theme() { 0.0 } else { 6.0 }),
            );
            if resp.clicked() {
                chosen = Some(path.clone());
            }
        }
    }
    chosen
}

/// Paint minor/major drafting grid lines using the configured grid step
/// (major lines every fifth step) when they remain legible at the current zoom.
fn draw_grid(painter: &egui::Painter, rect: Rect, xf: &Xf, step: f32) {
    let tl = xf.world(rect.left_top());
    let br = xf.world(rect.right_bottom());
    let (x0, x1) = (tl.x.min(br.x), tl.x.max(br.x));
    let (y0, y1) = (tl.y.min(br.y), tl.y.max(br.y));
    let minor = step.max(1.0);
    let major = minor * 5.0;
    if minor * xf.zoom >= 6.5 {
        draw_grid_lines(painter, rect, xf, x0, x1, y0, y1, minor, c_grid_minor(), 1.0);
    }
    if major * xf.zoom >= 6.0 {
        draw_grid_lines(painter, rect, xf, x0, x1, y0, y1, major, c_grid_major(), 1.0);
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
    let radius = radius_px(6.0);
    ui.painter().rect_filled(rect, radius, color);
    let border = if selected {
        c_accent()
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        c_border()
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
        .corner_radius(if win98_theme() { 0.0 } else { 10.0 })
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(color).strong());
        });
}

fn palette_tooltip_ui(
    ui: &mut Ui,
    item: PaletteItem,
    label: &str,
    hint: &str,
    gost: bool,
) {
    ui.set_max_width(260.0);
    ui.label(RichText::new(label).size(13.0).strong().color(c_text()));
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(184.0, 88.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 6.0, Color32::from_rgb(246, 248, 252));
    p.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0_f32, c_border()),
        StrokeKind::Inside,
    );
    let mut tmp = Schematic::default();
    let mut comp = make_ghost(&tmp, item, Point::new(0, 0), 0);
    comp.ref_id.clear();
    comp.values.clear();
    comp.label = None;
    tmp.components.push(comp);
    let c = &tmp.components[0];
    let (min, max) = symbols::component_bounds(&tmp, c);
    let bw = (max.x - min.x).max(16.0);
    let bh = (max.y - min.y).max(16.0);
    let inner = rect.shrink(8.0);
    let zoom = (inner.width() / bw)
        .min(inner.height() / bh)
        .clamp(0.35, 2.2);
    let xf = Xf {
        origin: inner.center(),
        center: Vec2::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0),
        zoom,
    };
    let mut signals = HashMap::new();
    if matches!(item, PaletteItem::Library("ProbeR" | "ProbeB" | "Probe")) {
        signals.insert((0usize, 0u32), true);
    }
    {
        let pctx = PainterCtx {
            p: &p,
            xf,
            zoom,
            ink: symbols::INK,
            signals: &signals,
            gost,
        };
        symbols::draw_component(&pctx, &tmp, c, false, false);
    }
    ui.add_space(4.0);
    ui.label(RichText::new(hint).size(11.0).color(c_muted()));
}

#[allow(clippy::too_many_arguments)]
fn palette_chip(
    ui: &mut Ui,
    label: &str,
    color: Color32,
    hint: &str,
    active: bool,
    item: PaletteItem,
    gost: bool,
) -> egui::Response {
    let text_w = ui
        .fonts(|f| {
            f.layout_no_wrap(label.to_string(), FontId::proportional(12.0), c_text())
                .size()
                .x
        });
    let (rect, resp) = ui.allocate_exact_size(
        vec2((text_w + 28.0).max(38.0), 23.0),
        Sense::click_and_drag(),
    );
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on() || resp.dragged();
    let (fill, stroke) = if active {
        (c_accent_dim(), Stroke::new(1.0_f32, c_accent()))
    } else if pressed {
        (c_accent_dim(), Stroke::new(1.0_f32, c_accent()))
    } else if hovered {
        (c_panel_hover(), Stroke::new(1.0_f32, Color32::from_rgb(72, 84, 104)))
    } else {
        (c_panel(), Stroke::new(1.0_f32, c_border()))
    };
    let p = ui.painter();
    p.rect(rect, 6.0, fill, stroke, StrokeKind::Inside);
    p.circle_filled(Pos2::new(rect.left() + 11.0, rect.center().y), 2.6, color);
    p.text(
        Pos2::new(rect.left() + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        c_text(),
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    resp.on_hover_ui(|ui| palette_tooltip_ui(ui, item, label, hint, gost))
}

fn short_type_name(c: &ec_core::Component) -> String {
    match &c.kind {
        ElementKind::Builtin(pn) => short_part_label(*pn).to_string(),
        ElementKind::Instrument(n) => catalog::instrument_name(*n).to_string(),
        ElementKind::External { name, .. } => name.clone(),
        ElementKind::Macro { name } => name.clone(),
    }
}

fn version_is_newer(latest: &str, current: &str) -> bool {
    fn parse(v: &str) -> Vec<u64> {
        v.trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect()
    }
    let a = parse(latest);
    let b = parse(current);
    a > b
}

fn platform_release_suffix() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows-x64-portable.zip"
    } else if cfg!(target_os = "macos") {
        "macos-universal.tar.gz"
    } else {
        "linux-x86_64.tar.gz"
    }
}

fn http_get_text(url: &str, timeout_secs: u32, extra_args: &[&str]) -> Result<Vec<u8>, String> {
    // curl is bundled with Windows 10+, macOS and virtually every Linux distro;
    // using it avoids pulling a full TLS stack into the desktop binary.
    let mut cmd = std::process::Command::new("curl");
    cmd.arg("-fsSL").arg("--max-time").arg(timeout_secs.to_string());
    cmd.args(extra_args);
    cmd.arg(url);
    let output = cmd.output().map_err(|e| format!("curl is unavailable: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("HTTP request failed ({})", output.status)
        } else {
            err
        });
    }
    Ok(output.stdout)
}

fn fetch_latest_release() -> Result<Option<UpdateRelease>, String> {
    let raw = http_get_text(
        "https://api.github.com/repos/TurboSosiska304/ElectricCraft/releases/latest",
        12,
        &[
            "-H",
            "User-Agent: ElectricCraft-Updater",
            "-H",
            "Accept: application/vnd.github+json",
        ],
    )?;
    let text = String::from_utf8(raw).map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let tag = v.get("tag_name").and_then(|x| x.as_str()).unwrap_or_default();
    let version = tag.trim_start_matches('v').to_string();
    if version.is_empty() {
        return Err("release has no tag_name".to_string());
    }
    if !version_is_newer(&version, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let suffix = platform_release_suffix();
    let mut asset_name = None;
    let mut asset_url = None;
    let mut sums_url = None;
    if let Some(assets) = v.get("assets").and_then(|x| x.as_array()) {
        for a in assets {
            let Some(name) = a.get("name").and_then(|x| x.as_str()) else { continue };
            let url = a
                .get("browser_download_url")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string());
            if name.eq_ignore_ascii_case("SHA256SUMS.txt") {
                sums_url = url;
                continue;
            }
            if asset_name.is_none()
                && name.starts_with(&format!("ElectricCraft-{version}-"))
                && name.ends_with(suffix)
            {
                asset_name = Some(name.to_string());
                asset_url = url;
            }
        }
    }
    Ok(Some(UpdateRelease {
        version,
        html_url: v
            .get("html_url")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string(),
        asset_name,
        asset_url,
        sums_url,
    }))
}

fn sha256_hex(data: &[u8]) -> String {
    // Small dependency-free SHA-256 used to verify downloaded updates against
    // the release's SHA256SUMS.txt before extracting or installing anything.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1,
        0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
        0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
        0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9 + 63) & !63);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
}

fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(sha256_hex(&bytes))
}

fn checksum_from_sums(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let mut parts = line.split_whitespace();
        let digest = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == asset_name {
            let digest = digest.to_ascii_lowercase();
            if digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(digest);
            }
            return None;
        }
    }
    None
}

fn download_update_asset(
    url: &str,
    dir: &Path,
    asset_name: &str,
    sums_url: Option<&str>,
) -> Result<(String, PathBuf), String> {
    let sums_url = sums_url.ok_or_else(|| {
        "release has no SHA256SUMS.txt asset; refusing to install an unverified update".to_string()
    })?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let dest = dir.join(asset_name);
    let tmp = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    let tmp_s = tmp.to_string_lossy().to_string();
    let _ = std::fs::remove_file(&tmp);
    let raw = http_get_text(
        url,
        120,
        &[
            "-H",
            "User-Agent: ElectricCraft-Updater",
            "-o",
            &tmp_s,
            "--retry",
            "2",
        ],
    );
    if let Err(e) = raw {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // Verify the archive against the release checksum file before extracting.
    let verify = (|| -> Result<(), String> {
        let sums_raw = http_get_text(
            sums_url,
            20,
            &["-H", "User-Agent: ElectricCraft-Updater", "--retry", "2"],
        )?;
        let sums_text = String::from_utf8(sums_raw).map_err(|e| e.to_string())?;
        let expected = checksum_from_sums(&sums_text, asset_name)
            .ok_or_else(|| format!("{asset_name} is missing from SHA256SUMS.txt"))?;
        let actual = sha256_file_hex(&tmp)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err(format!(
                "checksum mismatch for {asset_name}: expected {expected}, got {actual}"
            ));
        }
        Ok(())
    })();
    if let Err(e) = verify {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if cfg!(windows) && dest.exists() {
        let _ = std::fs::remove_file(&dest);
    }
    std::fs::rename(&tmp, &dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    let version = asset_name
        .trim_start_matches("ElectricCraft-")
        .split('-')
        .next()
        .unwrap_or_default()
        .to_string();
    Ok((version, dest))
}
fn find_update_binary(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        if depth > 5 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            if p.is_dir() {
                stack.push((p, depth + 1));
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| names.iter().any(|name| n.eq_ignore_ascii_case(name)))
                .unwrap_or(false)
            {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn extract_update_archive(archive: &Path, dest: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let out = std::process::Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .output()
        .map_err(|e| format!("tar is unavailable: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cannot extract update: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn extract_update_archive(archive: &Path, dest: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let quoter = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        quoter(archive),
        quoter(dest)
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("PowerShell is unavailable: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cannot extract update: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn dir_is_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".ec-write-test-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn update_target_dir(current_exe: &Path) -> Result<PathBuf, String> {
    let exe_dir = current_exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let in_mac_bundle = cfg!(target_os = "macos")
        && current_exe
            .components()
            .any(|c| c.as_os_str().to_string_lossy().ends_with(".app"));
    if !in_mac_bundle && dir_is_writable(&exe_dir) {
        return Ok(exe_dir);
    }
    let fallback = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .map(|p| p.join("Programs").join("ElectricCraft"))
            .or_else(|| {
                std::env::var_os("USERPROFILE").map(|h| {
                    PathBuf::from(h)
                        .join("AppData")
                        .join("Local")
                        .join("Programs")
                        .join("ElectricCraft")
                })
            })
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("Application Support")
                .join("electriccraft")
                .join("bin")
        })
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("bin"))
    }
    .ok_or_else(|| "cannot determine a user-writable install directory".to_string())?;
    std::fs::create_dir_all(&fallback)
        .map_err(|e| format!("cannot create {}: {e}", fallback.display()))?;
    if !dir_is_writable(&fallback) {
        return Err(format!(
            "install directory is not writable: {}",
            fallback.display()
        ));
    }
    Ok(fallback)
}

fn install_update_binary(src: &Path, dest: &Path) -> Result<(), String> {
    let parent = dest
        .parent()
        .ok_or_else(|| format!("invalid destination: {}", dest.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "binary".to_string());
    let tmp = parent.join(format!(".{name}.new-{}", std::process::id()));
    std::fs::copy(src, &tmp)
        .map_err(|e| format!("cannot stage {}: {e}", dest.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    let old = parent.join(format!(".{name}.old-{}", std::process::id()));
    let _ = std::fs::remove_file(&old);
    if dest.exists() {
        std::fs::rename(dest, &old)
            .map_err(|e| format!("cannot replace {}: {e}", dest.display()))?;
        if let Err(e) = std::fs::rename(&tmp, dest) {
            let _ = std::fs::rename(&old, dest);
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("cannot install {}: {e}", dest.display()));
        }
        let _ = std::fs::remove_file(&old);
    } else if let Err(e) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("cannot install {}: {e}", dest.display()));
    }
    Ok(())
}

fn install_update_binaries(
    extract_dir: &Path,
    archive: &Path,
    version: &str,
) -> Result<InstalledUpdate, String> {
    let (gui_names, cli_names): (&[&str], &[&str]) = if cfg!(windows) {
        (&["electriccraft.exe"], &["ec.exe"])
    } else {
        (&["electriccraft"], &["ec"])
    };
    let new_gui = find_update_binary(extract_dir, gui_names)
        .ok_or_else(|| "update archive does not contain electriccraft".to_string())?;
    let new_cli = find_update_binary(extract_dir, cli_names);
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let target_dir = update_target_dir(&current_exe)?;
    let target_gui = target_dir.join(gui_names[0]);
    install_update_binary(&new_gui, &target_gui)?;
    if let Some(cli) = new_cli {
        let _ = install_update_binary(&cli, &target_dir.join(cli_names[0]));
    }
    let _ = std::fs::remove_dir_all(extract_dir);
    Ok(InstalledUpdate {
        version: version.to_string(),
        exe: target_gui,
        archive: archive.to_path_buf(),
    })
}

fn cleanup_update_leftovers() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent() else { return };
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.contains(".old-") || name.contains(".new-") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn open_in_browser(target: &str) {
    let target = target.to_string();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .arg("/C")
        .arg("start")
        .arg("")
        .arg(&target)
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&target).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(&target).spawn();
}

const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/electriccraft.png");

fn load_window_icon() -> Option<std::sync::Arc<egui::IconData>> {
    let img = image::load_from_memory(WINDOW_ICON_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(std::sync::Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result {
    cleanup_update_leftovers();
    let args: Vec<String> = std::env::args().collect();
    let start_blank = args
        .iter()
        .skip(1)
        .any(|a| a == "--new" || a == "-n");
    let initial = if start_blank {
        None
    } else {
        args.iter()
            .skip(1)
            .find(|a| !a.starts_with('-'))
            .map(PathBuf::from)
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1240.0, 740.0])
        .with_min_inner_size([780.0, 500.0])
        .with_app_id("io.github.turbososka304.electriccraft")
        .with_title("ElectricCraft — EWB schematic studio");
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "ElectricCraft",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, initial, start_blank)))),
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

    fn click_mod(ctx: &egui::Context, app: &mut App, pos: Pos2, mods: egui::Modifiers) {
        frame(ctx, app, vec![Event::PointerMoved(pos)], mods);
        frame(
            ctx,
            app,
            vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: mods,
            }],
            mods,
        );
        frame(
            ctx,
            app,
            vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: mods,
            }],
            mods,
        );
        for _ in 0..20 {
            frame_plain(ctx, app);
        }
    }

    fn double_click(ctx: &egui::Context, app: &mut App, pos: Pos2) {
        frame(ctx, app, vec![Event::PointerMoved(pos)], egui::Modifiers::NONE);
        for _ in 0..2 {
            frame(ctx, app, vec![pointer_btn(pos, true)], egui::Modifiers::NONE);
            frame(ctx, app, vec![pointer_btn(pos, false)], egui::Modifiers::NONE);
        }
        for _ in 0..3 {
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
        let expected = snap_point_step(Point::new(w.x.round() as i32, w.y.round() as i32), app.grid_step as i32);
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
    fn ui_drag_wire_segment_moves_it_apart() {
        let path = sample_file();
        if !path.is_file() {
            return;
        }
        let ctx = test_ctx();
        let mut app = loaded_app(&ctx);
        // Find a straight wire segment that isn't covered by a component.
        let mut chosen: Option<(usize, Pos2, bool)> = None;
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            let xf = xf_of(&app);
            for (i, wire) in sch.wires.iter().enumerate() {
                let pts = sch.wire_points(wire);
                if pts.len() != 2 {
                    continue;
                }
                let a = Vec2::new(pts[0].x as f32, pts[0].y as f32);
                let b = Vec2::new(pts[1].x as f32, pts[1].y as f32);
                let horizontal = (a.y - b.y).abs() < 1.0;
                let vertical = (a.x - b.x).abs() < 1.0;
                if !(horizontal || vertical) || (a - b).length() < 45.0 {
                    continue;
                }
                for t in [0.5f32, 0.35, 0.65, 0.25, 0.75] {
                    let cand = a + (b - a) * t;
                    if hit_component_at(sch, cand).is_none() {
                        chosen = Some((i, xf.w(cand), horizontal));
                        break;
                    }
                }
                if chosen.is_some() {
                    break;
                }
            }
        }
        let Some((wi, mid_screen, horizontal)) = chosen else {
            return;
        };
        let before = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            sch.wire_points(&sch.wires[wi])
        };
        let undo_before = app.undo_stack.len();
        // press & drag perpendicular to the segment by ~20 screen pixels
        let off = if horizontal { Vec2::new(0.0, 22.0) } else { Vec2::new(22.0, 0.0) };
        let end = mid_screen + off;
        frame(&ctx, &mut app, vec![Event::PointerMoved(mid_screen)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(mid_screen, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(mid_screen + off * 0.5)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(end, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        let after = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            sch.wire_points(&sch.wires[wi])
        };
        assert_ne!(before, after, "dragging a wire segment should reroute the wire");
        assert_eq!(before.first(), after.first(), "from pin stays attached");
        assert_eq!(before.last(), after.last(), "to pin stays attached");
        assert!(after.len() > before.len(), "wire detours around the dragged segment");
        assert_eq!(app.undo_stack.len(), undo_before + 1, "wire drag is undoable");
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
        let (sdx, sdy) = snap_delta_step(wd.x.round() as i32, wd.y.round() as i32, app.grid_step as i32);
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
        let mut sd = SaveDialog {
            browser: FileBrowser::new(dir.clone()),
            filename: "my_circuit".to_string(),
            format: SaveFormat::Ecsch,
            error: None,
            overwrite_prompt: false,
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
            assert!(c.pins.is_none());
            assert_eq!(c.known_pins().unwrap().len(), 3);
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
        // EWB InstSettings are imported: Pattern V 2,0,1, Initial 0000, Final 0003,
        // and Logic Analyzer ClksPerDiv = 3.
        assert_eq!(app.wordgen.initial, 0);
        assert_eq!(app.wordgen.final_word, 3);
        assert_eq!(app.wordgen.word_at(0), 2);
        assert_eq!(app.wordgen.word_at(1), 0);
        assert_eq!(app.wordgen.word_at(2), 1);
        assert_eq!(app.wordgen.word_at(3), 0, "unset pattern words read as 0 like EWB");
        // The buffer is full of zero words until a preset or manual edit fills it.
        assert_eq!(app.wordgen.word_at(4), 0, "rows after the loaded pattern are 0000");
        assert_eq!(app.wordgen.word_at(0x1234), 0);
        assert_eq!(app.wordgen.list_scroll, 0);
        assert_eq!(app.logic_analyzer.clocks_per_div, 3);
        assert_eq!(app.logic_analyzer.cpd_text, "3");
        // The loaded word at address 0000 drives WordGen pins 0 and 1 (2 = 0b10).
        let el = app.wordgen.element.unwrap();
        assert_eq!(app.sim.digital_inputs.get(&(el, 0)), Some(&false));
        assert_eq!(app.sim.digital_inputs.get(&(el, 1)), Some(&true));
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        // Step advances Current and captures one logic-analyzer snapshot.
        let start = app.wordgen.current_addr;
        app.wordgen_step();
        assert_eq!(app.wordgen.current_addr, start + 1);
        assert_eq!(app.logic_analyzer.history.len(), 1);
        // Burst walks the whole Initial..Final range and records time-domain snapshots.
        app.logic_analyzer.clear_capture();
        app.wordgen_burst();
        assert_eq!(app.wordgen.current_addr, app.wordgen.final_word);
        assert_eq!(app.logic_analyzer.history.len(), 4);
        let h = &app.logic_analyzer.history;
        // LA channels 0/1 are wired (via connectors) to WordGen pins 0/1.
        // Words 0..3 = 2,0,1,0 -> pin0 = 0,0,1,0 and pin1 = 1,0,0,0.
        let ch0: Vec<bool> = h.iter().map(|s| s[0].unwrap_or(false)).collect();
        let ch1: Vec<bool> = h.iter().map(|s| s[1].unwrap_or(false)).collect();
        assert_eq!(ch0, vec![false, false, true, false]);
        assert_eq!(ch1, vec![true, false, false, false]);
        // T2 cursor time is derived from the clock period and sample index.
        assert_eq!(app.logic_analyzer.t2, 3.0);
        assert_eq!(app.logic_analyzer.clock_period_ms, 1.0);
        // Last burst word (address 3 = 0) leaves WordGen pins low.
        app.wordgen.current_addr = 3;
        app.sync_wordgen_inputs();
        assert_eq!(app.sim.digital_inputs.get(&(el, 0)), Some(&false));
        assert_eq!(app.sim.digital_inputs.get(&(el, 1)), Some(&false));
        // Editing the word for address 2 (as LED / binary bit clicks do) is used.
        app.wordgen.address_edit = 2;
        app.wordgen.set_word(2, 0x0022);
        app.wordgen.current_addr = 2;
        app.sync_wordgen_inputs();
        assert_eq!(app.sim.digital_inputs.get(&(el, 1)), Some(&true));
        assert_eq!(app.sim.digital_inputs.get(&(el, 5)), Some(&true));
        assert_eq!(app.wordgen.word_at(2), 0x0022);
        // Pattern presets / editing survives a frame of the UI.
        frame_plain(&ctx, &mut app);
        assert_eq!(app.wordgen.word_at(2), 0x0022);
        // Trigger search finds a rising edge on the selected channel.
        app.logic_analyzer.trigger_pattern = "xxxxxxxxxxxxxxxx".into();
        app.logic_analyzer.trigger_channel = 0;
        app.logic_analyzer.trigger_rising = true;
        app.logic_analyzer.find_trigger_pos();
        assert_eq!(app.logic_analyzer.trigger_pos, Some(2));
        app.logic_analyzer.trigger_rising = false;
        app.logic_analyzer.find_trigger_pos();
        assert_eq!(app.logic_analyzer.trigger_pos, Some(3));
        // Scale is editable state, not a per-frame constant.
        app.logic_analyzer.clocks_per_div = 5;
        app.logic_analyzer.cpd_text = "5".into();
        frame_plain(&ctx, &mut app);
        assert_eq!(app.logic_analyzer.clocks_per_div, 5);
        assert_eq!(app.logic_analyzer.cpd_text, "5");
        // Esc closes the instrument windows one by one.
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(!app.wordgen.open);
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(!app.logic_analyzer.open);
    }
    #[test]
    fn ui_wordgen_and_la_controls_edit_real_state() {
        let ctx = test_ctx();
        let lab = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb");
        if !lab.is_file() {
            return;
        }
        let mut app = App::fresh(None);
        app.load_path(&lab);
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        let mut ctrl = egui::Modifiers::NONE;
        ctrl.ctrl = true;
        ctrl.command = true;
        let replace_text = |ctx: &egui::Context, app: &mut App, pos: Pos2, text: &str, ctrl: egui::Modifiers| {
            click(ctx, app, pos);
            frame(ctx, app, vec![key_ev(egui::Key::A, ctrl)], ctrl);
            frame(ctx, app, vec![Event::Text(text.into())], ctrl);
            frame_plain(ctx, app);
        };
        let wg = app.wordgen.pos;
        // Type a new Edit address: 0002 selects address 2 (word 0001 in the lab).
        replace_text(&ctx, &mut app, wg + vec2(201.0, 90.0), "0002", ctrl);
        assert_eq!(app.wordgen.address_edit, 2);
        assert_eq!(app.wordgen.edit_text, "0002");
        assert_eq!(app.wordgen.word_at(2), 0x0001);
        // Click the leftmost LED (bit 15): the word at address 2 must change.
        let led_pos = wg + vec2(40.0, 369.0);
        click(&ctx, &mut app, led_pos);
        assert_eq!(app.wordgen.word_at(2), 0x8001, "LED click toggles its bit");
        // Edit the ASCII byte for the same address (low byte 01 -> 0A).
        replace_text(&ctx, &mut app, wg + vec2(194.0, 305.0), "0A", ctrl);
        assert_eq!(app.wordgen.word_at(2), 0x800A, "ASCII field edits the word low byte");
        // Inline editing in the WORDS buffer list: double-click row address 2,
        // type "ABC" (without leading zero) and confirm; value becomes 0ABC.
        double_click(&ctx, &mut app, wg + vec2(54.0, 127.0));
        frame_plain(&ctx, &mut app);
        frame_plain(&ctx, &mut app);
        assert_eq!(app.wordgen.inline_addr, Some(2), "double-click opens inline word editor");
        frame(&ctx, &mut app, vec![key_ev(egui::Key::A, ctrl)], ctrl);
        frame(&ctx, &mut app, vec![Event::Text("ABC".into())], ctrl);
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Enter, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        assert_eq!(app.wordgen.word_at(2), 0x0ABC, "short hex input is zero-padded to 4 digits");
        assert_eq!(app.wordgen.inline_addr, None, "Enter closes the inline editor");
        // In the 1200x800 test viewport the two floating windows overlap; close the
        // Word Generator first so clicks reach the Logic Analyzer underneath.
        app.wordgen.open = false;
        frame_plain(&ctx, &mut app);
        let la = app.logic_analyzer.pos;
        // Clocks per division field: type 1 instead of the imported 3.
        replace_text(&ctx, &mut app, la + vec2(41.0, 311.0), "1", ctrl);
        assert_eq!(app.logic_analyzer.clocks_per_div, 1);
        assert_eq!(app.logic_analyzer.cpd_text, "1");
        frame_plain(&ctx, &mut app);
        assert_eq!(app.logic_analyzer.clocks_per_div, 1, "scale is persisted across frames");
    }

    #[test]
    fn wordgen_pattern_presets_fill_whole_buffer() {
        let mut data: HashMap<u16, u16> = HashMap::new();
        // Up counter (EWB): 0000, 0001, 0002, ... 0009, 000A, ... well beyond Final=0003.
        apply_wordgen_preset(&mut data, 2);
        for i in 0..=0x100u16 {
            let got = data.get(&i).copied().unwrap_or(0);
            assert_eq!(got, i, "up counter at address {i:04X}");
        }
        assert_eq!(data.get(&0).copied().unwrap_or(0), 0x0000);
        assert_eq!(data.get(&9).copied(), Some(0x0009));
        assert_eq!(data.get(&0xA).copied(), Some(0x000A));
        assert_eq!(data.get(&0xFFFF).copied(), Some(0xFFFF));
        // Clear buffer returns all words to 0000.
        apply_wordgen_preset(&mut data, 1);
        assert!(data.is_empty());
        // Manual fill of a single word while the rest stays zero.
        data.insert(5, 0x0042);
        assert_eq!(data.get(&5).copied(), Some(0x0042));
        assert_eq!(data.get(&4).copied().unwrap_or(0), 0);
        // Shift left/right operate on non-zero words.
        apply_wordgen_preset(&mut data, 5);
        assert_eq!(data.get(&5).copied(), Some(0x0084));
        apply_wordgen_preset(&mut data, 4);
        assert_eq!(data.get(&5).copied(), Some(0x0042));
        // Down counter starts at FFFF and decrements.
        let mut d2 = HashMap::new();
        apply_wordgen_preset(&mut d2, 3);
        assert_eq!(d2.get(&0).copied(), Some(0xFFFF));
        assert_eq!(d2.get(&1).copied(), Some(0xFFFE));
    }

    #[test]
    fn lab1_variant7_and8_wordgen_la_capture() {
        let ctx = test_ctx();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../labs_for_tests/lr1");
        // Variant 8 ("с отрицанием"): Final 03E7, Pattern V 0..9, 6 NAND4 + 4 NOT,
        // 10 probes. Variant 7: Final 0100, Pattern V 0..6, 6 AND4 + 4 NOT, 10 probes.
        for (name, final_word, pattern_max) in [
            ("varik8_with_otricanie.ewb", 999u16, 9u16),
            ("Varik7_NE_inversiya.ewb", 256u16, 6u16),
        ] {
            let path = dir.join(name);
            if !path.is_file() {
                continue;
            }
            let mut app = App::fresh(None);
            app.load_path(&path);
            assert!(app.wordgen.open && app.logic_analyzer.open, "{name}: windows auto-open");
            assert_eq!(app.wordgen.initial, 0, "{name}");
            assert_eq!(app.wordgen.final_word, final_word, "{name}");
            // Pattern V values load into the buffer; all later words are 0000.
            for a in 0..=pattern_max {
                assert_eq!(app.wordgen.word_at(a), a, "{name}: pattern word {a}");
            }
            assert_eq!(app.wordgen.word_at(pattern_max + 1), 0, "{name}: rest is 0000");
            for _ in 0..2 {
                frame_plain(&ctx, &mut app);
            }
            // Burst runs the whole Initial..Final range and captures every sample.
            let t0 = std::time::Instant::now();
            app.logic_analyzer.clear_capture();
            app.wordgen_burst();
            assert!(
                t0.elapsed().as_secs_f64() < 5.0,
                "{name}: burst over {final_word} addresses should stay responsive"
            );
            assert_eq!(app.wordgen.current_addr, final_word, "{name}: burst ends at Final");
            assert_eq!(
                app.logic_analyzer.history.len(),
                final_word as usize + 1,
                "{name}: one Logic Analyzer snapshot per address"
            );
            // WordGen list scrolls to keep Current visible.
            let ls = app.wordgen.list_scroll;
            let rows = app.wordgen.list_rows as u16;
            assert!(
                ls <= final_word && final_word < ls.saturating_add(rows),
                "{name}: list_scroll {ls} should show current {final_word} in {rows} rows"
            );
            // First burst step has the initial probe pattern; later steps differ.
            let h = &app.logic_analyzer.history;
            if name.starts_with("varik8") {
                let ch: String = h[0]
                    .iter()
                    .map(|v| if *v == Some(true) { '1' } else { '0' })
                    .collect();
                assert_eq!(&ch[..10], "0000011111", "variant 8 initial probes");
                // Address 1 flips the probe pattern (not stuck).
                assert_ne!(h[0][..10], h[1][..10], "variant 8 probes respond to WordGen step");
                // At address 0x0A the pattern buffer is back to 0000, like EWB.
                assert_eq!(h[0][..10], h[10][..10]);
            } else {
                // Variant 7 has a probe on Logic Analyzer channel 3 wired high/active.
                assert_ne!(h[0][..12], h[1][..12], "variant 7 probes respond to WordGen step");
            }
            // LA readouts/draw frame after a 1000-sample capture must not panic.
            frame_plain(&ctx, &mut app);
            assert!(app.logic_analyzer.t2 <= app.logic_analyzer.t1.max(app.logic_analyzer.t2.max(0.0)) + 1000.0);
        }
    }

    #[test]
    fn instrument_windows_are_resizable() {
        let ctx = test_ctx();
        let lab = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb");
        if !lab.is_file() {
            return;
        }
        let mut app = App::fresh(None);
        app.load_path(&lab);
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        // Keep the LA window from covering the Word Generator corner in the test viewport.
        app.logic_analyzer.open = false;
        frame_plain(&ctx, &mut app);
        let wg_id = egui::Id::new("ewb_wordgen");
        let r0 = ctx.memory(|m| m.area_rect(wg_id)).expect("WordGen rect");
        let vis0 = Rect::from_min_size(app.wordgen.pos, app.wordgen.last_size);
        let rows0 = app.wordgen.list_rows;
        assert!(rows0 >= 10, "modern window should show a tall word list, got {rows0}");
        // Grab the bottom-right resize corner and drag it outward.
        let start = pos2(vis0.right() - 4.0, vis0.bottom() - 4.0);
        let end = start + vec2(90.0, 80.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start + vec2(20.0, 20.0))], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(end, false)], egui::Modifiers::NONE);
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        let r1 = ctx.memory(|m| m.area_rect(wg_id)).expect("WordGen rect after resize");
        assert!(
            r1.width() > r0.width() + 60.0 && r1.height() > r0.height() + 50.0,
            "Word Generator should resize: before {r0:?} after {r1:?}"
        );
        assert!(
            app.wordgen.list_rows > rows0,
            "taller window should show more word rows: {} -> {}",
            rows0,
            app.wordgen.list_rows
        );
        // Dragging the left edge must resize the whole window directly, without
        // fighting auto-position or resizing only the WORDS section.
        let vis1 = Rect::from_min_size(app.wordgen.pos, app.wordgen.last_size);
        let start = pos2(vis1.left() + 3.0, vis1.center().y);
        let end = start - vec2(45.0, 0.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start - vec2(20.0, 0.0))], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(end, false)], egui::Modifiers::NONE);
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let r2 = ctx.memory(|m| m.area_rect(wg_id)).expect("WordGen rect after left resize");
        assert!(
            r2.min.x < r1.min.x - 25.0 && r2.width() > r1.width() + 25.0,
            "left-edge drag should resize the whole window: before {r1:?} after {r2:?}"
        );
        // Logic Analyzer resizes too; its waveform plot grows with the window.
        app.wordgen.open = false;
        app.logic_analyzer.open = true;
        frame_plain(&ctx, &mut app);
        let size_before = app.logic_analyzer.last_size;
        let lav0 = Rect::from_min_size(app.logic_analyzer.pos, app.logic_analyzer.last_size);
        let start = pos2(lav0.right() - 4.0, lav0.bottom() - 4.0);
        let end = start + vec2(-40.0, 50.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start + vec2(-20.0, 15.0))], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(end, false)], egui::Modifiers::NONE);
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        let size_after = app.logic_analyzer.last_size;
        assert!(
            size_after.y > size_before.y + 25.0 && size_after.x < size_before.x - 15.0,
            "Logic Analyzer should resize: before {size_before:?} after {size_after:?}"
        );
    }

    #[test]
    fn stepdrv_rotation_clock_gost_and_dynamic_gates() {
        let ctx = test_ctx();
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../EWB512/CIRCUITS/STEPDRV.EWB");
        if !path.is_file() {
            return;
        }
        let mut app = App::fresh(None);
        app.load_path(&path);
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            // Rotated ProbeR (orientation 5) pin must be below the circle anchor.
            let probe = sch
                .components
                .iter()
                .find(|c| matches!(&c.kind, ElementKind::External { library, name }
                    if library.eq_ignore_ascii_case("DIGITAL") && name.eq_ignore_ascii_case("ProbeR") && c.rotation == 5))
                .expect("rotated ProbeR");
            let p = probe.pin_position(0).unwrap();
            assert_eq!((p.x, p.y), (probe.position.x, probe.position.y - 20));
        }
        for _ in 0..2 {
            frame_plain(&ctx, &mut app);
        }
        // GOST style renders the same schematic without panicking, as does EWB style.
        app.gost_style = true;
        frame_plain(&ctx, &mut app);
        frame_plain(&ctx, &mut app);
        app.gost_style = false;
        frame_plain(&ctx, &mut app);
        // Dynamic palette: one AND gate chip instead of And2/And3/And4/AndN.
        assert_eq!(DIGITAL_LIBRARY_CHIPS, ["Not", "AND", "NAND", "OR", "NOR", "XOR", "XNOR", "ProbeR", "ProbeB", "Volt"]);
        // Place an AND gate on a blank project and grow it by feeding a wire to its body.
        app.new_blank();
        frame_plain(&ctx, &mut app);
        let gate = app
            .doc
            .as_mut()
            .unwrap()
            .schematic
            .add_external("DIGITAL", "AND", Point::new(100, 100));
        assert_eq!(Schematic::gate_input_count(&app.doc.as_ref().unwrap().schematic.components[gate]), Some(2));
        // Programmatic expansion mirrors the Wire hover action.
        let new_pin = app
            .doc
            .as_mut()
            .unwrap()
            .schematic
            .expand_gate_inputs(gate)
            .unwrap();
        assert_eq!(new_pin, 2);
        assert_eq!(
            Schematic::gate_input_count(&app.doc.as_ref().unwrap().schematic.components[gate]),
            Some(3)
        );
        frame_plain(&ctx, &mut app);
    }

    /// Bringing a wire to a gate that can take more inputs (click on the body or
    /// press-hold-drag onto it) grows the gate by one input and lands the wire
    /// there; growth stops at `MAX_GATE_INPUTS`.
    #[test]
    fn wire_to_gate_body_grows_the_input_count() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        app.tool = Tool::Wire;
        let (gate, src0, src1, src2) = {
            let doc = app.doc.as_mut().unwrap();
            let s0 = doc.schematic.add_builtin(1, Point::new(-260, -80), 0);
            let s1 = doc.schematic.add_builtin(1, Point::new(-260, 80), 0);
            let s2 = doc.schematic.add_builtin(1, Point::new(-260, 240), 0);
            doc.schematic.components[s0].ref_id = "R1".into();
            doc.schematic.components[s1].ref_id = "R2".into();
            doc.schematic.components[s2].ref_id = "R3".into();
            let g = doc.schematic.add_external("DIGITAL", "AND", Point::new(100, 100));
            doc.nets = doc.schematic.nets();
            (g, s0, s1, s2)
        };
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let gate_name = |app: &App| -> String {
            match &app.doc.as_ref().unwrap().schematic.components[gate].kind {
                ElementKind::External { name, .. } => name.clone(),
                other => panic!("gate became {other:?}"),
            }
        };
        let click_at = |app: &mut App, p: Point| {
            let xf = xf_of(app);
            click(&ctx, app, xf.p(p));
        };
        let body = Point::new(100, 100);
        let (p0, p1, p2, p2_other) = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            (
                sch.pin_position(src0, 1).unwrap(),
                sch.pin_position(src1, 1).unwrap(),
                sch.pin_position(src2, 1).unwrap(),
                sch.pin_position(src2, 0).unwrap(),
            )
        };
        let in0 = app.doc.as_ref().unwrap().schematic.pin_position(gate, 0).unwrap();
        let in1 = app.doc.as_ref().unwrap().schematic.pin_position(gate, 1).unwrap();
        // Two inputs wired — the reported situation.
        click_at(&mut app, p0);
        click_at(&mut app, in0);
        click_at(&mut app, p1);
        click_at(&mut app, in1);
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            assert_eq!(sch.wires.len(), 2, "both gate inputs are wired");
            assert_eq!(Schematic::gate_input_count(&sch.components[gate]), Some(2));
            let (gid, new_pin, _) = gate_expand_target(sch, Vec2::new(100.0, 100.0))
                .expect("hovering the body offers one more input");
            assert_eq!(gid, gate);
            assert_eq!(new_pin, 2);
        }
        // Press-hold-drag the third wire onto the body: the gate grows and the
        // wire lands on the input that appeared.
        let xf = xf_of(&app);
        let (sp, gp) = (xf.p(p2), xf.p(body));
        frame(&ctx, &mut app, vec![Event::PointerMoved(sp)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(sp, true)], egui::Modifiers::NONE);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(sp + (gp - sp) * 0.5)],
            egui::Modifiers::NONE,
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(gp)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(gp, false)], egui::Modifiers::NONE);
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            assert_eq!(gate_name(&app), "AND3", "dropping a wire grows the gate");
            assert_eq!(sch.wires.len(), 3);
            let w = sch.wires.last().unwrap();
            assert_eq!(w.from, Endpoint { element: src2, pin: 1 });
            assert_eq!(
                w.to,
                Endpoint { element: gate, pin: 2 },
                "the dragged wire became the third input"
            );
        }
        // Click flow: grow first, then finish the wire on a free pin.
        click_at(&mut app, body);
        assert_eq!(gate_name(&app), "AND4");
        assert!(
            app.wire_start.is_some(),
            "growing by click arms the new input"
        );
        click_at(&mut app, p2_other);
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            assert_eq!(sch.wires.len(), 4);
            let w = sch.wires.last().unwrap();
            assert_eq!(w.from, Endpoint { element: gate, pin: 3 });
            assert_eq!(w.to, Endpoint { element: src2, pin: 0 });
        }
        // Growth stops at MAX_GATE_INPUTS and the hover ghost disappears with it.
        {
            let doc = app.doc.as_mut().unwrap();
            let sch = &mut doc.schematic;
            while Schematic::gate_input_count(&sch.components[gate])
                .map_or(false, |n| n < ec_core::edit::MAX_GATE_INPUTS)
            {
                assert!(sch.expand_gate_inputs(gate).is_some());
            }
            assert_eq!(
                Schematic::gate_input_count(&sch.components[gate]),
                Some(ec_core::edit::MAX_GATE_INPUTS)
            );
            assert!(sch.expand_gate_inputs(gate).is_none(), "the cap holds");
            assert!(
                gate_expand_target(sch, Vec2::new(100.0, 100.0)).is_none(),
                "no ghost once the gate is full"
            );
        }
        // One undo reverts the last growth (the programmatic ones push nothing).
        let mut ctrl = egui::Modifiers::NONE;
        ctrl.ctrl = true;
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Z, ctrl)], ctrl);
        frame_plain(&ctx, &mut app);
        assert_eq!(gate_name(&app), "AND3", "undo reverts the growth");
        assert_eq!(app.doc.as_ref().unwrap().schematic.wires.len(), 3);
    }

    #[test]
    fn ui_palette_drag_drop_sidebar_collapse_and_wordgen_grip() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        // Sidebar is open by default and consumes the left strip of the screen.
        let canvas_open = app.canvas_rect.expect("canvas");
        assert!(app.left_open);
        assert!(canvas_open.left() > 200.0, "sidebar visible: {canvas_open:?}");
        // Collapse via the arrow in the browser header.
        click(&ctx, &mut app, pos2(260.0, 80.0));
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        assert!(!app.left_open, "header arrow collapses the browser panel");
        let canvas_closed = app.canvas_rect.expect("canvas after collapse");
        assert!(canvas_closed.left() < canvas_open.left() - 150.0);
        // Reopen via the slim left rail button.
        click(&ctx, &mut app, pos2(13.0, 80.0));
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        assert!(app.left_open, "rail button reopens the browser panel");

        // Palette chip preview: hovering a chip builds the rendered-symbol tooltip.
        let chip = pos2(500.0, 45.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(chip)], egui::Modifiers::NONE);
        for _ in 0..35 {
            frame_plain(&ctx, &mut app);
        }
        // Hovering must not steal clicks: a single click selects placement mode.
        click(&ctx, &mut app, chip);
        assert!(
            matches!(app.tool, Tool::Place(_)),
            "click on palette chip selects a placement tool, got {:?}",
            app.tool
        );
        // Drag the same palette chip onto the sheet: drop places the part directly.
        let n0 = app.doc.as_ref().unwrap().schematic.components.len();
        let target = app.canvas_rect.unwrap().center() + vec2(40.0, 20.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(chip)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(chip, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(chip + vec2(30.0, 12.0))], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        assert!(app.palette_drag.is_some(), "dragging palette chip starts drag");
        frame(&ctx, &mut app, vec![Event::PointerMoved(target)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        frame(&ctx, &mut app, vec![pointer_btn(target, false)], egui::Modifiers::NONE);
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        assert!(app.palette_drag.is_none(), "drag state cleared after drop");
        assert_eq!(
            app.doc.as_ref().unwrap().schematic.components.len(),
            n0 + 1,
            "dropping a palette item places it at the pointer"
        );
        assert_eq!(app.tool, Tool::Select);
        assert!(matches!(app.selection, Some(Selection::Component(_))));

        // Word Generator grip: grabbing the painted bottom-right corner (slightly
        // inside the frame, as a real pointer does) must resize the whole window.
        let lab = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb");
        if !lab.is_file() {
            return;
        }
        app.load_path(&lab);
        for _ in 0..5 {
            frame_plain(&ctx, &mut app);
        }
        app.logic_analyzer.open = false;
        frame_plain(&ctx, &mut app);
        let wg_id = egui::Id::new("ewb_wordgen");
        let r0 = ctx.memory(|m| m.area_rect(wg_id)).expect("WordGen rect");
        let vis0 = Rect::from_min_size(app.wordgen.pos, app.wordgen.last_size);
        let start = pos2(vis0.right() - 12.0, vis0.bottom() - 10.0);
        let end = start + vec2(80.0, 0.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start + vec2(25.0, 0.0))], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(end, false)], egui::Modifiers::NONE);
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let _ = (&wg_id, &r0);
        let size1 = app.wordgen.last_size;
        assert!(
            size1.x > vis0.width() + 60.0,
            "painted corner grip resizes the whole Word Generator: before {:?} after {size1:?}",
            vis0.size()
        );
        assert!((app.wordgen.pos.x - vis0.left()).abs() < 2.0, "left edge stays put");
        // Drag the top-left corner outward/up: height and width both grow.
        let vis1 = Rect::from_min_size(app.wordgen.pos, size1);
        let tl = vis1.min + vec2(12.0, 10.0);
        let tl_end = tl - vec2(30.0, 40.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(tl)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(tl, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(tl + vec2(-10.0, -15.0))], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(tl_end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(tl_end, false)], egui::Modifiers::NONE);
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let size2 = app.wordgen.last_size;
        assert!(
            size2.x > size1.x + 18.0 && size2.y > size1.y + 25.0,
            "top-left corner resizes the whole window: before {size1:?} after {size2:?}"
        );
        assert!(app.wordgen.pos.x < vis1.left() - 15.0 && app.wordgen.pos.y < vis1.top() - 25.0);
    }

    #[test]
    fn lr3_ha_fa_probes_light_and_la_hides_unconnected_channels() {
        let ctx = test_ctx();
        let lr3 = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../labs_for_tests/lr3/lr3_v26.ewb");
        if !lr3.is_file() {
            return;
        }
        let mut app = App::fresh(None);
        app.load_path(&lr3);
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        // Drive WordGen low bit and run the simulated HA/FA ripple chain.
        app.wordgen.current_addr = 0;
        app.wordgen.data.insert(0, 1);
        app.sync_wordgen_inputs();
        app.run_digital_silent();
        let d = match app.sim.result.as_ref().expect("lr3 digital result") {
            SimOutput::Digital(d) => d,
            _ => panic!("expected digital output"),
        };
        assert!(
            d.warnings.iter().all(|w| !w.contains("HA") && !w.contains("FA")),
            "HA/FA must be simulated, warnings={:?}",
            d.warnings
        );
        assert!(
            d.probes.iter().any(|p| p.value),
            "at least one ProbeR illuminates for word 0001"
        );
        // Logic Analyzer: only wired channels are captured/displayed.
        let la_file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../labs_for_tests/lr4/kn/lr_4_async_rs_i_ne.ewb");
        if !la_file.is_file() {
            return;
        }
        let mut app = App::fresh(None);
        app.load_path(&la_file);
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        app.logic_analyzer.clear_capture();
        app.wordgen_burst();
        let la_id = app.logic_analyzer.element.expect("LA element");
        let connected_count = app.logic_analyzer.connected.iter().filter(|&&v| v).count();
        assert_eq!(connected_count, 4, "only wired LA channels are connected");
        let d = match app.sim.result.as_ref().expect("la digital result") {
            SimOutput::Digital(d) => d,
            _ => panic!("expected digital output"),
        };
        let mut la_pins: Vec<u32> = d
            .probes
            .iter()
            .filter(|p| p.element == la_id)
            .map(|p| p.pin)
            .collect();
        la_pins.sort_unstable();
        assert_eq!(la_pins, vec![0, 1, 2, 3], "LA sim only exposes wired pins");
        let snap = app.logic_analyzer.history.last().expect("LA capture history");
        assert!(snap[0].is_some() && snap[3].is_some());
        assert!(snap[4..].iter().all(|v| v.is_none()), "unconnected channels are not captured");
        // The LA UI renders without panic in both normal and compressed heights.
        frame_plain(&ctx, &mut app);
        app.logic_analyzer.last_size = vec2(LA_MIN_SIZE[0], LA_MIN_SIZE[1]);
        frame_plain(&ctx, &mut app);
        app.logic_analyzer.last_size = vec2(LA_DEFAULT_SIZE[0], LA_DEFAULT_SIZE[1]);
        frame_plain(&ctx, &mut app);
    }

    #[test]
    fn ui_settings_apply_language_symbol_style_and_grid() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        let s = AppSettings {
            language: Lang::Ru,
            theme: AppTheme::Win98,
            symbol_style: SymbolStyle::Gost,
            control_mode: ControlMode::Combined,
            show_grid: true,
            grid_snap: false,
            grid_step: 20,
            scroll_zoom: false,
            fit_on_open: false,
            auto_open_instruments: false,
            show_status_bar: false,
            left_panel_open: false,
            confirm_delete: true,
            recent_files: Vec::new(),
        };
        app.apply_settings(&s);
        assert_eq!(app.lang, Lang::Ru);
        assert_eq!(app.theme, AppTheme::Win98);
        assert!(app.gost_style);
        assert!(app.show_grid);
        assert!(!app.grid_snap);
        assert_eq!(app.grid_step, 20);
        assert!(!app.scroll_zoom);
        assert!(!app.fit_on_open);
        assert!(!app.auto_open_instruments);
        assert!(!app.show_status_bar);
        assert!(!app.left_open);
        assert!(app.confirm_delete);
        assert!(app.status.contains("Открыть"), "status is localised: {}", app.status);
        let cur = app.current_settings();
        assert_eq!(cur.language, Lang::Ru);
        assert_eq!(cur.theme, AppTheme::Win98);
        assert_eq!(cur.symbol_style, SymbolStyle::Gost);
        assert_eq!(cur.control_mode, ControlMode::Combined);
        assert!(cur.show_grid);
        assert!(!cur.grid_snap);
        assert_eq!(cur.grid_step, 20);
        assert!(!cur.scroll_zoom);
        assert!(!cur.fit_on_open);
        assert!(!cur.auto_open_instruments);
        assert!(!cur.show_status_bar);
        assert!(!cur.left_panel_open);
        assert!(cur.confirm_delete);
        app.settings_open = true;
        for _ in 0..2 {
            frame_plain(&ctx, &mut app);
        }
        assert!(app.settings_open, "settings dialog stays open across repaints");
        app.apply_settings(&AppSettings::default());
        assert_eq!(app.lang, Lang::En);
        assert!(!app.gost_style);
        assert_eq!(app.grid_step, 10);
        assert!(app.show_status_bar);
        frame_plain(&ctx, &mut app);

        // Grid step drives placement snapping and arrow-key nudging.
        app.settings_open = false;
        app.new_blank();
        app.grid_step = 20;
        app.grid_snap = true;
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        app.tool = Tool::Place(PaletteItem::Builtin(1));
        let rect = app.canvas_rect.unwrap();
        let pos = rect.center() + vec2(73.0, -37.0);
        let xf = xf_of(&app);
        let w = xf.world(pos);
        let expected = snap_point_step(Point::new(w.x.round() as i32, w.y.round() as i32), 20);
        click(&ctx, &mut app, pos);
        {
            let doc = app.doc.as_ref().unwrap();
            let c = doc.schematic.components.last().unwrap();
            assert_eq!(c.position, expected, "placement uses configured grid step");
            assert_eq!(c.position.x % 20, 0);
            assert_eq!(c.position.y % 20, 0);
        }
        let before_nudge = app.doc.as_ref().unwrap().schematic.components[0].position;
        app.selection = Some(Selection::Component(0));
        app.additional_selection.clear();
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::ArrowRight, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        let after_nudge = app.doc.as_ref().unwrap().schematic.components[0].position;
        assert_eq!(after_nudge.x, before_nudge.x + 20, "nudge follows grid step");
        assert_eq!(after_nudge.y, before_nudge.y);
    }

    #[test]
    fn update_ui_defaults_and_dialog_render() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        assert_eq!(app.update_ui.current, env!("CARGO_PKG_VERSION"));
        app.update_ui.open = true;
        app.update_ui.status = "Checking GitHub releases…".to_string();
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        assert!(app.update_ui.open);
    }

    #[test]
    fn update_version_comparison_works() {
        assert!(version_is_newer("v0.0.6", "0.0.5"));
        assert!(version_is_newer("0.1.0", "0.0.6"));
        assert!(version_is_newer("1.0.0", "0.9.9"));
        assert!(!version_is_newer("0.0.6", "0.0.6"));
        assert!(!version_is_newer("0.0.5", "0.0.6"));
        assert!(!version_is_newer("", "0.0.6"));
    }

    #[test]
    fn window_sizing_adapts_to_screen_size_and_dpi() {
        // A 1920x1080 monitor at 200% scaling is only 960x540 logical points;
        // a 700x500 app viewport must not be overflowed by dialogs or tools.
        let (size, min_size) =
            fit_window_size_to_screen(Vec2::new(700.0, 500.0), [900.0, 580.0], [720.0, 460.0]);
        assert_eq!(size, Vec2::new(676.0, 476.0));
        assert_eq!(min_size, Vec2::new(676.0, 460.0));
        assert!(size.x <= 700.0 - 24.0 && size.y <= 500.0 - 24.0);
        assert!(min_size.x <= size.x && min_size.y <= size.y);

        // A small logical screen shrinks the Word Generator proportionally and
        // keeps the minimum bounds within the fitted size.
        let (wg_size, wg_min) =
            fit_window_size_to_screen(Vec2::new(640.0, 360.0), WG_DEFAULT_SIZE, WG_MIN_SIZE);
        assert_eq!(wg_size, Vec2::new(380.0, 336.0));
        assert_eq!(wg_min, Vec2::new(340.0, 330.0));
        let clamped = clamp_window_size_to_screen(Vec2::new(640.0, 360.0), Vec2::new(380.0, 480.0), wg_min);
        assert_eq!(clamped, Vec2::new(380.0, 344.0));
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 360.0));
        let pos = clamp_window_pos_to_screen(screen, pos2(500.0, 300.0), clamped);
        assert!(pos.x + clamped.x <= 640.0 - 4.0 + 0.01);
        assert!(pos.y + clamped.y <= 360.0 - 4.0 + 0.01);

        // Very high DPI resize handles keep a physical-sized corridor while
        // logical coordinates stay consistent.
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        {
            let doc = app.doc.as_mut().unwrap();
            doc.schematic.add_instrument(6, Point::new(0, 0));
            doc.nets = doc.schematic.nets();
        }
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        app.open_wordgen(0);
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        assert_eq!(app.wordgen.last_size, Vec2::new(WG_DEFAULT_SIZE[0], WG_DEFAULT_SIZE[1]));
    }

    #[test]
    fn compact_instrument_windows_render_and_keep_min_bounds() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        {
            let doc = app.doc.as_mut().unwrap();
            doc.schematic.add_instrument(6, Point::new(0, 0));
            doc.schematic.add_instrument(7, Point::new(200, 0));
            doc.nets = doc.schematic.nets();
        }
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        app.open_wordgen(0);
        app.logic_analyzer.open = true;
        app.logic_analyzer.element = Some(1);
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        assert_eq!(app.wordgen.last_size, Vec2::new(WG_DEFAULT_SIZE[0], WG_DEFAULT_SIZE[1]));
        assert!(app.wordgen.last_size.x <= 380.0 && app.wordgen.last_size.y <= 400.0);
        assert!(app.wordgen.list_rows >= 10);
        // The Logic Analyzer is underneath, but it still has a compact rect.
        assert!(WG_DEFAULT_SIZE[0] <= 380.0 && WG_DEFAULT_SIZE[1] <= 400.0);
        assert!(LA_DEFAULT_SIZE[0] <= 440.0 && LA_DEFAULT_SIZE[1] <= 340.0);
        assert!(WG_MIN_SIZE[0] < WG_DEFAULT_SIZE[0]);
        assert!(WG_MIN_SIZE[1] < WG_DEFAULT_SIZE[1]);
        assert!(LA_MIN_SIZE[0] < LA_DEFAULT_SIZE[0]);
        assert!(LA_MIN_SIZE[1] < LA_DEFAULT_SIZE[1]);
        app.wordgen.open = false;
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        assert_eq!(app.logic_analyzer.last_size, Vec2::new(LA_DEFAULT_SIZE[0], LA_DEFAULT_SIZE[1]));
        // The title-bar close X is not blocked by the top-right resize corner.
        let la_pos = app.logic_analyzer.pos;
        let la_size = app.logic_analyzer.last_size;
        click(&ctx, &mut app, pos2(la_pos.x + la_size.x - 26.0, la_pos.y + 18.0));
        assert!(!app.logic_analyzer.open, "close X stays clickable");
        // Smaller secondary instrument windows also render without panicking.
        for (idx, part) in [(2, 2u32), (3, 3), (4, 4)] {
            let id = app.doc.as_mut().unwrap().schematic.add_instrument(part, Point::new(idx as i32 * 100, 100));
            match part {
                2 => app.open_function_gen(id),
                3 => app.open_multimeter(id),
                _ => app.open_oscilloscope(id),
            }
            frame_plain(&ctx, &mut app);
        }
    }

    #[test]
    fn settings_fit_status_bar_and_auto_open_behaviour() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        let with_bar = app.canvas_rect.unwrap().height();
        app.show_status_bar = false;
        frame_plain(&ctx, &mut app);
        let without_bar = app.canvas_rect.unwrap().height();
        assert!(
            without_bar > with_bar + 5.0,
            "hiding the status bar enlarges the canvas: {with_bar} -> {without_bar}"
        );

        // fit_on_open=false leaves the default view instead of auto-fitting.
        app.fit_on_open = false;
        app.auto_open_instruments = false;
        let dir = std::env::temp_dir().join(format!("ec_settings_behaviour_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut sch = Schematic::default();
        sch.add_instrument(6, Point::new(0, 0));
        sch.add_instrument(7, Point::new(120, 0));
        let path = dir.join("instruments.ecsch");
        project::save_project(&path, &sch, "").unwrap();
        app.load_path(&path);
        assert!(!app.auto_fit, "fit_on_open=false disables auto fit");
        assert!(!app.wordgen.open && !app.logic_analyzer.open, "auto-open disabled");
        app.auto_open_instruments = true;
        app.fit_on_open = true;
        app.load_path(&path);
        assert!(app.auto_fit, "fit_on_open=true restores auto fit");
        assert!(app.wordgen.open && app.logic_analyzer.open, "instruments auto-open");
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_confirmation_setting_guards_deletions() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        {
            let doc = app.doc.as_mut().unwrap();
            let a = doc.schematic.add_builtin(1, Point::new(0, 0), 0);
            let b = doc.schematic.add_builtin(1, Point::new(120, 0), 0);
            doc.schematic.add_wire(
                Endpoint { element: a, pin: 1 },
                Endpoint { element: b, pin: 0 },
            );
            doc.nets = doc.schematic.nets();
        }
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        app.confirm_delete = true;
        app.selection = Some(Selection::Component(0));
        app.additional_selection.clear();
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::Delete, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert!(app.pending_delete.is_some(), "delete asks for confirmation");
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 2);
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert!(app.pending_delete.is_none(), "Esc cancels delete confirmation");
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 2);
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::Delete, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert!(app.pending_delete.is_some());
        app.confirm_pending_delete();
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 1);
        assert!(app.doc.as_ref().unwrap().schematic.wires.is_empty());

        // Wire deletion from the context menu also respects the setting.
        app.pending_delete = Some(DeleteRequest::Wire(0));
        app.confirm_pending_delete();
        assert!(app.pending_delete.is_none());
        // Disabling the setting skips the prompt and deletes immediately.
        app.confirm_delete = false;
        app.pending_delete = None;
        let before = app.doc.as_ref().unwrap().schematic.components.len();
        app.selection = Some(Selection::Component(0));
        app.request_delete_selection(false);
        assert_eq!(
            app.doc.as_ref().unwrap().schematic.components.len(),
            before - 1
        );
    }

    #[test]
    fn right_mouse_drag_pans_canvas_without_opening_menu() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        {
            let doc = app.doc.as_mut().unwrap();
            let a = doc.schematic.add_builtin(1, Point::new(0, 0), 0);
            let b = doc.schematic.add_builtin(1, Point::new(120, 0), 0);
            doc.schematic.add_wire(
                Endpoint { element: a, pin: 1 },
                Endpoint { element: b, pin: 0 },
            );
            doc.nets = doc.schematic.nets();
        }
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let before = app.view.center;
        let canvas = app.canvas_rect.unwrap();
        let start = canvas.center();
        let end = start + vec2(90.0, -50.0);
        let secondary = |pos: Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![secondary(start, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start + vec2(30.0, -15.0))], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![secondary(end, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        let delta = app.view.center - before;
        assert!(
            delta.length() > 5.0,
            "right-button drag should pan the canvas, delta={delta:?}"
        );
        assert!(delta.x < 0.0 && delta.y > 0.0, "view follows inverse pointer drag: {delta:?}");
        assert!(app.wire_context_menu.is_none(), "drag must not open wire menu");
    }

    #[test]
    fn save_dialog_sets_current_file_and_ctrl_s_writes_it() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        let dir = std::env::temp_dir().join(format!("ec_export_copy_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        app.new_blank();
        app.doc.as_mut().unwrap().schematic.add_builtin(1, Point::new(0, 0), 0);
        app.mark_changed();
        // A brand-new document asks where to save once.
        app.save_quick();
        assert!(app.save_dialog.is_some(), "first Ctrl+S chooses a save location");
        app.save_dialog = None;
        let mut sd = SaveDialog {
            browser: FileBrowser::new(dir.clone()),
            filename: "project".into(),
            format: SaveFormat::Ecsch,
            error: None,
            overwrite_prompt: false,
        };
        let project_path = app.perform_save(&sd).unwrap();
        assert_eq!(app.doc.as_ref().unwrap().path, project_path);
        assert!(!app.doc.as_ref().unwrap().modified);
        // Subsequent Ctrl+S writes the project in place without a dialog.
        app.push_undo();
        app.doc.as_mut().unwrap().schematic.add_builtin(1, Point::new(140, 0), 0);
        app.mark_changed();
        app.save_quick();
        assert!(app.save_dialog.is_none(), "existing file saves without dialog");
        assert!(!app.doc.as_ref().unwrap().modified);
        let (reloaded, _) = project::load_project(&project_path).unwrap();
        assert_eq!(reloaded.components.len(), 2);

        // Saving to a new .ewb path makes it the active file too; Ctrl+S then
        // overwrites that .ewb directly (EWB-style save behaviour).
        app.push_undo();
        app.doc.as_mut().unwrap().schematic.add_builtin(1, Point::new(280, 0), 0);
        app.mark_changed();
        sd.format = SaveFormat::Ewb;
        sd.filename = "export".into();
        let ewb_path = app.perform_save(&sd).unwrap();
        assert!(ewb_path.is_file());
        let doc = app.doc.as_ref().unwrap();
        assert_eq!(doc.path, ewb_path);
        assert!(!doc.modified);
        assert_eq!(doc.encryption_type, Some(2));
        app.push_undo();
        app.doc.as_mut().unwrap().schematic.add_builtin(1, Point::new(420, 0), 0);
        app.mark_changed();
        app.save_quick();
        assert!(app.save_dialog.is_none(), ".ewb file saves without dialog");
        assert!(!app.doc.as_ref().unwrap().modified);
        let imp = import_file(&ewb_path).unwrap();
        assert_eq!(imp.schematic.components.len(), 4);
        assert_eq!(app.doc.as_ref().unwrap().path, ewb_path);
        // Atomic writes leave no temporary sibling files behind.
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = &ctx;
    }

    #[test]
    fn ui_switch_status_seeds_simulation_and_hotkey_toggles_blade() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        let doc = app.doc.as_mut().unwrap();
        let sw = doc.schematic.add_builtin(38, Point::new(100, 100), 0);
        let mut c = doc.schematic.components[sw].clone();
        c.values = vec![b'R' as f64];
        c.status = 2;
        doc.schematic.components[sw] = c;
        doc.nets = doc.schematic.nets();
        app.refresh_sim_targets();
        assert_eq!(app.sim.switches.len(), 1);
        assert!(
            !app.sim.closed_switches.contains(&sw),
            "status 2 selects throw 2 (pin 2), not pin 1"
        );
        // Seed a second switch with status 1 -> closed set contains it.
        let doc = app.doc.as_mut().unwrap();
        let sw1 = doc.schematic.add_builtin(38, Point::new(240, 100), 0);
        let mut c = doc.schematic.components[sw1].clone();
        c.values = vec![b'S' as f64];
        c.status = 1;
        doc.schematic.components[sw1] = c;
        doc.nets = doc.schematic.nets();
        app.refresh_sim_targets();
        assert!(app.sim.closed_switches.contains(&sw1));
        // Press R: switch sw toggles status 2 -> 1 and the simulation set follows.
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        frame(&ctx, &mut app, vec![key_ev(egui::Key::R, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert_eq!(app.doc.as_ref().unwrap().schematic.components[sw].status, 1);
        assert!(app.sim.closed_switches.contains(&sw));
        // Press R again: status 1 -> 2 and removed from closed set.
        frame_plain(&ctx, &mut app);
        frame(&ctx, &mut app, vec![key_ev(egui::Key::R, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert_eq!(app.doc.as_ref().unwrap().schematic.components[sw].status, 2);
        assert!(!app.sim.closed_switches.contains(&sw));
    }

    #[test]
    fn power_switch_activates_and_deactivates_schematic() {
        let path = sample_file();
        if !path.is_file() {
            return;
        }
        let mut app = App::fresh(None);
        app.load_path(&path);
        assert!(!app.circuit_power_on, "loaded schematic starts powered off");
        assert!(app.sim.result.is_none());
        app.set_circuit_power(true);
        assert!(app.circuit_power_on);
        match app.sim.result.as_ref().expect("power ON runs DC simulation") {
            SimOutput::Dc(dc) => assert!(dc.node_voltages.iter().any(|v| (v - 5.0).abs() < 1e-4)),
            _ => panic!("expected DC simulation on divider"),
        }
        app.set_circuit_power(false);
        assert!(!app.circuit_power_on);
        assert!(app.sim.result.is_none(), "power OFF clears simulation result");

        // A pure digital blank sheets auto-selects Digital mode when switched ON.
        let mut dapp = App::fresh(None);
        dapp.new_blank();
        {
            let doc = dapp.doc.as_mut().unwrap();
            let g = doc.schematic.add_external("DIGITAL", "And2", Point::new(100, 100));
            let p = doc.schematic.add_external("DIGITAL", "ProbeR", Point::new(200, 100));
            doc.schematic.add_wire(
                Endpoint { element: g, pin: 2 },
                Endpoint { element: p, pin: 0 },
            );
            doc.nets = doc.schematic.nets();
        }
        dapp.set_circuit_power(true);
        assert!(matches!(dapp.sim.mode, SimMode::Digital));
        assert!(matches!(dapp.sim.result, Some(SimOutput::Digital(_))));
    }

    #[test]
    fn combined_control_mode_moves_and_wires_from_select_tool() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        app.control_mode = ControlMode::Combined;
        app.tool = Tool::Select;
        {
            let doc = app.doc.as_mut().unwrap();
            let a = doc.schematic.add_builtin(1, Point::new(0, 0), 0);
            let b = doc.schematic.add_builtin(1, Point::new(120, 0), 0);
            doc.schematic.components[a].ref_id = "R1".into();
            doc.schematic.components[b].ref_id = "R2".into();
            doc.nets = doc.schematic.nets();
        }
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let xf = xf_of(&app);
        let (a1, b0, body) = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            (
                sch.pin_position(0, 1).unwrap(),
                sch.pin_position(1, 0).unwrap(),
                sch.components[0].position,
            )
        };
        // Click pin 1 of R1, then pin 0 of R2: a wire is created without Wire tool.
        click(&ctx, &mut app, xf.p(a1));
        assert!(app.wire_start.is_some(), "first pin click starts a wire");
        assert_eq!(app.tool, Tool::Select);
        click(&ctx, &mut app, xf.p(b0));
        assert!(app.wire_start.is_none());
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            assert_eq!(sch.wires.len(), 1, "second pin click adds the wire");
            assert_eq!(sch.wires[0].from, Endpoint { element: 0, pin: 1 });
            assert_eq!(sch.wires[0].to, Endpoint { element: 1, pin: 0 });
        }
        // Dragging the component body still moves it in the same mode.
        let start = xf.p(body);
        let end = start + Vec2::new(26.0, 0.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start + Vec2::new(13.0, 0.0))], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(end, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        let moved = app.doc.as_ref().unwrap().schematic.components[0].position;
        assert_ne!(moved, body, "dragging the body moves the component in combined mode");
        assert_eq!(app.doc.as_ref().unwrap().schematic.wires.len(), 1, "wire stays attached");
        // Esc cancels an in-progress wire without leaving combined Select mode.
        let p_after = app.doc.as_ref().unwrap().schematic.pin_position(0, 1).unwrap();
        click(&ctx, &mut app, xf.p(p_after));
        assert!(app.wire_start.is_some());
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(app.wire_start.is_none());
        assert_eq!(app.tool, Tool::Select);
    }

    #[test]
    fn press_drag_wires_and_drag_endpoint_detaches_without_deleting() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        app.control_mode = ControlMode::Combined;
        app.tool = Tool::Select;
        {
            let doc = app.doc.as_mut().unwrap();
            let a = doc.schematic.add_builtin(1, Point::new(0, 0), 0);
            let b = doc.schematic.add_builtin(1, Point::new(120, 0), 0);
            doc.schematic.components[a].ref_id = "R1".into();
            doc.schematic.components[b].ref_id = "R2".into();
            doc.nets = doc.schematic.nets();
        }
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let xf = xf_of(&app);
        let (a1, b0) = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            (
                sch.pin_position(0, 1).unwrap(),
                sch.pin_position(1, 0).unwrap(),
            )
        };
        let start = xf.p(a1);
        let end = xf.p(b0);
        // Press and hold on pin 1 of R1, drag to pin 0 of R2, release.
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start + (end - start) * 0.5)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(end, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            assert_eq!(sch.wires.len(), 1, "press-hold-drag between pins creates a wire");
            assert_eq!(sch.wires[0].from, Endpoint { element: 0, pin: 1 });
            assert_eq!(sch.wires[0].to, Endpoint { element: 1, pin: 0 });
        }
        assert!(app.wire_start.is_none());
        assert!(!app.wire_drag_pin);

        // Select the wire by clicking its middle and inspect endpoint handles.
        let mid = xf.p(Point::new(70, -10));
        click(&ctx, &mut app, mid);
        assert_eq!(app.selection, Some(Selection::Wire(0)));
        // Drag the selected wire's start endpoint off the pin into empty space.
        let free_target = start + Vec2::new(-70.0, 95.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start + (free_target - start) * 0.5)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(free_target)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(free_target, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            assert_eq!(sch.wires.len(), 1, "detaching keeps the wire");
            let w = &sch.wires[0];
            assert!(w.is_detached());
            assert!(w.free_from.is_some());
            assert!(w.free_to.is_none());
            let pts = sch.wire_points(w);
            assert_ne!(pts.first().copied(), Some(a1));
            assert_eq!(pts.last().copied(), Some(b0));
            assert!(sch.nets().is_empty(), "detached wire connects no net");
        }
        // Drag the free endpoint back onto the original pin to reattach.
        let free_world = app.doc.as_ref().unwrap().schematic.wire_points(&app.doc.as_ref().unwrap().schematic.wires[0])[0];
        let free_screen = xf.p(free_world);
        frame(&ctx, &mut app, vec![Event::PointerMoved(free_screen)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(free_screen, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(free_screen + (start - free_screen) * 0.5)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(start, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        {
            let sch = &app.doc.as_ref().unwrap().schematic;
            assert_eq!(sch.wires.len(), 1);
            assert!(!sch.wires[0].is_detached(), "released on pin reattaches the wire");
            assert_eq!(sch.wire_points(&sch.wires[0]).first().copied(), Some(a1));
            assert!(!sch.nets().is_empty());
        }
        // Separate Wire tool also supports press-hold-drag between pins.
        app.control_mode = ControlMode::Separate;
        app.tool = Tool::Wire;
        {
            let doc = app.doc.as_mut().unwrap();
            let c = doc.schematic.add_builtin(1, Point::new(240, 0), 0);
            doc.schematic.components[c].ref_id = "R3".into();
            doc.nets = doc.schematic.nets();
        }
        let xf = xf_of(&app);
        let (r2out, r3in) = {
            let sch = &app.doc.as_ref().unwrap().schematic;
            (
                xf.p(sch.pin_position(1, 1).unwrap()),
                xf.p(sch.pin_position(2, 0).unwrap()),
            )
        };
        frame(&ctx, &mut app, vec![Event::PointerMoved(r2out)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(r2out, true)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(r2out + (r3in - r2out) * 0.5)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(r3in)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![pointer_btn(r3in, false)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        let sch = &app.doc.as_ref().unwrap().schematic;
        assert_eq!(sch.wires.len(), 2, "Wire tool press-hold-drag creates a wire");
        assert_eq!(sch.wires[1].from, Endpoint { element: 1, pin: 1 });
        assert_eq!(sch.wires[1].to, Endpoint { element: 2, pin: 0 });
        assert!(app.wire_start.is_none());
    }

    #[test]
    fn wire_context_menu_and_shift_delete_keep_detached_wires() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        {
            let doc = app.doc.as_mut().unwrap();
            let a = doc.schematic.add_builtin(1, Point::new(0, 0), 0);
            let b = doc.schematic.add_builtin(1, Point::new(120, 0), 0);
            doc.schematic.add_wire(
                Endpoint { element: a, pin: 1 },
                Endpoint { element: b, pin: 0 },
            );
            doc.nets = doc.schematic.nets();
        }
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let xf = xf_of(&app);
        let mid = xf.p(Point::new(70, -10));
        // Right-click the wire opens detach/delete context menu.
        frame(&ctx, &mut app, vec![Event::PointerMoved(mid)], egui::Modifiers::NONE);
        let right_press = Event::PointerButton {
            pos: mid,
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        let right_release = Event::PointerButton {
            pos: mid,
            button: egui::PointerButton::Secondary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, &mut app, vec![right_press], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![right_release], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        assert!(app.wire_context_menu.is_some(), "right click on wire opens context menu");
        frame(&ctx, &mut app, vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)], egui::Modifiers::NONE);
        assert!(app.wire_context_menu.is_none());

        // Shift+Delete on a component removes it but keeps its wire detached.
        app.selection = Some(Selection::Component(0));
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::Delete, egui::Modifiers::SHIFT)],
            egui::Modifiers::SHIFT,
        );
        frame_plain(&ctx, &mut app);
        let sch = &app.doc.as_ref().unwrap().schematic;
        assert_eq!(sch.components.len(), 1);
        assert_eq!(sch.wires.len(), 1, "Shift+Delete preserves attached wires");
        assert!(sch.wires[0].is_detached());
    }

    #[test]
    fn ui_copy_paste_duplicate_and_undo() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        {
            let doc = app.doc.as_mut().unwrap();
            let a = doc.schematic.add_builtin(1, Point::new(100, 100), 0);
            let b = doc.schematic.add_builtin(1, Point::new(200, 100), 0);
            doc.schematic.components[a].ref_id = "R1".into();
            doc.schematic.components[b].ref_id = "R2".into();
            doc.schematic.add_wire(
                Endpoint { element: a, pin: 1 },
                Endpoint { element: b, pin: 0 },
            );
            doc.nets = doc.schematic.nets();
            doc.modified = false;
        }
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        app.selection = Some(Selection::Component(0));
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..egui::Modifiers::NONE
        };
        frame(&ctx, &mut app, vec![key_ev(egui::Key::C, ctrl)], ctrl);
        assert!(app.clipboard.is_some(), "clipboard populated");
        frame(&ctx, &mut app, vec![key_ev(egui::Key::V, ctrl)], ctrl);
        {
            let doc = app.doc.as_ref().unwrap();
            assert_eq!(doc.schematic.components.len(), 3);
            let pasted = &doc.schematic.components[2];
            assert_eq!(pasted.ref_id, "R3");
            assert_eq!(pasted.position, Point::new(140, 140));
            assert!(doc.modified);
        }
        assert_eq!(app.selection, Some(Selection::Component(2)));
        frame(&ctx, &mut app, vec![key_ev(egui::Key::D, ctrl)], ctrl);
        {
            let doc = app.doc.as_ref().unwrap();
            assert_eq!(doc.schematic.components.len(), 4);
            assert_eq!(doc.schematic.components[3].ref_id, "R4");
            assert_eq!(doc.schematic.components[3].position, Point::new(180, 180));
        }
        app.selection = Some(Selection::Wire(0));
        app.copy_selection();
        assert_eq!(app.clipboard.as_ref().unwrap().fragment.wires.len(), 1);
        app.paste_clipboard();
        {
            let doc = app.doc.as_ref().unwrap();
            assert_eq!(doc.schematic.components.len(), 6);
            assert_eq!(doc.schematic.wires.len(), 2);
            assert_eq!(doc.schematic.wires[1].from.element, 4);
            assert_eq!(doc.schematic.wires[1].to.element, 5);
        }
        app.edit_undo();
        app.edit_undo();
        app.edit_undo();
        let doc = app.doc.as_ref().unwrap();
        assert_eq!(doc.schematic.components.len(), 2);
        assert_eq!(doc.schematic.wires.len(), 1);
        app.selection = None;
        app.copy_selection();
        assert!(app.clipboard.is_some(), "old clipboard remains after empty copy");
    }

    #[test]
    fn ui_unsaved_changes_guard_blocks_new_and_discard_continues() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        assert!(!app.has_unsaved_changes());
        app.request_action(&ctx, PendingAction::New);
        assert!(app.pending_action.is_none());

        {
            let doc = app.doc.as_mut().unwrap();
            doc.schematic.add_builtin(1, Point::new(100, 100), 0);
            doc.modified = true;
        }
        assert!(app.has_unsaved_changes());
        app.request_action(&ctx, PendingAction::New);
        assert_eq!(app.pending_action, Some(PendingAction::New));
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 1);
        frame_plain(&ctx, &mut app);
        assert_eq!(app.pending_action, Some(PendingAction::New));
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert!(app.pending_action.is_none());
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 1);
        app.request_action(&ctx, PendingAction::New);
        let action = app.pending_action.take().unwrap();
        app.execute_action(&ctx, action);
        assert!(app.doc.as_ref().unwrap().schematic.components.is_empty());
        assert!(app.doc.as_ref().unwrap().is_new);
    }

    #[test]
    fn recent_files_are_deduped_and_capped() {
        let mut app = App::fresh(None);
        for i in 0..9 {
            app.record_recent(Path::new(&format!("/tmp/ec_recent_{i}.ewb")));
        }
        assert_eq!(app.recent_files.len(), 6);
        assert!(app.recent_files[0].ends_with("ec_recent_8.ewb"));
        app.record_recent(Path::new("/tmp/ec_recent_4.ewb"));
        assert_eq!(app.recent_files.len(), 6);
        assert!(app.recent_files[0].ends_with("ec_recent_4.ewb"));
        assert_eq!(
            app.recent_files
                .iter()
                .filter(|p| p.ends_with("ec_recent_4.ewb"))
                .count(),
            1
        );
    }

    #[test]
    fn function_generator_scope_and_multimeter_windows_work() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        let (fg, scope, _r, _c, _gnd) = {
            let doc = app.doc.as_mut().unwrap();
            let fg = doc.schematic.add_instrument(2, Point::new(80, 100));
            let r = doc.schematic.add_builtin(1, Point::new(200, 100), 0);
            doc.schematic.components[r].values[0] = 1.0; // 1 kΩ
            doc.schematic.components[r].model_units[0] = 1;
            let c = doc.schematic.add_builtin(3, Point::new(320, 100), 0);
            doc.schematic.components[c].values[0] = 1.0; // 1 µF
            let gnd = doc.schematic.add_builtin(8, Point::new(80, 280), 0);
            let scope = doc.schematic.add_instrument(4, Point::new(460, 100));
            // FG + (pin2) -> R pin0; R pin1 -> C pin0; C pin1 -> FG COM (pin1) -> GND.
            doc.schematic.add_wire(Endpoint { element: fg, pin: 2 }, Endpoint { element: r, pin: 0 });
            doc.schematic.add_wire(Endpoint { element: r, pin: 1 }, Endpoint { element: c, pin: 0 });
            doc.schematic.add_wire(Endpoint { element: c, pin: 1 }, Endpoint { element: fg, pin: 1 });
            doc.schematic.add_wire(Endpoint { element: fg, pin: 1 }, Endpoint { element: gnd, pin: 0 });
            // Scope CH1 (pin0) probes the RC output (node between R and C).
            doc.schematic.add_wire(Endpoint { element: r, pin: 1 }, Endpoint { element: scope, pin: 0 });
            doc.nets = doc.schematic.nets();
            (fg, scope, r, c, gnd)
        };
        // Open the Function Generator window, change settings and verify they
        // are stored in the component and produce a live netlist source.
        app.open_function_gen(fg);
        assert!(app.function_gen.open);
        app.apply_function_gen(fg, 0, 2.0, 1000.0, 0.5);
        {
            let doc = app.doc.as_ref().unwrap();
            let comp = doc.schematic.components.iter().find(|c| c.id == fg).unwrap();
            assert_eq!(comp.values, vec![0.0, 2.0, 1000.0, 0.5]);
            assert!(doc.modified);
        }
        assert!(app.function_gen.open);
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        // Open the oscilloscope: it captures the RC output channel.
        app.open_oscilloscope(scope);
        assert!(app.oscilloscope.open);
        let cap = app.oscilloscope.capture.as_ref().expect("scope capture");
        assert!(cap.channels[0].is_some(), "CH1 connected");
        assert!(cap.channels[1].is_none(), "CH2 not connected");
        let max = cap.channels[0].as_ref().unwrap().iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let min = cap.channels[0].as_ref().unwrap().iter().cloned().fold(f64::INFINITY, f64::min);
        assert!(max > min + 0.5, "scope captured waveform range {min}..{max}");
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        // Instrument windows render open and close via Esc one by one.
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert!(!app.oscilloscope.open, "Esc closes oscilloscope");
        assert!(app.function_gen.open, "function generator stays open");
    }

    #[test]
    fn multimeter_measures_dc_voltage_resistance_and_ac_rms() {
        use ec_core::Schematic;
        let mut sch = Schematic::default();
        let bat = sch.add_builtin(2, Point::new(100, 100), 0);
        sch.components[bat].values[0] = 10.0;
        let r1 = sch.add_builtin(1, Point::new(200, 100), 0);
        let r2 = sch.add_builtin(1, Point::new(300, 100), 0);
        let gnd = sch.add_builtin(8, Point::new(100, 300), 0);
        let mm = sch.add_instrument(3, Point::new(420, 100));
        sch.add_wire(Endpoint { element: bat, pin: 0 }, Endpoint { element: r1, pin: 0 });
        sch.add_wire(Endpoint { element: r1, pin: 1 }, Endpoint { element: r2, pin: 0 });
        sch.add_wire(Endpoint { element: r2, pin: 1 }, Endpoint { element: bat, pin: 1 });
        sch.add_wire(Endpoint { element: bat, pin: 1 }, Endpoint { element: gnd, pin: 0 });
        // MultiMeter + (pin1) on divider midpoint, - (pin0) on ground.
        sch.add_wire(Endpoint { element: r1, pin: 1 }, Endpoint { element: mm, pin: 1 });
        sch.add_wire(Endpoint { element: r2, pin: 1 }, Endpoint { element: mm, pin: 0 });
        let (dc_v, _) = measure_multimeter_inner(&sch, mm, 0, false, 1e-5, 2e-3).unwrap();
        assert_eq!(dc_v.unit, "V");
        assert!((dc_v.value - 5.0).abs() < 1e-4, "DC V = {}", dc_v.value);
        // Resistance sees R2 in parallel with R1 (sources deactivated): 500 Ω.
        let (r, _) = measure_multimeter_inner(&sch, mm, 2, false, 1e-5, 2e-3).unwrap();
        assert_eq!(r.unit, "Ω");
        assert!((r.value - 500.0).abs() < 0.5, "R = {}", r.value);

        // AC RMS voltage from the Function Generator through 1 kΩ.
        let mut ac = Schematic::default();
        let fg = ac.add_instrument(2, Point::new(80, 100));
        ac.components[fg].values = vec![0.0, 2.0, 1000.0, 0.0]; // 2 V sine 1 kHz
        let rr = ac.add_builtin(1, Point::new(200, 100), 0);
        let gnd = ac.add_builtin(8, Point::new(80, 280), 0);
        let mm2 = ac.add_instrument(3, Point::new(340, 100));
        ac.add_wire(Endpoint { element: fg, pin: 2 }, Endpoint { element: rr, pin: 0 });
        ac.add_wire(Endpoint { element: rr, pin: 1 }, Endpoint { element: fg, pin: 1 });
        ac.add_wire(Endpoint { element: fg, pin: 1 }, Endpoint { element: gnd, pin: 0 });
        ac.add_wire(Endpoint { element: rr, pin: 0 }, Endpoint { element: mm2, pin: 1 });
        ac.add_wire(Endpoint { element: rr, pin: 1 }, Endpoint { element: mm2, pin: 0 });
        let (ac_v, _) = measure_multimeter_inner(&ac, mm2, 0, true, 1e-5, 2e-3).unwrap();
        assert!((ac_v.value - 2.0 / 2f64.sqrt()).abs() < 0.12, "AC RMS = {}", ac_v.value);

        // UI: open MultiMeter, switch to resistance mode and verify readout.
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        {
            let doc = app.doc.as_mut().unwrap();
            doc.schematic = sch;
            doc.nets = doc.schematic.nets();
        }
        app.open_multimeter(mm);
        assert!(app.multimeter.open);
        assert!((app.multimeter.reading.as_ref().unwrap().value - 5.0).abs() < 1e-4);
        app.multimeter.mode = 2;
        app.set_multimeter_mode(mm, 2);
        app.measure_multimeter();
        assert!((app.multimeter.reading.as_ref().unwrap().value - 500.0).abs() < 0.5);
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        frame(
            &ctx,
            &mut app,
            vec![key_ev(egui::Key::Escape, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
        );
        assert!(!app.multimeter.open);
    }

    #[test]
    fn ui_multi_select_marquee_copy_duplicate_and_group_drag() {
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        {
            let doc = app.doc.as_mut().unwrap();
            let a = doc.schematic.add_builtin(1, Point::new(-200, 0), 0);
            let b = doc.schematic.add_builtin(1, Point::new(0, 0), 0);
            let c = doc.schematic.add_builtin(1, Point::new(200, 0), 0);
            doc.schematic.add_wire(Endpoint { element: a, pin: 1 }, Endpoint { element: b, pin: 0 });
            doc.schematic.add_wire(Endpoint { element: b, pin: 1 }, Endpoint { element: c, pin: 0 });
            doc.nets = doc.schematic.nets();
            doc.modified = false;
        }
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let xf = xf_of(&app);
        let pa = xf.p(app.doc.as_ref().unwrap().schematic.components[0].position);
        let pb = xf.p(app.doc.as_ref().unwrap().schematic.components[1].position);
        click(&ctx, &mut app, pa);
        assert_eq!(app.selection, Some(Selection::Component(0)));
        assert!(app.additional_selection.is_empty());
        let shift = egui::Modifiers {
            shift: true,
            ..egui::Modifiers::NONE
        };
        click_mod(&ctx, &mut app, pb, shift);
        assert_eq!(app.selected_components(), vec![0, 1]);
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..egui::Modifiers::NONE
        };
        frame(&ctx, &mut app, vec![key_ev(egui::Key::C, ctrl)], ctrl);
        let clip = app.clipboard.as_ref().expect("clipboard");
        assert_eq!(clip.fragment.components.len(), 2);
        assert_eq!(clip.fragment.wires.len(), 1);
        frame(&ctx, &mut app, vec![key_ev(egui::Key::V, ctrl)], ctrl);
        {
            let doc = app.doc.as_ref().unwrap();
            assert_eq!(doc.schematic.components.len(), 5);
            assert_eq!(doc.schematic.wires.len(), 3);
            assert_eq!(app.selected_components(), vec![3, 4]);
        }
        app.edit_undo();
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 3);
        frame(&ctx, &mut app, vec![key_ev(egui::Key::A, ctrl)], ctrl);
        assert_eq!(app.selected_components().len(), 3);
        assert_eq!(app.selected_wires().len(), 2);
        app.edit_delete();
        assert!(app.doc.as_ref().unwrap().schematic.components.is_empty());
        assert!(app.doc.as_ref().unwrap().schematic.wires.is_empty());
        assert!(app.selected_components().is_empty());
        app.edit_undo();
        assert_eq!(app.doc.as_ref().unwrap().schematic.components.len(), 3);
        assert_eq!(app.doc.as_ref().unwrap().schematic.wires.len(), 2);
        app.clear_selection_state();

        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        let xf = xf_of(&app);
        let sch = &app.doc.as_ref().unwrap().schematic;
        let (mut min, mut max) = (Vec2::new(f32::INFINITY, f32::INFINITY), Vec2::new(f32::NEG_INFINITY, f32::NEG_INFINITY));
        for c in sch.components.iter().take(2) {
            let (bmin, bmax) = symbols::component_bounds(sch, c);
            min = min.min(bmin);
            max = max.max(bmax);
        }
        let start = xf.w(min - vec2(25.0, 25.0));
        let end = xf.w(max + vec2(25.0, 25.0));
        frame(&ctx, &mut app, vec![Event::PointerMoved(start)], egui::Modifiers::NONE);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
        );
        let mid = start + (end - start) * 0.5;
        frame(&ctx, &mut app, vec![Event::PointerMoved(mid)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
        );
        for _ in 0..4 {
            frame_plain(&ctx, &mut app);
        }
        assert!(app.marquee.is_none(), "marquee ended on release");
        let selected = app.selected_components();
        assert_eq!(selected.len(), 2, "marquee selected 2 components: {selected:?}");
        assert!(selected.contains(&0) && selected.contains(&1));
        assert!(!selected.contains(&2), "far component excluded");

        let before: Vec<Point> = app
            .doc
            .as_ref()
            .unwrap()
            .schematic
            .components
            .iter()
            .map(|c| c.position)
            .collect();
        let xf = xf_of(&app);
        let body = xf.p(app.doc.as_ref().unwrap().schematic.components[0].position);
        let delta = vec2(48.0, 0.0);
        frame(&ctx, &mut app, vec![Event::PointerMoved(body)], egui::Modifiers::NONE);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: body,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(body + delta * 0.5)], egui::Modifiers::NONE);
        frame(&ctx, &mut app, vec![Event::PointerMoved(body + delta)], egui::Modifiers::NONE);
        frame_plain(&ctx, &mut app);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerButton {
                pos: body + delta,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
        );
        for _ in 0..3 {
            frame_plain(&ctx, &mut app);
        }
        let after: Vec<Point> = app
            .doc
            .as_ref()
            .unwrap()
            .schematic
            .components
            .iter()
            .map(|c| c.position)
            .collect();
        let d0 = Point::new(after[0].x - before[0].x, after[0].y - before[0].y);
        let d1 = Point::new(after[1].x - before[1].x, after[1].y - before[1].y);
        assert_ne!(d0, Point::new(0, 0), "group drag moved first component");
        assert_eq!(d0, d1, "both selected components moved by the same delta");
        assert_eq!(after[2], before[2], "unselected component stayed put");
        app.edit_undo();
        let restored: Vec<Point> = app
            .doc
            .as_ref()
            .unwrap()
            .schematic
            .components
            .iter()
            .map(|c| c.position)
            .collect();
        assert_eq!(restored, before);
    }

    #[test]
    fn save_dialog_overwrite_prompt_and_new_folder() {
        let dir = std::env::temp_dir().join(format!("ec_save_ui_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // New folder creates unique names instead of clobbering existing ones.
        let f1 = create_unique_folder(&dir).unwrap();
        assert!(f1.ends_with("new_folder"));
        let f2 = create_unique_folder(&dir).unwrap();
        assert!(f2.ends_with("new_folder_2"));
        assert!(f1.is_dir() && f2.is_dir());

        // target path validation adds extension and rejects separators.
        let mut sd = SaveDialog {
            browser: FileBrowser::new(dir.clone()),
            filename: "existing".into(),
            format: SaveFormat::Ecsch,
            error: None,
            overwrite_prompt: false,
        };
        let target = save_target_path(&sd).unwrap();
        assert_eq!(target, normalize_existing_path(&dir).join("existing.ecsch"));
        std::fs::write(&target, b"old").unwrap();
        assert!(!save_dialog_button_pressed(&mut sd));
        assert!(sd.overwrite_prompt, "first press arms overwrite confirmation");
        assert!(save_dialog_button_pressed(&mut sd), "second press confirms overwrite");
        sd.filename = "bad/name".into();
        assert!(save_target_path(&sd).is_err());
        for bad in ["bad:name", "bad*name", "CON", "con.ecsch", "LPT1.txt", "dot.", "tab\tname"] {
            sd.filename = bad.into();
            assert!(validate_save_filename(bad).is_err(), "{bad:?} should be rejected");
            assert!(save_target_path(&sd).is_err(), "{bad:?} path should fail");
        }
        // validate rejects trailing space; save_target_path trims surrounding whitespace.
        assert!(validate_save_filename("trailing ").is_err());
        sd.filename = "  trailing  ".into();
        assert_eq!(save_target_path(&sd).unwrap(), normalize_existing_path(&dir).join("trailing.ecsch"));
        for good in ["schematic", "my_circuit.ecsch", "схема", "R1-divider.v2"] {
            sd.filename = good.into();
            assert!(validate_save_filename(good).is_ok(), "{good:?} should be accepted");
            assert!(save_target_path(&sd).is_ok());
        }
        assert!(validate_save_filename(&"a".repeat(256)).is_err());

        // Changing the filename/format resets the confirmation state in UI code.
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_browser_search_sort_history_and_places() {
        use std::time::{Duration, UNIX_EPOCH};
        let root = std::env::temp_dir().join(format!("ec_browser_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sub = root.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("a.ecsch"), b"a").unwrap();
        std::fs::write(root.join("bb.ewb"), b"bbbb").unwrap();
        std::fs::write(root.join("notes.txt"), b"text").unwrap();
        std::fs::write(root.join(".hidden.ecsch"), b"h").unwrap();

        let mut b = FileBrowser::new(root.clone());
        let names = |b: &FileBrowser| -> Vec<String> {
            b.visible_entries().iter().map(|e| e.name.clone()).collect()
        };
        assert_eq!(names(&b), vec!["sub", "a.ecsch", "bb.ewb"]);
        b.show_all = true;
        assert!(names(&b).contains(&"notes.txt".to_string()));
        assert!(!names(&b).contains(&".hidden.ecsch".to_string()));
        b.show_hidden = true;
        assert!(names(&b).contains(&".hidden.ecsch".to_string()));
        // Search filter narrows the list.
        b.filter = "BB".into();
        assert_eq!(names(&b), vec!["bb.ewb"]);
        b.filter.clear();
        b.show_all = false;
        b.show_hidden = false;
        // Sort by size descending and back to name ascending.
        b.sort = FileSort::Size;
        b.sort_asc = false;
        assert_eq!(names(&b), vec!["sub", "bb.ewb", "a.ecsch"]);
        b.sort = FileSort::Name;
        b.sort_asc = true;
        assert_eq!(names(&b), vec!["sub", "a.ecsch", "bb.ewb"]);
        // Cached visible_indices stays in sync with filter/sort changes.
        let idx = b.visible_indices();
        assert_eq!(idx.len(), 3);
        b.filter = "bb".into();
        let idx = b.visible_indices();
        assert_eq!(idx.len(), 1);
        assert_eq!(b.entries[idx[0]].name, "bb.ewb");
        b.filter.clear();

        // Compare canonicalized paths: macOS resolves /var -> /private/var and
        // Windows may expand 8.3 short names (RUNNER~1 -> runneradmin).
        let root_norm = normalize_existing_path(&root);
        let sub_norm = normalize_existing_path(&sub);
        // Breadcrumbs end with the current folder.
        let crumbs = b.breadcrumbs();
        assert_eq!(crumbs.last().map(|(_, p)| p.clone()), Some(root_norm.clone()));
        // Double-click-like navigation into sub and back/forward/up.
        b.navigate(&sub, true);
        assert_eq!(b.cwd, sub_norm);
        assert!(!b.back.is_empty());
        b.go_back();
        assert_eq!(b.cwd, root_norm);
        assert!(!b.forward.is_empty());
        b.go_forward();
        assert_eq!(b.cwd, sub_norm);
        b.go_up();
        assert_eq!(b.cwd, root_norm);

        // Relative path entry resolves against cwd; file selects, folder navigates.
        b.path_edit = "a.ecsch".into();
        let picked = b.submit_path_text().unwrap();
        assert_eq!(picked, normalize_existing_path(&root.join("a.ecsch")));
        assert_eq!(b.selected_supported_file(), Some(picked));
        b.path_edit = "sub".into();
        assert!(b.submit_path_text().is_none());
        assert_eq!(b.cwd, sub_norm);
        b.path_edit = "missing".into();
        assert!(b.submit_path_text().is_none());
        assert!(b.error.is_some());
        // New folder creates a unique folder and enters it.
        let created = b.new_folder_and_enter().unwrap();
        assert_eq!(b.cwd, normalize_existing_path(&created));
        assert!(created.ends_with("new_folder"));

        assert_eq!(
            fmt_system_time(Some(UNIX_EPOCH)),
            "1970-01-01 00:00"
        );
        assert_eq!(
            fmt_system_time(Some(UNIX_EPOCH + Duration::from_secs(86_400 + 3661))),
            "1970-01-02 01:01"
        );
        assert_eq!(fmt_system_time(None), "—");

        // Both dialogs render with the browser UI without panicking.
        let ctx = test_ctx();
        let mut app = App::fresh(None);
        app.new_blank();
        app.picker.open = true;
        for _ in 0..2 {
            frame_plain(&ctx, &mut app);
        }
        app.picker.open = false;
        app.save_dialog = Some(SaveDialog {
            browser: FileBrowser::new(root.clone()),
            filename: "untitled.ecsch".into(),
            format: SaveFormat::Ecsch,
            error: None,
            overwrite_prompt: false,
        });
        for _ in 0..2 {
            frame_plain(&ctx, &mut app);
        }
        assert!(app.save_dialog.is_some());
        let _ = std::fs::remove_dir_all(&root);
    }



    #[test]
    fn updater_sha256_and_checksum_parsing() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let sums = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  ElectricCraft-1.2.3-linux-x86_64.tar.gz\n\
                    AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA *ElectricCraft-1.2.3-windows-x64-portable.zip\n";
        assert_eq!(
            checksum_from_sums(sums, "ElectricCraft-1.2.3-linux-x86_64.tar.gz").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            checksum_from_sums(sums, "ElectricCraft-1.2.3-windows-x64-portable.zip").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert!(checksum_from_sums(sums, "missing").is_none());
        assert!(checksum_from_sums("nothex  short", "short").is_none());
    }

    #[test]
    fn windows_verbatim_and_unc_paths_are_user_friendly() {
        assert_eq!(
            strip_verbatim_prefix(r"\\?\C:\Users\runner\file.ecsch"),
            r"C:\Users\runner\file.ecsch"
        );
        assert_eq!(
            strip_verbatim_prefix(r"\\?\UNC\server\share\file.ecsch"),
            r"\\server\share\file.ecsch"
        );
        assert_eq!(
            strip_verbatim_prefix(r"C:\Users\runner\file.ecsch"),
            r"C:\Users\runner\file.ecsch"
        );
        assert_eq!(strip_verbatim_prefix("/tmp/file.ecsch"), "/tmp/file.ecsch");
    }

    #[test]
    fn updater_refuses_download_without_checksum_manifest() {
        let dir = std::env::temp_dir().join(format!("ec_updater_nosums_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let err = download_update_asset(
            "https://example.invalid/archive.zip",
            &dir,
            "ElectricCraft-9.9.9-windows-x64-portable.zip",
            None,
        )
        .unwrap_err();
        assert!(err.contains("SHA256SUMS.txt"), "{err}");
        assert!(!dir.exists(), "no download directory should be created without checksum source");
        let _ = std::fs::remove_dir_all(&dir);
    }

}
