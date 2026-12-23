//! The File Explorer side of the app: This PC, local file operations, history, tabs, the path box, shell actions and
//! thumbnails. Everything here works on folders of this computer (storages with the `fs` scheme).
use crate::{
    app::*,
    core::{self, Conn, Entry, Item},
    local::{archive, clipboard, drives, menu, shell, thumbs},
    ui::{self, Kind},
};
use egui::{Frame, Margin, RichText, Ui};
use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Built-in storages (drives and known folders) have ids `pc:<path>`; they are never saved and can't be removed.
pub fn is_pc(id: &str) -> bool {
    id.starts_with("pc:")
}

fn pc_conn(path: &str, name: String, kind: &str) -> Conn {
    Conn { id: format!("pc:{path}"), name, kind: kind.into(), scheme: "fs".into() }
}

/// True when `dest` is `src` itself or somewhere below it (links and letter case resolved).
pub fn inside(dest: &Path, src: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    real(dest).starts_with(real(src))
}

/// `base.ext`, or `base (2).ext`… whichever does not exist yet.
fn free_name(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{base}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{base} ({n}).{ext}"));
        n += 1;
    }
    p
}

/// Permanent delete that never follows a link out of the folder.
fn remove_forever(p: &Path) -> std::io::Result<()> {
    let m = std::fs::symlink_metadata(p)?;
    if m.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        // a link to a folder needs remove_dir; neither call touches the target
        std::fs::remove_file(p).or_else(|e| std::fs::remove_dir(p).map_err(|_| e))
    }
}

pub enum Cmd {
    Open,
    NewTab,
    Preview,
    OpenWith,
    Cut,
    Copy,
    Paste,
    Compress,
    Extract,
    Reveal,
    CopyPath,
    Terminal,
    Properties,
    More,
}

/// Shell actions that open Windows dialogs or modal loops; they run at the start of the next frame, outside any widget code.
pub enum Native {
    Open(PathBuf),
    OpenWith(PathBuf),
    Properties(PathBuf),
    Reveal(PathBuf),
    Terminal(PathBuf),
    Menu(Vec<PathBuf>),
    DragOut(Vec<PathBuf>),
}

// ---- thumbnails ------------------------------------------------------------------------------------------------------
const THUMB_PX: u32 = 160;
const THUMB_CAP: usize = 200; // 200 × 160² × 4 B ≈ 20 MB at the very most

#[derive(Default)]
pub struct ThumbQueue {
    want: Vec<(String, PathBuf)>,
    busy: HashSet<String>,
}

#[derive(Default)]
pub struct Thumbs {
    cache: HashMap<String, (Option<egui::TextureHandle>, u64)>,
    queue: Arc<(Mutex<ThumbQueue>, Condvar)>,
    /// What the cards drawn this frame still need.
    want: Vec<(String, PathBuf)>,
    frame: u64,
    started: bool,
}

impl App {
    // ---- this PC -----------------------------------------------------------------------------------------------------
    /// Drives can block for a second (dead network drive), so they are listed on a thread.
    pub fn scan_drives(&self) {
        let sink = self.sink();
        std::thread::spawn(move || sink.send(Msg::Drives { drives: drives::drives(), folders: drives::known_folders() }));
    }

    pub fn drives_listed(&mut self, list: Vec<drives::Drive>, folders: Vec<(String, PathBuf)>) {
        let mut pc = vec![];
        for d in list {
            let root = d.root.to_string_lossy().into_owned();
            let letter = root.trim_end_matches(['\\', '/']);
            let conn = pc_conn(&root, if letter.is_empty() { d.label } else { format!("{} ({letter})", d.label) }, "pc-drive");
            if d.total > 0 {
                self.free.insert(conn.id.clone(), (d.free, d.total));
            }
            pc.push(conn);
        }
        pc.extend(folders.into_iter().map(|(name, p)| pc_conn(&p.to_string_lossy(), name, "pc-folder")));
        // keep what was added on demand (a network path typed or passed on the command line)
        let extra: Vec<Conn> = self.conns.iter().filter(|c| c.kind == "pc-other" && !pc.iter().any(|n| n.id == c.id)).cloned().collect();
        self.conns.retain(|c| !is_pc(&c.id));
        self.conns.extend(pc);
        self.conns.extend(extra);
    }

    /// The folder on this computer behind a storage, if it is one.
    pub fn root_of(&mut self, id: &str) -> Option<PathBuf> {
        if let Some(r) = id.strip_prefix("pc:") {
            return Some(r.into());
        }
        if !self.conns.iter().any(|c| c.id == id && c.scheme == "fs") {
            return None;
        }
        self.roots.entry(id.to_string()).or_insert_with(|| core::conn_root(id).and_then(|r| std::path::absolute(r).ok())).clone()
    }

    pub fn os_path(&mut self, id: &str, path: &str) -> Option<PathBuf> {
        let mut p = self.root_of(id)?;
        p.extend(path.split('/').filter(|s| !s.is_empty()));
        Some(p)
    }

    /// The folder the panel shows, when it is on this computer.
    pub fn local_dir(&mut self) -> Option<PathBuf> {
        let c = self.p.cur.as_ref()?;
        let (id, path) = (c.id.clone(), c.path.clone());
        self.os_path(&id, &path)
    }

    pub fn sel_paths(&mut self) -> Vec<PathBuf> {
        let Some(id) = self.p.cur.as_ref().map(|c| c.id.clone()) else { return vec![] };
        self.selected().iter().filter_map(|e| self.os_path(&id, &e.path)).collect()
    }

    /// Show any folder of this computer, reusing the current storage when the folder is inside it.
    pub fn open_local(&mut self, dir: &Path) {
        let Ok(dir) = std::path::absolute(dir) else { return };
        let rel = |root: &Path| dir.strip_prefix(root).ok().map(|r| to_abs(&r.to_string_lossy().replace('\\', "/")));
        let cur = self.p.cur.as_ref().map(|c| c.id.clone());
        let (id, path) = match cur.and_then(|id| Some((self.root_of(&id)?, id))).and_then(|(r, id)| Some((id, rel(&r)?))) {
            Some(x) => x,
            None => {
                let root: PathBuf = dir.components().take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir)).collect();
                let mut name = root.to_string_lossy().into_owned();
                if name.as_bytes().get(1) == Some(&b':') {
                    name = name.to_uppercase();
                }
                let conn = pc_conn(&name, name.clone(), "pc-other");
                let id = conn.id.clone();
                if !self.conns.iter().any(|c| c.id == id) {
                    self.conns.push(conn);
                }
                (id, rel(&root).unwrap_or_else(|| "/".into()))
            }
        };
        self.page = Page::Browse;
        self.browse(&id, &path);
    }

    /// Where the panel is, as text: the OS path, or `storage name/folder`.
    pub fn location(&mut self) -> String {
        if let Some(d) = self.local_dir() {
            return d.display().to_string();
        }
        let Some(c) = &self.p.cur else { return String::new() };
        let name = self.conns.iter().find(|x| x.id == c.id).map(|x| x.name.as_str()).unwrap_or_default();
        format!("{name}/{}", trim_slash(&c.path))
    }

    // ---- navigation --------------------------------------------------------------------------------------------------
    pub fn up(&mut self) {
        let Some(c) = &self.p.cur else { return };
        let (id, path) = (c.id.clone(), c.path.clone());
        if !trim_slash(&path).is_empty() {
            self.browse(&id, &to_abs(dir_of(trim_slash(&path))));
        } else if let Some(parent) = id.strip_prefix("pc:").and_then(|r| Path::new(r).parent()) {
            let parent = parent.to_path_buf();
            self.open_local(&parent);
        } else {
            self.go_home();
        }
    }

    pub fn history(&mut self, back: bool) {
        let Some((id, path)) = (if back { self.p.back.pop() } else { self.p.fwd.pop() }) else { return };
        let (mut b, mut f) = (std::mem::take(&mut self.p.back), std::mem::take(&mut self.p.fwd));
        if let Some(c) = &self.p.cur {
            if back { &mut f } else { &mut b }.push((c.id.clone(), c.path.clone()));
        }
        self.browse(&id, &path);
        (self.p.back, self.p.fwd) = (b, f);
    }

    /// Ctrl+L or a click on the current folder name: type a path.
    pub fn edit_path(&mut self) {
        let text = match self.local_dir() {
            Some(d) => d.display().to_string(),
            None => match &self.p.cur {
                Some(c) => to_abs(&c.path),
                None => String::new(),
            },
        };
        self.path_edit = Some((text, true));
    }

    pub fn path_box(&mut self, ui: &mut Ui, width: f32) {
        let Some((mut text, first)) = self.path_edit.take() else { return };
        let te = ui.add(egui::TextEdit::singleline(&mut text).desired_width(width).margin(Margin::symmetric(8, 6)));
        if first {
            te.request_focus();
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), te.id) {
                let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()));
                st.cursor.set_char_range(Some(all));
                st.store(ui.ctx(), te.id);
            }
        }
        if te.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.go_to(text.trim().trim_matches('"'));
            }
        } else {
            self.path_edit = Some((text, false));
        }
    }

    fn go_to(&mut self, text: &str) {
        let Some(id) = self.p.cur.as_ref().map(|c| c.id.clone()) else { return };
        if self.root_of(&id).is_none() {
            self.browse(&id, &to_abs(&text.replace('\\', "/")));
            return;
        }
        let mut dir = PathBuf::from(text);
        if text.len() == 2 && text.ends_with(':') {
            dir = format!("{text}\\").into();
        } else if dir.is_relative()
            && let Some(cur) = self.local_dir()
        {
            dir = cur.join(dir);
        }
        if dir.is_dir() {
            self.open_local(&dir);
        } else {
            self.toast(ToastKind::Error, "Not a folder", dir.display().to_string());
        }
    }

    // ---- tabs (per panel: the panel is the current tab, the others wait in it) ----------------------------------------
    pub fn switch_tab(&mut self, k: usize) {
        if k == self.p.tab_at || k > self.p.tabs.len() {
            return;
        }
        let mut all = std::mem::take(&mut self.p.tabs);
        let at = self.p.tab_at;
        all.insert(at, std::mem::take(&mut self.p));
        self.p = all.remove(k);
        self.p.tabs = all;
        self.p.tab_at = k;
        self.path_edit = None;
    }

    /// Open `path` of storage `id` in a new tab after the current one; `focus` switches to it.
    pub fn new_tab(&mut self, to: Option<(String, String)>, focus: bool) {
        let prev = self.p.tab_at;
        let k = prev + 1;
        self.p.tabs.insert(prev, Pane::default());
        self.switch_tab(k);
        if let Some((id, path)) = to {
            self.browse(&id, &path);
        }
        if !focus {
            self.switch_tab(prev);
        }
    }

    pub fn close_tab(&mut self, k: usize) {
        if self.p.tabs.is_empty() {
            return;
        }
        if k == self.p.tab_at {
            self.switch_tab(if k > 0 { k - 1 } else { 1 });
        }
        // `tabs` skips the current one, so positions after it shift down by one
        let i = if k > self.p.tab_at { k - 1 } else { k };
        self.p.tabs.remove(i).gen_.fetch_add(1, Ordering::SeqCst);
        if k < self.p.tab_at {
            self.p.tab_at -= 1;
        }
    }

    pub fn tab_bar(&mut self, ui: &mut Ui) {
        if self.p.tabs.is_empty() {
            return;
        }
        let p = self.palette;
        let title = |t: &Pane, conns: &[Conn]| match &t.cur {
            None => "Overview".to_string(),
            Some(c) if !trim_slash(&c.path).is_empty() => core::base_name(&c.path).to_string(),
            Some(c) => conns.iter().find(|x| x.id == c.id).map(|x| x.name.clone()).unwrap_or_default(),
        };
        let mut names: Vec<String> = self.p.tabs.iter().map(|t| title(t, &self.conns)).collect();
        names.insert(self.p.tab_at, title(&self.p, &self.conns));
        let (mut go, mut close, mut add) = (None, None, false);
        Frame::new().inner_margin(Margin { left: 12, right: 12, top: 6, bottom: 0 }).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (k, name) in names.iter().enumerate() {
                    let short: String =
                        if name.chars().count() > 22 { name.chars().take(21).chain(['…']).collect() } else { name.clone() };
                    let r =
                        ui.add(egui::Button::selectable(k == self.p.tab_at, RichText::new(short).color(p.foreground))).on_hover_text(name);
                    if r.clicked() {
                        go = Some(k);
                    }
                    if r.middle_clicked() || ui.add(egui::Button::new("×").frame(false)).on_hover_text("Close tab (Ctrl+W)").clicked() {
                        close = Some(k);
                    }
                    ui.add_space(6.0);
                }
                add = ui::icon_button(ui, &p, Kind::Ghost, "plus", "New tab (Ctrl+T)").clicked();
            });
        });
        if let Some(k) = close {
            self.close_tab(k);
        } else if let Some(k) = go {
            self.switch_tab(k);
        } else if add {
            self.new_tab_here();
        }
    }

    pub fn new_tab_here(&mut self) {
        let to = self.p.cur.as_ref().map(|c| (c.id.clone(), c.path.clone()));
        self.new_tab(to, true);
    }

    // ---- keyboard ----------------------------------------------------------------------------------------------------
    /// Ctrl+C / X / V and Shift+Delete. egui turns the first two into events and only reports a paste when the clipboard
    /// holds text, so files copied in Explorer are caught on the release of V instead.
    pub fn clipboard_keys(&mut self, ctx: &egui::Context, typing: bool) {
        let (mut copy, mut cut, mut paste, mut forever) = (false, false, false, false);
        ctx.input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Copy => copy = true,
                    egui::Event::Cut if i.modifiers.shift => forever = true,
                    egui::Event::Cut => cut = true,
                    egui::Event::Paste(_) => {
                        paste = true;
                        self.pasted = true;
                    }
                    egui::Event::Key { key: egui::Key::V, pressed: false, modifiers, .. } => {
                        paste |= modifiers.command && !self.pasted;
                        self.pasted = false;
                    }
                    _ => {}
                }
            }
        });
        if typing || self.local_dir().is_none() {
            return;
        }
        if forever {
            self.ask_delete(true);
        } else if copy {
            self.clip(false);
        } else if cut {
            self.clip(true);
        } else if paste {
            self.paste();
        }
    }

    pub fn clip(&mut self, cut: bool) {
        let paths = self.sel_paths();
        if paths.is_empty() {
            return;
        }
        match clipboard::set_files(&paths, cut) {
            Ok(()) => self.toast(ToastKind::Info, format!("{} {}", if cut { "Cut" } else { "Copied" }, plural(paths.len(), "item")), ""),
            Err(e) => self.toast(ToastKind::Error, "Clipboard", e),
        };
    }

    pub fn paste(&mut self) {
        let Some(dest) = self.local_dir() else { return };
        match clipboard::get_files() {
            Some((paths, cut)) => self.transfer(dest, paths, cut, cut),
            None => {
                self.toast(ToastKind::Info, "Nothing to paste", "Copy or cut files first.");
            }
        }
    }

    // ---- file operations ---------------------------------------------------------------------------------------------
    /// Copy or move with the Windows engine (it shows its own progress and conflict dialogs, so nothing is overwritten
    /// without asking). `empty_clip` clears the clipboard after a successful cut.
    pub fn transfer(&mut self, dest: PathBuf, paths: Vec<PathBuf>, mv: bool, empty_clip: bool) {
        if paths.iter().any(|p| p.is_dir() && inside(&dest, p)) {
            self.toast(ToastKind::Error, "A folder can't be copied into itself", dest.display().to_string());
            return;
        }
        if paths.is_empty() {
            return;
        }
        let n = plural(paths.len(), "item");
        let toast = self.loading_toast(format!("{} {n}…", if mv { "Moving" } else { "Copying" }), false);
        let sink = self.sink();
        std::thread::spawn(move || {
            let res = clipboard::paste_into(&dest, &paths, mv).map(|()| {
                if empty_clip {
                    let _ = clipboard::set_files(&[], false);
                }
                format!("{} {n}", if mv { "Moved" } else { "Copied" })
            });
            let mut dirs: Vec<PathBuf> = vec![dest];
            if mv {
                dirs.extend(paths.iter().filter_map(|p| p.parent().map(Path::to_path_buf)));
            }
            sink.send(Msg::Local { toast, res, dirs });
        });
    }

    /// Recycle Bin, or permanently after Shift+Delete.
    pub fn delete_local(&mut self, items: Vec<Entry>, forever: bool) {
        let Some(id) = self.p.cur.as_ref().map(|c| c.id.clone()) else { return };
        let paths: Vec<PathBuf> = items.iter().filter_map(|e| self.os_path(&id, &e.path)).collect();
        let toast = self.loading_toast("Deleting…".into(), false);
        let (sink, gone) = (self.sink(), items.into_iter().map(|e| e.path).collect());
        std::thread::spawn(move || {
            let res = if forever {
                paths.iter().try_for_each(|p| remove_forever(p).map_err(|e| format!("{}: {e}", p.display())))
            } else {
                drives::recycle(&paths)
            };
            sink.send(Msg::Deleted { toast, conn: id, gone, res });
        });
    }

    /// A plain OS rename: instant, and never replaces an existing item.
    pub fn rename_local(&mut self, e: Entry, name: String) {
        let Some(id) = self.p.cur.as_ref().map(|c| c.id.clone()) else { return };
        let Some(from) = self.os_path(&id, &e.path) else { return };
        let to = from.with_file_name(&name);
        let res = if name.contains([':', '*', '?', '"', '<', '>', '|']) {
            Err("A name can't contain : * ? \" < > |".into())
        } else if to.exists() && name.to_lowercase() != e.name.to_lowercase() {
            Err(format!("\"{name}\" already exists there"))
        } else {
            std::fs::rename(&from, &to).map_err(|e| e.to_string())
        };
        let new = join_p(dir_of(&e.path), &name);
        self.sink().send(Msg::Renamed { from: e.path, to: new, name, res });
    }

    pub fn compress(&mut self) {
        let paths = self.sel_paths();
        let Some(first) = paths.first() else { return };
        let Some(dir) = first.parent().map(Path::to_path_buf) else { return };
        let base = first.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Archive".into());
        let base = if first.is_dir() { first.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or(base) } else { base };
        let dest = free_name(&dir, &base, "zip");
        let name = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let toast = self.loading_toast(format!("Compressing to {name}"), true);
        let (cancel, sink) = (Arc::new(AtomicBool::new(false)), self.sink());
        self.jobs.insert(toast, cancel.clone());
        std::thread::spawn(move || {
            let mut last = u64::MAX;
            let res = archive::compress(&paths, &dest, &cancel, |done, total| {
                let pct = done * 100 / total.max(1);
                if pct != last {
                    last = pct;
                    sink.send(Msg::Percent { toast, pct });
                }
            })
            .map(|()| format!("Created {name}"));
            sink.send(Msg::Local { toast, res, dirs: vec![dir] });
        });
    }

    pub fn extract_here(&mut self) {
        let zips: Vec<PathBuf> = self.sel_paths().into_iter().filter(|p| ext_of(&p.to_string_lossy()) == "zip").collect();
        let Some(dir) = self.local_dir() else { return };
        if zips.is_empty() {
            return;
        }
        let toast = self.loading_toast(format!("Extracting {}", plural(zips.len(), "archive")), true);
        let (cancel, sink) = (Arc::new(AtomicBool::new(false)), self.sink());
        self.jobs.insert(toast, cancel.clone());
        std::thread::spawn(move || {
            let (mut skipped, mut dirs) = (0, vec![dir]);
            let res = zips.iter().try_for_each(|zip| {
                // next to the archive itself, which in search results is not the folder on screen
                let into = zip.parent().ok_or("Bad path")?.to_path_buf();
                let mut last = u64::MAX;
                skipped += archive::extract(zip, &into, &cancel, |done, total| {
                    let pct = done * 100 / total.max(1);
                    if pct != last {
                        last = pct;
                        sink.send(Msg::Percent { toast, pct });
                    }
                })?;
                dirs.push(into);
                Ok::<_, String>(())
            });
            let res = res.map(|()| match skipped {
                0 => "Extracted".into(),
                n => format!("Extracted · {n} skipped (already exist)"),
            });
            sink.send(Msg::Local { toast, res, dirs });
        });
    }

    /// Reload the panels showing one of these folders.
    pub fn refresh_local(&mut self, dirs: &[PathBuf]) {
        for i in 0..self.panes.len() {
            self.visit(i, |a| {
                if a.local_dir().is_some_and(|d| dirs.contains(&d)) {
                    a.refresh();
                }
            });
        }
    }

    /// Copy between panels when at least one side is on this computer; false means the normal cloud path applies.
    pub fn copy_between_local(&mut self, items: &[Entry], src: &str, dconn: &str, dest: &str) -> bool {
        let from: Vec<PathBuf> = items.iter().filter_map(|e| self.os_path(src, &e.path)).collect();
        match (self.root_of(src).is_some(), self.os_path(dconn, dest)) {
            (true, Some(to)) => {
                let from = from.into_iter().filter(|p| p.parent() != Some(&to)).collect();
                self.transfer(to, from, false, false);
            }
            (true, None) => {
                let Ok((op, _)) = self.op_pub(dconn) else { return true };
                let toast = self.loading_toast(format!("Uploading {}", plural(from.len(), "item")), true);
                let (sink, me) = (self.sink(), core::begin_transfer());
                let (conn, dest) = (dconn.to_string(), dest.to_string());
                self.rt.spawn(async move {
                    let s2 = sink.clone();
                    let res = core::upload_core(
                        &op,
                        &dest,
                        &from,
                        || core::transfer_live(me),
                        move |p| s2.send(Msg::Progress { toast, p: p.clone() }),
                    )
                    .await;
                    sink.send(Msg::Transferred { toast, upload: true, conn, dest, res });
                });
            }
            (false, Some(to)) => {
                let Ok((op, _)) = self.op_pub(src) else { return true };
                let toast = self.loading_toast(format!("Downloading {}", plural(items.len(), "item")), true);
                let (sink, me) = (self.sink(), core::begin_transfer());
                let list: Vec<Item> = items.iter().map(|e| Item { path: e.path.clone(), is_dir: e.is_dir }).collect();
                let (conn, dest) = (dconn.to_string(), dest.to_string());
                self.rt.spawn(async move {
                    let s2 = sink.clone();
                    let res = core::download_core(
                        &op,
                        &list,
                        &to,
                        || core::transfer_live(me),
                        move |p| s2.send(Msg::Progress { toast, p: p.clone() }),
                    )
                    .await;
                    // `upload: true` refreshes the destination panel
                    sink.send(Msg::Transferred { toast, upload: true, conn, dest, res });
                });
            }
            (false, None) => return false,
        }
        true
    }

    /// Files dropped from Explorer onto a local folder.
    pub fn drop_local(&mut self, dest: PathBuf, paths: Vec<PathBuf>) {
        // dropping something where it already is (a drag that came back) does nothing
        let paths = paths.into_iter().filter(|p| p.parent() != Some(&dest)).collect();
        self.transfer(dest, paths, false, false);
    }

    // ---- menu and shell ----------------------------------------------------------------------------------------------
    pub fn command(&mut self, c: Cmd) {
        let one = (self.p.sel.len() == 1).then(|| self.selected().remove(0));
        let paths = self.sel_paths();
        let target = if paths.len() == 1 { Some(paths[0].clone()) } else { self.local_dir() };
        match c {
            Cmd::Open => {
                if let Some(e) = one {
                    self.open_entry(e);
                }
            }
            Cmd::NewTab => {
                if let (Some(e), Some(id)) = (one.filter(|e| e.is_dir), self.p.cur.as_ref().map(|c| c.id.clone())) {
                    self.new_tab(Some((id, to_abs(&e.path))), true);
                }
            }
            Cmd::Preview => {
                if let Some(e) = one {
                    self.open_preview(e);
                }
            }
            Cmd::OpenWith => self.native.extend(target.map(Native::OpenWith)),
            Cmd::Properties => self.native.extend(target.map(Native::Properties)),
            Cmd::Reveal => self.native.extend(target.map(Native::Reveal)),
            Cmd::CopyPath => {
                let list = if paths.is_empty() { target.into_iter().collect() } else { paths };
                if !list.is_empty() {
                    // Explorer's "Copy as path" quotes; Finder's "Copy as Pathname" does not
                    let q = if cfg!(windows) { "\"" } else { "" };
                    let text = list.iter().map(|p| format!("{q}{}{q}", p.display())).collect::<Vec<_>>().join("\n");
                    self.ctx.copy_text(text);
                    self.toast(ToastKind::Info, if list.len() == 1 { "Path copied" } else { "Paths copied" }, "");
                }
            }
            Cmd::Terminal => {
                let dir = target.filter(|p| p.is_dir()).or_else(|| self.local_dir());
                self.native.extend(dir.map(Native::Terminal));
            }
            Cmd::More => {
                let paths = if paths.is_empty() { target.into_iter().collect() } else { paths };
                self.native.push(Native::Menu(paths));
            }
            Cmd::Cut => self.clip(true),
            Cmd::Copy => self.clip(false),
            Cmd::Paste => self.paste(),
            Cmd::Compress => self.compress(),
            Cmd::Extract => self.extract_here(),
        }
        self.ctx.request_repaint();
    }

    /// Start a drag to other programs once the pointer has left the window; inside it the drag stays ours.
    pub fn watch_drag_out(&mut self) {
        if !matches!(self.drag, Some(Drag { kind: DragKind::Move })) || !shell::pointer_outside_window() {
            return;
        }
        let paths = self.sel_paths();
        if paths.is_empty() {
            return; // a cloud storage
        }
        self.drag = None;
        self.drop_target = None;
        self.native.push(Native::DragOut(paths));
        self.ctx.request_repaint();
    }

    pub fn run_native(&mut self) {
        for n in std::mem::take(&mut self.native) {
            let res = match n {
                Native::Open(p) => shell::open(&p),
                Native::OpenWith(p) => shell::open_with(&p),
                Native::Properties(p) => shell::properties(&p),
                Native::Reveal(p) => shell::reveal_in_explorer(&p),
                Native::Terminal(p) => shell::open_terminal(&p),
                Native::Menu(paths) => {
                    let (x, y) = shell::cursor_position();
                    let res = menu::context_menu(shell::window(), &paths, x, y);
                    self.refresh_after_shell(&paths);
                    res
                }
                Native::DragOut(paths) => {
                    let res = shell::drag_out(&paths);
                    self.refresh_after_shell(&paths);
                    res
                }
            };
            if let Err(e) = res {
                self.toast(ToastKind::Error, "Windows couldn't do that", e);
            }
        }
    }

    /// The other program may have moved or deleted things; reload only if something is gone or new.
    fn refresh_after_shell(&mut self, paths: &[PathBuf]) {
        let Some(dir) = self.local_dir() else { return };
        let count = std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
        if paths.iter().any(|p| !p.exists()) || (!self.p.in_search && count != self.p.entries.len()) {
            self.refresh_local(&[dir]);
        }
    }

    // ---- thumbnails --------------------------------------------------------------------------------------------------
    /// The thumbnail of a card that is on screen; asks the workers for it when not loaded yet.
    pub fn thumb(&mut self, dir: &Path, e: &Entry) -> Option<egui::TextureHandle> {
        if !matches!(kind_of(&e.name), "image" | "video") && ext_of(&e.name) != "pdf" {
            return None;
        }
        let name = e.path.rsplit('/').next().unwrap_or_default();
        // search results can be deeper than the folder on screen
        let depth = self.p.cur.as_ref().map(|c| trim_slash(&c.path).to_string()).unwrap_or_default();
        let rel = dir_of(&e.path).strip_prefix(&depth).unwrap_or("").trim_matches('/');
        let mut path = dir.to_path_buf();
        path.extend(rel.split('/').filter(|s| !s.is_empty()));
        path.push(name);
        let key = format!("{}|{:?}|{}", path.display(), e.modified, e.size);
        let t = &mut self.thumbs;
        match t.cache.get_mut(&key) {
            Some((tex, used)) => {
                *used = t.frame;
                tex.clone()
            }
            None => {
                t.want.push((key, path));
                None
            }
        }
    }

    /// Once per frame: hand the workers what is visible now (scrolled-past requests are dropped) and trim the cache.
    pub fn thumbs_tick(&mut self) {
        let t = &mut self.thumbs;
        let mut want = std::mem::take(&mut t.want);
        if !want.is_empty() && !t.started {
            t.started = true;
            for _ in 0..2 {
                let (queue, sink) = (t.queue.clone(), Sink { tx: self.tx.clone(), ctx: self.ctx.clone() });
                std::thread::spawn(move || {
                    loop {
                        let (key, path) = {
                            let mut q = queue.0.lock().unwrap();
                            loop {
                                if let Some(x) = q.want.pop() {
                                    if q.busy.insert(x.0.clone()) {
                                        break x;
                                    }
                                } else {
                                    q = queue.1.wait(q).unwrap();
                                }
                            }
                        };
                        let thumb = thumbs::thumbnail(&path, THUMB_PX);
                        sink.send(Msg::Thumb { key, thumb });
                    }
                });
            }
        }
        if t.started {
            want.reverse(); // workers pop from the end: top cards first
            t.queue.0.lock().unwrap().want = want;
            t.queue.1.notify_all();
        }
        while t.cache.len() > THUMB_CAP {
            let Some(old) = t.cache.iter().filter(|(_, v)| v.1 < t.frame).min_by_key(|(_, v)| v.1).map(|(k, _)| k.clone()) else { break };
            t.cache.remove(&old);
        }
        t.frame += 1;
    }

    pub fn thumb_loaded(&mut self, key: String, thumb: Option<thumbs::Thumb>) {
        let tex = thumb.map(|t| {
            let img = egui::ColorImage::from_rgba_unmultiplied([t.width as usize, t.height as usize], &t.rgba);
            self.ctx.load_texture(&key, img, egui::TextureOptions::LINEAR)
        });
        self.thumbs.queue.0.lock().unwrap().busy.remove(&key);
        self.thumbs.cache.insert(key, (tex, self.thumbs.frame));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_into_itself_never_onto_an_existing_name() {
        let d = std::env::temp_dir().join(format!("ztorage-explorer-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        assert!(inside(&d.join("a/b"), &d.join("a")) && inside(&d.join("a"), &d.join("a")));
        assert!(!inside(&d, &d.join("a")));
        std::fs::write(d.join("a.zip"), b"").unwrap();
        assert_eq!(free_name(&d, "a", "zip"), d.join("a (2).zip"));
        remove_forever(&d.join("a.zip")).unwrap();
        remove_forever(&d.join("a")).unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        std::fs::remove_dir(&d).unwrap();
    }
}
