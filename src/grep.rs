//! Find and replace in all files of the project. The search runs in its own thread.
use crate::{search::Search, theme};
use eframe::egui::{self, pos2, vec2, Align2, FontId, Rect, Sense};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc, Arc};

const MAX_HITS: usize = 20_000;
const MAX_BYTES: u64 = 64_000_000;

/// `col` and `len` count characters; `shown` is a short piece of the line and `mark` the match in it, in bytes.
pub struct Hit { line: usize, col: usize, len: usize, shown: String, mark: (usize, usize) }
pub struct Found { pub path: PathBuf, name: String, hits: Vec<Hit>, closed: bool }
enum Msg { File(Found), Done { files: usize, skipped: usize, capped: bool } }

pub enum Action { Run, Browse, Goto(PathBuf, usize, usize, usize), Replace(Vec<PathBuf>), Copy(PathBuf) }

#[derive(Default)]
pub struct Grep {
    pub search: Search, pub with: String, pub folder: String, include: String, exclude: String, pub focus: bool,
    results: Vec<Found>, rx: Option<mpsc::Receiver<Msg>>, stop: Arc<AtomicBool>,
    /// the search that produced the results
    pub ran: Search, note: String, capped: bool, confirm: Option<Vec<PathBuf>>,
}

/// `*` and `?` wildcards.
fn glob(p: &[char], s: &[char]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some('*') => (0..=s.len()).any(|i| glob(&p[1..], &s[i..])),
        Some(c) => s.first().is_some_and(|x| *c == '?' || c == x) && glob(&p[1..], &s[1..]),
    }
}

/// Comma separated patterns. Without wildcards a pattern is a part of the path.
fn listed(patterns: &str, rel: &str) -> bool {
    let rel = rel.to_lowercase();
    let chars = |s: &str| s.chars().collect::<Vec<_>>();
    patterns.split(',').map(|p| p.trim().to_lowercase().replace('\\', "/")).filter(|p| !p.is_empty()).any(|p| {
        if !p.contains(['*', '?']) { return rel.contains(p.trim_start_matches("./")); }
        let name = rel.rsplit('/').next().unwrap_or(&rel);
        glob(&chars(&p), &chars(if p.contains('/') { &rel } else { name }))
    })
}

fn hit(line: &str, n: usize, a: usize, b: usize) -> Hit {
    // keep a short piece, lines can be megabytes long
    let from = if a > 24 { a - 14 } else { 0 };
    let from = if from == 0 { line.chars().take(a).take_while(|c| c.is_whitespace()).count() } else { from };
    let mut shown = String::new();
    let mut mark = (0, 0);
    for (i, c) in line.chars().enumerate().skip(from).take(200) {
        if i == a { mark.0 = shown.len(); }
        shown.push(if c == '\t' { ' ' } else { c });
        if i < b { mark.1 = shown.len(); }
    }
    Hit { line: n, col: a, len: b - a, shown, mark }
}

struct Job { root: PathBuf, search: Search, include: String, exclude: String, open: HashMap<PathBuf, String>, stop: Arc<AtomicBool>, tx: mpsc::Sender<Msg>, ctx: egui::Context,
    files: usize, skipped: usize, hits: usize }

impl Job {
    /// Returns false when the search must stop.
    fn walk(&mut self, dir: &Path) -> bool {
        let Ok(rd) = std::fs::read_dir(dir) else { return true };
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            if self.stop.load(Relaxed) || self.hits >= MAX_HITS { return false; }
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "target" || name == "node_modules" { continue; }
            let path = e.path();
            let rel = path.strip_prefix(&self.root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            if listed(&self.exclude, &rel) { continue; }
            match e.file_type() {
                Ok(t) if t.is_dir() => if !self.walk(&path) { return false; },
                Ok(t) if t.is_file() => if self.include.trim().is_empty() || listed(&self.include, &rel) { self.file(path, rel); },
                _ => {}
            }
        }
        true
    }
    fn file(&mut self, path: PathBuf, name: String) {
        // open files are searched as they are in the editor
        let text = match self.open.remove(&path) { Some(t) => t, None => match read(&path) { Some(t) => t, None => { self.skipped += 1; return; } } };
        self.files += 1;
        if !self.search.maybe(&text) { return; }
        let mut hits = Vec::new();
        for (n, line) in text.split_inclusive('\n').enumerate() {
            if self.stop.load(Relaxed) { return; }
            for (a, b) in self.search.hits(line) {
                if self.hits >= MAX_HITS { break; }
                hits.push(hit(line.trim_end(), n, a, b));
                self.hits += 1;
            }
        }
        if !hits.is_empty() { let _ = self.tx.send(Msg::File(Found { path, name, hits, closed: false })); self.ctx.request_repaint(); }
    }
}

/// Text files only: UTF-8, no zero bytes, not too large.
pub fn read(p: &Path) -> Option<String> {
    if std::fs::metadata(p).ok()?.len() > MAX_BYTES { return None; }
    let b = std::fs::read(p).ok()?;
    if b[..b.len().min(8000)].contains(&0) { return None; }
    String::from_utf8(b).ok()
}

/// The text with all matches replaced, and their number.
pub fn replaced(text: &str, s: &Search, with: &str) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    for line in text.split_inclusive('\n') { let (l, n) = s.replace(line, with, |_, _| true); out.push_str(&l); count += n; }
    (out, count)
}

impl Grep {
    pub fn run(&mut self, root: &Path, open: HashMap<PathBuf, String>, ctx: &egui::Context) {
        self.stop.store(true, Relaxed);
        self.stop = Default::default();
        self.clear();
        self.rx = None;
        self.search.build();
        if !self.search.active() { return; }
        self.ran = self.search.clone();
        // a chosen place: "~" is the home folder, other relative paths start in the project
        let folder = self.folder.trim();
        let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
        let root = match folder.strip_prefix('~') {
            Some(rest) => Path::new(&home).join(rest.trim_start_matches(['/', '\\'])),
            None if folder.is_empty() => root.to_path_buf(),
            None => root.join(folder),
        };
        if root.as_os_str().is_empty() { self.note = "No folder open: write a folder or file to search".into(); return; }
        if !root.exists() { self.note = format!("No such folder: {}", root.display()); return; }
        let root = std::path::absolute(&root).unwrap_or(root);
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.note = "Searching…".into();
        let mut job = Job { root: root.into(), search: self.search.clone(), include: self.include.clone(), exclude: self.exclude.clone(), open,
            stop: self.stop.clone(), tx, ctx: ctx.clone(), files: 0, skipped: 0, hits: 0 };
        std::thread::spawn(move || {
            let root = job.root.clone();
            if root.is_file() {
                let name = root.file_name().unwrap_or_default().to_string_lossy().into_owned();
                job.file(root, name);
            } else { job.walk(&root); }
            let _ = job.tx.send(Msg::Done { files: job.files, skipped: job.skipped, capped: job.hits >= MAX_HITS });
            job.ctx.request_repaint();
        });
    }
    pub fn clear(&mut self) { self.results.clear(); self.note.clear(); self.capped = false; self.confirm = None; }
    pub fn set_note(&mut self, s: String) { self.note = s; }
    pub fn forget(&mut self, paths: &[PathBuf]) { self.results.retain(|f| !paths.contains(&f.path)); }

    fn receive(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut done = false;
        for m in rx.try_iter() {
            match m {
                Msg::File(f) => self.results.push(f),
                Msg::Done { files, skipped, capped } => {
                    let n: usize = self.results.iter().map(|f| f.hits.len()).sum();
                    self.capped = capped;
                    self.note = format!("{n}{} matches in {} files · {files} searched", if capped { "+" } else { "" }, self.results.len());
                    if skipped > 0 { self.note += &format!(", {skipped} skipped (binary, not UTF-8 or too large)"); }
                    done = true;
                }
            }
        }
        if done { self.rx = None; }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        self.receive();
        let mut action = None;
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let field = |ui: &mut egui::Ui, s: &mut String, hint: &str| ui.add(egui::TextEdit::singleline(s).hint_text(hint).desired_width(f32::INFINITY));
        ui.strong("Find in files");
        let q = field(ui, &mut self.search.q, "Search…");
        if std::mem::take(&mut self.focus) {
            q.request_focus();
            // typing replaces the old query
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), q.id) {
                let end = egui::text::CCursor::new(self.search.q.chars().count());
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
                st.store(ui.ctx(), q.id);
            }
        }
        let mut go = q.lost_focus() && enter;
        field(ui, &mut self.with, "Replace with…");
        let c = ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("…").on_hover_text("Choose a folder").clicked() { action = Some(Action::Browse); }
                field(ui, &mut self.folder, "Folder or file (empty: project)")
            }).inner
        }).inner;
        let a = field(ui, &mut self.include, "Files to include, e.g. *.rs, src/");
        let b = field(ui, &mut self.exclude, "Files to exclude, e.g. *.min.js, dist/");
        go |= (a.lost_focus() || b.lost_focus() || c.lost_focus()) && enter;
        ui.horizontal_wrapped(|ui| {
            go |= options(ui, &mut self.search) && !self.search.q.is_empty();
            if ui.button("Search").clicked() { go = true; }
            if self.rx.is_some() && ui.button("Stop").clicked() { self.stop.store(true, Relaxed); }
        });
        self.search.build();
        if self.search.error { ui.colored_label(ui.visuals().error_fg_color, "Invalid regular expression"); }
        if go { action = Some(Action::Run); }
        let same = self.search.key() == self.ran.key();
        if !self.results.is_empty() {
            let ready = self.rx.is_none() && same && !self.capped;
            let why = if self.capped { "Too many matches: narrow the search first" } else if !same { "The query changed: search again first" } else { "Wait for the search to finish" };
            if ui.add_enabled(ready, egui::Button::new("Replace all in files…")).on_disabled_hover_text(why).clicked() {
                self.confirm = Some(self.results.iter().map(|f| f.path.clone()).collect());
            }
        }
        if !self.note.is_empty() { ui.weak(&self.note); }
        if let Some(paths) = &self.confirm {
            let n: usize = self.results.iter().filter(|f| paths.contains(&f.path)).map(|f| f.hits.len()).sum();
            let (mut yes, mut no) = (false, false);
            ui.group(|ui| {
                ui.label(format!("Replace {n} matches in {} files with “{}”? Files that are not open cannot be undone.", paths.len(), self.with));
                ui.horizontal(|ui| { yes = ui.button("Replace").clicked(); no = ui.button("Cancel").clicked(); });
            });
            if yes && same { action = Some(Action::Replace(paths.clone())); }
            if yes || no { self.confirm = None; }
        }
        ui.separator();
        self.list(ui, &mut action);
        action
    }

    fn list(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        const H: f32 = 21.0;
        let rows: Vec<(usize, Option<usize>)> = self.results.iter().enumerate().flat_map(|(i, f)|
            std::iter::once((i, None)).chain((0..if f.closed { 0 } else { f.hits.len() }).map(move |k| (i, Some(k))))).collect();
        let v = ui.visuals().clone();
        let (mut fold, mut drop) = (None, None);
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().id_salt("found").auto_shrink(false).show_rows(ui, H, rows.len(), |ui, range| for &(i, k) in &rows[range] {
            let f = &self.results[i];
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::hover());
            let resp = ui.interact(r, ui.id().with(("found", i, k)), Sense::click());
            if resp.hovered() { ui.painter().rect_filled(r, 3.0, v.widgets.hovered.weak_bg_fill); }
            let p = ui.painter_at(r);
            let y = r.center().y;
            match k {
                None => {
                    let (dir, name) = f.name.rsplit_once('/').unwrap_or(("", &f.name));
                    p.text(pos2(r.left() + 7.0, y), Align2::CENTER_CENTER, if f.closed { "⏵" } else { "⏷" }, FontId::proportional(9.0), v.weak_text_color());
                    let g = p.text(pos2(r.left() + 16.0, y), Align2::LEFT_CENTER, name, FontId::proportional(13.5), v.text_color());
                    p.text(pos2(g.right() + 8.0, y), Align2::LEFT_CENTER, format!("{}  {dir}", f.hits.len()), FontId::proportional(11.5), v.weak_text_color());
                    if resp.clicked() { fold = Some(i); }
                    let ready = self.rx.is_none() && !self.capped && self.search.key() == self.ran.key();
                    resp.on_hover_text(&f.name).context_menu(|ui| {
                        if ui.add_enabled(ready, egui::Button::new("Replace in this file…")).clicked() { self.confirm = Some(vec![f.path.clone()]); ui.close_menu(); }
                        if ui.button("Remove from results").clicked() { drop = Some(i); ui.close_menu(); }
                        if ui.button("Copy full path").clicked() { *action = Some(Action::Copy(f.path.clone())); ui.close_menu(); }
                    });
                }
                Some(k) => {
                    let h = &f.hits[k];
                    let font = FontId::monospace(12.0);
                    let n = p.text(pos2(r.left() + 46.0, y), Align2::RIGHT_CENTER, h.line + 1, FontId::monospace(11.0), v.weak_text_color());
                    let mut job = egui::text::LayoutJob::default();
                    let plain = egui::TextFormat::simple(font.clone(), v.text_color());
                    let mut found = plain.clone();
                    found.background = theme::mark(0.45);
                    job.append(&h.shown[..h.mark.0], 0.0, plain.clone());
                    job.append(&h.shown[h.mark.0..h.mark.1.max(h.mark.0)], 0.0, found);
                    job.append(&h.shown[h.mark.1.max(h.mark.0)..], 0.0, plain);
                    let g = p.layout_job(job);
                    let at = pos2(n.right() + 10.0, y - g.size().y / 2.0);
                    p.with_clip_rect(Rect::from_min_max(pos2(at.x, r.top()), r.max).intersect(p.clip_rect())).galley(at, g, v.text_color());
                    if resp.clicked() { *action = Some(Action::Goto(f.path.clone(), h.line, h.col, h.len)); }
                }
            }
        });
        if let Some(i) = fold { self.results[i].closed = !self.results[i].closed; }
        if let Some(i) = drop { self.results.remove(i); }
    }
}

/// The three search switches. Returns true when one changed.
pub fn options(ui: &mut egui::Ui, s: &mut Search) -> bool {
    let a = ui.toggle_value(&mut s.case, "Aa").on_hover_text("Match case").changed();
    let b = ui.toggle_value(&mut s.word, "W").on_hover_text("Whole word").changed();
    let c = ui.toggle_value(&mut s.regex, ".*").on_hover_text("Regular expression. In the replacement, $1 inserts a group and \\n a new line").changed();
    a || b || c
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn patterns() {
        assert!(listed("*.rs, *.md", "src/Main.rs"));
        assert!(!listed("*.rs", "src/rs.txt"));
        assert!(listed("src/", "src/main.rs"));
        assert!(listed("src/*.rs", "src/a/b.rs"));
        assert!(!listed("", "a"));
    }
}
