//! Application state, background work and the top-level layout. Views live in home.rs, files.rs and dialogs.rs.
use crate::{
    core::{self, Conn, Entry, Item, Progress, Summary},
    explorer::{Native, Thumbs, is_pc},
    icons::icon,
    local::{drives::Drive, search, shell, thumbs::Thumb},
    theme::{self, Palette},
    ui::{self, Kind},
};
use chrono::{Datelike, NaiveDate};
use egui::{Align, CentralPanel, Color32, Frame, Layout, Margin, Panel, RichText, Sense, Stroke, vec2};
use opendal::Operator;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

pub const PAGE_PAD: f32 = 24.0;
/// Search results kept at most; more would cost memory and nobody scrolls that far.
const MAX_HITS: usize = 10_000;

// ---- paths (entries carry "a/b", the current folder is "/a/b") -----------------------------------------------------
pub fn trim_slash(p: &str) -> &str {
    p.trim_matches('/')
}
pub fn to_abs(p: &str) -> String {
    format!("/{}", p.trim_start_matches('/'))
}
pub fn dir_of(p: &str) -> &str {
    p.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}
pub fn join_p(d: &str, n: &str) -> String {
    let d = trim_slash(d);
    if d.is_empty() { n.to_string() } else { format!("{d}/{n}") }
}
pub fn same(a: &str, b: &str) -> bool {
    trim_slash(a) == trim_slash(b)
}
pub fn plural(n: usize, w: &str) -> String {
    format!("{n} {w}{}", if n == 1 { "" } else { "s" })
}
pub fn fmt_size(n: u64) -> String {
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{n} B") } else { format!("{v:.1} {}", ["B", "KB", "MB", "GB", "TB"][i]) }
}
pub fn fmt_date(t: Option<i64>) -> String {
    use chrono::TimeZone;
    t.and_then(|t| chrono::Local.timestamp_opt(t, 0).single()).map(|d| d.format("%b %-d, %Y, %-I:%M %p").to_string()).unwrap_or_default()
}
pub fn ext_of(n: &str) -> String {
    match n.rfind('.') {
        Some(i) if i > 0 => n[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

pub const KIND_EXT: &[(&str, &[&str])] = &[
    ("image", &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "heic", "avif"]),
    ("video", &["mp4", "mov", "mkv", "webm", "avi"]),
    ("audio", &["mp3", "wav", "flac", "ogg", "m4a"]),
    ("archive", &["zip", "rar", "7z", "tar", "gz", "tgz"]),
    ("code", &["rs", "js", "ts", "tsx", "jsx", "py", "php", "sh", "html", "css", "java", "kt", "c", "cpp", "go"]),
    ("document", &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "csv", "json", "odt", "rtf"]),
];
pub fn kind_of(n: &str) -> &'static str {
    let e = ext_of(n);
    KIND_EXT.iter().find(|(_, x)| x.contains(&e.as_str())).map(|(k, _)| *k).unwrap_or("other")
}
pub fn icon_for(n: &str) -> &'static str {
    match kind_of(n) {
        "image" => "image",
        "video" => "video",
        "audio" => "audio",
        "archive" => "file-zip",
        _ => "file",
    }
}

// ---- providers -----------------------------------------------------------------------------------------------------
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub secret: bool,
    pub value: &'static str,
    pub hint: &'static str,
}
const fn f(key: &'static str, label: &'static str, secret: bool, value: &'static str, hint: &'static str) -> Field {
    Field { key, label, secret, value, hint }
}
const KEYS: [Field; 2] = [f("access_key_id", "Access key ID", false, "", ""), f("secret_access_key", "Secret access key", true, "", "")];
const OAUTH: [Field; 3] = [
    f("client_id", "Client ID", false, "", ""),
    f("client_secret", "Client secret", true, "", ""),
    f("refresh_token", "Refresh token", true, "", ""),
];

const GOOGLE: [Field; 2] = [f("client_id", "Client ID", false, "", ""), f("client_secret", "Client secret", true, "", "")];

pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub scheme: &'static str,
    pub fields: Vec<Field>,
}
pub fn presets() -> Vec<Preset> {
    let with_keys = |mut v: Vec<Field>| {
        v.extend(KEYS);
        v
    };
    vec![
        Preset {
            id: "aws",
            label: "AWS S3",
            scheme: "s3",
            fields: with_keys(vec![f("bucket", "Bucket", false, "", ""), f("region", "Region", false, "us-east-1", "")]),
        },
        Preset {
            id: "do",
            label: "DigitalOcean Spaces",
            scheme: "s3",
            fields: with_keys(vec![f("bucket", "Space name", false, "", ""), f("region", "Region", false, "sgp1", "nyc3, sgp1, fra1…")]),
        },
        Preset {
            id: "s3",
            label: "S3-compatible (R2, MinIO, …)",
            scheme: "s3",
            fields: with_keys(vec![
                f("bucket", "Bucket", false, "", ""),
                f("endpoint", "Endpoint", false, "", "https://…"),
                f("region", "Region", false, "auto", ""),
            ]),
        },
        Preset { id: "gdrive", label: "Google Drive", scheme: "gdrive", fields: GOOGLE.into() },
        Preset { id: "dropbox", label: "Dropbox", scheme: "dropbox", fields: OAUTH.into() },
        Preset {
            id: "fs",
            label: "Local folder",
            scheme: "fs",
            fields: vec![f(
                "root",
                "Folder path",
                false,
                "",
                if cfg!(windows) { "C:\\Users\\you\\Documents" } else { "/home/you/Documents" },
            )],
        },
    ]
}

// ---- messages from background tasks --------------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq)]
pub enum ToastKind {
    Loading,
    Success,
    Warning,
    Error,
    Info,
}
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub desc: String,
    pub expires: Option<Instant>,
    pub cancellable: bool,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Files,
    Folders,
    DownloadTo,
}
pub enum Msg {
    Entries {
        run: u64,
        batch: Vec<Entry>,
    },
    ListDone {
        run: u64,
        res: Result<(), String>,
    },
    Hits {
        run: u64,
        scanned: u64,
        batch: Vec<Entry>,
    },
    Connected(Result<(Conn, Operator), String>),
    Progress {
        toast: u64,
        p: Progress,
    },
    Transferred {
        toast: u64,
        upload: bool,
        conn: String,
        dest: String,
        res: Result<Summary, String>,
    },
    Created {
        name: String,
        res: Result<(), String>,
    },
    Renamed {
        from: String,
        to: String,
        name: String,
        res: Result<(), String>,
    },
    Deleted {
        toast: u64,
        conn: String,
        gone: Vec<String>,
        res: Result<(), String>,
    },
    Drives {
        drives: Vec<Drive>,
        folders: Vec<(String, PathBuf)>,
    },
    /// A local operation finished: the toast text, and the folders that changed.
    Local {
        toast: u64,
        res: Result<String, String>,
        dirs: Vec<PathBuf>,
    },
    Percent {
        toast: u64,
        pct: u64,
    },
    Thumb {
        key: String,
        thumb: Option<Thumb>,
    },
    Moving {
        toast: u64,
        desc: String,
    },
    Moved {
        toast: u64,
        done: Vec<String>,
        total: usize,
        first_fail: Option<String>,
    },
    Picked {
        kind: Pick,
        paths: Vec<PathBuf>,
    },
    Preview {
        path: String,
        res: Result<Vec<u8>, String>,
    },
    External {
        toast: u64,
        res: Result<PathBuf, String>,
    },
    Peek {
        key: String,
        n: usize,
    },
    Update {
        manual: bool,
        res: Result<Option<crate::update::Release>, String>,
    },
    Updated {
        rel: crate::update::Release,
        res: Result<(), String>,
    },
}

#[derive(Clone)]
pub struct Sink {
    pub tx: Sender<Msg>,
    pub ctx: egui::Context,
}
impl Sink {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        self.ctx.request_repaint();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum SortKey {
    Relevance,
    Location,
    Name,
    Size,
    Modified,
}
#[derive(Clone, Copy, PartialEq)]
pub enum SizeFilter {
    Any,
    Small,
    Medium,
    Large,
    Huge,
}

pub struct Cur {
    pub id: String,
    pub path: String,
}

pub enum Dialog {
    Prompt { title: String, value: String, ok: String, error: String, rename: Option<Entry>, first: bool },
    Confirm { title: String, desc: String, label: String, action: ConfirmAction },
    Connect,
}
pub enum ConfirmAction {
    Delete(Vec<Entry>, bool), // true: skip the Recycle Bin (local folders)
    RemoveConn(String),
}

pub struct PreviewState {
    pub entry: Entry,
    pub body: PreviewBody,
}
pub enum PreviewBody {
    Loading,
    Note(String),
    Text(String),
    Image(std::sync::Arc<[u8]>),
    External,
}

#[derive(Default)]
pub struct ConnectForm {
    pub kind: usize,
    pub name: String,
    pub values: HashMap<String, String>,
    pub error: String,
    pub busy: bool,
    /// Google app credentials are already saved, so only the browser sign-in is needed.
    pub has_google: bool,
}

pub enum DragKind {
    Box { start: egui::Pos2, start_scroll: f32, base: HashSet<String> },
    Move,
}
pub struct Drag {
    pub kind: DragKind,
}

/// The filter row: name, extensions, size, date range, plus the date picker's own state.
pub struct Filters {
    pub name: String,
    /// Extensions typed by hand in the Type menu.
    pub kind: String,
    /// Categories ticked in the Type menu (keys of `KIND_EXT`).
    pub cats: Vec<&'static str>,
    pub size: SizeFilter,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub cal_month: NaiveDate,
    pub cal_pending: bool,
}

/// First day of the month before `d`: the left of the two calendar months.
pub fn month_before(d: NaiveDate) -> NaiveDate {
    (d.with_day(1).unwrap() - chrono::Duration::days(1)).with_day(1).unwrap()
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: String::new(),
            cats: vec![],
            size: SizeFilter::Any,
            from: None,
            to: None,
            cal_month: month_before(chrono::Local::now().date_naive()),
            cal_pending: false,
        }
    }
}

impl Filters {
    /// Ticked categories plus typed extensions: lowercase, without the dot.
    pub fn types(&self) -> Vec<String> {
        let typed = self.kind.to_lowercase();
        let typed = typed.split(|c: char| c == ',' || c.is_whitespace()).map(|t| t.trim_start_matches('.'));
        self.cats.iter().copied().chain(typed).filter(|t| !t.is_empty()).map(String::from).collect()
    }

    /// Clear every filter; the calendar keeps showing the month the user was on.
    pub fn reset(&mut self) {
        *self = Self { cal_month: self.cal_month, ..Self::default() };
    }

    pub fn active(&self) -> bool {
        !self.name.is_empty() || !self.types().is_empty() || self.from.is_some() || self.size != SizeFilter::Any
    }
}

/// Everything one browsing panel owns. The app keeps the active one in `App::p`; the others wait in `App::panes`.
pub struct Pane {
    pub cur: Option<Cur>,
    pub entries: Vec<Entry>,
    pub view: Vec<usize>,
    pub view_dirty: bool,
    pub sel: HashSet<String>,
    pub anchor: Option<String>,
    pub sort_key: SortKey,
    pub sort_asc: bool,
    pub loading: bool,
    pub in_search: bool,
    pub searching: bool,
    pub scanned: u64,
    pub run: u64,
    pub f: Filters,
    pub note: String,
    pub error: Option<(String, String)>,
    pub scroll_set: Option<f32>,
    /// Bumped to stop this panel's running list/search without touching the other panels.
    pub gen_: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Where the current search looked, for the status line.
    pub searched: String,
    /// Search results start as a list; the grid is a choice of its own.
    pub search_cards: bool,
    pub query: String,
    pub stopped_at: Option<usize>,
    pub started: Option<std::time::Instant>,
    pub took: f32,
    /// A file to scroll to once its folder has loaded.
    pub reveal: Option<String>,
    /// Scroll position and height of the list, for keyboard navigation.
    pub off: f32,
    pub view_h: f32,
    pub back: Vec<(String, String)>,
    pub fwd: Vec<(String, String)>,
    /// The other tabs of this panel (this struct is the current one) and the current tab's position among all.
    pub tabs: Vec<Pane>,
    pub tab_at: usize,
}

impl Pane {
    /// Stop every list or search this panel and its tabs are running.
    fn stop(&self) {
        self.gen_.fetch_add(1, Ordering::SeqCst);
        self.tabs.iter().for_each(Pane::stop);
    }
    fn remember(&mut self) {
        if let Some(c) = &self.cur {
            self.back.push((c.id.clone(), c.path.clone()));
            self.fwd.clear();
            if self.back.len() > 50 {
                self.back.remove(0);
            }
        }
    }
}

impl Default for Pane {
    fn default() -> Self {
        Self {
            cur: None,
            entries: vec![],
            view: vec![],
            view_dirty: false,
            sel: HashSet::new(),
            anchor: None,
            sort_key: SortKey::Name,
            sort_asc: true,
            loading: false,
            in_search: false,
            searching: false,
            scanned: 0,
            run: 0,
            search_cards: false,
            query: String::new(),
            stopped_at: None,
            started: None,
            took: 0.0,
            reveal: None,
            off: 0.0,
            view_h: 0.0,
            f: Filters::default(),
            note: String::new(),
            error: None,
            scroll_set: None,
            gen_: Default::default(),
            searched: String::new(),
            back: vec![],
            fwd: vec![],
            tabs: vec![],
            tab_at: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Browse,
    Settings,
    Devices,
}

/// User-tunable look, saved to settings.json.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub cards: bool,
    pub card_w: f32,
    pub lift: f32,
    pub folder: [u8; 3],
    /// Where received files go; empty means Downloads/Ztorage.
    pub receive: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self { cards: false, card_w: 180.0, lift: 22.0, folder: [0x2d, 0x8a, 0xe6], receive: String::new() }
    }
}

pub const MIN_PANE_W: f32 = 380.0;
pub const MIN_PANE_H: f32 = 300.0;
pub const MAX_PANES: usize = 4;

static RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Run ids are unique across panels, so a background message always finds its own panel.
pub fn next_run() -> u64 {
    RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}

pub struct App {
    pub upd: crate::update::State,
    pub rt: tokio::runtime::Runtime,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub ctx: egui::Context,
    pub dark: bool,
    pub sidebar_open: bool,
    pub conns: Vec<Conn>,
    pub ops: HashMap<String, (Operator, String)>,
    pub p: Pane,
    pub panes: Vec<Pane>,
    pub active: usize,
    /// Index of the panel currently being drawn or updated (see `visit`).
    pub cur_i: usize,
    /// Panel whose close button was pressed this frame.
    pub close_req: Option<usize>,
    pub pane_rects: Vec<egui::Rect>,
    /// Columns the split layout asks for (4 panels with 2 columns is a 2×2 grid).
    pub max_cols: usize,
    /// A storage card being dragged out of Overview / the sidebar, and the open right-click menu on a card.
    pub card_drag: Option<String>,
    /// Folder contents seen by the card view (`conn|path` → 0..=3 entries) and the lookups still running.
    pub peek: HashMap<String, usize>,
    pub peeking: HashSet<String>,
    pub card_menu: Option<(String, egui::Pos2)>,
    pub page: Page,
    pub settings: Settings,
    pub toasts: Vec<Toast>,
    pub next_toast: u64,
    pub cancelled: HashSet<u64>,
    pub dialog: Option<Dialog>,
    pub preview: Option<PreviewState>,
    pub form: ConnectForm,
    pub presets: Vec<Preset>,
    pub drag: Option<Drag>,
    pub drop_target: Option<String>,
    pub crumb_rects: Vec<(String, egui::Rect)>,
    pub focus_filter: bool,
    pub palette: Palette,
    /// Free and total bytes per drive.
    pub free: HashMap<String, (u64, u64)>,
    /// Folder behind each saved "Local folder" connection.
    pub roots: HashMap<String, Option<PathBuf>>,
    /// The path being typed (and whether the box still needs focus).
    pub path_edit: Option<(String, bool)>,
    /// A paste event arrived for the V key that is still down.
    pub pasted: bool,
    pub native: Vec<Native>,
    /// Cancel flags of running zip jobs, by toast.
    pub jobs: HashMap<u64, Arc<AtomicBool>>,
    pub thumbs: Thumbs,
    /// Cached registry state for the Settings page.
    pub default_handler: Option<bool>,
    pub dev: crate::devices::State,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        theme::install_fonts(&cc.egui_ctx);
        let dark = cc.egui_ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false);
        let (tx, rx) = channel();
        let mut app = Self {
            rt: tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime"),
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
            dark,
            sidebar_open: true,
            conns: core::load().unwrap_or_default(),
            ops: HashMap::new(),
            p: Pane::default(),
            panes: vec![Pane::default()],
            active: 0,
            cur_i: 0,
            close_req: None,
            pane_rects: vec![],
            max_cols: 2,
            card_drag: None,
            card_menu: None,
            peek: HashMap::new(),
            peeking: HashSet::new(),
            page: Page::Browse,
            settings: core::load_settings(),
            toasts: vec![],
            next_toast: 1,
            cancelled: HashSet::new(),
            dialog: None,
            preview: None,
            form: ConnectForm::default(),
            presets: presets(),
            drag: None,
            drop_target: None,
            crumb_rects: vec![],
            focus_filter: false,
            palette: theme::palette(dark),
            free: HashMap::new(),
            roots: HashMap::new(),
            path_edit: None,
            pasted: false,
            native: vec![],
            jobs: HashMap::new(),
            thumbs: Thumbs::default(),
            default_handler: None,
            dev: Default::default(),
            upd: Default::default(),
        };
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::remove_file(exe.with_extension("old")); // left by the last self-update
        }
        app.check_updates(false);
        match crate::link_backend::LinkBackend::start(app.receive_dir()) {
            Ok(b) => app.dev.backend = Some(std::sync::Arc::new(b)),
            Err(e) => eprintln!("device transfer unavailable: {e}"),
        }
        theme::apply(&app.ctx, &app.palette);
        app.palette = theme::palette(app.dark);
        app.scan_drives();
        if let Some(dir) = shell::startup_dir(std::env::args_os()) {
            app.open_local(&dir);
        }
        app
    }

    pub fn sink(&self) -> Sink {
        Sink { tx: self.tx.clone(), ctx: self.ctx.clone() }
    }

    pub fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        self.palette = theme::palette(dark);
        theme::apply(&self.ctx, &self.palette);
    }

    // ---- toasts ----------------------------------------------------------------------------------------------------
    pub fn toast(&mut self, kind: ToastKind, title: impl Into<String>, desc: impl Into<String>) -> u64 {
        let id = self.next_toast;
        self.next_toast += 1;
        let expires = (kind != ToastKind::Loading).then(|| Instant::now() + Duration::from_secs(5));
        self.toasts.push(Toast { id, kind, title: title.into(), desc: desc.into(), expires, cancellable: false });
        id
    }
    pub fn toast_update(&mut self, id: u64, kind: ToastKind, title: Option<String>, desc: String, secs: u64) {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.id == id) {
            t.kind = kind;
            if let Some(x) = title {
                t.title = x;
            }
            t.desc = desc;
            t.cancellable = false;
            t.expires = (kind != ToastKind::Loading).then(|| Instant::now() + Duration::from_secs(secs));
        }
    }
    pub fn loading_toast(&mut self, title: String, cancellable: bool) -> u64 {
        let id = self.toast(ToastKind::Loading, title, "");
        if let Some(t) = self.toasts.iter_mut().find(|t| t.id == id) {
            t.cancellable = cancellable;
        }
        id
    }

    // ---- connections / navigation ----------------------------------------------------------------------------------
    pub fn op_pub(&mut self, id: &str) -> Result<(Operator, String), String> {
        if let Some(x) = self.ops.get(id) {
            return Ok(x.clone());
        }
        let x = match id.strip_prefix("pc:") {
            Some(root) => (core::operator("fs", [("root".into(), root.into())].into())?, "fs".into()),
            None => core::conn_op(id)?,
        };
        self.ops.insert(id.to_string(), x.clone());
        Ok(x)
    }

    // ---- panels ----------------------------------------------------------------------------------------------------
    /// Swap panel `i` with the working slot. Calling it twice with the same `i` puts everything back.
    fn enter(&mut self, i: usize) {
        std::mem::swap(&mut self.p, &mut self.panes[i]);
    }

    /// Run `f` as if panel `i` were the active one.
    pub fn visit(&mut self, i: usize, f: impl FnOnce(&mut App)) {
        let prev = std::mem::replace(&mut self.cur_i, i);
        if i == self.active {
            f(self);
        } else {
            self.enter(i);
            f(self);
            self.enter(i);
        }
        self.cur_i = prev;
    }

    pub fn set_active(&mut self, j: usize) {
        if j == self.active || j >= self.panes.len() {
            return;
        }
        self.enter(self.active); // park the working panel, leaving a blank in the slot
        self.enter(j);
        self.active = j;
    }

    /// Remove panel `i` (never the last one). The neighbour before it becomes active if it was the active one.
    pub fn close_pane(&mut self, i: usize) {
        if self.panes.len() < 2 || i >= self.panes.len() {
            return;
        }
        if i == self.active {
            self.set_active(if i > 0 { i - 1 } else { 1 });
        }
        self.panes.remove(i).stop();
        if self.active > i {
            self.active -= 1;
        }
    }

    pub fn close_button(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        if ui::icon_button(ui, &p, Kind::Ghost, "x", "Close panel").clicked() {
            self.close_req = Some(self.cur_i);
        }
    }

    pub fn set_panes(&mut self, n: usize) {
        let n = n.clamp(1, MAX_PANES);
        if self.active >= n {
            self.set_active(0);
        }
        for q in self.panes.iter().skip(n) {
            q.stop();
        }
        self.panes.truncate(n);
        while self.panes.len() < n {
            self.panes.push(Pane::default());
        }
    }

    /// Reload every panel that is showing folder `dir` of connection `conn`.
    pub fn refresh_matching(&mut self, conn: &str, dir: &str) {
        for i in 0..self.panes.len() {
            self.visit(i, |a| {
                if a.p.cur.as_ref().is_some_and(|c| c.id == conn && same(dir, &c.path)) {
                    a.refresh();
                }
            });
        }
    }

    fn stop_list(&self) {
        self.p.gen_.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn go_home(&mut self) {
        self.p.remember();
        self.path_edit = None;
        self.scan_drives(); // fresh free space
        self.p.run = next_run();
        self.stop_list();
        self.p.cur = None;
        self.p.entries.clear();
        self.p.view.clear();
        self.p.sel.clear();
        self.p.in_search = false;
        self.p.searching = false;
        self.p.loading = false;
        self.p.error = None;
    }

    pub fn browse(&mut self, id: &str, path: &str) {
        self.peek.clear(); // folder contents may have changed
        if self.p.cur.as_ref().is_some_and(|c| c.id != id || !same(&c.path, path)) {
            self.p.remember();
        }
        self.path_edit = None;
        self.p.run = next_run();
        let me = self.p.run;
        self.p.cur = Some(Cur { id: id.to_string(), path: path.to_string() });
        self.p.entries.clear();
        self.p.view.clear();
        self.p.sel.clear();
        self.p.anchor = None;
        self.p.error = None;
        self.p.note.clear();
        self.p.in_search = false;
        self.p.searching = false;
        self.p.scanned = 0;
        self.p.loading = true;
        self.p.reveal = None;
        if matches!(self.p.sort_key, SortKey::Relevance | SortKey::Location) {
            (self.p.sort_key, self.p.sort_asc) = (SortKey::Name, true);
        }
        self.p.f.reset(); // a fresh folder starts with fresh filters, like the old interface
        let op = match self.op_pub(id) {
            Ok((op, _)) => op,
            Err(e) => {
                self.p.loading = false;
                self.p.error = Some(("Couldn't load this folder".into(), e));
                return;
            }
        };
        let (sink, path, g) = (self.sink(), path.to_string(), self.p.gen_.clone());
        let live = g.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        self.rt.spawn(async move {
            let s2 = sink.clone();
            let res = core::stream(&op, &path, move |batch| {
                core::list_live(&g, live) && {
                    s2.send(Msg::Entries { run: me, batch });
                    true
                }
            })
            .await;
            sink.send(Msg::ListDone { run: me, res });
        });
    }

    pub fn refresh(&mut self) {
        if let Some(c) = &self.p.cur
            && !self.p.in_search
        {
            let (id, path) = (c.id.clone(), c.path.clone());
            self.browse(&id, &path);
        }
    }

    pub fn deep_search(&mut self) {
        let Some(c) = &self.p.cur else { return };
        let (id, path) = (c.id.clone(), c.path.clone());
        let name = self.p.f.name.trim().to_lowercase();
        let mut wanted: Vec<String> = vec![];
        for t in &self.p.f.types() {
            let t = t.as_str();
            let group = KIND_EXT.iter().find(|(k, _)| *k == t || *k == t.trim_end_matches('s'));
            match group {
                Some((_, x)) => wanted.extend(x.iter().map(|s| s.to_string())),
                None if matches!(t, "folder" | "folders" | "other") => {}
                None => wanted.push(t.to_string()),
            }
        }
        wanted.sort();
        wanted.dedup();
        if name.is_empty() && wanted.is_empty() {
            self.p.note = "Type a name or pick a type first, then search.".into();
            return;
        }
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        let local = self.local_dir();
        self.p.searched = self.location();
        self.p.query = self.p.f.name.trim().to_string();
        self.p.stopped_at = None;
        self.p.started = Some(std::time::Instant::now());
        (self.p.sort_key, self.p.sort_asc) = (SortKey::Relevance, true);
        self.p.run = next_run();
        let me = self.p.run;
        self.p.entries.clear();
        self.p.sel.clear();
        self.p.error = None;
        self.p.note.clear();
        self.p.in_search = true;
        self.p.searching = true;
        self.p.loading = false;
        self.p.scanned = 0;
        self.p.view_dirty = true;
        let (sink, g) = (self.sink(), self.p.gen_.clone());
        let live = g.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        if let Some(root) = local {
            std::thread::spawn(move || {
                let cancel = AtomicBool::new(false);
                search::search(&root, &name, &wanted, &cancel, |b| {
                    if !core::list_live(&g, live) {
                        cancel.store(true, Ordering::Relaxed);
                        return;
                    }
                    let entries = b.hits.into_iter().filter_map(|h| {
                        let rel = h.path.strip_prefix(&root).ok()?.to_string_lossy().replace('\\', "/");
                        let name = h.path.file_name()?.to_string_lossy().into_owned();
                        Some(Entry { name, path: join_p(&path, &rel), is_dir: h.is_dir, size: h.size, modified: h.modified })
                    });
                    sink.send(Msg::Hits { run: me, scanned: b.scanned, batch: entries.collect() });
                });
                sink.send(Msg::ListDone { run: me, res: Ok(()) });
            });
            return;
        }
        self.rt.spawn(async move {
            let s2 = sink.clone();
            let res = core::scan(&op, &path, &name, &wanted, move |h| {
                core::list_live(&g, live) && {
                    s2.send(Msg::Hits { run: me, scanned: h.scanned, batch: h.entries });
                    true
                }
            })
            .await;
            sink.send(Msg::ListDone { run: me, res });
        });
    }

    fn finish_clock(&mut self) {
        if let Some(t) = self.p.started.take() {
            self.p.took = t.elapsed().as_secs_f32();
        }
    }

    pub fn stop_search(&mut self) {
        self.finish_clock();
        self.p.run = next_run();
        self.p.searching = false;
        self.stop_list();
    }

    fn add_entries(&mut self, batch: Vec<Entry>) {
        for e in batch {
            self.p.entries.push(e);
        }
        self.p.view_dirty = true;
    }

    pub fn selected(&self) -> Vec<Entry> {
        self.p.entries.iter().filter(|e| self.p.sel.contains(&e.path)).cloned().collect()
    }

    // ---- file operations -------------------------------------------------------------------------------------------
    pub fn start_upload(&mut self, paths: Vec<PathBuf>, dest: String) {
        let Some(c) = &self.p.cur else { return };
        if paths.is_empty() {
            return;
        }
        let id = c.id.clone();
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        let toast = self.loading_toast(format!("Uploading {}", plural(paths.len(), "item")), true);
        let (sink, me) = (self.sink(), core::begin_transfer());
        self.rt.spawn(async move {
            let s2 = sink.clone();
            let res =
                core::upload_core(&op, &dest, &paths, || core::transfer_live(me), move |p| s2.send(Msg::Progress { toast, p: p.clone() }))
                    .await;
            sink.send(Msg::Transferred { toast, upload: true, conn: id, dest, res });
        });
    }

    pub fn start_download(&mut self, dest: PathBuf) {
        let items = self.selected();
        let Some(c) = &self.p.cur else { return };
        if items.is_empty() {
            return;
        }
        let id = c.id.clone();
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        let toast = self.loading_toast(format!("Downloading {}", plural(items.len(), "item")), true);
        let (sink, me) = (self.sink(), core::begin_transfer());
        let items: Vec<Item> = items.iter().map(|e| Item { path: e.path.clone(), is_dir: e.is_dir }).collect();
        self.rt.spawn(async move {
            let s2 = sink.clone();
            let res = core::download_core(
                &op,
                &items,
                &dest,
                || core::transfer_live(me),
                move |p| s2.send(Msg::Progress { toast, p: p.clone() }),
            )
            .await;
            sink.send(Msg::Transferred { toast, upload: false, conn: String::new(), dest: String::new(), res });
        });
    }

    /// Drag from the active panel onto panel `j`: copy the selection into the folder that panel shows.
    pub fn copy_to_pane(&mut self, j: usize) {
        let items = self.selected();
        let (Some(src), Some(dst)) = (self.p.cur.as_ref().map(|c| c.id.clone()), self.panes.get(j).and_then(|q| q.cur.as_ref())) else {
            self.toast(ToastKind::Info, "Open a storage in that panel first", "Then drop onto it to copy.");
            return;
        };
        let (dconn, dest) = (dst.id.clone(), dst.path.clone());
        if items.is_empty() || self.copy_between_local(&items, &src, &dconn, &dest) {
            return;
        }
        let (Ok((sop, _)), Ok((dop, _))) = (self.op_pub(&src), self.op_pub(&dconn)) else { return };
        let toast = self.loading_toast(format!("Copying {}", plural(items.len(), "item")), true);
        let (sink, me) = (self.sink(), core::begin_transfer());
        let list: Vec<Item> = items.iter().map(|e| Item { path: e.path.clone(), is_dir: e.is_dir }).collect();
        let tmp = std::env::temp_dir()
            .join("ztorage-copy")
            .join(format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        // ponytail: goes through a temp folder (download, then upload); stream straight across if huge copies matter
        self.rt.spawn(async move {
            let res = async {
                let s2 = sink.clone();
                let down =
                    core::download_core(&sop, &list, &tmp, || core::transfer_live(me), |p| s2.send(Msg::Progress { toast, p: p.clone() }))
                        .await?;
                let locals: Vec<PathBuf> = items.iter().map(|e| tmp.join(&e.name)).filter(|p| p.exists()).collect();
                let s3 = sink.clone();
                let mut up = core::upload_core(
                    &dop,
                    &dest,
                    &locals,
                    || core::transfer_live(me),
                    move |p| s3.send(Msg::Progress { toast, p: p.clone() }),
                )
                .await?;
                up.failed.extend(down.failed);
                Ok(up)
            }
            .await;
            let _ = tokio::fs::remove_dir_all(&tmp).await;
            sink.send(Msg::Transferred { toast, upload: true, conn: dconn, dest, res });
        });
    }

    /// Native file dialogs block, so they run on their own thread and report back with a message.
    pub fn pick(&self, kind: Pick) {
        let sink = self.sink();
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new();
            let paths = match kind {
                Pick::Files => d.set_title("Choose files to upload").pick_files(),
                Pick::Folders => d.set_title("Choose folders to upload").pick_folders(),
                Pick::DownloadTo => d.set_title("Download to…").pick_folder().map(|p| vec![p]),
            };
            sink.send(Msg::Picked { kind, paths: paths.unwrap_or_default() });
        });
    }

    pub fn create_folder(&mut self, name: String) {
        let Some(c) = &self.p.cur else { return };
        let (id, path) = (c.id.clone(), join_p(&c.path, &name));
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        let sink = self.sink();
        self.rt.spawn(async move {
            let res = core::make_dir(&op, &path).await;
            sink.send(Msg::Created { name, res });
        });
    }

    pub fn rename(&mut self, e: Entry, name: String) {
        let Some(c) = &self.p.cur else { return };
        let id = c.id.clone();
        if self.root_of(&id).is_some() {
            return self.rename_local(e, name);
        }
        let to = join_p(dir_of(&e.path), &name);
        let Ok((op, scheme)) = self.op_pub(&id) else {
            return;
        };
        let (sink, from) = (self.sink(), e.path.clone());
        self.rt.spawn(async move {
            let res = core::move_core(&op, &scheme, &from, &to, e.is_dir).await;
            sink.send(Msg::Renamed { from, to, name, res });
        });
    }

    pub fn delete(&mut self, items: Vec<Entry>, forever: bool) {
        let Some(c) = &self.p.cur else { return };
        let id = c.id.clone();
        if self.root_of(&id).is_some() {
            return self.delete_local(items, forever);
        }
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        let toast = self.loading_toast("Deleting…".into(), false);
        let sink = self.sink();
        let gone: Vec<String> = items.iter().map(|e| e.path.clone()).collect();
        let list: Vec<Item> = items.iter().map(|e| Item { path: e.path.clone(), is_dir: e.is_dir }).collect();
        self.rt.spawn(async move {
            let res = core::delete_items(&op, &list).await;
            sink.send(Msg::Deleted { toast, conn: id, gone, res });
        });
    }

    /// Drag-move: `target` is "/" or "/a/b". Items already there, and folders onto themselves, are skipped.
    pub fn move_to(&mut self, target: &str) {
        let Some(c) = &self.p.cur else { return };
        let id = c.id.clone();
        let tdir = trim_slash(target).to_string();
        let items: Vec<Entry> =
            self.selected().into_iter().filter(|e| dir_of(&e.path) != tdir && !(e.is_dir && same(&e.path, &tdir))).collect();
        if items.is_empty() {
            return;
        }
        if let Some(dest) = self.os_path(&id, &tdir) {
            let paths = items.iter().filter_map(|e| self.os_path(&id, &e.path)).collect();
            return self.transfer(dest, paths, true, false);
        }
        let Ok((op, scheme)) = self.op_pub(&id) else {
            return;
        };
        let toast = self.loading_toast(format!("Moving {}…", plural(items.len(), "item")), false);
        let sink = self.sink();
        self.rt.spawn(async move {
            let (mut done, mut first_fail) = (vec![], None);
            for (i, e) in items.iter().enumerate() {
                sink.send(Msg::Moving { toast, desc: format!("{}/{} · {}", i + 1, items.len(), e.name) });
                match core::move_core(&op, &scheme, &e.path, &join_p(&tdir, &e.name), e.is_dir).await {
                    Ok(()) => done.push(e.path.clone()),
                    Err(x) => {
                        first_fail.get_or_insert(format!("{}: {x}", e.name));
                    }
                }
            }
            sink.send(Msg::Moved { toast, done, total: items.len(), first_fail });
        });
    }

    pub fn open_entry(&mut self, e: Entry) {
        if e.is_dir {
            if let Some(c) = &self.p.cur {
                let id = c.id.clone();
                self.browse(&id, &to_abs(&e.path));
            }
        } else {
            // like Explorer: a file on this computer opens in its program (Preview is in the right-click menu)
            let id = self.p.cur.as_ref().map(|c| c.id.clone()).unwrap_or_default();
            match self.os_path(&id, &e.path) {
                Some(p) => {
                    self.native.push(Native::Open(p));
                    self.ctx.request_repaint();
                }
                None => self.open_preview(e),
            }
        }
    }

    pub fn connect(&mut self) {
        let p = &self.presets[self.form.kind];
        if p.id == "gdrive" {
            let app = if self.form.has_google {
                crate::google::load_app()
            } else {
                let v = |k: &str| self.form.values.get(k).map(|s| s.trim().to_string()).unwrap_or_default();
                Some(crate::google::GoogleApp { client_id: v("client_id"), client_secret: v("client_secret") })
                    .filter(|a| !a.client_id.is_empty() && !a.client_secret.is_empty())
            };
            let Some(app) = app else {
                self.form.error = "Enter the client ID and client secret of your Google OAuth client.".into();
                return;
            };
            let name = self.form.name.trim().to_string();
            self.form.busy = true;
            self.form.error.clear();
            let sink = self.sink();
            self.rt.spawn(async move {
                sink.send(Msg::Connected(crate::google::connect(name, app).await));
            });
            return;
        }
        let mut opts: HashMap<String, String> = p
            .fields
            .iter()
            .map(|f| (f.key.to_string(), self.form.values.get(f.key).cloned().unwrap_or_else(|| f.value.to_string()).trim().to_string()))
            .collect();
        if p.id == "do" {
            let region = opts.get("region").cloned().unwrap_or_default();
            opts.insert("endpoint".into(), format!("https://{region}.digitaloceanspaces.com"));
        }
        let (name, kind, scheme) = (self.form.name.trim().to_string(), p.id.to_string(), p.scheme.to_string());
        self.form.busy = true;
        self.form.error.clear();
        let sink = self.sink();
        self.rt.spawn(async move {
            sink.send(Msg::Connected(core::add_connection(name, kind, scheme, opts).await));
        });
    }

    // ---- messages --------------------------------------------------------------------------------------------------
    /// Run `f` on the panel that started list run `run`; a run nobody owns any more is dropped.
    fn in_run(&mut self, run: u64, f: impl FnOnce(&mut App)) {
        let mut f = Some(f);
        for i in 0..self.panes.len() {
            self.visit(i, |a| {
                if a.p.run == run {
                    if let Some(f) = f.take() {
                        f(a);
                    }
                } else if let Some(k) = a.p.tabs.iter().position(|t| t.run == run)
                    && let Some(f) = f.take()
                {
                    // a background tab: make it the working one just for this message
                    let mut tabs = std::mem::take(&mut a.p.tabs);
                    std::mem::swap(&mut a.p, &mut tabs[k]);
                    f(a);
                    std::mem::swap(&mut a.p, &mut tabs[k]);
                    a.p.tabs = tabs;
                }
            });
        }
    }

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Entries { run, batch } => self.in_run(run, |a| a.add_entries(batch)),
            Msg::Hits { run, scanned, batch } => self.in_run(run, |a| {
                a.p.scanned = scanned;
                a.add_entries(batch);
                if a.p.entries.len() >= MAX_HITS {
                    a.stop_search();
                    a.p.stopped_at = Some(MAX_HITS);
                }
            }),
            Msg::ListDone { run, res } => self.in_run(run, |a| {
                a.p.loading = false;
                a.p.searching = false;
                a.p.view_dirty = true;
                a.finish_clock();
                if let Some(path) = a.p.reveal.take() {
                    a.rebuild_view();
                    a.scroll_to(a.p.view.iter().position(|&i| a.p.entries[i].path == path));
                }
                if let Err(e) = res {
                    a.p.error = Some((if a.p.in_search { "Search failed" } else { "Couldn't load this folder" }.into(), e));
                }
            }),
            Msg::Connected(res) => {
                self.form.busy = false;
                match res {
                    Ok((c, op)) => {
                        self.ops.insert(c.id.clone(), (op, c.scheme.clone()));
                        self.dialog = None;
                        self.toast(ToastKind::Success, format!("Connected “{}”", c.name), "");
                        let id = c.id.clone();
                        self.conns.push(c);
                        self.browse(&id, "/");
                    }
                    Err(e) => self.form.error = e,
                }
            }
            Msg::Progress { toast, p } => {
                let pct = if p.total > 0 { (p.done as f64 / p.total as f64 * 100.0).round() as u64 } else { 100 };
                self.toast_update(
                    toast,
                    ToastKind::Loading,
                    None,
                    format!("{}/{} files · {pct}% · {}", p.files_done, p.files_total, p.current),
                    0,
                );
                if let Some(t) = self.toasts.iter_mut().find(|t| t.id == toast) {
                    t.cancellable = true;
                }
            }
            Msg::Transferred { toast, upload, conn, dest, res } => {
                let cancelled = self.cancelled.remove(&toast);
                match res {
                    Ok(s) => {
                        let bits: Vec<String> = [
                            (s.skipped > 0).then(|| format!("{} skipped (already exist)", s.skipped)),
                            s.failed.first().map(|f| format!("{} failed: {f}", s.failed.len())),
                        ]
                        .into_iter()
                        .flatten()
                        .collect();
                        if cancelled {
                            self.toasts.retain(|t| t.id != toast);
                            self.toast(
                                ToastKind::Warning,
                                "Transfer cancelled",
                                format!("{} finished first", plural(s.done as usize, "file")),
                            );
                        } else {
                            let kind = if s.failed.is_empty() { ToastKind::Success } else { ToastKind::Warning };
                            self.toast_update(
                                toast,
                                kind,
                                Some(format!("{} {}", if upload { "Uploaded" } else { "Downloaded" }, plural(s.done as usize, "file"))),
                                bits.join(" · "),
                                7,
                            );
                        }
                        if upload {
                            self.refresh_matching(&conn, &dest);
                        }
                    }
                    Err(e) => self.toast_update(
                        toast,
                        ToastKind::Error,
                        Some(format!("{} failed", if upload { "Upload" } else { "Download" })),
                        e,
                        8,
                    ),
                }
            }
            Msg::Created { name, res } => match res {
                Ok(()) => {
                    self.toast(ToastKind::Success, format!("Created “{name}”"), "");
                    self.refresh();
                }
                Err(e) => {
                    self.toast(ToastKind::Error, "Couldn't create folder", e);
                }
            },
            Msg::Renamed { from, to, name, res } => match res {
                Ok(()) => {
                    if let Some(e) = self.p.entries.iter_mut().find(|e| e.path == from) {
                        e.name = name.clone();
                        e.path = to.clone();
                    }
                    self.p.sel = HashSet::from([to.clone()]);
                    self.p.anchor = Some(to);
                    self.p.view_dirty = true;
                    self.toast(ToastKind::Success, "Renamed", name);
                }
                Err(e) => {
                    self.toast(ToastKind::Error, "Couldn't rename", e);
                }
            },
            Msg::Deleted { toast, conn, gone, res } => match res {
                Ok(()) => {
                    let n = gone.len();
                    let gone: HashSet<String> = gone.into_iter().collect();
                    for i in 0..self.panes.len() {
                        self.visit(i, |a| {
                            if a.p.cur.as_ref().is_some_and(|c| c.id == conn) {
                                a.p.entries.retain(|e| !gone.contains(&e.path));
                                a.p.sel.retain(|s| !gone.contains(s));
                                a.p.view_dirty = true;
                            }
                        });
                    }
                    self.toast_update(toast, ToastKind::Success, Some(format!("Deleted {}", plural(n, "item"))), String::new(), 4);
                }
                Err(e) => {
                    self.toast_update(toast, ToastKind::Error, Some("Delete failed".into()), e, 8);
                    self.refresh(); // some items may already be gone
                }
            },
            Msg::Moving { toast, desc } => self.toast_update(toast, ToastKind::Loading, None, desc, 0),
            Msg::Moved { toast, done, total, first_fail } => {
                let moved: HashSet<String> = done.into_iter().collect();
                self.p.entries.retain(|e| !moved.contains(&e.path));
                self.p.sel.retain(|p| !moved.contains(p));
                self.p.view_dirty = true;
                let kind = if first_fail.is_some() { ToastKind::Warning } else { ToastKind::Success };
                self.toast_update(toast, kind, Some(format!("Moved {} of {}", moved.len(), total)), first_fail.unwrap_or_default(), 6);
            }
            Msg::Picked { kind, paths } => {
                if paths.is_empty() {
                    return;
                }
                match kind {
                    Pick::DownloadTo => self.start_download(paths[0].clone()),
                    _ => {
                        if let Some(c) = &self.p.cur {
                            let dest = c.path.clone();
                            self.start_upload(paths, dest);
                        }
                    }
                }
            }
            Msg::Preview { path, res } => self.preview_loaded(&path, res),
            Msg::Drives { drives, folders } => self.drives_listed(drives, folders),
            Msg::Thumb { key, thumb } => self.thumb_loaded(key, thumb),
            Msg::Percent { toast, pct } => {
                self.toast_update(toast, ToastKind::Loading, None, format!("{pct}%"), 0);
                if let Some(t) = self.toasts.iter_mut().find(|t| t.id == toast) {
                    t.cancellable = true;
                }
            }
            Msg::Local { toast, res, dirs } => {
                self.jobs.remove(&toast);
                match res {
                    Ok(done) => self.toast_update(toast, ToastKind::Success, Some(done), String::new(), 5),
                    Err(e) => self.toast_update(toast, ToastKind::Error, Some("That didn't work".into()), e, 8),
                }
                self.refresh_local(&dirs);
            }
            Msg::Update { manual, res } => self.on_update(manual, res),
            Msg::Updated { rel, res } => self.on_updated(rel, res),
            Msg::Peek { key, n } => {
                self.peeking.remove(&key);
                self.peek.insert(key, n);
            }
            Msg::External { toast, res } => match res {
                Ok(p) => {
                    self.toasts.retain(|t| t.id != toast);
                    if let Err(e) = open::that(&p) {
                        self.toast(ToastKind::Error, "Couldn't open the file", e.to_string());
                    }
                }
                Err(e) => self.toast_update(toast, ToastKind::Error, Some("Couldn't open the file".into()), e, 8),
            },
        }
    }

    pub fn open_external(&mut self, e: Entry) {
        let Some(c) = &self.p.cur else { return };
        let id = c.id.clone();
        if let Some(p) = self.os_path(&id, &e.path) {
            self.native.push(Native::Open(p));
            return;
        }
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        let toast = self.loading_toast(format!("Opening {}…", e.name), false);
        let sink = self.sink();
        let dir = std::env::temp_dir()
            .join("ztorage-open")
            .join(format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        self.rt.spawn(async move {
            let items = [Item { path: e.path.clone(), is_dir: false }];
            let res = match core::download_core(&op, &items, &dir, || true, |_| {}).await {
                Ok(s) if s.failed.is_empty() => Ok(dir.join(&e.name)),
                Ok(s) => Err(s.failed.join("; ")),
                Err(x) => Err(x),
            };
            sink.send(Msg::External { toast, res });
        });
    }

    fn drain(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            self.handle(m);
        }
        let now = Instant::now();
        self.toasts.retain(|t| t.expires.is_none_or(|x| x > now));
        if let Some(next) = self.toasts.iter().filter_map(|t| t.expires).min() {
            self.ctx.request_repaint_after(next.saturating_duration_since(now) + Duration::from_millis(20));
        }
        if self.p.view_dirty {
            self.rebuild_view();
        }
    }

    // ---- layout ----------------------------------------------------------------------------------------------------
    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let key = |ctx: &egui::Context, m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let cmd = |ctx: &egui::Context, k: Key| key(ctx, Modifiers::COMMAND, k);
        if cmd(ctx, Key::B) {
            self.sidebar_open = !self.sidebar_open;
        }
        let blocked = self.dialog.is_some() || self.preview.is_some() || self.page != Page::Browse;
        self.clipboard_keys(ctx, blocked || self.p.cur.is_none() || ctx.egui_wants_keyboard_input());
        if blocked {
            return;
        }
        // tabs (more modifiers first: consume_key ignores extra Shift / Alt)
        let n = self.p.tabs.len() + 1;
        if cmd(ctx, Key::T) {
            self.new_tab_here();
        } else if cmd(ctx, Key::W) {
            if n > 1 {
                self.close_tab(self.p.tab_at);
            } else {
                self.close_pane(self.active);
            }
        } else if key(ctx, Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab) {
            self.switch_tab((self.p.tab_at + n - 1) % n);
        } else if cmd(ctx, Key::Tab) {
            self.switch_tab((self.p.tab_at + 1) % n);
        }
        if self.p.cur.is_some() && cmd(ctx, Key::K) {
            self.focus_filter = true;
        }
        // an open menu keeps the keys (Esc closes it)
        if ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) {
            return;
        }
        if key(ctx, Modifiers::ALT, Key::ArrowLeft) {
            self.history(true);
        } else if key(ctx, Modifiers::ALT, Key::ArrowRight) {
            self.history(false);
        }
        if self.p.cur.is_none() {
            return;
        }
        if cmd(ctx, Key::L) {
            self.edit_path();
        }
        if !self.cards_on() {
            let step = if key(ctx, Modifiers::NONE, Key::ArrowDown) {
                1
            } else if key(ctx, Modifiers::NONE, Key::ArrowUp) {
                -1
            } else {
                0
            };
            if step != 0 {
                self.move_selection(step);
            }
        }
        if self.p.in_search && self.p.sel.len() == 1 && key(ctx, Modifiers::COMMAND, Key::Enter) {
            let path = self.selected().remove(0).path;
            self.reveal(&path);
            return;
        }
        if cmd(ctx, Key::A) {
            self.p.sel = self.p.view.iter().map(|&i| self.p.entries[i].path.clone()).collect();
        }
        let plain = |ctx: &egui::Context, k: Key| key(ctx, Modifiers::NONE, k);
        if key(ctx, Modifiers::ALT, Key::ArrowUp) || plain(ctx, Key::Backspace) {
            self.up();
        } else if plain(ctx, Key::F5) {
            self.refresh();
        } else if plain(ctx, Key::Delete) {
            let shift = ctx.input(|i| i.modifiers.shift);
            self.ask_delete(shift);
        } else if plain(ctx, Key::F2) {
            self.ask_rename();
        } else if plain(ctx, Key::Escape) {
            self.p.sel.clear();
        } else if plain(ctx, Key::Enter) && self.p.sel.len() == 1 {
            let e = self.selected().remove(0);
            self.open_entry(e);
        }
    }

    pub fn ask_delete(&mut self, forever: bool) {
        let items = self.selected();
        if items.is_empty() {
            return;
        }
        let names = items.iter().take(5).map(|e| e.name.clone()).collect::<Vec<_>>().join(", ")
            + &if items.len() > 5 { format!(" and {} more", items.len() - 5) } else { String::new() };
        let recycle = !forever && self.local_dir().is_some();
        let n = plural(items.len(), "item");
        let (title, desc, label) = if recycle {
            (format!("Move {n} to the Recycle Bin?"), format!("{names}. You can restore from the Recycle Bin."), "Move to Recycle Bin")
        } else {
            (format!("Delete {n}?"), format!("{names}. Folders are deleted with everything inside. This can't be undone."), "Delete")
        };
        self.dialog = Some(Dialog::Confirm { title, desc, label: label.into(), action: ConfirmAction::Delete(items, forever) });
    }

    pub fn ask_rename(&mut self) {
        if self.p.sel.len() != 1 {
            return;
        }
        let e = self.selected().remove(0);
        self.dialog = Some(Dialog::Prompt {
            title: format!("Rename {}", if e.is_dir { "folder" } else { "file" }),
            value: e.name.clone(),
            ok: "Rename".into(),
            error: String::new(),
            rename: Some(e),
            first: true,
        });
    }

    pub fn ask_new_folder(&mut self) {
        self.dialog = Some(Dialog::Prompt {
            title: "New folder".into(),
            value: String::new(),
            ok: "Create".into(),
            error: String::new(),
            rename: None,
            first: true,
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let w = if self.sidebar_open { 248.0 } else { 60.0 };
        Panel::left("sidebar")
            .exact_size(w)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.sidebar).inner_margin(Margin::same(8)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.add(
                        egui::Image::new(egui::include_image!("../assets/logo-mark.png"))
                            .fit_to_exact_size(vec2(if self.sidebar_open { 40.0 } else { 30.0 }, 28.0))
                            .maintain_aspect_ratio(true),
                    );
                    if self.sidebar_open {
                        ui.label(ui::strong("Ztorage").size(16.0));
                    }
                });
                ui.add_space(14.0);
                if self.sidebar_open {
                    ui.label(RichText::new("Workspace").size(12.0).color(p.muted_fg));
                }
                if self.nav_item(ui, "dashboard", "Overview", self.page == Page::Browse && self.p.cur.is_none()).clicked() {
                    self.page = Page::Browse;
                    self.go_home();
                }
                if self.nav_item(ui, "smartphone", "Devices", self.page == Page::Devices).clicked() {
                    self.page = Page::Devices;
                }
                ui.add_space(6.0);
                if self.sidebar_open {
                    ui.label(RichText::new("Storage").size(12.0).color(p.muted_fg));
                }
                // the storages scroll, so Settings stays reachable in a short window
                let room = (ui.available_height() - 80.0).max(72.0);
                egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                    let mut open = None;
                    let (pc, saved): (Vec<Conn>, Vec<Conn>) = self.conns.iter().cloned().partition(|c| is_pc(&c.id));
                    for c in saved {
                        self.storage_item(ui, c, &mut open);
                    }
                    if self.nav_item(ui, "plus", "Connect storage", false).clicked() {
                        self.open_connect();
                    }
                    ui.add_space(6.0);
                    if self.sidebar_open {
                        ui.label(RichText::new("This PC").size(12.0).color(p.muted_fg));
                    }
                    for c in pc {
                        self.storage_item(ui, c, &mut open);
                    }
                    if let Some(id) = open {
                        self.page = Page::Browse;
                        self.browse(&id, "/");
                    }
                });
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    if self.nav_item(ui, if self.dark { "sun" } else { "moon" }, "Light / dark", false).clicked() {
                        self.set_dark(!self.dark);
                    }
                    if self.nav_item(ui, "sliders", "Settings", self.page == Page::Settings).clicked() {
                        self.page = Page::Settings;
                        self.default_handler = None;
                    }
                });
            });
    }

    fn storage_item(&mut self, ui: &mut egui::Ui, c: Conn, open: &mut Option<String>) {
        let on = self.page == Page::Browse && self.p.cur.as_ref().is_some_and(|x| x.id == c.id);
        let r = self.nav_item(ui, storage_icon(&c), &c.name, on);
        if let Some(&(free, _)) = self.free.get(&c.id)
            && self.sidebar_open
        {
            let at = r.rect.right_center() - vec2(8.0, 0.0);
            let text = format!("{} free", fmt_size(free));
            ui.painter().text(at, egui::Align2::RIGHT_CENTER, text, egui::FontId::proportional(11.0), self.palette.muted_fg);
        }
        if crate::split::drag_moved(&r) {
            self.card_drag.get_or_insert_with(|| c.id.clone());
        }
        if r.clicked() {
            *open = Some(c.id);
        }
    }

    fn nav_item(&self, ui: &mut egui::Ui, ico: &str, label: &str, selected: bool) -> egui::Response {
        let p = self.palette;
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click_and_drag());
        if selected || r.hovered() {
            ui.painter().rect_filled(rect, 8.0, if selected { p.accent } else { p.accent.gamma_multiply(0.55) });
        }
        let ir = egui::Rect::from_center_size(
            egui::pos2(rect.left() + if self.sidebar_open { 20.0 } else { rect.width() / 2.0 }, rect.center().y),
            vec2(18.0, 18.0),
        );
        icon(ico, 18.0, p.foreground).paint_at(ui, ir);
        if self.sidebar_open {
            let galley = ui.painter().layout(label.to_string(), egui::FontId::proportional(14.0), p.foreground, rect.width() - 52.0);
            ui.painter().galley(egui::pos2(rect.left() + 38.0, rect.center().y - galley.size().y / 2.0), galley, p.foreground);
        }
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        if self.sidebar_open { r } else { r.on_hover_text(label) }
    }

    pub fn open_connect(&mut self) {
        self.form = ConnectForm { has_google: crate::google::load_app().is_some(), ..Default::default() };
        self.dialog = Some(Dialog::Connect);
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        self.crumb_rects.clear();
        Panel::top("bar")
            .exact_size(52.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.background).inner_margin(Margin::symmetric(12, 8)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if ui::icon_button(
                        ui,
                        &p,
                        Kind::Ghost,
                        "panel-left",
                        if self.sidebar_open { "Collapse sidebar" } else { "Expand sidebar" },
                    )
                    .clicked()
                    {
                        self.sidebar_open = !self.sidebar_open;
                    }
                    if self.panes.len() == 1 || self.page != Page::Browse {
                        self.breadcrumb(ui);
                    }
                    if self.page == Page::Browse {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.p.cur.is_some() {
                                self.filter_box(ui);
                            }
                            self.split_menu(ui);
                        });
                    }
                });
            });
    }

    /// Choose the split layout; options that don't fit the window are disabled.
    fn split_menu(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let area = egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            vec2(ui.ctx().content_rect().width() - if self.sidebar_open { 248.0 } else { 60.0 }, ui.ctx().content_rect().height() - 52.0),
        );
        let cap = self.capacity(area);
        let r = ui::icon_button(ui, &p, Kind::Ghost, "columns", "Split view");
        egui::Popup::menu(&r).show(|ui| {
            for (n, cols, label) in [
                (1, 1, "Single panel"),
                (2, 2, "2 panels"),
                (3, 3, "3 panels"),
                (4, 4, "4 panels in a row"),
                (4, 2, "4 panels, 2 × 2 grid"),
            ] {
                let on = n == self.panes.len() && (n == 1 || cols == self.max_cols);
                let text = format!("{}{label}", if on { "✓  " } else { "     " });
                if ui.add_enabled(n <= cap, egui::Button::new(text).frame(false).min_size(vec2(200.0, 28.0))).clicked() {
                    self.set_layout(n, cols);
                    ui.close();
                }
            }
        });
    }

    pub(crate) fn breadcrumb(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let sep = |ui: &mut egui::Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            icon("chevron-right", 14.0, p.muted_fg).paint_at(ui, r);
        };
        ui.spacing_mut().item_spacing.x = 6.0;
        if self.page != Page::Browse {
            ui.label(RichText::new(if self.page == Page::Settings { "Settings" } else { "Devices" }).color(p.foreground));
            return;
        }
        if self.path_edit.is_some() && self.cur_i == self.active && self.p.cur.is_some() {
            let w = if self.panes.len() > 1 { ui.available_width() - 60.0 } else { ui.available_width() - 340.0 };
            self.path_box(ui, w.max(120.0));
            return;
        }
        let Some(cur) = &self.p.cur else {
            ui.label(RichText::new("Overview").color(p.foreground));
            return;
        };
        let name = self.conns.iter().find(|c| c.id == cur.id).map(|c| c.name.clone()).unwrap_or_default();
        let parts: Vec<String> = cur.path.split('/').filter(|s| !s.is_empty()).map(String::from).collect();
        let mut go: Option<Option<String>> = None; // Some(None) = home, Some(Some(path)) = folder
        let link = |ui: &mut egui::Ui, t: &str| {
            ui.add(egui::Label::new(RichText::new(t).color(p.muted_fg)).sense(Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
        };
        let mut edit = false;
        let here = |ui: &mut egui::Ui, t: &str| {
            ui.add(egui::Label::new(t).sense(Sense::click())).on_hover_text("Click to type a path (Ctrl+L)").clicked()
        };
        if link(ui, "Overview").clicked() {
            go = Some(None);
        }
        sep(ui);
        if parts.is_empty() {
            edit = here(ui, &name);
        } else {
            let r = link(ui, &name);
            if self.cur_i == self.active {
                self.crumb_rects.push(("/".into(), r.rect));
            }
            if r.clicked() {
                go = Some(Some("/".into()));
            }
            // a long path keeps its last folders; "…" goes to the one above them
            let tail = if self.p.in_search { 130.0 } else { 0.0 }; // "Search results"
            let room = ui.available_width() - tail - if self.panes.len() > 1 { 40.0 } else { 340.0 };
            let width = |s: &str| s.chars().count() as f32 * 7.5 + 26.0;
            let (mut first, mut used) = (parts.len(), 40.0);
            while first > 0 && (first == parts.len() || used + width(&parts[first - 1]) < room) {
                first -= 1;
                used += width(&parts[first]);
            }
            let mut acc = String::new();
            for (i, part) in parts.iter().enumerate() {
                if i + 1 < first {
                    acc.push('/');
                    acc.push_str(part);
                    continue;
                }
                sep(ui);
                acc.push('/');
                acc.push_str(part);
                if i == parts.len() - 1 {
                    edit = here(ui, part);
                } else {
                    let r = link(ui, if i < first { "…" } else { part });
                    if self.cur_i == self.active {
                        self.crumb_rects.push((acc.clone(), r.rect));
                    }
                    if r.clicked() {
                        go = Some(Some(acc.clone()));
                    }
                }
            }
        }
        match go {
            Some(None) => self.go_home(),
            Some(Some(path)) => {
                let id = self.p.cur.as_ref().unwrap().id.clone();
                self.browse(&id, &path);
            }
            None => {}
        }
        if self.p.in_search {
            sep(ui);
            ui.label(RichText::new("Search results").color(p.foreground));
        }
        if edit && self.cur_i == self.active {
            self.edit_path();
        }
    }

    fn filter_box(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let r = Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.control)).corner_radius(8).inner_margin(Margin::symmetric(8, 0)).show(
            ui,
            |ui| {
                ui.set_width(256.0);
                ui.set_height(32.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(icon("search", 16.0, p.muted_fg));
                    let w = ui.available_width() - 56.0;
                    let te = ui.add(
                        egui::TextEdit::singleline(&mut self.p.f.name)
                            .frame(egui::Frame::NONE)
                            .hint_text(RichText::new("Filter this folder").color(p.muted_fg))
                            .desired_width(w)
                            .align(egui::Align2::LEFT_CENTER)
                            .id(egui::Id::unique("filter_box")),
                    );
                    ui::kbd(ui, &p, if cfg!(target_os = "macos") { "⌘ K" } else { "Ctrl K" });
                    te
                })
                .inner
            },
        );
        let te = r.inner;
        if self.focus_filter {
            te.request_focus();
            self.focus_filter = false;
        }
        if te.changed() {
            self.p.view_dirty = true;
        }
        if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.deep_search();
        }
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::local::hotspot::stop();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.run_native();
        self.drain();
        self.link_tick();
        self.watch_drag_out(); // before the widgets: leaving the window may end their drag
        self.shortcuts(&ctx);
        self.sidebar(ui);
        self.top_bar(ui);
        CentralPanel::default().frame(Frame::new().fill(self.palette.background)).show(ui, |ui| match self.page {
            Page::Settings => self.settings_view(ui),
            Page::Devices => self.devices_view(ui),
            Page::Browse => self.panes_view(ui),
        });
        // One border per edge: sidebar's right edge and the top bar's bottom edge (each panel boxing itself doubled the corner).
        let (full, sw) = (ctx.content_rect(), if self.sidebar_open { 248.0 } else { 60.0 });
        let line = Stroke::new(1.0, self.palette.border);
        ui.painter().vline(full.left() + sw - 0.5, full.y_range(), line);
        ui.painter().hline(full.left() + sw..=full.right(), full.top() + 52.0 - 0.5, line);
        self.card_menu_view(&ctx);
        self.dialogs(&ctx);
        self.toasts_view(&ctx);
        self.drop_overlay(&ctx);
        self.thumbs_tick();
    }
}

pub fn storage_icon(c: &Conn) -> &'static str {
    match c.kind.as_str() {
        "pc-folder" => "folder",
        "fs" | "pc-drive" | "pc-other" => "hard-drive",
        _ => "cloud",
    }
}

pub fn card_frame(p: &Palette) -> Frame {
    Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(12)
}

pub fn warn_color(p: &Palette, k: ToastKind) -> Color32 {
    match k {
        ToastKind::Success => p.success,
        ToastKind::Warning => p.warning,
        ToastKind::Error => p.destructive,
        ToastKind::Info | ToastKind::Loading => p.primary,
    }
}
