//! Application state, background work and the top-level layout. Views live in home.rs, files.rs and dialogs.rs.
use crate::{
    core::{self, Conn, Entry, Item, Progress, Summary},
    icons::icon,
    theme::{self, Palette},
    ui::{self, Kind},
};
use chrono::{Datelike, NaiveDate};
use egui::{Align, CentralPanel, Color32, Frame, Layout, Margin, Panel, RichText, Sense, Stroke, vec2};
use opendal::Operator;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};

pub const PAGE_PAD: f32 = 24.0;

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
    Entries { run: u64, batch: Vec<Entry> },
    ListDone { run: u64, res: Result<(), String> },
    Hits { run: u64, scanned: u64, batch: Vec<Entry> },
    Connected(Result<(Conn, Operator), String>),
    Progress { toast: u64, p: Progress },
    Transferred { toast: u64, upload: bool, dest: String, res: Result<Summary, String> },
    Created { name: String, res: Result<(), String> },
    Renamed { from: String, to: String, name: String, res: Result<(), String> },
    Deleted { toast: u64, gone: Vec<String>, res: Result<(), String> },
    Moving { toast: u64, desc: String },
    Moved { toast: u64, done: Vec<String>, total: usize, first_fail: Option<String> },
    Picked { kind: Pick, paths: Vec<PathBuf> },
    Preview { path: String, res: Result<Vec<u8>, String> },
    External { toast: u64, res: Result<PathBuf, String> },
}

#[derive(Clone)]
pub struct Sink {
    tx: Sender<Msg>,
    ctx: egui::Context,
}
impl Sink {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        self.ctx.request_repaint();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum SortKey {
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
    Delete(Vec<Entry>),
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
    pub kind: String,
    pub size: SizeFilter,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub cal_month: NaiveDate,
    pub cal_pending: bool,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: String::new(),
            size: SizeFilter::Any,
            from: None,
            to: None,
            cal_month: chrono::Local::now().date_naive().with_day(1).unwrap(),
            cal_pending: false,
        }
    }
}

impl Filters {
    /// Clear every filter; the calendar keeps showing the month the user was on.
    pub fn reset(&mut self) {
        *self = Self { cal_month: self.cal_month, ..Self::default() };
    }

    pub fn active(&self) -> bool {
        !self.name.is_empty() || !self.kind.is_empty() || self.from.is_some() || self.size != SizeFilter::Any
    }
}

pub struct App {
    pub rt: tokio::runtime::Runtime,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub ctx: egui::Context,
    pub dark: bool,
    pub sidebar_open: bool,
    pub conns: Vec<Conn>,
    pub ops: HashMap<String, (Operator, String)>,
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
    pub exts: HashMap<String, usize>,
    pub f: Filters,
    pub note: String,
    pub error: Option<(String, String)>,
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
    pub row_rects: Vec<(String, bool, egui::Rect)>,
    pub focus_filter: bool,
    pub scroll_set: Option<f32>,
    pub palette: Palette,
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
            exts: HashMap::new(),
            f: Filters::default(),
            note: String::new(),
            error: None,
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
            row_rects: vec![],
            focus_filter: false,
            scroll_set: None,
            palette: theme::palette(dark),
        };
        theme::apply(&app.ctx, &app.palette);
        app.palette = theme::palette(app.dark);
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
    fn loading_toast(&mut self, title: String, cancellable: bool) -> u64 {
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
        let x = core::conn_op(id)?;
        self.ops.insert(id.to_string(), x.clone());
        Ok(x)
    }

    pub fn go_home(&mut self) {
        self.run += 1;
        core::cancel_list();
        self.cur = None;
        self.entries.clear();
        self.view.clear();
        self.sel.clear();
        self.in_search = false;
        self.searching = false;
        self.loading = false;
        self.error = None;
    }

    pub fn browse(&mut self, id: &str, path: &str) {
        self.run += 1;
        let me = self.run;
        self.cur = Some(Cur { id: id.to_string(), path: path.to_string() });
        self.entries.clear();
        self.view.clear();
        self.sel.clear();
        self.anchor = None;
        self.exts.clear();
        self.error = None;
        self.note.clear();
        self.in_search = false;
        self.searching = false;
        self.scanned = 0;
        self.loading = true;
        self.f.reset(); // a fresh folder starts with fresh filters, like the old interface
        let op = match self.op_pub(id) {
            Ok((op, _)) => op,
            Err(e) => {
                self.loading = false;
                self.error = Some(("Couldn't load this folder".into(), e));
                return;
            }
        };
        let (sink, path, live) = (self.sink(), path.to_string(), core::begin_list());
        self.rt.spawn(async move {
            let s2 = sink.clone();
            let res = core::stream(&op, &path, move |batch| {
                core::list_live(live) && {
                    s2.send(Msg::Entries { run: me, batch });
                    true
                }
            })
            .await;
            sink.send(Msg::ListDone { run: me, res });
        });
    }

    pub fn refresh(&mut self) {
        if let Some(c) = &self.cur
            && !self.in_search
        {
            let (id, path) = (c.id.clone(), c.path.clone());
            self.browse(&id, &path);
        }
    }

    pub fn deep_search(&mut self) {
        let Some(c) = &self.cur else { return };
        let (id, path) = (c.id.clone(), c.path.clone());
        let name = self.f.name.trim().to_lowercase();
        let mut wanted: Vec<String> = vec![];
        for t in self
            .f
            .kind
            .to_lowercase()
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(|t| t.trim_start_matches('.'))
            .filter(|t| !t.is_empty())
        {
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
            self.note = "Type a name and/or an extension (e.g. php, sh) first, then search all subfolders.".into();
            return;
        }
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        self.run += 1;
        let me = self.run;
        self.entries.clear();
        self.sel.clear();
        self.exts.clear();
        self.error = None;
        self.note.clear();
        self.in_search = true;
        self.searching = true;
        self.loading = false;
        self.scanned = 0;
        self.view_dirty = true;
        let (sink, live) = (self.sink(), core::begin_list());
        self.rt.spawn(async move {
            let s2 = sink.clone();
            let res = core::scan(&op, &path, &name, &wanted, move |h| {
                core::list_live(live) && {
                    s2.send(Msg::Hits { run: me, scanned: h.scanned, batch: h.entries });
                    true
                }
            })
            .await;
            sink.send(Msg::ListDone { run: me, res });
        });
    }

    pub fn stop_search(&mut self) {
        self.run += 1;
        self.searching = false;
        core::cancel_list();
    }

    fn add_entries(&mut self, batch: Vec<Entry>) {
        for e in batch {
            if !e.is_dir {
                let x = ext_of(&e.name);
                if !x.is_empty() {
                    *self.exts.entry(x).or_default() += 1;
                }
            }
            self.entries.push(e);
        }
        self.view_dirty = true;
    }

    pub fn selected(&self) -> Vec<Entry> {
        self.entries.iter().filter(|e| self.sel.contains(&e.path)).cloned().collect()
    }

    // ---- file operations -------------------------------------------------------------------------------------------
    pub fn start_upload(&mut self, paths: Vec<PathBuf>, dest: String) {
        let Some(c) = &self.cur else { return };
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
            sink.send(Msg::Transferred { toast, upload: true, dest, res });
        });
    }

    pub fn start_download(&mut self, dest: PathBuf) {
        let items = self.selected();
        let Some(c) = &self.cur else { return };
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
            sink.send(Msg::Transferred { toast, upload: false, dest: String::new(), res });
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
        let Some(c) = &self.cur else { return };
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
        let Some(c) = &self.cur else { return };
        let id = c.id.clone();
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

    pub fn delete(&mut self, items: Vec<Entry>) {
        let Some(c) = &self.cur else { return };
        let id = c.id.clone();
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        let toast = self.loading_toast("Deleting…".into(), false);
        let sink = self.sink();
        let gone: Vec<String> = items.iter().map(|e| e.path.clone()).collect();
        let list: Vec<Item> = items.iter().map(|e| Item { path: e.path.clone(), is_dir: e.is_dir }).collect();
        self.rt.spawn(async move {
            let res = core::delete_items(&op, &list).await;
            sink.send(Msg::Deleted { toast, gone, res });
        });
    }

    /// Drag-move: `target` is "/" or "/a/b". Items already there, and folders onto themselves, are skipped.
    pub fn move_to(&mut self, target: &str) {
        let Some(c) = &self.cur else { return };
        let id = c.id.clone();
        let tdir = trim_slash(target).to_string();
        let items: Vec<Entry> =
            self.selected().into_iter().filter(|e| dir_of(&e.path) != tdir && !(e.is_dir && same(&e.path, &tdir))).collect();
        if items.is_empty() {
            return;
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
            if let Some(c) = &self.cur {
                let id = c.id.clone();
                self.browse(&id, &to_abs(&e.path));
            }
        } else {
            self.open_preview(e);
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
    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Entries { run, batch } if run == self.run => self.add_entries(batch),
            Msg::Hits { run, scanned, batch } if run == self.run => {
                self.scanned = scanned;
                self.add_entries(batch);
            }
            Msg::ListDone { run, res } if run == self.run => {
                self.loading = false;
                self.searching = false;
                self.view_dirty = true;
                if let Err(e) = res {
                    self.error = Some((if self.in_search { "Search failed" } else { "Couldn't load this folder" }.into(), e));
                }
            }
            Msg::Entries { .. } | Msg::Hits { .. } | Msg::ListDone { .. } => {}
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
            Msg::Transferred { toast, upload, dest, res } => {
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
                        if upload && self.cur.as_ref().is_some_and(|c| same(&dest, &c.path)) {
                            self.refresh();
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
                    if let Some(e) = self.entries.iter_mut().find(|e| e.path == from) {
                        e.name = name.clone();
                        e.path = to.clone();
                    }
                    self.sel = HashSet::from([to.clone()]);
                    self.anchor = Some(to);
                    self.view_dirty = true;
                    self.toast(ToastKind::Success, "Renamed", name);
                }
                Err(e) => {
                    self.toast(ToastKind::Error, "Couldn't rename", e);
                }
            },
            Msg::Deleted { toast, gone, res } => match res {
                Ok(()) => {
                    let n = gone.len();
                    let gone: HashSet<String> = gone.into_iter().collect();
                    self.entries.retain(|e| !gone.contains(&e.path));
                    self.sel.clear();
                    self.view_dirty = true;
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
                self.entries.retain(|e| !moved.contains(&e.path));
                self.sel.retain(|p| !moved.contains(p));
                self.view_dirty = true;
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
                        if let Some(c) = &self.cur {
                            let dest = c.path.clone();
                            self.start_upload(paths, dest);
                        }
                    }
                }
            }
            Msg::Preview { path, res } => self.preview_loaded(&path, res),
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
        let Some(c) = &self.cur else { return };
        let id = c.id.clone();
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
        if self.view_dirty {
            self.rebuild_view();
        }
    }

    // ---- layout ----------------------------------------------------------------------------------------------------
    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let cmd = |ctx: &egui::Context, k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if cmd(ctx, Key::B) {
            self.sidebar_open = !self.sidebar_open;
        }
        if self.cur.is_none() || self.dialog.is_some() {
            return;
        }
        if cmd(ctx, Key::K) {
            self.focus_filter = true;
        }
        if ctx.egui_wants_keyboard_input() || self.preview.is_some() {
            return;
        }
        if cmd(ctx, Key::A) {
            self.sel = self.view.iter().map(|&i| self.entries[i].path.clone()).collect();
        }
        let key = |ctx: &egui::Context, k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if key(ctx, Key::Delete) {
            self.ask_delete();
        } else if key(ctx, Key::F2) {
            self.ask_rename();
        } else if key(ctx, Key::Escape) {
            self.sel.clear();
        } else if key(ctx, Key::Enter) && self.sel.len() == 1 {
            let e = self.selected().remove(0);
            self.open_entry(e);
        }
    }

    pub fn ask_delete(&mut self) {
        let items = self.selected();
        if items.is_empty() {
            return;
        }
        let names = items.iter().take(5).map(|e| e.name.clone()).collect::<Vec<_>>().join(", ")
            + &if items.len() > 5 { format!(" and {} more", items.len() - 5) } else { String::new() };
        self.dialog = Some(Dialog::Confirm {
            title: format!("Delete {}?", plural(items.len(), "item")),
            desc: format!("{names}. Folders are deleted with everything inside. This can't be undone."),
            label: "Delete".into(),
            action: ConfirmAction::Delete(items),
        });
    }

    pub fn ask_rename(&mut self) {
        if self.sel.len() != 1 {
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
            .frame(Frame::new().fill(p.sidebar).stroke(Stroke::new(1.0, p.border)).inner_margin(Margin::same(8)))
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
                if self.nav_item(ui, "dashboard", "Overview", self.cur.is_none()).clicked() {
                    self.go_home();
                }
                ui.add_space(6.0);
                if self.sidebar_open {
                    ui.label(RichText::new("Storage").size(12.0).color(p.muted_fg));
                }
                let mut open = None;
                for c in self.conns.clone() {
                    let on = self.cur.as_ref().is_some_and(|x| x.id == c.id);
                    if self.nav_item(ui, if c.kind == "fs" { "hard-drive" } else { "cloud" }, &c.name, on).clicked() {
                        open = Some(c.id);
                    }
                }
                if let Some(id) = open {
                    self.browse(&id, "/");
                }
                if self.nav_item(ui, "plus", "Connect storage", false).clicked() {
                    self.open_connect();
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    if self.nav_item(ui, if self.dark { "sun" } else { "moon" }, "Light / dark", false).clicked() {
                        self.set_dark(!self.dark);
                    }
                });
            });
    }

    fn nav_item(&self, ui: &mut egui::Ui, ico: &str, label: &str, selected: bool) -> egui::Response {
        let p = self.palette;
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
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
            .frame(Frame::new().fill(p.background).stroke(Stroke::new(1.0, p.border)).inner_margin(Margin::symmetric(12, 8)))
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
                    self.breadcrumb(ui);
                    if self.cur.is_some() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.filter_box(ui));
                    }
                });
            });
    }

    fn breadcrumb(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let sep = |ui: &mut egui::Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            icon("chevron-right", 14.0, p.muted_fg).paint_at(ui, r);
        };
        ui.spacing_mut().item_spacing.x = 6.0;
        let Some(cur) = &self.cur else {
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
        if link(ui, "Overview").clicked() {
            go = Some(None);
        }
        sep(ui);
        if parts.is_empty() {
            ui.label(&name);
        } else {
            let r = link(ui, &name);
            self.crumb_rects.push(("/".into(), r.rect));
            if r.clicked() {
                go = Some(Some("/".into()));
            }
            let mut acc = String::new();
            for (i, part) in parts.iter().enumerate() {
                sep(ui);
                acc.push('/');
                acc.push_str(part);
                if i == parts.len() - 1 {
                    ui.label(part);
                } else {
                    let r = link(ui, part);
                    self.crumb_rects.push((acc.clone(), r.rect));
                    if r.clicked() {
                        go = Some(Some(acc.clone()));
                    }
                }
            }
        }
        match go {
            Some(None) => self.go_home(),
            Some(Some(path)) => {
                let id = self.cur.as_ref().unwrap().id.clone();
                self.browse(&id, &path);
            }
            None => {}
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
                        egui::TextEdit::singleline(&mut self.f.name)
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
            self.view_dirty = true;
        }
        if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.deep_search();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain();
        self.shortcuts(&ctx);
        self.sidebar(ui);
        self.top_bar(ui);
        CentralPanel::default().frame(Frame::new().fill(self.palette.background)).show(ui, |ui| {
            if self.cur.is_some() {
                self.files_view(ui);
            } else {
                self.home_view(ui);
            }
        });
        self.dialogs(&ctx);
        self.toasts_view(&ctx);
        self.drop_overlay(&ctx);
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
