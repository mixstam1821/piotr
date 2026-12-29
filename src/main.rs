// Windows release builds: no console window behind the editor
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod clip;
mod config;
mod csv;
mod doc;
mod encoding;
mod files;
mod git;
mod grep;
mod help;
mod lsp;
mod macros;
mod multi;
mod ops;
mod outline;
mod remote;
mod session;
mod spell;
mod search;
mod syntax;
mod tabs;
mod term;
mod theme;
use doc::Doc;
use search::Search;
use theme::accent;
use std::sync::mpsc;
use eframe::egui::{self, Color32, Key, Modifiers};
use std::path::{Path, PathBuf};

/// State of the two sides of a split view.
#[derive(Default)]
struct Panes { vertical: bool, shown: [Option<doc::Id>; 2], rect: [Option<egui::Rect>; 2], mirror: ((f32, f32), Option<f32>), sheet: csv::Table }

struct App { macro_dialog: Option<(String, String, String)>, closed: Vec<(PathBuf, usize)>, spell_languages: String, session: Option<String>, session_saved: String, session_name: Option<String>, session_list: Option<Vec<String>>, session_ask: Option<String>, remotes: remote::Remotes, address: Option<String>, alert: Option<String>, compare: Option<Compare>, ctx: egui::Context, memory: Option<u64>, ram: Option<(u64, u64)>, lsp: lsp::Lsp, lsp_at: Option<(doc::Id, u64, usize)>, hover: Option<(doc::Id, u64, usize, String)>, run_cmds: std::collections::HashMap<String, String>, trim: bool, icons: bool, outline_filter: String, max_fps: u32, frame_start: std::time::Instant, _lock: Option<std::fs::File>, back: Vec<files::Spot>, forward: Vec<files::Spot>, conflict: Option<doc::Id>, backed: Vec<(doc::Id, u64, Option<PathBuf>)>, checked: f64, git_checked: f64, last_input: f64, was_focused: bool, theme_before: Option<&'static str>, pick_shown: bool, extra_window: bool, panes: Panes, docs: Vec<Doc>, at: usize, root: PathBuf, path: String, git: String, git_top: PathBuf, git_head: String, git_stale: bool, git_job: Option<mpsc::Receiver<Git>>, status: String,
    terms: term::Terms, show_term: bool, minimap: bool,
    palette: bool, filter: String, with: String, closing: Option<usize>, files: Vec<PathBuf>,
    preview: bool, split: bool, zen: bool, md: egui_commonmark::CommonMarkCache,
    side: usize, reload: bool, keys: Vec<(String, Modifiers, Key)>,
    search: Search, find_bar: bool, replace_bar: bool, find_focus: bool, sidebar: bool, pick: usize,
    prompt: Option<bool>, recent: Vec<PathBuf>, quit: bool,
    file_op: Option<(FileOp, String)>, wheel: f32, tab_first: bool, table: bool, sheet: csv::Table, project_filter: String, open_filter: String, index: Index, ask: Option<Ask>, asked: Option<(Ask, mpsc::Receiver<Vec<PathBuf>>)>, new_theme: Option<String>, grep: grep::Grep, matches: Matches, grab: Option<f32>, copy: Option<String> }

const COMMANDS: &[(&str, &str)] = &[("New file", "new"), ("New window", "new_window"), ("Open file…", "open_path"), ("Open recent file…", "open_recent"), ("Open folder…", "open_folder"), ("Close folder", "close_folder"), ("Save session…", "save_session"), ("Open session…", "open_session"), ("Open by typing a path…", "type_path"), ("Go to file…", "open_file"),
    ("Save", "save"), ("Save as…", "save_as"), ("Save as by typing a path…", "type_save"), ("Close tab", "close_tab"), ("Close other tabs", "close_others"),
    ("Reload from disk", "reload_file"), ("Toggle read-only", "readonly"), ("Settings and key bindings", "settings"),
    ("Find…", "find"), ("Replace…", "replace"), ("Find in files…", "find_files"), ("Replace in files…", "replace_files"), ("Toggle comment", "comment"), ("Go to line…", "goto_line"), ("Go to symbol…", "goto_symbol"), ("Back", "back"), ("Forward", "forward"),
    ("Select next occurrence", "select_next"), ("Complete word", "complete"), ("Jump to matching bracket", "bracket"),
    ("Toggle bookmark", "bookmark"), ("Next bookmark", "next_bookmark"), ("Clear bookmarks", "clear_bookmarks"),
    ("Toggle fold", "fold"), ("Fold all", "fold_all"), ("Unfold all", "unfold_all"),
    ("Line endings: LF", "lf"), ("Line endings: CRLF", "crlf"), ("Run line or selection", "run"),
    ("Toggle sidebar", "sidebar"), ("Toggle terminal", "terminal"), ("New terminal", "new_terminal"), ("Close terminal", "close_terminal"), ("Toggle minimap", "minimap"), ("Toggle whitespace", "blanks"), ("Toggle word wrap", "wrap"),
    ("Toggle Markdown preview", "preview"), ("Toggle CSV table", "table"), ("Split right / unsplit", "split"), ("Split down / unsplit", "split_down"), ("Move tab to other side", "move_pane"), ("Toggle distraction free", "zen"), ("Open in browser", "browser"), ("Copy full path", "copy_path"),
    ("Highlight selection", "highlight"), ("Remove highlights", "clear_highlights"),
    ("Open remote file (SSH)…", "remote_open"), ("Compare with file… / stop comparing", "compare"), ("Next difference", "next_diff"), ("Previous difference", "prev_diff"),
    ("Run this file", "run_file"), ("Go to definition (LSP)", "definition"), ("Show documentation (LSP)", "hover"), ("Restart language servers", "lsp_restart"),
    ("Reopen closed tab", "reopen_closed"), ("Record macro / stop", "record_macro"), ("Play macro", "play_macro"), ("Play macro to end of file", "play_macro_end"), ("Toggle spell check", "spell"), ("Macros: save, keys…", "macros"), ("Toggle indent guides", "guides"), ("Toggle indent rainbow", "rainbow"), ("Show in file manager", "reveal"), ("Insert date and time", "insert_date"),
    ("Show git changes of this file", "diff"), ("Select theme…", "themes"), ("Settings and keys", "help")];

/// What the system file window was opened for.
enum Ask { Open, Folder, Save(doc::Id), SearchIn, Compare(doc::Id) }

/// Matches of the find bar: (line, start, end), found again only after an edit or a new query.
#[derive(Default)]
struct Matches { key: Option<(doc::Id, u64, search::Key)>, list: Vec<(usize, usize, usize)>, more: bool }

fn bar(fill: Color32, x: f32, y: f32) -> egui::Frame { egui::Frame::none().fill(fill).inner_margin(egui::Margin::symmetric(x, y)) }

fn flat(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>, on: bool) -> egui::Response {
    ui.add(egui::Button::new(text).frame(on))
}

/// What a background refresh brings back. `bases` holds the committed text of the tabs that needed it.
struct Git { status: String, top: PathBuf, head: String, bases: Vec<(doc::Id, PathBuf, Option<String>)> }

/// (is a file, path), folders first.
type Items = std::sync::Arc<Vec<(bool, PathBuf)>>;

/// Counts changes made by the editor itself, so the tree shows them at once.
static TREE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Folder listing for the tree. Read from disk at most once a second.
fn list(ui: &egui::Ui, dir: &Path) -> Items {
    let id = egui::Id::new(("dir", dir));
    let (now, version) = (ui.input(|i| i.time), TREE.load(std::sync::atomic::Ordering::Relaxed));
    if let Some((at, v, items)) = ui.data(|d| d.get_temp::<(f64, usize, Items)>(id)) {
        if v == version && now - at < 1.0 { return items; }
    }
    let mut items: Vec<(bool, PathBuf)> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .map(|e| { let p = e.path(); (!p.is_dir(), p) }).collect();
    items.sort();
    let items = Items::new(items);
    ui.data_mut(|d| d.insert_temp(id, (now, version, items.clone())));
    items
}

/// A change asked for in the file panel. New items carry the folder they go into.
enum FileOp { NewFile(PathBuf), NewFolder(PathBuf), Rename(PathBuf), Delete(PathBuf) }

/// Right-click menu of a file or folder.
fn file_menu(ui: &mut egui::Ui, p: &Path, is_dir: bool, op: &mut Option<FileOp>) {
    let dir = if is_dir { p } else { p.parent().unwrap_or(p) };
    let mut new = None;
    if ui.button("New file…").clicked() { new = Some(FileOp::NewFile(dir.into())); }
    if ui.button("New folder…").clicked() { new = Some(FileOp::NewFolder(dir.into())); }
    if ui.button("Rename…").clicked() { new = Some(FileOp::Rename(p.into())); }
    if ui.button("Delete…").clicked() { new = Some(FileOp::Delete(p.into())); }
    ui.separator();
    if ui.button("Copy full path").clicked() { ui.ctx().copy_text(p.display().to_string()); ui.close_menu(); }
    if new.is_some() { *op = new; ui.close_menu(); }
}

fn tree(ui: &mut egui::Ui, dir: &Path, open: &mut Option<PathBuf>, op: &mut Option<FileOp>, icons: bool) {
    for (is_file, p) in list(ui, dir).iter() {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !*is_file {
            egui::CollapsingHeader::new(name).id_salt(p).show(ui, |ui| tree(ui, p, open, op, icons)).header_response.context_menu(|ui| file_menu(ui, p, true, op));
        } else {
            let r = ui.horizontal(|ui| {
                if icons { outline::badge(ui, outline::file_badge(&name)); }
                ui.selectable_label(false, &name)
            }).inner;
            if r.clicked() { *open = Some(p.clone()); }
            r.context_menu(|ui| file_menu(ui, p, false, op));
        }
    }
}

/// All names under the project folder, for the search in the Project panel.
#[derive(Default)]
struct Index { root: PathBuf, at: f64, items: Vec<(String, PathBuf, bool)> }

impl Index {
    fn refresh(&mut self, root: &Path, now: f64) {
        if self.root == root && now - self.at < 5.0 && !self.items.is_empty() { return; }
        (self.root, self.at) = (root.into(), now);
        self.items.clear();
        let mut dirs = std::collections::VecDeque::from([root.to_path_buf()]);
        // level by level, so that a limit cuts the deepest names
        while let Some(dir) = dirs.pop_front() {
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name == ".git" || name == "target" || name == "node_modules" { continue; }
                let path = e.path();
                let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
                if is_dir { dirs.push_back(path.clone()); }
                self.items.push((name.to_lowercase(), path, is_dir));
                if self.items.len() >= 20_000 { return; }
            }
        }
    }
}

/// A search box. Escape empties it.
fn filter_box(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    let r = ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY));
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) { text.clear(); }
    r
}

fn matches(root: &Path, path: &Path, name: &str, q: &str) -> bool {
    // with a slash the whole path inside the project is searched
    if q.contains('/') { path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/").to_lowercase().contains(q) } else { name.contains(q) }
}

fn session() -> PathBuf {
    PathBuf::from(std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()).join(".piotr_session")
}

// all filter characters must appear in order
fn fuzzy(name: &str, q: &str) -> bool {
    let mut chars = name.chars().flat_map(char::to_lowercase);
    q.chars().flat_map(char::to_lowercase).all(|c| chars.any(|x| x == c))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if out.len() >= 5000 { return; }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "target" || name == "node_modules" { continue; }
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), out),
            Ok(t) if t.is_file() => out.push(e.path()),
            _ => {}
        }
    }
}

/// "2026-12-24 23:30" in UTC, without a date library.
fn now_text() -> String {
    let secs = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
    let (days, rest) = ((secs / 86_400) as i64, secs % 86_400);
    // days since 1970 to a calendar date
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {:02}:{:02} UTC", rest / 3600, rest / 60 % 60)
}

struct Compare { ids: [doc::Id; 2], key: Option<[(u64, usize); 2]>, hunks: Vec<(usize, usize, usize, usize)>, top: [f32; 2] }

/// The line on the other side that goes with `line`. Hunks are (old start, old length, new start, new length).
fn matching_line(hunks: &[(usize, usize, usize, usize)], from_old: bool, line: f32) -> f32 {
    let mut shift = 0.0;
    for &(a, n, b, m) in hunks {
        let (a, n, b, m) = if from_old { (a as f32, n as f32, b as f32, m as f32) } else { (b as f32, m as f32, a as f32, n as f32) };
        if line < a { break; }
        if line < a + n { return b + (line - a).min(m); }
        shift = (b + m) - (a + n);
    }
    line + shift
}

fn recent_file() -> PathBuf { home().join(".piotr_recent") }
fn read_recent() -> Vec<PathBuf> { std::fs::read_to_string(recent_file()).unwrap_or_default().lines().take(15).map(PathBuf::from).collect() }

fn home() -> PathBuf { PathBuf::from(std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()) }

/// The folder the program was started in, or none when that says nothing about a project:
/// started from a menu or by a double click (home, the program's own folder, the root or Windows folders).
fn start_folder(cwd: PathBuf) -> PathBuf {
    let own = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let system = cwd.file_name().is_some_and(|n| n.eq_ignore_ascii_case("system32"));
    if cwd.parent().is_none() || cwd == home() || own.as_ref() == Some(&cwd) || system { PathBuf::new() } else { cwd }
}

/// Memory that this program holds now, in bytes.
#[cfg(target_os = "linux")]
fn memory() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.split_whitespace().next()?;
    Some(kb.parse::<u64>().ok()? * 1024)
}

#[cfg(windows)]
fn memory() -> Option<u64> {
    #[repr(C)]
    struct Counters { size: u32, faults: u32, sizes: [usize; 8] }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, size: u32) -> i32;
    }
    let size = std::mem::size_of::<Counters>() as u32;
    let mut c = Counters { size, faults: 0, sizes: [0; 8] };
    // safe: the struct has the layout of PROCESS_MEMORY_COUNTERS and its own size is passed
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) };
    // the second size is the working set
    (ok != 0).then_some(c.sizes[1] as u64)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn memory() -> Option<u64> {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok()?;
    Some(String::from_utf8(out.stdout).ok()?.trim().parse::<u64>().ok()? * 1024)
}

/// (used, total) memory of the whole computer, in bytes.
#[cfg(target_os = "linux")]
fn system_memory() -> Option<(u64, u64)> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let get = |name: &str| info.lines().find_map(|l| l.strip_prefix(name))?.split_whitespace().next()?.parse::<u64>().ok();
    let (total, free) = (get("MemTotal:")?, get("MemAvailable:")?);
    Some((total.saturating_sub(free) * 1024, total * 1024))
}

#[cfg(windows)]
fn system_memory() -> Option<(u64, u64)> {
    #[repr(C)]
    struct Status { size: u32, load: u32, total: u64, free: u64, rest: [u64; 5] }
    #[link(name = "kernel32")]
    extern "system" { fn GlobalMemoryStatusEx(status: *mut Status) -> i32; }
    let mut s = Status { size: std::mem::size_of::<Status>() as u32, load: 0, total: 0, free: 0, rest: [0; 5] };
    // safe: the struct has the layout of MEMORYSTATUSEX and holds its own size
    let ok = unsafe { GlobalMemoryStatusEx(&mut s) };
    (ok != 0).then_some((s.total.saturating_sub(s.free), s.total))
}

// macOS has no simple reading for this: only Piotr's own memory is shown there
#[cfg(not(any(target_os = "linux", windows)))]
fn system_memory() -> Option<(u64, u64)> { None }

/// Opens a web address in the default browser. No shell is involved.
fn browse_url(url: &str) -> std::io::Result<()> {
    let mut cmd = if cfg!(windows) { std::process::Command::new("rundll32") }
        else if cfg!(target_os = "macos") { std::process::Command::new("open") }
        else { std::process::Command::new("xdg-open") };
    if cfg!(windows) { cmd.arg("url.dll,FileProtocolHandler"); }
    let mut child = cmd.arg(url).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn browse(path: &Path) -> std::io::Result<std::process::Child> {
    let mut cmd = if cfg!(windows) { std::process::Command::new("explorer") }
        else if cfg!(target_os = "macos") { std::process::Command::new("open") }
        else { std::process::Command::new("xdg-open") };
    cmd.arg(path).spawn()
}

fn write(d: &mut Doc) -> std::io::Result<()> {
    let Some(p) = &d.path else { return Ok(()) };
    if d.enc == encoding::Enc::Utf8 {
        files::safe_write(p, |w| d.text.chunks().try_for_each(|c| w.write_all(c.as_bytes())))?;
    } else {
        let data = encoding::encode(&d.text.to_string(), d.enc).map_err(|c| std::io::Error::other(format!("Not saved: {} cannot hold '{c}'. Choose UTF-8 in the status bar", d.enc.name())))?;
        files::safe_write(p, |w| w.write_all(&data))?;
    }
    d.disk = files::stamp(p);
    d.dirty = false;
    d.mark_saved();
    d.scan();
    TREE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

impl App {
    fn apply(&mut self, ctx: &egui::Context) {
        let c = match config::load() {
            Ok(c) => c,
            Err(e) => { self.status = e; return; }
        };
        theme::apply(ctx, &c.theme);
        doc::FONT.store(c.font, std::sync::atomic::Ordering::Relaxed);
        doc::TAB.store(c.tab, std::sync::atomic::Ordering::Relaxed);
        self.minimap = c.minimap;
        doc::WRAP.store(c.wrap, std::sync::atomic::Ordering::Relaxed);
        self.tab_first = c.tab_first;
        self.show_term = c.terminal;
        self.keys = c.keys;
        self.bind_macros();
        self.max_fps = c.max_fps;
        (self.icons, self.trim, self.run_cmds) = (c.icons, c.trim, c.run);
        doc::GUIDES.store(c.guides, std::sync::atomic::Ordering::Relaxed);
        doc::RAINBOW.store(c.rainbow, std::sync::atomic::Ordering::Relaxed);
        self.lsp.configure(c.lsp);
        spell::ON.store(c.spell, std::sync::atomic::Ordering::Relaxed);
        self.spell_languages = c.spell_languages;
        encoding::GREEK.store(c.greek, std::sync::atomic::Ordering::Relaxed);
    }
    fn act(&mut self, name: &str) {
        let at = self.at;
        if ["find", "replace", "find_next", "find_prev", "goto_line", "goto_symbol", "bookmark", "next_bookmark", "bracket", "complete", "select_next"].contains(&name) { self.table = false; }
        macros::command(name);
        match name {
            "record_macro" => self.record_macro(),
            "macros" => {
                // suggest a free key
                let key = (1..=9).map(|n| format!("ctrl+alt+{n}")).find(|k| config::chord(k).is_some_and(|c| !self.keys.iter().any(|x| (x.1, x.2) == c))).unwrap_or_default();
                self.macro_dialog = Some((String::new(), key, String::new()));
            }
            n if n.starts_with("macro:") => self.play_saved(&n[6..], false),
            "play_macro" => self.play_macro(false),
            "play_macro_end" => self.play_macro(true),
            "reopen_closed" => self.reopen_closed(),
            "spell" => { let on = !spell::ON.fetch_xor(true, std::sync::atomic::Ordering::Relaxed); self.status = if on { "Spell check on" } else { "Spell check off" }.into(); }
            "open_recent" => { self.pick = 0; self.palette = true; self.filter = "&".into(); }
            "help" => self.show_help(),
            "new" => self.new_tab(self.docs[at].pane),
            "new_window" => self.new_window(),
            "open_path" => self.ask = Some(Ask::Open),
            "open_folder" => self.ask = Some(Ask::Folder),
            "close_folder" => self.close_folder(),
            "save_session" => self.session_name = Some(self.session.clone().unwrap_or_else(|| self.root.file_name().unwrap_or_default().to_string_lossy().into_owned())),
            "open_session" => self.session_list = Some(session::list()),
            "save_as" => self.ask = Some(Ask::Save(self.docs[at].id)),
            "type_path" => { self.prompt = Some(false); self.path.clear(); }
            "type_save" => { self.prompt = Some(true); self.path = self.docs[at].path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(); }
            "comment" => self.docs[at].toggle_comment(),
            "find_files" | "replace_files" => {
                (self.side, self.sidebar, self.zen, self.grep.focus) = (4, true, false, true);
                let s = self.docs[at].selection();
                if !s.is_empty() && !s.contains('\n') { self.grep.search.q = s; }
                else if self.grep.search.q.is_empty() { self.grep.search = self.search.clone(); }
            }
            "settings" => { let _ = config::load(); self.open(config::path()); }
            "close_others" => self.close_others(at),
            "reload_file" => if let Some(p) = self.docs[at].path.clone() {
                if self.docs[at].dirty { self.status = "Save or undo your changes before reloading".into(); }
                else { match Doc::open(p) { Ok(mut d) => { let old = &self.docs[at]; (d.color, d.id, d.rev, d.pane) = (old.color, old.id, old.rev + 1, old.pane); self.docs[at] = d; } Err(e) => self.status = e.to_string() } }
            },
            "readonly" => self.docs[at].readonly = !self.docs[at].readonly,
            "find" | "replace" => {
                self.find_bar = true;
                self.replace_bar = name == "replace";
                self.find_focus = true;
                let s = self.docs[at].selection();
                if !s.is_empty() && !s.contains('\n') { self.search.q = s; }
            }
            "find_next" => self.docs[at].find(&self.search, false),
            "find_prev" => self.docs[at].find(&self.search, true),
            "goto_symbol" => { self.palette = true; self.filter = "@".into(); }
            "complete" => {
                let mut words = std::collections::BTreeSet::new();
                for d in &self.docs { d.collect_words(&mut words); }
                self.docs[at].words = std::rc::Rc::new(words);
                self.docs[at].start_complete();
                // a language server, when enabled, replaces these words with its own answer
                self.ask_server(lsp::Ask::Completion);
            }
            "bracket" => { self.mark_jump(); self.docs[at].jump_bracket(); }
            "bookmark" => self.docs[at].bookmark(),
            "next_bookmark" => { self.mark_jump(); self.docs[at].next_bookmark(); }
            "back" => self.travel(true),
            "forward" => self.travel(false),
            "clear_bookmarks" => self.docs[at].marks.clear(),
            "fold" => { let l = self.docs[at].text.char_to_line(self.docs[at].cur); self.docs[at].toggle_fold(l); }
            "fold_all" => self.docs[at].fold_all(),
            "unfold_all" => self.docs[at].folds.clear(),
            "lf" => self.docs[at].set_eol(false),
            "crlf" => self.docs[at].set_eol(true),
            "sidebar" => self.sidebar = !self.sidebar,
            "minimap" => self.minimap = !self.minimap,
            "wrap" => { doc::WRAP.fetch_xor(true, std::sync::atomic::Ordering::Relaxed); }
            "blanks" => for d in &mut self.docs { d.blanks = !d.blanks },
            "split" => self.toggle_split(true),
            "split_down" => self.toggle_split(false),
            "move_pane" => self.move_pane(at),
            "next_tab" => self.step_tab(1),
            "prev_tab" => self.step_tab(-1),
            "save" => self.save(),
            "run" => self.run(),
            "terminal" => { self.show_term = !self.show_term; if self.show_term { self.terms.focus(); } else { self.terms.blur(); self.docs[at].focus = true; } }
            "close_terminal" => self.terms.close_active(),
            "close_tab" => if self.closing.is_none() { self.ask_close(self.at) },
            "palette" => { self.palette = true; self.filter.clear(); self.pick = 0; }
            "goto_line" => { self.palette = true; self.filter = ":".into(); }
            "open_file" => {
                self.pick = 0;
                self.files.clear();
                walk(&self.root, &mut self.files);
                self.palette = true;
                self.filter = "/".into();
            }
            "select_next" => self.docs[self.at].select_next(),
            "duplicate" => self.docs[self.at].op(ops::Op::Duplicate),
            "preview" => if self.is_csv() { self.table = !self.table; self.docs[at].focus = true; } else { self.preview = !self.preview; },
            "diff" => match self.docs[at].path.clone() { Some(p) => self.show_diff(&p), None => self.status = "Save the file first".into() },
            "table" => if self.is_csv() { self.table = !self.table; self.docs[at].focus = true; } else { self.status = "The table view is for CSV files".into(); },
            "browser" => self.open_in_browser(),
            "copy_path" => match self.docs[at].path.as_ref().map(|p| p.display().to_string()) {
                Some(p) => { self.status = format!("Copied {p}"); self.copy = Some(p); }
                None => self.status = "Save the file first".into(),
            },
            "zen" => self.zen = !self.zen,
            "run_file" => self.run_file(),
            "remote_open" => self.address = Some(String::new()),
            "compare" => self.toggle_compare(),
            "next_diff" => self.step_diff(true),
            "prev_diff" => self.step_diff(false),
            "highlight" => self.docs[at].highlight(0),
            "clear_highlights" => self.docs[at].clear_highlights(),
            "definition" => self.ask_server(lsp::Ask::Definition),
            "hover" => self.ask_server(lsp::Ask::Hover),
            "lsp_restart" => self.lsp.stop(),
            "guides" => { doc::GUIDES.fetch_xor(true, std::sync::atomic::Ordering::Relaxed); }
            "rainbow" => { doc::RAINBOW.fetch_xor(true, std::sync::atomic::Ordering::Relaxed); }
            "reveal" => match self.docs[at].path.as_ref().and_then(|p| p.parent()) {
                Some(p) => if let Err(e) = browse(p) { self.status = e.to_string(); },
                None => self.status = "Save the file first".into(),
            },
            "insert_date" => { let now = now_text(); self.docs[at].replace(&now); }
            "themes" => {
                self.theme_before = Some(theme::current());
                self.pick = theme::THEMES.iter().position(|t| t.name == theme::current()).unwrap_or(0);
                (self.palette, self.filter, self.pick_shown) = (true, "#".into(), false);
            }
            _ => {}
        }
    }
    fn ask_file(&mut self, op: FileOp) {
        let name = match &op { FileOp::Rename(p) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(), _ => String::new() };
        self.file_op = Some((op, name));
    }
    fn file_change(&mut self, op: &FileOp, name: &str) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind};
        let taken = || Error::new(ErrorKind::AlreadyExists, "That name already exists");
        match op {
            FileOp::NewFile(dir) => { let p = dir.join(name); std::fs::OpenOptions::new().write(true).create_new(true).open(&p)?; self.open(p); self.docs[self.at].focus = true; }
            FileOp::NewFolder(dir) => std::fs::create_dir(dir.join(name))?,
            FileOp::Rename(old) => {
                let new = old.with_file_name(name);
                if new.exists() { return Err(taken()); }
                std::fs::rename(old, &new)?;
                // open tabs follow the file, also inside a renamed folder
                for d in &mut self.docs {
                    let Some(rest) = d.path.as_ref().and_then(|p| p.strip_prefix(old).ok()) else { continue };
                    d.path = Some(if rest.as_os_str().is_empty() { new.clone() } else { new.join(rest) });
                    d.lang = syntax::detect(d.path.as_deref(), &d.text.line(0).to_string());
                    d.touched(0);
                    d.git = Default::default();
                }
            }
            FileOp::Delete(p) => {
                if p.is_dir() && !p.is_symlink() { std::fs::remove_dir_all(p)?; } else { std::fs::remove_file(p)?; }
                // the text stays in its tab, marked as unsaved
                for d in &mut self.docs { if d.path.as_ref().is_some_and(|x| x.starts_with(p)) { d.dirty = true; } }
            }
        }
        TREE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.index.items.clear();
        self.git_stale = true;
        Ok(())
    }
    /// Runs git in its own thread, so a large repository never freezes the window.
    fn refresh_git(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.git_job {
            match rx.try_recv() {
                Ok(g) => {
                    for (id, path, text) in g.bases {
                        if let Some(d) = self.docs.iter_mut().find(|d| d.id == id && d.path.as_ref() == Some(&path)) { d.git.set_base(text); }
                    }
                    (self.git, self.git_top, self.git_head) = (g.status, g.top, g.head);
                    self.git_job = None;
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Disconnected) => self.git_job = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        let new_tab = self.docs.iter().any(|d| d.path.is_some() && !d.git.loaded);
        if !self.git_stale && !new_tab { return; }
        self.git_stale = false;
        let (root, old, ctx) = (self.tool_dir(), self.git_head.clone(), ctx.clone());
        let tabs: Vec<_> = self.docs.iter().filter_map(|d| Some((d.id, d.path.clone()?, d.git.loaded))).collect();
        let (tx, rx) = mpsc::channel();
        self.git_job = Some(rx);
        std::thread::spawn(move || {
            let head = git::head(&root);
            // committed texts only change with a new commit or branch
            let bases = tabs.into_iter().filter(|t| !t.2 || head != old).map(|(id, p, _)| { let text = git::committed(&p); (id, p, text) }).collect();
            let _ = tx.send(Git { status: git::status(&root), top: git::top(&root), head, bases });
            ctx.request_repaint();
        });
    }
    /// Opens the saved changes of a file in a read-only tab.
    fn show_diff(&mut self, file: &Path) {
        let text = git::diff(&self.git_top, file).unwrap_or_default();
        if text.is_empty() { self.status = "No saved changes to show (new files have no diff)".into(); return; }
        let title = format!("Diff: {}", file.file_name().unwrap_or_default().to_string_lossy());
        self.mark_jump();
        let i = self.docs.iter().position(|d| d.title.as_ref() == Some(&title)).unwrap_or_else(|| {
            let mut d = Doc::default();
            (d.title, d.pane) = (Some(title.clone()), self.docs[self.at].pane);
            d.lang = syntax::LANGS.iter().position(|l| l.name == "Diff").unwrap_or(0);
            self.docs.push(d);
            self.docs.len() - 1
        });
        self.at = i;
        let d = &mut self.docs[i];
        d.readonly = false;
        d.set_text(&text);
        (d.readonly, d.focus, d.dirty) = (true, true, false);
        self.table = false;
    }
    fn git_panel(&mut self, ui: &mut egui::Ui) {
        if ui.button("Refresh").clicked() { self.git_stale = true; self.git_head.clear(); }
        let Some(branch) = git::branch(&self.git) else { ui.weak("Not a git repository"); return; };
        ui.strong(branch);
        let list: Vec<(String, PathBuf, String)> = git::entries(&self.git).into_iter().map(|(c, p)| (c.to_string(), self.git_top.join(p), p.to_string())).collect();
        if list.is_empty() { ui.weak("No changes"); return; }
        ui.weak(format!("{} changed · click for diff", list.len()));
        let (mut open, mut diff) = (None, None);
        egui::ScrollArea::vertical().id_salt("git").auto_shrink(false).show_rows(ui, 18.0, list.len(), |ui, range| for (code, path, name) in &list[range] {
            let kind = if code.contains('D') { git::REMOVED } else if code.contains(['?', 'A']) { git::ADDED } else { git::CHANGED };
            ui.horizontal(|ui| {
                ui.colored_label(theme::git(kind), egui::RichText::new(code).monospace());
                let r = ui.add(egui::Label::new(name).truncate().sense(egui::Sense::click())).on_hover_text(name);
                let new = code == "??";
                if r.double_clicked() || (r.clicked() && new) { open = Some(path.clone()); }
                else if r.clicked() { diff = Some(path.clone()); }
                r.context_menu(|ui| {
                    if ui.add_enabled(path.is_file(), egui::Button::new("Open file")).clicked() { open = Some(path.clone()); ui.close_menu(); }
                    if ui.add_enabled(!new, egui::Button::new("Show changes")).clicked() { diff = Some(path.clone()); ui.close_menu(); }
                });
            });
        });
        if let Some(p) = diff { self.show_diff(&p); }
        if let Some(p) = open { if p.is_file() { self.mark_jump(); self.open(p); } }
    }
    fn is_csv(&self) -> bool { syntax::LANGS[self.docs[self.at].lang].name == "CSV" }
    fn close_others(&mut self, at: usize) {
        // tabs with unsaved changes stay open
        let (mut i, mut now, mut kept) = (0, 0, 0);
        let pane = self.docs[at].pane;
        self.docs.retain(|d| { let keep = i == at || d.dirty || d.pane != pane; if i == at { now = kept; } i += 1; kept += usize::from(keep); keep });
        self.at = now;
    }
    /// One side of the view: tabs, path, minimap and text.
    fn pane(&mut self, ui: &mut egui::Ui, pane: u8, cmd: &mut Option<&'static str>) {
        self.panes.rect[pane as usize] = Some(ui.max_rect());
        if !self.zen { self.tab_strip(ui, pane, &mut None); }
        // a tab may have just moved or closed
        if pane == 1 && !self.split { return; }
        let own = self.shown(pane);
        // a side without tabs shows a second view of the current file
        let i = own.unwrap_or(self.at);
        let current = own == Some(self.at);
        self.crumbs(ui, pane, i, cmd);
        if current { self.find_panel(ui, cmd); }
        if own.is_some() { self.editor(ui, pane, i, current); return; }
        // the second view has its own scroll position, and leaves the keyboard to the first one
        let d = &mut self.docs[i];
        let keys = (std::mem::take(&mut d.focus), std::mem::take(&mut d.jump));
        std::mem::swap(&mut d.view, &mut self.panes.mirror.0);
        std::mem::swap(&mut d.scroll_to, &mut self.panes.mirror.1);
        self.editor(ui, pane, i, false);
        let d = &mut self.docs[i];
        std::mem::swap(&mut d.view, &mut self.panes.mirror.0);
        std::mem::swap(&mut d.scroll_to, &mut self.panes.mirror.1);
        d.focus |= keys.0;
        d.jump |= keys.1;
    }
    fn tab_strip(&mut self, ui: &mut egui::Ui, pane: u8, _cmd: &mut Option<&str>) {
        let editor = ui.visuals().extreme_bg_color;
        let panel = ui.visuals().panel_fill;
        let list: Vec<usize> = (0..self.docs.len()).filter(|&i| self.docs[i].pane == pane).collect();
        let current = self.shown(pane);
        let active = current.and_then(|c| list.iter().position(|&i| i == c)).unwrap_or(0);
        egui::TopBottomPanel::top(egui::Id::new(("tabs", pane))).frame(bar(panel, 0.0, 0.0)).show_separator_line(false).show_inside(ui, |ui| {
            let items: Vec<tabs::Tab> = list.iter().map(|&i| &self.docs[i]).map(|d| tabs::Tab { movable: true, id: egui::Id::new(d.id), title: d.name(), dirty: d.dirty, color: d.color, path: d.path.as_ref().map(|p| p.display().to_string()) }).collect();
            let salt = if pane == 0 { "files" } else { "files2" };
            let action = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(4.0);
                // previous and next tab, as in Sublime Text
                let mut step = None;
                for (icon, hint, by) in [("⏴", "Previous tab (Alt+Left)", list.len().saturating_sub(1)), ("⏵", "Next tab (Alt+Right)", 1)] {
                    let button = egui::Button::new(icon).frame(false).min_size(egui::vec2(20.0, 33.0));
                    if ui.add_enabled(list.len() > 1, button).on_hover_text(hint).clicked() { step = Some(tabs::Action::Select((active + by) % list.len())); }
                }
                tabs::strip(ui, salt, &items, active, editor, 0.0).or(step)
            }).inner;
            match action {
                Some(tabs::Action::Select(k)) => { self.at = list[k]; self.docs[list[k]].focus = true; }
                Some(tabs::Action::Close(k)) => self.ask_close(list[k]),
                Some(tabs::Action::CloseOthers(k)) => self.close_others(list[k]),
                Some(tabs::Action::Color(k, c)) => self.docs[list[k]].color = c,
                // the unsaved-changes question refers to a tab by its position
                Some(tabs::Action::Move(a, b)) => if self.closing.is_none() { self.docs.swap(list[a], list[b]); self.at = list[b]; ui.ctx().request_repaint(); },
                Some(tabs::Action::Other(k)) => { self.move_pane(list[k]); ui.ctx().request_repaint(); }
                Some(tabs::Action::Drop(k, p)) => {
                    if self.split && self.panes.rect[(1 - pane) as usize].is_some_and(|r| r.contains(p)) { self.move_pane(list[k]); ui.ctx().request_repaint(); }
                }
                Some(tabs::Action::New) => { self.new_tab(pane); ui.ctx().request_repaint(); }
                None => {}
            }
        });
    }
    fn crumbs(&mut self, ui: &mut egui::Ui, pane: u8, i: usize, cmd: &mut Option<&'static str>) {
        let mut pick = None;
        egui::TopBottomPanel::top(egui::Id::new(("crumbs", pane))).frame(bar(ui.visuals().extreme_bg_color, 16.0, 4.0)).show_animated_inside(ui, !self.zen, |ui| ui.horizontal(|ui| {
            let d = &self.docs[i];
            let line = d.text.char_to_line(d.cur);
            let mut crumbs = d.path.as_ref().map(|p| p.strip_prefix(&self.root).unwrap_or(p).components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("  ›  ")).unwrap_or_else(|| self.docs[i].name());
            if let Some(s) = d.symbols.iter().rev().find(|s| s.line <= line) { crumbs += &format!("  ›  {}", s.name); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if flat(ui, "Run", false).clicked() { pick = Some("run"); }
                if flat(ui, "Split down", self.split && !self.panes.vertical).clicked() { pick = Some("split_down"); }
                if flat(ui, "Split right", self.split && self.panes.vertical).clicked() { pick = Some("split"); }
                if syntax::LANGS[d.lang].name == "CSV" && flat(ui, "Table", self.table).clicked() { pick = Some("table"); }
                if flat(ui, "Find", self.find_bar).clicked() { if self.find_bar { self.find_bar = false; } else { pick = Some("find"); } }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&crumbs).weak()).truncate());
                });
            });
        }));
        // a button works on the tab of its own side
        if let Some(p) = pick { if p != "split" && p != "split_down" { self.at = i; } *cmd = Some(p); }
    }
    fn find_panel(&mut self, ui: &mut egui::Ui, cmd: &mut Option<&'static str>) {
        egui::TopBottomPanel::top("find").frame(bar(ui.visuals().panel_fill, 16.0, 6.0)).show_animated_inside(ui, self.find_bar, |ui| {
            let (enter, back, all, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift, i.modifiers.alt, i.key_pressed(Key::Escape)));
            let at = self.at;
            let mut select_all = false;
            ui.horizontal_wrapped(|ui| {
                if flat(ui, if self.replace_bar { "⏷" } else { "⏵" }, false).on_hover_text("Show or hide replace").clicked() { self.replace_bar = !self.replace_bar; }
                let f = ui.add(egui::TextEdit::singleline(&mut self.search.q).hint_text("Search…").desired_width(ui.available_width().min(300.0)));
                if std::mem::take(&mut self.find_focus) {
                    f.request_focus();
                    // typing replaces the old query
                    if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), f.id) {
                        let end = egui::text::CCursor::new(self.search.q.chars().count());
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
                        st.store(ui.ctx(), f.id);
                    }
                }
                let changed = f.changed() | grep::options(ui, &mut self.search);
                self.search.build();
                if changed {
                    // jump to the first match while typing
                    let d = &mut self.docs[at];
                    d.extra.clear();
                    d.cur = d.cur.min(d.anchor);
                    d.anchor = d.cur;
                    d.find(&self.search, false);
                }
                if f.lost_focus() && enter {
                    if all { select_all = true; } else { self.docs[at].extra.clear(); self.docs[at].find(&self.search, back); f.request_focus(); }
                }
                if ui.button("⏶").on_hover_text("Previous (Shift+Enter, Shift+F3)").clicked() { self.docs[at].find(&self.search, true); }
                if ui.button("⏷").on_hover_text("Next (Enter, F3)").clicked() { self.docs[at].find(&self.search, false); }
                if ui.button("Select all").on_hover_text("A cursor on every match (Alt+Enter)").clicked() { select_all = true; }
                self.find_matches();
                let (d, m) = (&self.docs[at], &self.matches);
                let sel = (d.cur.min(d.anchor), d.cur.max(d.anchor));
                let n = m.list.len();
                if self.search.error { ui.colored_label(ui.visuals().error_fg_color, "Invalid regular expression"); }
                else if m.more && n == 0 { ui.weak("Large file: matches are not counted"); }
                else if self.search.active() {
                    let i = m.list.partition_point(|x| x.1 < sel.0);
                    let more = if m.more { "+" } else { "" };
                    if m.list.get(i).is_some_and(|x| (x.1, x.2) == sel) { ui.weak(format!("{} of {n}{more}", i + 1)); }
                    else if n == 0 { ui.colored_label(ui.visuals().warn_fg_color, "No matches"); } else { ui.weak(format!("{n}{more} matches")); }
                }
                if flat(ui, "In files", false).on_hover_text("Search the whole project").clicked() { self.grep.search = self.search.clone(); *cmd = Some("find_files"); }
                if flat(ui, "×", false).clicked() || esc { self.find_bar = false; self.docs[at].focus = true; }
            });
            if self.replace_bar {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(27.0);
                    let r = ui.add(egui::TextEdit::singleline(&mut self.with).hint_text("Replace with…").desired_width(ui.available_width().min(300.0)));
                    let key = r.lost_focus() && enter;
                    if key { r.request_focus(); }
                    if ui.button("Replace").on_hover_text("Replace this match and go to the next (Enter)").clicked() || key {
                        let d = &mut self.docs[at];
                        d.replace_one(&self.search, &self.with);
                        d.find(&self.search, false);
                    }
                    if ui.button("Replace all").clicked() { self.replace_all(None); }
                    let d = &self.docs[at];
                    let sel = (d.cur.min(d.anchor), d.cur.max(d.anchor));
                    if ui.add_enabled(sel.0 < sel.1, egui::Button::new("Replace in selection")).clicked() { self.replace_all(Some(sel)); }
                    ui.weak(&self.status);
                });
            }
            if select_all {
                let mut all: Vec<(usize, usize)> = self.matches.list.iter().take(10_000).map(|x| (x.2, x.1)).collect();
                if let Some((c, a)) = all.pop() { let d = &mut self.docs[at]; (d.cur, d.anchor, d.extra, d.focus) = (c, a, all, true); }
            }
        });
    }
    fn editor(&mut self, ui: &mut egui::Ui, pane: u8, i: usize, current: bool) {
        let editor = ui.visuals().extreme_bg_color;
        let table = self.table && syntax::LANGS[self.docs[i].lang].name == "CSV";
        if self.minimap && !self.zen && !table {
            egui::SidePanel::right(egui::Id::new(("map", pane))).frame(bar(editor, 4.0, 4.0)).resizable(false).exact_width(90.0).show_inside(ui, |ui| {
                let d = &mut self.docs[i];
                let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                let n = d.text.len_lines();
                let step = n.div_ceil((rect.height() / 2.0).max(1.0) as usize).max(1);
                let color = ui.visuals().weak_text_color().gamma_multiply(0.6);
                let cur = d.text.char_to_line(d.cur);
                // the box shows the visible part; dragging it scrolls and leaves the cursor alone
                let px = 2.0 / step as f32; // height of one line
                let height = (d.visible().1 * px).max(14.0).min(rect.height());
                if let Some(p) = resp.interact_pointer_pos() {
                    let top = rect.top() + d.visible().0 * px;
                    let grab = *self.grab.get_or_insert(if (top..=top + height).contains(&p.y) { p.y - top } else { height / 2.0 });
                    d.scroll_line((p.y - grab - rect.top()) / px);
                    ui.ctx().request_repaint();
                } else if !ui.input(|i| i.pointer.primary_down()) { self.grab = None; }
                let top = rect.top() + d.visible().0 * px;
                let strong = if self.grab.is_some() { 0.24 } else if resp.hovered() { 0.18 } else { 0.11 };
                let area = egui::Rect::from_min_size(egui::pos2(rect.left() - 4.0, top), egui::vec2(rect.width() + 8.0, height));
                ui.painter().with_clip_rect(rect.expand(4.0)).rect_filled(area, 2.0, ui.visuals().text_color().gamma_multiply(strong));
                // the line bars change only with the text or the size, so they are built once
                let key = (d.id, d.rev, d.text.len_bytes(), n, step, color, [rect.left(), rect.top(), rect.right(), rect.bottom()].map(f32::to_bits));
                tabs::cached(ui.painter(), ("map lines", pane), key, |out| {
                    for (row, i) in (0..n).step_by(step).enumerate() {
                        let y = rect.top() + row as f32 * 2.0;
                        if y > rect.bottom() { break; }
                        let len = d.len(i).min(82);
                        let indent = d.text.line(i).chars().take(len).take_while(|c| *c == ' ').count();
                        out.push(egui::Shape::hline(rect.left() + indent as f32..=rect.left() + len as f32, y, (1.0, color)));
                    }
                });
                // micromap: bookmarks and the cursor line
                let at = |line: usize| Some(rect.top() + (line / step) as f32 * 2.0).filter(|y| *y <= rect.bottom());
                let mut last = None;
                for y in d.marks.iter().filter_map(|&m| at(m)) {
                    if last != Some(y) { ui.painter().hline(rect.right() - 8.0..=rect.right(), y, (2.0, accent())); }
                    last = Some(y);
                }
                if let Some(y) = at(cur) { ui.painter().hline(rect.left()..=rect.right(), y, (1.0, accent())); }
                if self.find_bar && current {
                    let mut last = usize::MAX;
                    for row in self.matches.list.iter().map(|x| x.0 / step) {
                        if row != last { ui.painter().hline(rect.right() - 6.0..=rect.right(), rect.top() + row as f32 * 2.0, (2.0, tabs::rgb(0xe0912f))); }
                        last = row;
                    }
                }
                let line = |y: f32| (((y - rect.top()) / 2.0).max(0.0) as usize * step).min(n - 1);
                if self.grab.is_some() { return; }
                if let Some(p) = resp.hover_pos() {
                    let l = line(p.y);
                    let preview: Vec<String> = (l.saturating_sub(5)..(l + 6).min(n)).map(|i| format!("{:>6}  {}", i + 1, d.part(i, 0, 80))).collect();
                    resp.on_hover_ui_at_pointer(|ui| { ui.add(egui::Label::new(egui::RichText::new(preview.join("\n")).monospace()).extend()); });
                }
            });
        }

        egui::CentralPanel::default().frame(bar(editor, 0.0, 0.0)).show_inside(ui, |ui| {
            let d = &mut self.docs[i];
            if table {
                let sheet = if pane == 0 { &mut self.sheet } else { &mut self.panes.sheet };
                if let Some(line) = sheet.ui(ui, d) { d.goto(line); d.focus = true; self.table = false; ui.ctx().request_repaint(); }
                return;
            }
            let mut area = egui::ScrollArea::both().drag_to_scroll(false).id_salt((pane, d.id)).auto_shrink(false);
            if let Some(y) = d.scroll_to.take() { area = area.vertical_scroll_offset(y); }
            let out = area.show(ui, |ui| d.ui(ui));
            let view = (out.state.offset.y, out.inner_rect.height());
            if view != d.view { d.view = view; ui.ctx().request_repaint(); }
        });
    }
    /// Another editor in the same folder. It leaves the saved tabs alone.
    fn new_window(&mut self) {
        let child = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("--new-window").current_dir(self.work_dir()).spawn());
        match child {
            Ok(mut c) => { std::thread::spawn(move || c.wait()); }
            Err(e) => self.status = e.to_string(),
        }
    }
    fn new_terminal(&mut self, ctx: &egui::Context) {
        if self.terms.add(ctx, &self.work_dir()) { self.show_term = true; } else { self.status = "Terminal failed to start".into(); }
    }
    fn open_in_browser(&mut self) {
        let d = &self.docs[self.at];
        match &d.path {
            Some(p) if !d.dirty => if let Err(e) = browse(p) { self.status = e.to_string(); },
            _ => self.status = "Save the file first".into(),
        }
    }
    fn folder_open(&self) -> bool { !self.root.as_os_str().is_empty() }
    fn work_dir(&self) -> PathBuf { if self.folder_open() { self.root.clone() } else { home() } }
    /// Where git and the language servers look: the open folder, or else beside the current file.
    fn tool_dir(&self) -> PathBuf {
        let beside = self.docs[self.at].path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        if self.folder_open() { self.root.clone() } else { beside.unwrap_or_else(home) }
    }
    fn open(&mut self, p: PathBuf) {
        let p = std::path::absolute(&p).unwrap_or(p);
        if p.is_dir() { if p != self.root && !self.leave_session() { return; } self.git_stale = true; self.root = p; return; }
        if let Some(i) = self.docs.iter().position(|d| d.path.as_ref() == Some(&p)) { self.at = i; self.add_recent(p); return; }
        let pane = self.docs[self.at].pane;
        // an untouched empty tab that is alone on its side is replaced
        let d = &self.docs[self.at];
        let blank = d.path.is_none() && !d.dirty && self.docs.iter().filter(|d| d.pane == pane).count() == 1;
        match Doc::open(p.clone()) {
            Ok(mut d) => {
                self.add_recent(p);
                d.pane = pane;
                if blank { self.docs[self.at] = d; } else { self.docs.push(d); self.at = self.docs.len() - 1; }
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    /// For a file that was read with the wrong code page.
    fn reload_as(&mut self, enc: encoding::Enc) {
        let d = &mut self.docs[self.at];
        let Some(p) = d.path.clone() else { return };
        if d.dirty { self.status = "Save or undo your changes before reading the file again".into(); return; }
        match std::fs::read(&p) {
            // only bytes that are not Unicode can be read another way
            Ok(b) if std::str::from_utf8(&b).is_ok() || b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) => self.status = "This file is Unicode: it has no code page to choose".into(),
            Ok(b) => match encoding::decode(&b, enc) {
                Some((text, found)) => { d.set_text(&text); d.enc = found; d.disk = files::stamp(&p); d.mark_clean(); }
                None => self.status = "This is not a text file".into(),
            },
            Err(e) => self.status = e.to_string(),
        }
    }
    fn add_recent(&mut self, p: PathBuf) {
        // read again: another window may have added files
        if recent_file().exists() { self.recent = read_recent(); }
        if self.recent.first() == Some(&p) { return; }
        self.recent.retain(|r| r != &p);
        self.recent.insert(0, p);
        self.recent.truncate(15);
        let text = self.recent.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
        let _ = std::fs::write(recent_file(), text);
    }
    /// The help page in a read-only tab.
    fn show_help(&mut self) {
        let ctx = self.ctx.clone();
        let text = help::text(COMMANDS, |id| self.shortcut(&ctx, id));
        let title = "Help";
        let i = self.docs.iter().position(|d| d.title.as_deref() == Some(title)).unwrap_or_else(|| {
            let mut d = Doc::default();
            (d.title, d.pane) = (Some(title.into()), self.docs[self.at].pane);
            d.lang = syntax::LANGS.iter().position(|l| l.name == "Markdown").unwrap_or(0);
            self.docs.push(d);
            self.docs.len() - 1
        });
        self.at = i;
        let d = &mut self.docs[i];
        d.readonly = false;
        d.set_text(&text);
        (d.cur, d.anchor, d.readonly, d.focus, d.dirty, d.seen_rev) = (0, 0, true, true, false, d.rev);
        self.table = false;
    }
    fn save(&mut self) {
        if self.docs[self.at].path.is_none() { self.act("save_as"); return; }
        let d = &mut self.docs[self.at];
        if self.trim && !d.readonly && d.path.as_deref().and_then(files::stamp) == d.disk {
            let keep = (d.cur, d.anchor);
            let line = d.text.char_to_line(d.cur);
            let dirty_lines = d.text.lines().any(|l| { let s = l.to_string(); let s = s.trim_end_matches(['\n', '\r']); s.ends_with([' ', '\t']) });
            if dirty_lines {
                let column = keep.0 - d.text.line_to_char(line);
                (d.cur, d.anchor) = (0, 0);
                d.op(ops::Op::Trim);
                d.goto(line);
                d.cur += column.min(d.len(line));
                d.anchor = d.cur;
            }
        }
        let d = &self.docs[self.at];
        let now = d.path.as_deref().and_then(files::stamp);
        if now.is_some() && now != d.disk { self.conflict = Some(d.id); return; }
        self.status = match write(&mut self.docs[self.at]) { Ok(()) => "Saved".into(), Err(e) => e.to_string() };
        if let Some(p) = &self.docs[self.at].path { self.lsp.saved(p); }
        if let Some(p) = self.docs[self.at].path.clone().filter(|p| !self.docs[self.at].dirty && self.remotes.files.contains_key(p)) {
            self.status = "Uploading…".into();
            self.remotes.upload(&p, &self.ctx);
        }
        self.git_stale = true;
        if self.docs[self.at].path == Some(config::path()) { self.reload = true; }
    }
    fn save_to(&mut self, p: PathBuf) {
        let d = &mut self.docs[self.at];
        // the file window already asked about overwriting
        let disk = std::mem::replace(&mut d.disk, files::stamp(&p));
        let previous = d.path.replace(p);
        d.readonly = false;
        d.dirty = true;
        d.git = Default::default();
        d.title = None;
        self.save();
        if self.docs[self.at].dirty { let d = &mut self.docs[self.at]; (d.path, d.disk) = (previous, disk); }
    }

    /// Opens the system file window.
    fn file_window(&mut self, ask: Ask, frame: &eframe::Frame) {
        if self.asked.is_some() { return; }
        let d = &self.docs[self.at];
        let dir = d.path.as_ref().and_then(|p| p.parent()).filter(|p| p.is_dir()).map(Path::to_path_buf).unwrap_or_else(|| self.work_dir());
        let mut w = rfd::FileDialog::new().set_parent(frame).set_directory(if matches!(ask, Ask::Folder | Ask::SearchIn) { self.work_dir() } else { dir.clone() });
        if let Ask::Save(_) = ask { w = w.set_file_name(if d.path.is_some() { d.name() } else { "untitled.txt".into() }); }
        let kind = match ask { Ask::Open | Ask::Compare(_) => 0, Ask::Folder | Ask::SearchIn => 1, Ask::Save(_) => 2 };
        let show = move || match kind {
            0 => w.set_title("Open file").pick_files().unwrap_or_default(),
            1 => w.set_title("Open folder").pick_folder().into_iter().collect(),
            _ => w.set_title("Save as").save_file().into_iter().collect::<Vec<_>>(),
        };
        let (tx, rx) = mpsc::channel();
        // Windows and macOS want this window on the main thread; on Linux that would freeze the editor
        if cfg!(target_os = "linux") { std::thread::spawn(move || { let _ = tx.send(show()); }); } else { let _ = tx.send(show()); }
        self.asked = Some((ask, rx));
    }
    fn file_window_done(&mut self, ctx: &egui::Context) {
        let Some((_, rx)) = &self.asked else { return };
        let paths = match rx.try_recv() {
            Ok(p) => p,
            Err(mpsc::TryRecvError::Empty) => { ctx.request_repaint_after(std::time::Duration::from_millis(100)); return; }
            Err(_) => Vec::new(),
        };
        let Some((ask, _)) = self.asked.take() else { return };
        if let Ask::Save(id) = ask {
            if let (Some(p), Some(i)) = (paths.into_iter().next(), self.docs.iter().position(|d| d.id == id)) { self.at = i; self.save_to(p); }
        } else if let Ask::Compare(left) = ask {
            if let Some(p) = paths.into_iter().next() {
                self.open(p.clone());
                let right = &self.docs[self.at];
                if right.path.as_deref() == Some(&std::path::absolute(&p).unwrap_or(p)) { let right = right.id; self.start_compare(left, right); }
            }
        } else if let Ask::SearchIn = ask {
            if let Some(p) = paths.into_iter().next() { self.grep.folder = p.display().to_string(); }
            return;
        } else { for p in paths { self.open(p); } }
        self.docs[self.at].focus = true;
    }

    fn find_matches(&mut self) {
        let d = &self.docs[self.at];
        let key = (d.id, d.rev, self.search.key());
        if self.matches.key.as_ref() == Some(&key) { return; }
        self.matches = Matches { key: Some(key), ..Default::default() };
        if !self.search.active() || d.text.len_bytes() > 20_000_000 { self.matches.more = self.search.active(); return; }
        let mut start = 0;
        for (i, l) in d.text.lines().enumerate() {
            let hits = match l.as_str() { Some(s) => self.search.hits(s), None => self.search.hits(&l.to_string()) };
            self.matches.list.extend(hits.into_iter().map(|(a, b)| (i, start + a, start + b)));
            start += l.len_chars();
            if self.matches.list.len() >= 100_000 { self.matches.more = true; break; }
        }
    }

    fn search_files(&mut self, ctx: &egui::Context) {
        let open = self.docs.iter().filter(|d| d.dirty).filter_map(|d| Some((d.path.clone()?, d.text.to_string()))).collect();
        self.grep.run(&self.root, open, ctx);
    }
    fn replace_files(&mut self, paths: Vec<PathBuf>) {
        let (s, with) = (self.grep.ran.clone(), self.grep.with.clone());
        let (mut total, mut files, mut unsaved, mut failed) = (0, 0, 0, Vec::new());
        let mut done = Vec::new();
        for p in paths {
            let fail = |e: String| format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy());
            let n = if let Some(d) = self.docs.iter_mut().find(|d| d.path.as_ref() == Some(&p)) {
                // open files can be undone; files with your own unsaved changes stay unsaved
                if d.readonly { failed.push(fail("read-only".into())); continue; }
                if files::stamp(&p) != d.disk { failed.push(fail("changed on disk".into())); continue; }
                let clean = !d.dirty;
                let n = d.replace_all(&s, &with, None);
                if n > 0 { if clean { if let Err(e) = write(d) { failed.push(fail(e.to_string())); } } else { unsaved += 1; } }
                n
            } else {
                let Some(text) = grep::read(&p) else { failed.push(fail("cannot be read".into())); continue };
                let (new, n) = grep::replaced(&text, &s, &with);
                if n > 0 { if let Err(e) = files::safe_write(&p, |w| std::io::Write::write_all(w, new.as_bytes())) { failed.push(fail(e.to_string())); continue; } }
                n
            };
            total += n;
            files += usize::from(n > 0);
            done.push(p);
        }
        self.grep.forget(&done);
        let mut note = format!("Replaced {total} matches in {files} files");
        if unsaved > 0 { note += &format!(". {unsaved} already had unsaved changes: save them yourself"); }
        if !failed.is_empty() { note += &format!(". Not changed: {}", failed.join(", ")); }
        self.grep.set_note(note);
        self.git_stale = true;
    }
    /// The tab of the file you edit becomes the first one.
    fn edited_to_front(&mut self, ctx: &egui::Context) {
        let d = &mut self.docs[self.at];
        if d.rev == d.seen_rev || self.closing.is_some() { return; }
        d.seen_rev = d.rev;
        if !self.tab_first || self.at == 0 { return; }
        let d = self.docs.remove(self.at);
        self.docs.insert(0, d);
        self.at = 0;
        ctx.request_repaint();
    }
    fn close(&mut self, i: usize) {
        let pane = self.docs[i].pane;
        let current = self.docs[self.at].id;
        if let Some(p) = &self.docs[i].path {
            self.closed.push((p.clone(), self.docs[i].cur));
            if self.closed.len() > 30 { self.closed.remove(0); }
        }
        self.docs.remove(i);
        if self.docs.is_empty() { self.docs.push(Doc::default()); }
        // the last tab of a side is gone: back to one view
        if self.split && pane == 1 && !self.docs.iter().any(|d| d.pane == 1) { self.split = false; }
        if !self.docs.iter().any(|d| d.pane == 0) { for d in &mut self.docs { d.pane = 0; } self.split = false; }
        self.at = self.docs.iter().position(|d| d.id == current).unwrap_or_else(|| {
            // a neighbor on the same side
            let same = |k: &usize| self.docs[*k].pane == pane;
            (i..self.docs.len()).find(same).or_else(|| (0..i.min(self.docs.len())).rev().find(same)).unwrap_or(0)
        });
    }
    fn reopen_closed(&mut self) {
        while let Some((p, cur)) = self.closed.pop() {
            if !p.is_file() || self.docs.iter().any(|d| d.path.as_ref() == Some(&p)) { continue; }
            self.open(p.clone());
            let d = &mut self.docs[self.at];
            if d.path.as_ref() == Some(&p) {
                let cur = cur.min(d.text.len_chars());
                d.goto(d.text.char_to_line(cur));
                (d.cur, d.anchor, d.focus) = (cur, cur, true);
            }
            return;
        }
        self.status = "No closed tab to bring back".into();
    }
    fn new_tab(&mut self, pane: u8) {
        let mut d = Doc::default();
        (d.pane, d.focus) = (pane, true);
        self.docs.push(d);
        self.at = self.docs.len() - 1;
    }
    /// Remembers which tab each side shows.
    fn remember(&mut self) {
        let d = &self.docs[self.at];
        self.panes.shown[d.pane as usize] = Some(d.id);
    }
    /// The tab that a side shows. None for a side without tabs of its own.
    fn shown(&self, pane: u8) -> Option<usize> {
        if self.docs[self.at].pane == pane { return Some(self.at); }
        let id = self.panes.shown[pane as usize];
        self.docs.iter().position(|d| Some(d.id) == id && d.pane == pane).or_else(|| self.docs.iter().position(|d| d.pane == pane))
    }
    fn step_tab(&mut self, by: isize) {
        let pane = self.docs[self.at].pane;
        let list: Vec<usize> = (0..self.docs.len()).filter(|&i| self.docs[i].pane == pane).collect();
        let k = list.iter().position(|&i| i == self.at).unwrap_or(0) as isize;
        self.at = list[(k + by).rem_euclid(list.len() as isize) as usize];
        self.docs[self.at].focus = true;
    }
    fn toggle_split(&mut self, vertical: bool) {
        if self.split && self.panes.vertical == vertical {
            self.split = false;
            for d in &mut self.docs { d.pane = 0; }
        } else {
            (self.split, self.panes.vertical) = (true, vertical);
        }
    }
    fn move_pane(&mut self, i: usize) {
        if self.closing.is_some() { return; }
        let from = self.docs[i].pane;
        if !self.split { (self.split, self.panes.vertical) = (true, true); }
        // the first side always keeps a tab
        if from == 0 && self.docs.iter().filter(|d| d.pane == 0).count() == 1 {
            self.docs.push(Doc::default());
        }
        let d = &mut self.docs[i];
        d.pane = 1 - from;
        d.focus = true;
        d.scroll_to = Some(d.view.0);
        self.at = i;
        if !self.docs.iter().any(|d| d.pane == 1) { self.split = false; }
    }
    fn ask_close(&mut self, i: usize) {
        if self.docs[i].dirty { self.closing = Some(i); } else { self.close(i); }
    }
    fn replace_all(&mut self, within: Option<(usize, usize)>) {
        let n = self.docs[self.at].replace_all(&self.search, &self.with, within);
        self.status = format!("{n} replaced");
    }
    /// Remote tabs are named after the file and the server.
    fn label_remote(&mut self, i: usize) {
        let d = &mut self.docs[i];
        if let Some((p, f)) = d.path.as_ref().and_then(|p| Some((p, self.remotes.files.get(p)?))) {
            d.title = Some(format!("{} @ {}", p.file_name().unwrap_or_default().to_string_lossy(), f.host));
        }
    }
    fn update_remote(&mut self, ctx: &egui::Context) {
        let docs = &self.docs;
        let events = self.remotes.poll(|p| docs.iter().any(|d| d.dirty && d.path.as_deref() == Some(p)), ctx);
        for e in events {
            match e {
                remote::Event::Opened(p) => {
                    self.mark_jump();
                    self.open(p);
                    self.check_disk();
                    let at = self.at;
                    self.label_remote(at);
                    (self.docs[at].focus, self.table, self.status) = (true, false, "Opened".into());
                }
                remote::Event::Saved(p) => {
                    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    self.status = format!("Uploaded {name}");
                }
                remote::Event::Failed(p, message) => {
                    // the tab shows that the server does not have this text
                    if let Some(p) = p { for d in &mut self.docs { if d.path.as_ref() == Some(&p) { d.dirty = true; } } }
                    self.status = message.clone();
                    self.alert = Some(message);
                }
            }
        }
    }

    fn toggle_compare(&mut self) {
        if self.compare.take().is_some() { for d in &mut self.docs { d.diff.clear(); } return; }
        // two different files side by side already: compare those
        match (self.split.then(|| self.shown(0)).flatten(), self.shown(1)) {
            (Some(a), Some(b)) if self.split && !self.docs[b].text.len_chars().eq(&0) => { let (a, b) = (self.docs[a].id, self.docs[b].id); self.start_compare(a, b); }
            _ => self.ask = Some(Ask::Compare(self.docs[self.at].id)),
        }
    }
    fn start_compare(&mut self, left: doc::Id, right: doc::Id) {
        let find = |id| self.docs.iter().position(|d| d.id == id);
        let (Some(a), Some(b)) = (find(left), find(right)) else { return };
        if a == b { self.status = "Choose a different file to compare with".into(); return; }
        for d in &mut self.docs { d.diff.clear(); }
        (self.docs[a].pane, self.docs[b].pane) = (0, 1);
        // the first side must keep a tab, which it does; the second has the other file
        (self.split, self.panes.vertical, self.table) = (true, true, false);
        self.panes.shown = [Some(left), Some(right)];
        self.at = a;
        self.docs[a].focus = true;
        for i in [a, b] { self.docs[i].goto(0); self.docs[i].scroll_line(0.0); }
        self.compare = Some(Compare { ids: [left, right], key: None, hunks: Vec::new(), top: [0.0; 2] });
    }
    /// Recomputes the differences after edits and keeps both sides on matching lines.
    fn update_compare(&mut self, ctx: &egui::Context) {
        let Some(mut c) = self.compare.take() else { return };
        let shown = |pane: u8| self.shown(pane).map(|i| (i, self.docs[i].id));
        let (a, b) = match (self.split, shown(0), shown(1)) {
            (true, Some((a, x)), Some((b, y))) if [x, y] == c.ids => (a, b),
            // another tab was chosen or the split closed: the comparison ends
            _ => { for d in &mut self.docs { d.diff.clear(); } return; }
        };
        let key = [a, b].map(|i| (self.docs[i].rev, self.docs[i].text.len_bytes()));
        if c.key != Some(key) {
            c.key = Some(key);
            c.hunks = git::hunks(&git::hashes(&self.docs[a].text), &git::hashes(&self.docs[b].text));
            self.docs[a].diff = c.hunks.iter().flat_map(|&(s, n, _, m)| (s..s + n).map(move |l| (l, if m == 0 { git::REMOVED } else { git::CHANGED }))).collect();
            self.docs[b].diff = c.hunks.iter().flat_map(|&(_, n, s, m)| (s..s + m).map(move |l| (l, if n == 0 { git::ADDED } else { git::CHANGED }))).collect();
            self.status = match c.hunks.len() { 0 => "The files are the same".into(), n => format!("{n} differences · F7 next, Shift+F7 previous") };
            ctx.request_repaint();
        }
        // the side under the mouse leads, or else the one with the cursor
        let mouse = ctx.input(|i| i.pointer.hover_pos());
        let lead = (0..2).find(|&s| mouse.is_some_and(|p| self.panes.rect[s].is_some_and(|r| r.contains(p)))).unwrap_or(usize::from(self.at == b));
        let (from, to) = if lead == 0 { (a, b) } else { (b, a) };
        let top = self.docs[from].visible().0;
        if (top - c.top[lead]).abs() > 0.01 {
            c.top[lead] = top;
            let other = matching_line(&c.hunks, lead == 0, top);
            c.top[1 - lead] = other;
            self.docs[to].scroll_line(other);
            ctx.request_repaint();
        }
        self.compare = Some(c);
    }
    fn step_diff(&mut self, forward: bool) {
        let Some(c) = &self.compare else { self.status = "Start a comparison first".into(); return };
        let d = &self.docs[self.at];
        let side = usize::from(d.id == c.ids[1]);
        let line = d.text.char_to_line(d.cur);
        let starts = c.hunks.iter().map(|h| if side == 0 { h.0 } else { h.2 });
        let to = if forward { starts.filter(|&s| s > line).min() } else { starts.filter(|&s| s < line).max() };
        match to { Some(l) => { let d = &mut self.docs[self.at]; d.goto(l); d.focus = true; } None => self.status = "No more differences that way".into() }
    }

    /// Saves and runs the whole file with the command set for its extension.
    fn run_file(&mut self) {
        if self.docs[self.at].dirty || self.docs[self.at].path.is_none() { self.save(); }
        let d = &self.docs[self.at];
        let Some(p) = d.path.clone().filter(|_| !d.dirty) else { return };
        if self.remotes.files.contains_key(&p) { self.status = "This is a remote file: run it in a terminal on the server".into(); return; }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let Some(command) = self.run_cmds.get(&ext) else { self.status = format!("No run command for .{ext}: add one under \"run\" in the settings"); return; };
        let quote = |s: &Path| { let s = s.display().to_string(); if cfg!(windows) { format!("\"{s}\"") } else { format!("'{}'", s.replace('\'', "'\\''")) } };
        let dir = p.parent().unwrap_or(&self.root);
        let stem = PathBuf::from(p.file_stem().unwrap_or_default());
        let line = command.replace("{file}", &quote(&p)).replace("./{stem}", &quote(&dir.join(&stem))).replace("{stem}", &quote(&dir.join(&stem)));
        self.send_to_terminal(&line);
    }
    fn ask_server(&mut self, what: lsp::Ask) {
        let d = &self.docs[self.at];
        let Some(path) = d.path.as_deref() else { return };
        let asked = self.lsp.ask(what, &lsp::Open { path, text: &d.text, rev: d.rev }, d.cur);
        if asked { self.lsp_at = Some((d.id, d.rev, d.cur)); }
        else if what != lsp::Ask::Completion { self.status = "LSP is off, not ready, or this feature is not enabled in the settings".into(); }
    }
    /// Sends changes to the language servers and shows what comes back.
    fn update_lsp(&mut self, ctx: &egui::Context) {
        if !self.lsp.cfg.enabled {
            for d in &mut self.docs { d.problems.clear(); }
            self.hover = None;
            return;
        }
        let tool_dir = self.tool_dir();
        let open: Vec<lsp::Open> = self.docs.iter().filter_map(|d| Some(lsp::Open { path: d.path.as_deref()?, text: &d.text, rev: d.rev })).collect();
        let reply = self.lsp.update(&open, &tool_dir, ctx, &mut self.status);
        drop(open);
        let d = &mut self.docs[self.at];
        // an answer is only used while the cursor is still where the question was asked
        let fresh = self.lsp_at == Some((d.id, d.rev, d.cur));
        match reply {
            Some(lsp::Reply::Completion(list)) if fresh => {
                let mut a = d.cur;
                while a > 0 && (d.text.char(a - 1).is_alphanumeric() || d.text.char(a - 1) == '_') { a -= 1; }
                let typed = d.text.slice(a..d.cur).to_string().to_lowercase();
                let list: Vec<String> = list.into_iter().filter(|w| w.to_lowercase().starts_with(&typed)).take(12).collect();
                if !list.is_empty() { (d.complete, d.pick) = (list, 0); }
            }
            Some(lsp::Reply::Hover(text)) if fresh => self.hover = Some((d.id, d.rev, d.cur, text)),
            Some(lsp::Reply::Definition(p, line, col)) if fresh => {
                self.mark_jump();
                self.open(p.clone());
                let d = &mut self.docs[self.at];
                if d.path.as_ref() == Some(&p) {
                    d.goto(line);
                    d.cur = lsp::index(&d.text, (line, col));
                    (d.anchor, d.focus) = (d.cur, true);
                    self.table = false;
                }
            }
            Some(lsp::Reply::Nothing(what)) if what != lsp::Ask::Completion => self.status = "The language server found nothing here".into(),
            _ => {}
        }
        let d = &mut self.docs[self.at];
        d.problems = d.path.as_ref().and_then(|p| self.lsp.diagnostics.get(p)).map_or_else(Vec::new, |list| {
            list.iter().map(|x| (lsp::index(&d.text, x.from), lsp::index(&d.text, x.to), x.severity, x.message.clone())).collect()
        });
        // the documentation window closes when the cursor moves, or with Escape
        if self.hover.as_ref().is_some_and(|h| (h.0, h.1, h.2) != (d.id, d.rev, d.cur) || ctx.input(|i| i.key_pressed(Key::Escape))) { self.hover = None; }
        if let Some((.., text)) = &self.hover {
            egui::Window::new("Documentation").resizable(false).collapsible(false).anchor(egui::Align2::RIGHT_TOP, [-110.0, 70.0]).show(ctx, |ui| {
                ui.set_max_width(520.0);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| ui.label(egui::RichText::new(text).monospace()));
            });
        }
    }
    fn run(&mut self) {
        let d = &mut self.docs[self.at];
        let mut s = d.selection();
        if s.is_empty() { s = d.part(d.text.char_to_line(d.cur), 0, 10_000); d.down(); }
        self.send_to_terminal(&s);
    }
    fn send_to_terminal(&mut self, text: &str) {
        if self.terms.is_empty() { let ctx = self.ctx.clone(); self.new_terminal(&ctx); }
        if let Some(t) = self.terms.active() { t.run(text); }
        self.show_term = true;
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.lsp.stop();
        let _ = self.autosave_session();
        if self.extra_window { return; }
        let files: Vec<String> = self.docs.iter().filter_map(|d| d.path.as_ref().map(|p| match d.color {
            Some(c) => format!("{}\t{:02x}{:02x}{:02x}", p.display(), c.r(), c.g(), c.b()),
            None => p.display().to_string(),
        })).collect();
        let _ = std::fs::write(session(), files.join("\n"));
    }
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // "max_fps" in the settings: wait here so a fast screen does not redraw more often than that
        if self.max_fps > 0 {
            let gap = std::time::Duration::from_secs_f64(1.0 / self.max_fps as f64);
            std::thread::sleep(gap.saturating_sub(self.frame_start.elapsed()));
        }
        self.frame_start = std::time::Instant::now();
        self.file_window_done(ctx);
        // Ctrl + mouse wheel (or pinch) zooms like Ctrl +/-
        self.wheel += ctx.input(|i| i.events.iter().map(|e| match e {
            egui::Event::MouseWheel { unit, delta, modifiers } if modifiers.command => if *unit == egui::MouseWheelUnit::Point { delta.y / 50.0 } else { delta.y },
            _ => 0.0,
        }).sum::<f32>());
        if self.wheel.abs() >= 1.0 {
            if self.wheel > 0.0 { if ctx.zoom_factor() < 3.0 { egui::gui_zoom::zoom_in(ctx); } } else if ctx.zoom_factor() > 0.5 { egui::gui_zoom::zoom_out(ctx); }
            self.wheel = 0.0;
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for p in dropped { self.open(p); self.docs[self.at].focus = true; }
        if let Some(p) = self.copy.take() { ctx.copy_text(p); }
        if let Some(t) = self.new_theme.take() { theme::apply(ctx, &t); config::save_theme(&t); }
        if ctx.input(|i| i.viewport().close_requested()) && self.remotes.busy() > 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = "Still uploading: close again in a moment".into();
        } else if ctx.input(|i| i.viewport().close_requested()) {
            let failed = self.backup().err();
            if let Some(i) = self.docs.iter().position(|d| d.dirty).filter(|_| failed.is_some()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.closing = Some(i);
                self.quit = true;
            }
        }
        let now = ctx.input(|i| i.time);
        // every redraw costs CPU: wake often only while the editor is being used
        let (focused, used) = ctx.input(|i| (i.focused, !i.events.is_empty()));
        if used { self.last_input = now; }
        let returned = focused && !self.was_focused;
        self.was_focused = focused;
        if returned || now - self.git_checked >= 10.0 { self.git_checked = now; self.git_stale = true; }
        if returned || now - self.checked >= 2.0 {
            self.checked = now;
            self.check_disk();
            self.memory = memory();
            self.ram = system_memory();
            if let Err(e) = self.backup() { self.status = format!("Backup failed: {e}"); }
            if let Err(e) = self.autosave_session() { self.status = format!("Cannot save the session: {e}"); }
        }
        let wait = if focused && now - self.last_input < 10.0 { 2 } else { 10 };
        ctx.request_repaint_after(std::time::Duration::from_secs(wait));
        self.refresh_git(ctx);
        if std::mem::take(&mut self.reload) { self.apply(ctx); }
        let in_term = self.show_term && !self.zen && self.terms.focused();
        let pressed: Vec<String> = self.keys.iter()
            .filter(|(n, _, _)| !in_term || ["terminal", "new_terminal", "palette", "zen", "find_files", "replace_files"].contains(&n.as_str()))
            .filter(|(_, m, k)| ctx.input_mut(|i| i.consume_key(*m, *k))).map(|x| x.0.clone()).collect();
        // Alt shortcuts must not also type their letter
        if self.keys.iter().any(|(n, m, _)| m.alt && !m.command && pressed.contains(n)) { ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_)))); }
        for name in pressed { if name == "new_terminal" { self.new_terminal(ctx); } else { self.act(&name); } }

        self.remember();
        if self.split && !self.palette && self.closing.is_none() && self.prompt.is_none() {
            if let Some(p) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
                if ctx.layer_id_at(p).is_some_and(|l| l.order == egui::Order::Background) {
                    let side = (0..2u8).find(|&s| self.panes.rect[s as usize].is_some_and(|r| r.contains(p)));
                    if let Some(i) = side.and_then(|s| self.shown(s)) {
                        if i != self.at { self.docs[self.at].focus = false; self.at = i; self.docs[i].focus = true; self.remember(); }
                    }
                }
            }
        }

        spell::load(&self.spell_languages, ctx);
        if let Some(dict) = spell::get().filter(|d| !d.missing.is_empty()) {
            if self.status == "Spell check on" { self.status = format!("No dictionary for {}: see Help", dict.missing.join(", ")); }
        }
        self.update_remote(ctx);
        self.update_lsp(ctx);
        self.update_compare(ctx);
        self.search.build();
        if self.find_bar { self.find_matches(); }
        for d in &mut self.docs { d.search = if self.find_bar { self.search.clone() } else { Search::default() }; }
        let (panel, editor) = (ctx.style().visuals.panel_fill, ctx.style().visuals.extreme_bg_color);
        let mut cmd: Option<&str> = None;
        let mut open = None;

        egui::TopBottomPanel::top("menu").show_animated(ctx, !self.zen, |ui| egui::menu::bar(ui, |ui| {
            let groups: [(&str, &[&str]); 5] = [
                ("File", &["new", "new_window", "open_path", "open_recent", "open_folder", "close_folder", "save_session", "open_session", "open_file", "remote_open", "type_path", "save", "save_as", "reload_file", "readonly", "close_tab", "reopen_closed", "close_others", "copy_path", "reveal", "settings"]),
                ("Edit", &["find", "replace", "find_files", "replace_files", "comment", "select_next", "complete", "goto_line", "goto_symbol", "back", "forward", "bracket", "bookmark", "next_bookmark", "clear_bookmarks", "lf", "crlf", "insert_date", "highlight", "clear_highlights", "record_macro", "play_macro", "play_macro_end", "macros"]),
                ("View", &["sidebar", "terminal", "new_terminal", "minimap", "blanks", "wrap", "preview", "table", "split", "split_down", "move_pane", "compare", "next_diff", "prev_diff", "zen", "fold", "fold_all", "unfold_all", "guides", "rainbow", "spell", "browser", "themes"]),
                ("Run", &["run", "run_file", "definition", "hover", "lsp_restart"]),
                ("Help", &["help", "settings"])];
            for (title, ids) in groups {
                ui.menu_button(title, |ui| {
                    ui.set_min_width(250.0);
                    for id in ids {
                        if *id == "open_recent" {
                            ui.menu_button("Open recent", |ui| {
                                // files that are gone are not offered
                                for p in self.recent.iter().filter(|p| p.is_file()) {
                                    if ui.button(p.display().to_string()).clicked() { open = Some(p.clone()); ui.close_menu(); }
                                }
                                if self.recent.is_empty() { ui.weak("No recent files yet"); }
                                else { ui.separator(); if ui.button("Clear list").clicked() { self.recent.clear(); let _ = std::fs::remove_file(recent_file()); ui.close_menu(); } }
                            });
                            continue;
                        }
                        let Some(&(label, _)) = COMMANDS.iter().find(|c| c.1 == *id) else { continue };
                        if ui.add(egui::Button::new(label).shortcut_text(self.shortcut(ui.ctx(), id))).clicked() { cmd = Some(id); ui.close_menu(); }
                    }
                    if title == "Edit" {
                        ui.separator();
                        if ui.button("Undo").clicked() { self.docs[self.at].history(false); ui.close_menu(); }
                        if ui.button("Redo").clicked() { self.docs[self.at].history(true); ui.close_menu(); }
                        ui.menu_button("Lines and case", |ui| for (name, op) in ops::OPS {
                            if ui.button(name).clicked() { macros::record(macros::Step::Op(op)); self.docs[self.at].op(op); ui.close_menu(); }
                        });
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(self.root.file_name().unwrap_or_default().to_string_lossy());
                if let Some(name) = &self.session { ui.weak(format!("Session: {name}  ·")); }
            });
        }));

        egui::TopBottomPanel::bottom("status").frame(bar(panel, 8.0, 3.0)).show_animated(ctx, !self.zen, |ui| ui.horizontal(|ui| {
            for (i, name) in ["Project", "Outline", "Git", "Open", "Search"].iter().enumerate() {
                let on = self.sidebar && self.side == i;
                if flat(ui, *name, on).clicked() { self.sidebar = !on; self.side = i; if i == 2 { self.git_stale = true; } if i == 4 { self.grep.focus = !on; } }
            }
            ui.separator();
            if let Some(b) = git::branch(&self.git) { ui.weak(b); ui.separator(); }
            let status = ui.available_rect_before_wrap();
            let used = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if flat(ui, "Terminal", self.show_term).clicked() { cmd = Some("terminal"); }
                ui.separator();
                let d = &self.docs[self.at];
                let line = d.text.char_to_line(d.cur);
                let selected = d.cur.abs_diff(d.anchor);
                let mut pos = format!("{}:{}", line + 1, d.cur - d.text.line_to_char(line) + 1);
                if selected > 0 { pos += &format!(" ({selected} selected)"); }
                if !d.extra.is_empty() { pos += &format!(" · {} cursors", d.extra.len() + 1); }
                if flat(ui, pos, false).clicked() { cmd = Some("goto_line"); }
                if flat(ui, if d.readonly { "Read-only" } else { "Editable" }, false).clicked() { cmd = Some("readonly"); }
                if flat(ui, if d.crlf { "CRLF" } else { "LF" }, false).clicked() { cmd = Some(if d.crlf { "lf" } else { "crlf" }); }
                let mut reload = None;
                let d = &mut self.docs[self.at];
                ui.menu_button(d.enc.name(), |ui| {
                    ui.weak("Save as");
                    for e in encoding::Enc::ALL {
                        if ui.radio(d.enc == e, e.name()).clicked() && d.enc != e && !d.readonly { d.enc = e; d.dirty = true; d.rev += 1; ui.close_menu(); }
                    }
                    ui.separator();
                    ui.menu_button("Read the file again as", |ui| for e in [encoding::Enc::Cp1253, encoding::Enc::Cp1252] {
                        if ui.button(e.name()).clicked() { reload = Some(e); ui.close_menu(); }
                    });
                });
                if let Some(e) = reload { self.reload_as(e); }
                let d = &self.docs[self.at];
                if macros::recording() && ui.button(egui::RichText::new("⏹ Stop recording").color(theme::git(git::REMOVED))).clicked() { cmd = Some("record_macro"); }
                if !d.problems.is_empty() {
                    let errors = d.problems.iter().filter(|p| p.2 == 1).count();
                    ui.colored_label(theme::git(git::CHANGED), format!("Errors: {errors}  Warnings: {}", d.problems.len() - errors));
                }
                let d = &mut self.docs[self.at];
                let width = doc::TAB.load(std::sync::atomic::Ordering::Relaxed);
                let label = match d.indent { Some(0) => "Tabs".to_string(), n => format!("Spaces: {}", n.unwrap_or(width)) };
                ui.menu_button(label, |ui| {
                    for n in [2, 4, 8] { if ui.button(format!("Spaces: {n}")).clicked() { d.indent = Some(n); ui.close_menu(); } }
                    if ui.button("Tabs").clicked() { d.indent = Some(0); ui.close_menu(); }
                });
                let d = &mut self.docs[self.at];
                ui.menu_button(syntax::LANGS[d.lang].name, |ui| for (i, l) in syntax::LANGS.iter().enumerate() {
                    if ui.button(l.name).clicked() { d.lang = i; d.touched(0); ui.close_menu(); }
                });
                if let Some(bytes) = self.memory {
                    ui.separator();
                    let mut text = format!("RAM {} MB", bytes >> 20);
                    if let Some((used, total)) = self.ram {
                        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
                        text += &format!(" · {:.1}/{:.0} GB", gb(used), gb(total));
                    }
                    ui.weak(text).on_hover_text("Piotr itself (without terminals and language servers) · whole computer: used / total");
                }
                ui.available_width()
            }).inner;
            // the message gets the room that is left, so it never covers the buttons
            let room = egui::Rect::from_min_size(status.min, egui::vec2(used.max(0.0), status.height()));
            ui.scope_builder(egui::UiBuilder::new().max_rect(room).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&self.status).weak()).truncate());
            });
        }));

        if self.show_term && !self.zen {
            if self.terms.is_empty() {
                let focused_editor = self.docs[self.at].focus;
                self.new_terminal(ctx);
                // do not take the keyboard from the editor at start
                if focused_editor || ctx.memory(|m| m.focused().is_none()) { self.terms.blur(); }
            }
            let height = ctx.screen_rect().height();
            let panel = egui::TopBottomPanel::bottom(if self.terms.max { "term_max" } else { "term" }).frame(bar(editor, 0.0, 0.0));
            let panel = if self.terms.max { panel.exact_height((height - 90.0).max(120.0)) }
                else { panel.resizable(true).default_height(260.0).height_range(110.0..=(height * 0.8).max(120.0)) };
            let work_dir = self.work_dir();
            let hide = panel.show(ctx, |ui| self.terms.ui(ui, &work_dir, self.minimap)).inner;
            if hide { self.show_term = false; self.docs[self.at].focus = true; }
        }
        if let Some((p, line, col)) = self.terms.goto.take() {
            self.mark_jump();
            self.open(p);
            (self.table, self.terms.max) = (false, false);
            self.docs[self.at].select_at(line.saturating_sub(1), col.saturating_sub(1), 0);
            ctx.request_repaint();
        }

        let mut found = None;
        let mut close = None;
        egui::SidePanel::left(if self.side == 4 { "search" } else { "side" }).frame(bar(panel, 8.0, 6.0)).default_width(if self.side == 4 { 340.0 } else { 240.0 })
            .width_range(120.0..=ctx.screen_rect().width() * 0.6).show_animated(ctx, self.sidebar && !self.zen, |ui| {
            if self.side == 4 { found = self.grep.ui(ui); return; }
            // a bar that is always there when the list is longer than the panel, so it can be dragged
            ui.spacing_mut().scroll = egui::style::ScrollStyle { bar_width: 8.0, ..egui::style::ScrollStyle::solid() };
            egui::ScrollArea::both().auto_shrink(false).drag_to_scroll(false).show(ui, |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); match self.side {
                0 if !self.folder_open() => {
                    ui.weak("No folder open");
                    if ui.button("Open folder…").clicked() { self.ask = Some(Ask::Folder); }
                    if ui.button("Open session…").clicked() { self.session_list = Some(session::list()); }
                }
                0 => {
                    ui.strong(self.root.file_name().unwrap_or_default().to_string_lossy());
                    let mut op = None;
                    ui.horizontal(|ui| {
                        if ui.small_button("+ File").clicked() { op = Some(FileOp::NewFile(self.root.clone())); }
                        if ui.small_button("+ Folder").clicked() { op = Some(FileOp::NewFolder(self.root.clone())); }
                    });
                    let box_ = filter_box(ui, &mut self.project_filter, "Search files and folders…");
                    let q = self.project_filter.to_lowercase().replace('\\', "/");
                    if q.is_empty() {
                        self.index.items.clear();
                        tree(ui, &self.root, &mut open, &mut op, self.icons);
                        if let Some(op) = op { self.ask_file(op); }
                        return;
                    }
                    self.index.refresh(&self.root, ui.input(|i| i.time));
                    let enter = box_.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let mut shown = 0;
                    for (name, p, is_dir) in &self.index.items {
                        if !matches(&self.root, p, name, &q) { continue; }
                        if shown == 200 { ui.weak("More results: type more letters"); break; }
                        shown += 1;
                        let rel = p.strip_prefix(&self.root).unwrap_or(p).display().to_string();
                        if *is_dir {
                            egui::CollapsingHeader::new(format!("{rel}{}", std::path::MAIN_SEPARATOR)).id_salt(("found", p)).show(ui, |ui| tree(ui, p, &mut open, &mut op, self.icons)).header_response.context_menu(|ui| file_menu(ui, p, true, &mut op));
                        } else {
                            let r = ui.horizontal(|ui| {
                                if self.icons { outline::badge(ui, outline::file_badge(name)); }
                                ui.selectable_label(false, &rel)
                            }).inner;
                            if r.clicked() || (enter && open.is_none()) { open = Some(p.clone()); }
                            r.context_menu(|ui| file_menu(ui, p, false, &mut op));
                        }
                    }
                    if shown == 0 { ui.weak("Nothing found"); }
                    if let Some(op) = op { self.ask_file(op); }
                }
                1 => {
                    ui.strong("Outline");
                    filter_box(ui, &mut self.outline_filter, "Search symbols…");
                    let d = &self.docs[self.at];
                    let line = d.text.char_to_line(d.cur);
                    let current = d.symbols.iter().rposition(|s| s.line <= line);
                    let mut to = None;
                    if d.symbols.is_empty() { ui.weak("No symbols in this file"); }
                    for (i, s) in d.symbols.iter().enumerate().filter(|(_, s)| fuzzy(&s.name, &self.outline_filter)) {
                        ui.horizontal(|ui| {
                            ui.add_space(s.depth as f32 * 12.0);
                            outline::badge(ui, outline::symbol_badge(s.kind));
                            if ui.selectable_label(current == Some(i), &s.name).clicked() { to = Some(s.line); }
                        });
                    }
                    if let Some(l) = to { self.mark_jump(); let d = &mut self.docs[self.at]; d.goto(l); d.focus = true; self.table = false; }
                }
                2 => self.git_panel(ui),
                _ => {
                    ui.strong("Open files");
                    let box_ = filter_box(ui, &mut self.open_filter, "Search open files…");
                    let q = self.open_filter.to_lowercase().replace('\\', "/");
                    let enter = box_.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let mut to = None;
                    for (i, d) in self.docs.iter().enumerate() {
                        let name = d.name().to_lowercase();
                        if !q.is_empty() && !matches(&self.root, d.path.as_deref().unwrap_or(Path::new(&name)), &name, &q) { continue; }
                        if enter && to.is_none() { to = Some(i); }
                        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::hover());
                        let id = ui.id().with(("open", d.id));
                        let row = ui.interact(r, id, egui::Sense::click());
                        let x = egui::Rect::from_center_size(egui::pos2(r.right() - 12.0, r.center().y), egui::vec2(18.0, 18.0));
                        let hit = ui.interact(x, id.with("x"), egui::Sense::click());
                        let v = ui.visuals();
                        let over = row.hovered() || hit.hovered();
                        if i == self.at { ui.painter().rect_filled(r, 4.0, v.selection.bg_fill); } else if over { ui.painter().rect_filled(r, 4.0, v.widgets.hovered.weak_bg_fill); }
                        let clip = egui::Rect::from_min_max(r.min, egui::pos2(x.left() - 2.0, r.bottom())).intersect(ui.clip_rect());
                        ui.painter().with_clip_rect(clip).text(egui::pos2(r.left() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, d.name(), egui::FontId::proportional(13.5), v.text_color());
                        if d.dirty && !over { ui.painter().circle_filled(x.center(), 3.5, accent()); }
                        if over { ui.painter().text(x.center(), egui::Align2::CENTER_CENTER, "×", egui::FontId::proportional(16.0), if hit.hovered() { v.text_color() } else { v.weak_text_color() }); }
                        if hit.clicked() || row.middle_clicked() { close = Some((i, false)); } else if row.clicked() { to = Some(i); }
                        let row = match &d.path { Some(p) => row.on_hover_text(p.display().to_string()), None => row };
                        row.context_menu(|ui| {
                            if ui.button("Close").clicked() { close = Some((i, false)); ui.close_menu(); }
                            if ui.button("Close others").clicked() { close = Some((i, true)); ui.close_menu(); }
                            if let Some(p) = &d.path { if ui.button("Copy full path").clicked() { ui.ctx().copy_text(p.display().to_string()); ui.close_menu(); } }
                        });
                    }
                    if let Some(i) = to { self.at = i; self.docs[i].focus = true; }
                }
            }});
        });
        match close { Some((i, true)) => self.close_others(i), Some((i, false)) => self.ask_close(i), None => {} }
        match found {
            Some(grep::Action::Run) => self.search_files(ctx),
            Some(grep::Action::Browse) => self.ask = Some(Ask::SearchIn),
            Some(grep::Action::Goto(p, line, col, len)) => {
                self.mark_jump();
                self.open(p.clone());
                self.table = false;
                if self.docs[self.at].path.as_ref() == Some(&p) { self.docs[self.at].select_at(line, col, len); }
            }
            Some(grep::Action::Replace(paths)) => self.replace_files(paths),
            Some(grep::Action::Copy(p)) => ctx.copy_text(p.display().to_string()),
            None => {}
        }

        let ext = self.docs[self.at].path.as_ref().and_then(|p| p.extension()).and_then(|e| e.to_str());
        if self.preview && matches!(ext, Some("md" | "markdown")) {
            egui::SidePanel::right("preview").resizable(true).default_width(450.0).show(ctx, |ui| {
                let text = &self.docs[self.at].text;
                if text.len_bytes() > 500_000 { ui.label("File too large to preview"); return; }
                let text = text.to_string();
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    egui_commonmark::CommonMarkViewer::new().show(ui, &mut self.md, &text);
                });
            });
        }
        if !self.split { self.panes.rect[1] = None; }
        if self.split {
            let area = ctx.available_rect();
            if self.panes.vertical {
                egui::SidePanel::right("split_right").frame(bar(editor, 0.0, 0.0)).resizable(true).default_width(area.width() / 2.0)
                    .width_range(150.0..=(area.width() - 150.0).max(150.0)).show(ctx, |ui| self.pane(ui, 1, &mut cmd));
            } else {
                egui::TopBottomPanel::bottom("split_down").frame(bar(editor, 0.0, 0.0)).resizable(true).default_height(area.height() / 2.0)
                    .height_range(90.0..=(area.height() - 90.0).max(90.0)).show(ctx, |ui| {
                    // fill the panel, or it shrinks back to its text and cannot be dragged up
                    ui.set_min_height(ui.available_height());
                    self.pane(ui, 1, &mut cmd);
                });
            }
        }
        egui::CentralPanel::default().frame(bar(editor, 0.0, 0.0)).show(ctx, |ui| self.pane(ui, 0, &mut cmd));

        if std::mem::take(&mut self.docs[self.at].want_run) { cmd = Some("run"); }
        self.dialogs(ctx, &mut open);
        if let Some(p) = open { self.mark_jump(); self.open(p); self.docs[self.at].focus = true; }
        if let Some(s) = self.docs[self.at].note.take() { self.status = s; }
        if let Some(a) = self.ask.take() { self.file_window(a, frame); ctx.request_repaint(); }
        if self.new_theme.is_some() { ctx.request_repaint(); }
        if let Some(c) = cmd { ctx.request_repaint(); if c == "new_terminal" { self.new_terminal(ctx); } else { self.act(c); } }
        if !(self.palette && self.filter.starts_with('#')) { if let Some(t) = self.theme_before.take() { theme::apply(ctx, t); } }
        self.edited_to_front(ctx);
        self.remember();
    }
}

impl App {
    fn shortcut(&self, ctx: &egui::Context, id: &str) -> String {
        self.keys.iter().find(|k| k.0 == id).map(|k| ctx.format_shortcut(&egui::KeyboardShortcut::new(k.1, k.2))).unwrap_or_default()
    }

    fn dialogs(&mut self, ctx: &egui::Context, open: &mut Option<PathBuf>) {
        let window = |name: &str| egui::Window::new(name.to_string()).collapsible(false).resizable(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 80.0]);
        if self.palette {
            let (up, down, enter, esc) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape)));
            let q = self.filter.to_lowercase();
            // (label, shortcut, choice)
            enum Pick { Theme(&'static str), Cmd(&'static str), Op(ops::Op), File(PathBuf), Line(usize, usize) }
            let mut items: Vec<(String, String, Pick)> = Vec::new();
            if let Some(f) = q.strip_prefix('#') {
                for t in theme::THEMES.iter().filter(|t| fuzzy(t.name, f)) {
                    items.push((t.name.into(), if t.light { "light" } else { "dark" }.into(), Pick::Theme(t.name)));
                }
            } else if let Some(f) = q.strip_prefix('&') {
                for p in self.recent.iter().filter(|p| p.is_file()) {
                    let name = p.display().to_string();
                    if fuzzy(&name, f) { items.push((name, String::new(), Pick::File(p.clone()))); }
                }
            } else if let Some(f) = q.strip_prefix('/') {
                for p in &self.files {
                    let name = p.strip_prefix(&self.root).unwrap_or(p).display().to_string();
                    if fuzzy(&name, f) { items.push((name, String::new(), Pick::File(p.clone()))); }
                    if items.len() == 50 { break; }
                }
            } else if let Some(n) = q.strip_prefix(':') {
                let mut it = n.split(':').map(|x| x.parse::<usize>().unwrap_or(1).saturating_sub(1));
                items.push(("Go to line[:column]".into(), String::new(), Pick::Line(it.next().unwrap_or(0), it.next().unwrap_or(0))));
            } else if let Some(s) = q.strip_prefix('@') {
                for sym in self.docs[self.at].symbols.iter().filter(|x| fuzzy(&x.name, s)) {
                    items.push((sym.name.clone(), (sym.line + 1).to_string(), Pick::Line(sym.line, 0)));
                }
            } else {
                for &(label, id) in COMMANDS.iter().filter(|c| fuzzy(c.0, &q)) { items.push((label.into(), self.shortcut(ctx, id), Pick::Cmd(id))); }
                for &(label, op) in ops::OPS.iter().filter(|c| fuzzy(c.0, &q)) { items.push((label.into(), String::new(), Pick::Op(op))); }
            }
            let n = items.len();
            if down && n > 0 { self.pick = (self.pick + 1) % n; }
            if up && n > 0 { self.pick = (self.pick + n - 1) % n; }
            self.pick = self.pick.min(n.saturating_sub(1));
            let mut chosen = if enter && n > 0 { Some(self.pick) } else { None };
            window("palette").title_bar(false).show(ctx, |ui| {
                ui.set_width(520.0);
                let edit = ui.add(egui::TextEdit::singleline(&mut self.filter).frame(false).desired_width(f32::INFINITY)
                    .hint_text("Command,  /file,  :line,  @symbol"));
                edit.request_focus();
                if edit.changed() { self.pick = 0; self.pick_shown = false; }
                ui.separator();
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (i, (label, key, _)) in items.iter().enumerate() {
                        let r = ui.add_sized([ui.available_width(), 26.0], egui::Button::new(label.as_str()).shortcut_text(key.as_str())
                            .selected(i == self.pick).frame(i == self.pick));
                        if i == self.pick && (up || down || !self.pick_shown) { r.scroll_to_me(None); }
                        // themes follow the mouse too
                        if q.starts_with('#') && r.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) { self.pick = i; }
                        if r.clicked() { chosen = Some(i); }
                    }
                });
            });
            self.pick_shown = true;
            // the selected theme is shown at once
            if q.starts_with('#') && !esc {
                if let Some((_, _, Pick::Theme(t))) = items.get(self.pick) { if *t != theme::current() { theme::apply(ctx, t); ctx.request_repaint(); } }
            }
            if esc {
                self.palette = false;
                self.docs[self.at].focus = true;
                if let Some(t) = self.theme_before.take() { theme::apply(ctx, t); }
            }
            if let Some(i) = chosen {
                self.palette = false;
                self.docs[self.at].focus = true;
                match items.swap_remove(i).2 {
                    Pick::Theme(t) => { theme::apply(ctx, t); config::save_theme(t); self.theme_before = None; }
                    Pick::Cmd("new_terminal") => self.new_terminal(ctx),
                    Pick::Cmd(c) => self.act(c),
                    Pick::Op(op) => { macros::record(macros::Step::Op(op)); self.docs[self.at].op(op) }
                    Pick::File(p) => *open = Some(p),
                    Pick::Line(line, col) => {
                        self.mark_jump();
                        let d = &mut self.docs[self.at];
                        d.goto(line);
                        d.cur += col.min(d.len(d.text.char_to_line(d.cur)));
                        d.anchor = d.cur;
                    }
                }
            }
        }

        if let Some(saving) = self.prompt {
            let mut done = false;
            window(if saving { "Save as" } else { "Open file or folder" }).show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.path).desired_width(460.0).hint_text("Path, absolute or relative to the project"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !r.lost_focus() { r.request_focus(); }
                ui.horizontal(|ui| {
                    if (ui.button(if saving { "Save" } else { "Open" }).clicked() || enter) && !self.path.is_empty() {
                        let p = self.work_dir().join(&self.path);
                        if saving {
                            self.save_to(p);
                        } else { *open = Some(p); }
                        done = true;
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) { done = true; }
                });
            });
            if done { self.prompt = None; self.docs[self.at].focus = true; }
        }

        if let Some((op, mut name)) = self.file_op.take() {
            let (title, delete) = match &op { FileOp::NewFile(_) => ("New file", false), FileOp::NewFolder(_) => ("New folder", false), FileOp::Rename(_) => ("Rename", false), FileOp::Delete(_) => ("Delete", true) };
            let (mut yes, mut no) = (false, false);
            window(title).show(ctx, |ui| {
                if let FileOp::Delete(p) = &op {
                    ui.label(format!("Permanently delete {}{}? This cannot be undone.", p.display(), if p.is_dir() { " and everything in it" } else { "" }));
                } else {
                    let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(320.0).hint_text("Name"));
                    yes = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if !r.lost_focus() { r.request_focus(); }
                }
                ui.horizontal(|ui| {
                    yes |= ui.button(if delete { "Delete" } else { "OK" }).clicked();
                    no = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                });
            });
            if yes && (delete || !name.trim().is_empty()) {
                if let Err(e) = self.file_change(&op, name.trim()) { self.status = e.to_string(); }
            } else if !no { self.file_op = Some((op, name)); }
        }

        if let Some(id) = self.conflict {
            match self.docs.iter().find(|d| d.id == id).map(|d| d.name()) {
                None => self.conflict = None,
                Some(name) => {
                    let mut answer = None;
                    window("Changed on disk").show(ctx, |ui| {
                        ui.label(format!("{name} was changed by another program, and you have unsaved edits."));
                        ui.horizontal(|ui| {
                            if ui.button("Reload (undo brings yours back)").clicked() { answer = Some(true); }
                            if ui.button("Keep mine").on_hover_text("The next save overwrites the file").clicked() { answer = Some(false); }
                        });
                    });
                    if let Some(a) = answer { self.resolve(id, a); self.conflict = None; }
                }
            }
        }

        if let Some(mut address) = self.address.take() {
            let (mut go, mut close) = (false, false);
            window("Open remote file").show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut address).desired_width(420.0).hint_text("user@host:/path/to/file"));
                go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !r.lost_focus() { r.request_focus(); }
                ui.weak("Uses your ssh program and keys. Password prompts are not supported.");
                ui.horizontal(|ui| {
                    go |= ui.button("Open").clicked();
                    close = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                });
            });
            match remote::parse(&address).filter(|_| go) {
                Some((host, path)) => { self.status = format!("Downloading from {host}…"); self.remotes.open(host, path, ctx); }
                None if !close => { if go { self.status = "Write it as user@host:/path/to/file".into(); } self.address = Some(address); }
                None => {}
            }
        }

        if let Some(message) = self.alert.clone() {
            window("Remote file").show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(message);
                if ui.button("OK").clicked() { self.alert = None; }
            });
        }

        if let Some((mut name, mut key, mut problem)) = self.macro_dialog.take() {
            let (mut save, mut close, mut play, mut delete) = (false, false, None, None);
            let all = macros::saved();
            window("Macros").show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.weak("Save the last recorded macro:");
                egui::Grid::new("macro").num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(240.0));
                    if name.is_empty() && ui.memory(|m| m.focused().is_none()) { r.request_focus(); }
                    ui.end_row();
                    ui.label("Key");
                    ui.add(egui::TextEdit::singleline(&mut key).desired_width(240.0).hint_text("ctrl+alt+1, f4 or empty"));
                    ui.end_row();
                });
                save = ui.button("Save").clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                if !problem.is_empty() { ui.colored_label(theme::git(git::REMOVED), &problem); }
                if !all.is_empty() { ui.separator(); }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| for saved in &all {
                    ui.horizontal(|ui| {
                        ui.label(&saved.name);
                        ui.weak(&saved.key);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Delete").clicked() { delete = Some(saved.name.clone()); }
                            if ui.small_button("To end").clicked() { play = Some((saved.name.clone(), true)); }
                            if ui.small_button("Play").clicked() { play = Some((saved.name.clone(), false)); }
                        });
                    });
                });
                close = ui.button("Close").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
            });
            if save { match self.save_macro(&name, &key) { Ok(()) => { name.clear(); key.clear(); problem.clear(); } Err(e) => problem = e } }
            if let Some(n) = delete { self.delete_macro(&n); }
            if let Some((n, to_end)) = play { self.play_saved(&n, to_end); }
            else if !close { self.macro_dialog = Some((name, key, problem)); }
        }

        if let Some(mut name) = self.session_name.take() {
            let (mut save, mut close) = (false, false);
            window("Save session").show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(300.0).hint_text("name"));
                save = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !r.lost_focus() { r.request_focus(); }
                if session::list().contains(&session::clean(&name)) { ui.weak("A session with this name exists and will be replaced."); }
                ui.weak("Saved: folder, open files, cursor places and terminal folders. Not running programs.");
                ui.horizontal(|ui| {
                    save |= ui.button("Save").clicked();
                    close = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                });
            });
            if save && !session::clean(&name).is_empty() { self.save_session_as(&name); } else if !close { self.session_name = Some(name); }
        }

        if let Some(names) = self.session_list.take() {
            let (mut open, mut delete, mut close) = (None, None, false);
            window("Open session").show(ctx, |ui| {
                ui.set_min_width(320.0);
                if names.is_empty() { ui.weak("No saved sessions yet. Use File → Save session."); }
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| for name in &names {
                    ui.horizontal(|ui| {
                        if ui.button(name).clicked() { open = Some(name.clone()); }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Delete").clicked() { delete = Some(name.clone()); }
                        });
                    });
                });
                close = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
            });
            if let Some(name) = delete {
                if let Err(e) = session::delete(&name) { self.status = e.to_string(); }
                if self.session.as_ref() == Some(&name) { self.session = None; }
                self.session_list = Some(session::list());
            } else if let Some(name) = open {
                // closing terminals stops what runs in them
                if self.terms.is_empty() { self.open_session(&name, ctx); } else { self.session_ask = Some(name); }
            } else if !close {
                self.session_list = Some(names);
            }
            ctx.request_repaint();
        }

        if let Some(name) = self.session_ask.clone() {
            window("Close terminals?").show(ctx, |ui| {
                ui.label(format!("Opening \"{name}\" closes the terminals that are open now, and stops what runs in them."));
                ui.horizontal(|ui| {
                    if ui.button("Open session").clicked() { self.session_ask = None; self.open_session(&name, ctx); }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) { self.session_ask = None; }
                });
            });
        }

        if let Some(i) = self.closing {
            window("Unsaved changes").show(ctx, |ui| {
                ui.label(format!("Discard changes to {}?", self.docs[i].name()));
                ui.horizontal(|ui| {
                    if ui.button("Discard").clicked() {
                        self.close(i);
                        self.closing = None;
                        if self.quit { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                    }
                    if ui.button("Cancel").clicked() { self.closing = None; self.quit = false; }
                });
            });
        }
    }
}

/// Starts this program again with Mesa's software renderer chosen, as setting the variable by hand would.
/// Returns false when the variable is already set, so this happens once.
#[cfg(windows)]
fn restart_with_software_gl() -> bool {
    if std::env::var_os("GALLIUM_DRIVER").is_some() { return false; }
    let Ok(exe) = std::env::current_exe() else { return false };
    std::process::Command::new(exe).args(std::env::args_os().skip(1)).env("GALLIUM_DRIVER", "llvmpipe").spawn().is_ok()
}

fn main() -> eframe::Result {
    // a Mesa opengl32.dll next to the program means the PC has no usable graphics driver
    #[cfg(windows)]
    if std::env::current_exe().is_ok_and(|e| e.with_file_name("opengl32.dll").exists()) && restart_with_software_gl() { return Ok(()); }
    let extra_window = std::env::args().nth(1).is_some_and(|a| a == "--new-window");
    let arg = std::env::args().nth(1).filter(|_| !extra_window).map(PathBuf::from);
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/logo.png")).expect("bad logo");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_app_id("piotr").with_icon(icon),
        ..Default::default()
    };
    let result = eframe::run_native("Piotr", options, Box::new(move |cc| {
        theme::apply(&cc.egui_ctx, "One Dark");
        let root = start_folder(std::env::current_dir().unwrap_or_default());
        let mut app = App { macro_dialog: None, closed: Vec::new(), spell_languages: String::new(), session: None, session_saved: String::new(), session_name: None, session_list: None, session_ask: None, remotes: remote::Remotes::new(home().join(".piotr_remote")), address: None, alert: None, compare: None, ctx: cc.egui_ctx.clone(), memory: None, ram: None, lsp: Default::default(), lsp_at: None, hover: None, run_cmds: Default::default(), trim: false, icons: true, outline_filter: String::new(), max_fps: 0, frame_start: std::time::Instant::now(), _lock: files::lock(), back: Vec::new(), forward: Vec::new(), conflict: None, backed: Vec::new(), checked: 0.0, git_checked: 0.0, last_input: 0.0, was_focused: true, theme_before: None, pick_shown: false, extra_window, panes: Default::default(), docs: vec![Doc::default()], at: 0, git: String::new(), git_top: root.clone(), git_head: String::new(), git_stale: true, git_job: None, root, path: String::new(),
            status: String::new(), terms: Default::default(), show_term: false, minimap: false,
            palette: false, filter: String::new(), with: String::new(), closing: None, files: Vec::new(),
            preview: false, split: false, zen: false, md: Default::default(),
            side: 0, reload: true, keys: Vec::new(), search: Default::default(), find_bar: false, replace_bar: false,
            find_focus: false, sidebar: true, pick: 0, prompt: None, recent: read_recent(), quit: false,
            file_op: None, wheel: 0.0, tab_first: true, table: false, sheet: Default::default(), project_filter: String::new(), open_filter: String::new(), index: Default::default(), ask: None, asked: None, new_theme: None, grep: Default::default(), matches: Default::default(), grab: None, copy: None };
        let restore = config::load().is_ok_and(|c| c.restore);
        for f in std::fs::read_to_string(session()).unwrap_or_default().lines().filter(|_| !extra_window) {
            let (f, color) = f.split_once('\t').unwrap_or((f, ""));
            // a remote file whose changes never reached the server is always brought back
            if Path::new(f).is_file() && (restore || app.remotes.unsent(Path::new(f))) {
                app.open(f.into());
                app.docs[app.at].color = u32::from_str_radix(color, 16).ok().map(tabs::rgb);
            }
        }
        if !extra_window { app.restore(); }
        if let Some(p) = arg { app.open(p); }
        for i in 0..app.docs.len() {
            app.label_remote(i);
            if app.docs[i].path.as_ref().is_some_and(|p| app.remotes.unsent(p)) {
                app.docs[i].dirty = true;
                app.status = "A remote file has changes that were not uploaded: press Ctrl+S".into();
            }
        }
        let at = app.at;
        app.docs[at].focus = true;
        Ok(Box::new(app))
    }));
    // without a console a failed start would be silent: leave the reason in a file, and try software graphics
    if let Err(e) = &result {
        let _ = std::fs::write(home().join("piotr-error.txt"), format!("Piotr could not start: {e}\n"));
        #[cfg(windows)]
        if restart_with_software_gl() { return Ok(()); }
    }
    result
}

#[cfg(test)]
mod compare_tests {
    #[test]
    fn lines_match_across_differences() {
        // two lines added after line 2, one removed at old line 6
        let h = [(2, 0, 2, 2), (6, 1, 8, 0)];
        assert_eq!([0.0, 3.0, 7.0].map(|l| super::matching_line(&h, true, l)), [0.0, 5.0, 8.0]);
        assert_eq!([3.0, 5.0, 9.0].map(|l| super::matching_line(&h, false, l)), [2.0, 3.0, 8.0]);
    }
}
