use eframe::egui::{self, pos2, vec2, Color32, Rect};
use ropey::Rope;
use std::path::PathBuf;
use std::collections::{BTreeSet, HashSet};
use std::hash::{Hash, Hasher};
use crate::search::Search;
use crate::syntax::{self, LANGS};
use crate::theme;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
pub static WRAP: AtomicBool = AtomicBool::new(false);
pub static FONT: AtomicU32 = AtomicU32::new(14);
pub static TAB: AtomicUsize = AtomicUsize::new(4);
pub static GUIDES: AtomicBool = AtomicBool::new(false);
pub static RAINBOW: AtomicBool = AtomicBool::new(false);

/// Background colours of the indentation levels, repeating.
const LEVELS: [u32; 4] = [0xf2d249, 0x5fc25a, 0xd673d6, 0x4ec9e0];

const LONG: usize = 2000; // longer lines are not highlighted
const BIG: usize = 5_000_000; // larger files are not highlighted

const HIGHLIGHTS: [(&str, u32); 4] = [("Yellow", 0xf2c744), ("Green", 0x5fc25a), ("Blue", 0x4c9be8), ("Pink", 0xe667a8)];

/// Column ranges of the indentation: one level is a tab, or up to `step` spaces.
fn indent_levels(line: &str, step: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut chars = line.chars().peekable();
    let mut col = 0;
    std::iter::from_fn(move || {
        let from = col;
        match chars.peek()? {
            '\t' => { chars.next(); col += 1; }
            ' ' => while col - from < step.max(1) && chars.peek() == Some(&' ') { chars.next(); col += 1; },
            _ => return None,
        }
        Some((from, col))
    })
}

#[cfg(test)]
mod rainbow_tests {
    #[test]
    fn splits_indentation_into_levels() {
        let levels = |s| super::indent_levels(s, 4).collect::<Vec<_>>();
        assert_eq!(levels("          x  y"), [(0, 4), (4, 8), (8, 10)]);
        assert_eq!(levels("\t\tx"), [(0, 1), (1, 2)]);
        assert!(levels("x").is_empty() && levels("").is_empty());
    }
}

fn is_word(c: char) -> bool { c.is_alphanumeric() || c == '_' }

pub fn hash(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.trim_end_matches(['\n', '\r']).hash(&mut h);
    h.finish()
}

/// First column of each visual row of a wrapped line. Breaks after a space when possible.
fn breaks(chars: impl Iterator<Item = char>, w: usize) -> Vec<usize> {
    let mut out = vec![0];
    let (mut start, mut space) = (0, 0);
    for (i, c) in chars.enumerate() {
        if i - start >= w { start = if space > start { space } else { i }; out.push(start); }
        if c == ' ' || c == '\t' { space = i + 1; }
    }
    out
}

/// The characters `from..to` of a colored line.
fn cut(job: &egui::text::LayoutJob, from: usize, to: Option<usize>) -> egui::text::LayoutJob {
    let byte = |c: usize| job.text.char_indices().nth(c).map_or(job.text.len(), |x| x.0);
    let (a, b) = (byte(from), to.map_or(job.text.len(), byte));
    let mut out = egui::text::LayoutJob::default();
    for s in &job.sections {
        let (x, y) = (s.byte_range.start.max(a), s.byte_range.end.min(b));
        if x < y { out.append(&job.text[x..y], 0.0, s.format.clone()); }
    }
    out
}

/// Unique number of a document, also after tabs move.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Id(usize);
impl Default for Id {
    fn default() -> Self { static NEXT: AtomicUsize = AtomicUsize::new(0); Id(NEXT.fetch_add(1, Relaxed)) }
}

#[derive(Default)]
pub struct Doc {
    pub id: Id,
    /// counts edits
    pub rev: u64,
    /// the last edit that the tab order has taken into account
    pub seen_rev: u64,
    /// the side of a split view that has this tab
    pub pane: u8,
    /// scroll position and height of the main view, height of one row, and where to scroll next
    pub view: (f32, f32), row_h: f32, pub scroll_to: Option<f32>,
    /// set by the right-click menu
    pub note: Option<String>,
    pub path: Option<PathBuf>, pub text: Rope, pub cur: usize, pub anchor: usize, pub dirty: bool,
    pub extra: Vec<(usize, usize)>, pub jump: bool, pub widest: usize, pub symbols: Vec<crate::outline::Sym>,
    /// colour under the picker: the character range, and whether this change already has an undo step
    picking: Option<(usize, usize, bool)>,
    /// what the language server says about this file, as character ranges
    pub problems: Vec<(usize, usize, u8, String)>,
    /// lines that differ from the file it is compared with
    pub diff: std::collections::HashMap<usize, u8>,
    /// highlighted ranges (start, end, colour), only on screen, and the text they were made for
    highlights: Vec<(usize, usize, u8)>, highlighted: Rope,
    undo: Vec<(Rope, usize, BTreeSet<usize>)>, redo: Vec<(Rope, usize, BTreeSet<usize>)>,
    pub enc: crate::encoding::Enc,
    /// word under the right click and what it could be
    spelling: Option<(usize, usize, String, Vec<String>)>,
    pub lang: usize, pub crlf: bool, pub readonly: bool, pub focus: bool, pub blanks: bool,
    pub marks: BTreeSet<usize>, pub folds: Vec<(usize, usize)>, states: Vec<u8>, saved: HashSet<u64>,
    drag: (usize, usize), pub complete: Vec<String>, pub pick: usize, pub words: std::rc::Rc<BTreeSet<String>>,
    occur: Search,
    /// the file as last read or written
    pub disk: crate::files::Stamp,
    /// None: the default from the settings, 0: tabs, n: spaces
    pub indent: Option<usize>,
    /// word wrap: columns per row (0 = off), first row of each line plus the total, and what they were made from
    wrap_w: usize, starts: Vec<usize>, wrapped: (u64, usize, usize, Vec<(usize, usize)>),
    pub search: Search, pub color: Option<Color32>, pub want_run: bool,
    /// changes since the last commit, and the tab name of a diff
    pub git: crate::git::Marks, pub title: Option<String>,
    selecting: Option<egui::Id>, unit: u8, origin: (usize, usize), click: (f64, usize, u8),
}

impl Doc {
    pub fn open(path: PathBuf) -> std::io::Result<Self> {
        let disk = crate::files::stamp(&path);
        let mut enc = crate::encoding::Enc::default();
        let mut text = match Rope::from_reader(std::io::BufReader::new(std::fs::File::open(&path)?)) {
            Ok(t) => t,
            // not UTF-8
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => { let (s, found) = crate::encoding::read(&path, enc)?; enc = found; Rope::from_str(&s) }
            Err(e) => return Err(e),
        };
        if text.len_chars() > 0 && text.char(0) == '\u{feff}' { text.remove(0..1); enc = crate::encoding::Enc::Utf8Bom; }
        let crlf = text.len_lines() > 1 && text.line(0).to_string().ends_with("\r\n");
        let mut d = Doc { path: Some(path), text, crlf, disk, enc, ..Default::default() };
        d.detect_indent();
        d.mark_saved();
        d.widest = (0..d.text.len_lines()).map(|i| d.len(i)).max().unwrap_or(0);
        d.scan();
        Ok(d)
    }
    fn detect_indent(&mut self) {
        let name = self.name().to_lowercase();
        let (mut tabs, mut spaces, mut last, mut steps) = (0, 0, 0, [0usize; 9]);
        for l in self.text.lines().take(10_000) {
            if l.get_char(0) == Some('\t') { tabs += 1; continue; }
            let n = l.chars().take_while(|c| *c == ' ').count();
            if n == l.len_chars() || l.get_char(n).is_some_and(|c| c == '\n' || c == '\r' || c == '*') { continue; }
            if n >= 2 { spaces += 1; }
            if n > last && n - last <= 8 { steps[n - last] += 1; }
            last = n;
        }
        let step = [4, 2, 8].into_iter().rev().max_by_key(|&s| steps[s]).filter(|&s| steps[s] > 0);
        self.indent = if tabs > spaces || (tabs + spaces == 0 && (name == "makefile" || name.ends_with(".mk") || name.ends_with(".go"))) { Some(0) } else { step };
    }
    /// What one press of Tab inserts.
    fn unit(&self) -> String {
        match self.indent { Some(0) => "\t".into(), n => " ".repeat(n.unwrap_or_else(|| TAB.load(Relaxed))) }
    }
    /// New contents from disk or from a backup. Can be undone.
    pub fn set_text(&mut self, t: &str) {
        self.snapshot();
        self.text = Rope::from_str(t);
        self.crlf = t.split_once('\n').is_some_and(|x| x.0.ends_with('\r'));
        let n = self.text.len_chars();
        (self.cur, self.anchor, self.jump) = (self.cur.min(n), self.cur.min(n), false);
        self.extra.clear();
        self.folds.clear();
        self.states.clear();
        self.widest = (0..self.text.len_lines()).map(|i| self.len(i)).max().unwrap_or(0);
        self.detect_indent();
        self.scan();
    }
    /// The text is the same as on disk.
    pub fn mark_clean(&mut self) {
        let lang = self.lang;
        self.dirty = false;
        self.mark_saved();
        self.lang = lang;
    }
    pub fn name(&self) -> String {
        if let Some(t) = &self.title { return t.clone(); }
        self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into()).unwrap_or("untitled".into())
    }
    pub fn len(&self, line: usize) -> usize {
        let s = self.text.line(line);
        let mut n = s.len_chars();
        while n > 0 && matches!(s.char(n - 1), '\n' | '\r') { n -= 1; }
        n
    }
    pub fn part(&self, line: usize, from: usize, max: usize) -> String {
        let n = self.len(line);
        let a = from.min(n);
        self.text.line(line).slice(a..(a + max).min(n)).to_string().replace('\t', " ")
    }
    pub fn mark_saved(&mut self) {
        self.saved = if self.text.len_bytes() > BIG { HashSet::new() } else { self.text.lines().map(|l| hash(&l.to_string())).collect() };
        let first = self.text.line(0).to_string();
        self.lang = syntax::detect(self.path.as_deref(), &first);
        self.states.clear();
    }
    pub fn eol(&self) -> &'static str { if self.crlf { "\r\n" } else { "\n" } }
    pub fn set_eol(&mut self, crlf: bool) {
        if self.readonly { return; }
        let t = self.text.to_string().replace("\r\n", "\n");
        let line = self.text.char_to_line(self.cur);
        self.snapshot();
        self.crlf = crlf;
        self.text = Rope::from_str(&if crlf { t.replace('\n', "\r\n") } else { t });
        self.extra.clear();
        self.states.clear();
        self.goto(line);
    }
    /// Drops cached highlight states from the given line on.
    pub fn touched(&mut self, line: usize) { self.states.truncate(line + 1); }
    fn state(&mut self, line: usize) -> u8 {
        if self.states.is_empty() { self.states.push(0); }
        while self.states.len() <= line {
            let i = self.states.len() - 1;
            let s = self.part(i, 0, LONG);
            let next = syntax::lex(&LANGS[self.lang], &s, self.states[i], |_, _| {});
            self.states.push(next);
        }
        self.states[line]
    }
    fn indent_of(&self, line: usize) -> Option<usize> {
        let s = self.part(line, 0, 400);
        (!s.trim().is_empty()).then(|| s.len() - s.trim_start().len())
    }
    /// Last line of the indented block that starts at `line`.
    pub fn fold_end(&self, line: usize) -> Option<usize> {
        let base = self.indent_of(line)?;
        let mut end = line;
        for i in line + 1..self.text.len_lines() {
            match self.indent_of(i) { Some(n) if n > base => end = i, Some(_) => break, None => {} }
        }
        (end > line).then_some(end)
    }
    pub fn toggle_fold(&mut self, line: usize) {
        if let Some(i) = self.folds.iter().position(|f| f.0 == line) { self.folds.remove(i); return; }
        if let Some(end) = self.fold_end(line) {
            self.folds.retain(|f| f.0 < line || f.0 > end);
            self.folds.push((line, end));
            self.folds.sort();
            let c = self.text.char_to_line(self.cur);
            if c > line && c <= end { self.cur = self.text.line_to_char(line); self.anchor = self.cur; self.extra.clear(); }
        }
    }
    pub fn fold_all(&mut self) {
        self.folds.clear();
        let mut i = 0;
        while i < self.text.len_lines() {
            match self.fold_end(i) { Some(e) => { self.folds.push((i, e)); i = e + 1; } None => i += 1 }
        }
        self.goto(0);
    }
    // folds never nest: (first visible line, last hidden line), sorted
    fn row_of(&self, line: usize) -> usize {
        if self.wrap_w > 0 && self.starts.len() > 1 { return self.starts[line.min(self.starts.len() - 2)]; }
        line - self.folds.iter().filter(|f| f.0 < line).map(|f| line.min(f.1) - f.0).sum::<usize>()
    }
    fn line_at(&self, row: usize) -> usize {
        if self.wrap_w > 0 && self.starts.len() > 1 {
            let n = self.starts[..self.starts.len() - 1].partition_point(|&s| s <= row);
            return n.saturating_sub(1).min(self.text.len_lines() - 1);
        }
        let mut line = row;
        for f in &self.folds { if f.0 < line { line += f.1 - f.0; } }
        line.min(self.text.len_lines() - 1)
    }
    fn segs(&self, line: usize) -> Vec<usize> {
        if self.wrap_w == 0 { return vec![0]; }
        breaks(self.text.line(line).chars().take(self.len(line)), self.wrap_w)
    }
    fn rows(&self) -> usize {
        match self.starts.last() { Some(&n) if self.wrap_w > 0 => n, _ => self.row_of(self.text.len_lines() - 1) + 1 }
    }
    fn relayout(&mut self) {
        if self.wrap_w == 0 { self.starts.clear(); return; }
        let key = (self.rev, self.wrap_w, self.text.len_chars(), self.folds.clone());
        if !self.starts.is_empty() && self.wrapped == key { return; }
        let n = self.text.len_lines();
        let mut starts = Vec::with_capacity(n + 1);
        let (mut row, mut f) = (0, 0);
        for i in 0..n {
            starts.push(row);
            while f < self.folds.len() && self.folds[f].1 < i { f += 1; }
            if !self.folds.get(f).is_some_and(|x| i > x.0 && i <= x.1) { row += self.segs(i).len(); }
        }
        starts.push(row);
        (self.starts, self.wrapped) = (starts, key);
    }
    /// Visual row and column of a character.
    fn place(&self, c: usize) -> (usize, usize) {
        let l = self.text.char_to_line(c);
        let col = c - self.text.line_to_char(l);
        let s = self.segs(l);
        let k = s.partition_point(|&x| x <= col) - 1;
        (self.row_of(l) + k, col - s[k])
    }
    /// The line at a visual row, the column in that line, and the character there.
    fn at_place(&self, row: usize, x: usize) -> (usize, usize, usize) {
        let l = self.line_at(row);
        let s = self.segs(l);
        let k = row.saturating_sub(self.row_of(l)).min(s.len() - 1);
        let end = s.get(k + 1).map_or(self.len(l), |n| n - 1);
        (l, s[k] + x, self.text.line_to_char(l) + (s[k] + x).min(end))
    }
    pub fn bookmark(&mut self) {
        let l = self.text.char_to_line(self.cur);
        if !self.marks.remove(&l) { self.marks.insert(l); }
    }
    pub fn next_bookmark(&mut self) {
        let l = self.text.char_to_line(self.cur);
        if let Some(&m) = self.marks.range(l + 1..).next().or_else(|| self.marks.iter().next()) { self.goto(m); }
    }
    pub fn jump_bracket(&mut self) {
        if let Some(i) = self.matching() { self.cur = i; self.anchor = i; self.extra.clear(); self.jump = true; }
    }
    pub fn start_complete(&mut self) {
        let mut a = self.cur;
        while a > 0 && is_word(self.text.char(a - 1)) { a -= 1; }
        let prefix = self.text.slice(a..self.cur).to_string();
        self.complete = self.words.iter().filter(|w| !prefix.is_empty() && w.starts_with(&prefix) && **w != prefix).take(12).cloned().collect();
        self.pick = 0;
    }
    pub fn collect_words(&self, out: &mut BTreeSet<String>) {
        if self.text.len_bytes() > 1_000_000 { return; }
        for w in self.text.to_string().split(|c| !is_word(c)) {
            if w.len() > 2 && w.len() < 60 && !out.contains(w) { out.insert(w.to_string()); }
        }
    }
    fn accept(&mut self) {
        let Some(w) = self.complete.get(self.pick).cloned() else { return };
        let mut a = self.cur;
        while a > 0 && is_word(self.text.char(a - 1)) { a -= 1; }
        self.extra.clear();
        self.anchor = a;
        self.replace(&w);
        self.complete.clear();
    }
    fn indent(&mut self, out: bool) {
        if self.readonly { return; }
        let (a, b) = self.range();
        let first = self.text.char_to_line(a);
        let last = self.text.char_to_line(if b > a { b - 1 } else { b });
        let unit = self.unit();
        let tab = match self.indent { Some(n) if n > 0 => n, _ => TAB.load(Relaxed) };
        self.snapshot();
        self.extra.clear();
        for i in first..=last {
            let at = self.text.line_to_char(i);
            if !out { self.text.insert(at, &unit); continue; }
            let s = self.part(i, 0, tab);
            let n = if self.text.line(i).get_char(0) == Some('\t') { 1 } else { s.chars().take_while(|c| *c == ' ').count() };
            self.text.remove(at..at + n);
        }
        self.anchor = self.text.line_to_char(first);
        self.cur = self.text.line_to_char(last) + self.len(last);
        self.widest += tab;
        self.touched(first);
    }
    pub fn scan(&mut self) {
        self.symbols.clear();
        if self.text.len_bytes() > BIG { return; }
        let lines = (0..self.text.len_lines()).map(|i| (i, std::borrow::Cow::from(self.part(i, 0, 160).trim_end().to_string())));
        self.symbols = crate::outline::scan(LANGS[self.lang].name, lines);
    }
    pub fn goto(&mut self, line: usize) {
        let line = line.min(self.text.len_lines() - 1);
        self.folds.retain(|f| !(line > f.0 && line <= f.1));
        self.cur = self.text.line_to_char(line);
        self.anchor = self.cur;
        self.extra.clear();
        self.jump = true;
    }
    fn range(&self) -> (usize, usize) { (self.cur.min(self.anchor), self.cur.max(self.anchor)) }
    pub fn selection(&self) -> String { let (a, b) = self.range(); self.text.slice(a..b).to_string() }
    pub fn snapshot(&mut self) {
        self.rev += 1;
        self.undo.push((self.text.clone(), self.cur, self.marks.clone())); // rope clones are cheap
        if self.undo.len() > 500 { self.undo.remove(0); }
        self.redo.clear();
        self.complete.clear();
        self.dirty = true;
        self.jump = true;
    }
    pub fn replace(&mut self, s: &str) {
        if self.readonly { return; }
        self.snapshot();
        self.replace_each(&vec![s.to_string(); self.extra.len() + 1]);
    }
    pub fn history(&mut self, redo: bool) {
        if self.readonly { return; }
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        if let Some((t, c, m)) = from.pop() {
            to.push((std::mem::replace(&mut self.text, t), self.cur, std::mem::replace(&mut self.marks, m)));
            self.rev += 1;
            self.states.clear();
            self.folds.clear();
            self.cur = c;
            self.anchor = c;
            self.extra.clear();
            self.dirty = true;
            self.jump = true;
        }
    }
    pub fn find(&mut self, s: &Search, back: bool) {
        let n = self.text.len_lines();
        let (lo, hi) = self.range();
        let from = if back { lo } else { hi };
        let start = self.text.char_to_line(from);
        for k in 0..=n {
            let i = if back { (start + n - k % n) % n } else { (start + k) % n };
            let first = self.text.line_to_char(i);
            let hits = s.hits(&self.text.line(i).to_string());
            let hit = if back { hits.iter().rev().find(|h| k > 0 || first + h.1 <= from) }
                else { hits.iter().find(|h| k > 0 || first + h.0 >= from) };
            if let Some(&(a, b)) = hit {
                self.folds.retain(|f| !(i > f.0 && i <= f.1));
                self.anchor = first + a;
                self.cur = first + b;
                self.jump = true;
                return;
            }
        }
    }
    /// Selects a match found by a search in files.
    pub fn select_at(&mut self, line: usize, col: usize, len: usize) {
        self.goto(line);
        let line = self.text.char_to_line(self.cur);
        let (start, n) = (self.cur, self.len(line));
        self.anchor = start + col.min(n);
        self.cur = start + (col + len).min(n);
        self.focus = true;
    }
    /// Replaces the selected match and returns true, or returns false when the selection is not a match.
    pub fn replace_one(&mut self, s: &Search, with: &str) -> bool {
        let (a, b) = self.range();
        if a == b || self.readonly { return false; }
        let start = self.text.line_to_char(self.text.char_to_line(a));
        let line = self.text.line(self.text.char_to_line(a)).to_string();
        let rest: usize = line.chars().count() - (a - start);
        let (new, n) = s.replace(&line, with, |x, y| (start + x, start + y) == (a, b));
        if n == 0 { return false; }
        let keep = new.chars().count() - (rest - (b - a));
        let part: String = new.chars().take(keep).skip(a - start).collect();
        self.extra.clear();
        self.replace(&part);
        true
    }
    /// Replaces all matches, or only those inside a range. One undo step.
    pub fn replace_all(&mut self, s: &Search, with: &str, within: Option<(usize, usize)>) -> usize {
        if self.readonly || !s.active() { return 0; }
        let (lo, hi) = within.unwrap_or((0, self.text.len_chars()));
        let (first, last) = (self.text.char_to_line(lo), self.text.char_to_line(hi));
        let start = self.text.line_to_char(first);
        let end = if last + 1 < self.text.len_lines() { self.text.line_to_char(last + 1) } else { self.text.len_chars() };
        let (mut out, mut count, mut at) = (String::new(), 0, start);
        for line in self.text.slice(start..end).lines() {
            let (new, n) = s.replace(&line.to_string(), with, |a, b| at + a >= lo && at + b <= hi);
            out.push_str(&new);
            count += n;
            at += line.len_chars();
        }
        if count == 0 { return 0; }
        let (line, old) = (self.text.char_to_line(self.cur), self.text.len_chars());
        self.extra.clear();
        self.anchor = start;
        self.cur = end;
        self.replace(&out);
        if within.is_some() {
            self.anchor = lo;
            self.cur = (hi + self.text.len_chars()).saturating_sub(old).max(lo);
        } else { self.goto(line); }
        count
    }
    /// Ctrl+/ : comments the selected lines, or removes the comments. Keeps the selection.
    pub fn toggle_comment(&mut self) {
        if self.readonly { return; }
        let (a, b) = self.range();
        let (first, last) = (self.text.char_to_line(a), self.text.char_to_line(if b > a { b - 1 } else { b }));
        let (open, close) = self.comment_marks(first);
        if open.is_empty() { self.note = Some(format!("{} has no comments", LANGS[self.lang].name)); return; }
        let lines: Vec<String> = (first..=last).map(|i| self.text.line(i).slice(..self.len(i)).to_string()).collect();
        let blank = |l: &str| l.trim().is_empty();
        let only_blank = lines.iter().all(|l| blank(l));
        let done = |l: &str| l.trim_start().starts_with(open) && l.trim_end().ends_with(close);
        let remove = !only_blank && lines.iter().all(|l| blank(l) || done(l));
        // all marks go in the same column
        let indent = lines.iter().filter(|l| only_blank || !blank(l)).map(|l| l.chars().take_while(|c| c.is_whitespace()).count()).min().unwrap_or(0);
        let (forward, head, tail) = (self.cur >= self.anchor, a - self.text.line_to_char(first), self.text.line_to_char(last) + self.len(last));
        let from_end = tail.saturating_sub(b);
        let mut shift = (0isize, 0usize); // change of the first line, and the column where it happened
        let mut trail = 0isize; // change after the last line's text
        let mut out = Vec::new();
        for (k, l) in lines.iter().enumerate() {
            let new = if blank(l) && !only_blank { l.clone() } else if remove {
                let at = l.len() - l.trim_start().len();
                let mut body = &l[at + open.len()..];
                body = body.strip_prefix(' ').unwrap_or(body);
                if k == 0 { shift = (body.len() as isize - (l.len() - at) as isize, at); }
                let mut body = body.trim_end();
                if !close.is_empty() {
                    let n = body.len();
                    body = &body[..n - close.len()];
                    body = body.strip_suffix(' ').unwrap_or(body);
                    if k + 1 == lines.len() { trail = body.len() as isize - n as isize; }
                } else { body = &l[l.len() - (body.len() + (l.len() - l.trim_end().len()))..]; }
                format!("{}{body}", &l[..at])
            } else if !close.is_empty() && done(l) { l.clone() } else {
                let at = l.char_indices().nth(indent).map_or(l.len(), |x| x.0);
                if k == 0 { shift = (open.len() as isize + 1, indent); }
                if k + 1 == lines.len() && !close.is_empty() { trail = close.len() as isize + 1; }
                if close.is_empty() { format!("{}{open} {}", &l[..at], &l[at..]) } else { format!("{}{open} {} {close}", &l[..at], &l[at..]) }
            };
            out.push(new);
        }
        let start = self.text.line_to_char(first);
        let selected = a != b;
        self.extra.clear();
        self.anchor = start;
        self.cur = tail;
        self.replace(&out.join(self.eol()));
        let end = self.cur;
        let head = if head >= shift.1 { (head as isize + shift.0).max(shift.1 as isize) as usize } else { head };
        let from_end = (from_end as isize + trail).max(0) as usize;
        let lo = (start + head).min(end);
        let hi = if !selected { lo } else if b > tail { (end + self.eol().len()).min(self.text.len_chars()) } else { end.saturating_sub(from_end).max(lo) };
        (self.anchor, self.cur) = if forward { (lo, hi) } else { (hi, lo) };
    }
    /// Comment marks at a line. In HTML they depend on the surrounding script or style.
    fn comment_marks(&self, line: usize) -> (&'static str, &'static str) {
        let l = &LANGS[self.lang];
        if l.name == "HTML/XML" {
            for i in (line.saturating_sub(20_000)..line).rev() {
                let s = self.part(i, 0, LONG).to_lowercase();
                let last = |tag: &str| s.rfind(tag);
                let (script, style, end) = (last("<script"), last("<style"), last("</script").max(last("</style")));
                if script.max(style).is_none() && end.is_none() { continue; }
                if end > script.max(style) { break; }
                let here = self.part(line, 0, LONG).to_lowercase();
                if here.contains("</script") || here.contains("</style") { break; }
                return if script > style { ("//", "") } else { ("/*", "*/") };
            }
        }
        if l.line.is_empty() { l.block } else { (l.line, "") }
    }
    /// First visible line (with fraction) and number of visible rows.
    pub fn visible(&self) -> (f32, f32) {
        let h = self.row_h.max(1.0);
        let row = self.view.0 / h;
        (self.line_at(row as usize) as f32 + row.fract(), self.view.1 / h)
    }
    /// Scrolls so that this line is the first one, without moving the cursor.
    pub fn scroll_line(&mut self, line: f32) {
        let last = self.text.len_lines() - 1;
        let l = line.clamp(0.0, last as f32);
        let y = (self.row_of(l as usize) as f32 + l.fract()) * self.row_h;
        self.scroll_to = Some(y);
        self.view.0 = y;
    }
    fn vertical(&self, delta: isize) -> usize {
        let (row, x) = self.place(self.cur);
        let row = (row as isize + delta).clamp(0, self.rows() as isize - 1) as usize;
        self.at_place(row, x).2
    }
    pub fn down(&mut self) { self.relayout(); self.cur = self.vertical(1); self.anchor = self.cur; self.jump = true; }

    fn target(&self, key: egui::Key, ctrl: bool) -> Option<usize> {
        use egui::Key;
        let l = self.text.char_to_line(self.cur);
        let home = self.text.line_to_char(l);
        Some(match key {
            Key::ArrowLeft if ctrl => self.word(self.cur, false),
            Key::ArrowRight if ctrl => self.word(self.cur, true),
            Key::ArrowLeft => self.step(self.cur, false),
            Key::ArrowRight => self.step(self.cur, true),
            Key::ArrowUp => self.vertical(-1),
            Key::ArrowDown => self.vertical(1),
            Key::PageUp => self.vertical(-30),
            Key::PageDown => self.vertical(30),
            Key::Home if ctrl => 0,
            Key::End if ctrl => self.text.len_chars(),
            Key::Home => {
                let first = home + self.part(l, 0, 10_000).chars().take_while(|c| *c == ' ').count();
                if self.cur == first { home } else { first }
            }
            Key::End => home + self.len(l),
            _ => return None,
        })
    }

    // never stop between CR and LF
    fn step(&self, i: usize, forward: bool) -> usize {
        let mid = |j: usize| j > 0 && self.text.get_char(j) == Some('\n') && self.text.get_char(j - 1) == Some('\r');
        let j = if forward { (i + 1).min(self.text.len_chars()) } else { i.saturating_sub(1) };
        if mid(j) { if forward { j + 1 } else { j - 1 } } else { j }
    }

    fn keys(&mut self, ui: &egui::Ui) {
        for e in ui.input(|i| i.events.clone()) {
            if matches!(e, egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Key { pressed: true, .. }) {
                crate::macros::record(crate::macros::Step::Input(e.clone()));
            }
            self.input(e, ui.ctx());
        }
    }
    /// The copied text: the selections, or the whole line without one.
    pub fn copy_text(&self) -> String {
        if self.cur == self.anchor && self.extra.is_empty() { format!("{}{}", self.part(self.text.char_to_line(self.cur), 0, usize::MAX / 2), self.eol()) } else { self.copied() }
    }
    /// After copying: removes the selections, or the line.
    pub fn cut(&mut self) {
        if self.cur == self.anchor && self.extra.is_empty() { self.op(crate::ops::Op::Delete); } else { self.replace(""); }
    }
    /// Keeps the undo history aside, so that many changes can become one step.
    pub fn undo_begin(&mut self) -> (Vec<(Rope, usize, BTreeSet<usize>)>, (Rope, usize, BTreeSet<usize>)) {
        (std::mem::take(&mut self.undo), (self.text.clone(), self.cur, self.marks.clone()))
    }
    pub fn undo_end(&mut self, (mut old, start): (Vec<(Rope, usize, BTreeSet<usize>)>, (Rope, usize, BTreeSet<usize>))) {
        if self.text != start.0 { old.push(start); }
        self.undo = old;
    }
    /// One key press, typed text or clipboard action.
    pub fn input(&mut self, e: egui::Event, ctx: &egui::Context) {
        use egui::{Event, Key};
            self.relayout();
            match e {
                Event::Text(t) => {
                    let open = !self.complete.is_empty();
                    self.typed(&t);
                    if open { self.start_complete(); }
                }
                Event::Paste(t) => self.paste(&t),
                Event::Copy => ctx.copy_text(self.copy_text()),
                Event::Cut => { ctx.copy_text(self.copy_text()); self.cut(); }
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    let l = self.text.char_to_line(self.cur);
                    let home = self.text.line_to_char(l);
                    let n = self.complete.len();
                    if n > 0 && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                        self.pick = (self.pick + if key == Key::ArrowUp { n - 1 } else { 1 }) % n;
                    } else if n > 0 && matches!(key, Key::Enter | Key::Tab) { self.accept();
                    } else if m.alt && !m.command && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                        self.move_lines(key == Key::ArrowUp);
                    } else if let Some(c) = self.target(key, m.command) {
                        self.complete.clear();
                        self.cur = c;
                        if !m.shift { self.anchor = c; }
                        for i in 0..self.extra.len() {
                            let (ec, ea) = self.extra[i];
                            let keep = std::mem::replace(&mut self.cur, ec);
                            let c = self.target(key, m.command).unwrap_or(ec);
                            self.cur = keep;
                            self.extra[i] = (c, if m.shift { ea } else { c });
                        }
                        self.jump = true;
                    } else if key == Key::Escape { if n > 0 { self.complete.clear(); } else { self.extra.clear(); }
                    } else if key == Key::Enter && !m.command {
                        let indent: String = self.text.slice(home..self.cur).chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                        let before = self.part(l, 0, self.cur - home);
                        let extra = if before.trim_end().ends_with(['{', '[', '(', ':']) { self.unit() } else { String::new() };
                        self.replace(&format!("{}{indent}{extra}", self.eol()));
                    } else if key == Key::Tab {
                        let (a, b) = self.range();
                        // a line selected from end to end moves too, instead of being replaced
                        let whole = a < b && a == home && b == home + self.len(l);
                        if m.shift || whole || self.text.char_to_line(a) != self.text.char_to_line(b) { self.indent(m.shift); }
                        else { self.replace(&self.unit()); }
                    } else if key == Key::Backspace || key == Key::Delete {
                        let n = self.text.len_chars();
                        for (c, a) in &mut self.extra {
                            if *c == *a { *a = if key == Key::Backspace { c.saturating_sub(1) } else { (*c + 1).min(n) }; }
                        }
                        if self.cur == self.anchor {
                            self.anchor = self.step(self.cur, key == Key::Delete);
                            // delete an empty pair at once
                            let next = self.text.get_char(self.cur);
                            if key == Key::Backspace && self.extra.is_empty() && self.anchor < self.cur && next.is_some() && pair(self.text.char(self.anchor)) == next {
                                self.cur += 1;
                            }
                        }
                        self.replace("");
                    } else if m.command && key == Key::Z { self.history(m.shift);
                    } else if m.command && key == Key::A { self.anchor = 0; self.cur = self.text.len_chars(); }
                }
                _ => {}
            }
    }

    fn typed(&mut self, t: &str) {
        let mut it = t.chars();
        let (Some(c), None) = (it.next(), it.next()) else { return self.replace(t) };
        if self.readonly { return; }
        if !self.extra.is_empty() { return self.replace(t); }
        let next = self.text.get_char(self.cur);
        if self.cur == self.anchor && next == Some(c) && ")]}\"'".contains(c) {
            self.cur += 1;
            self.anchor = self.cur;
            return;
        }
        let Some(close) = pair(c) else { return self.replace(t) };
        let sel = self.selection();
        let after_word = self.cur > 0 && self.text.char(self.cur - 1).is_alphanumeric();
        if sel.is_empty() && (next.is_some_and(|n| n.is_alphanumeric()) || (c == close && after_word)) {
            return self.replace(t);
        }
        self.replace(&format!("{c}{sel}{close}"));
        self.cur -= 1;
        self.anchor = self.cur - sel.chars().count();
    }
    fn word(&self, mut i: usize, forward: bool) -> usize {
        let is = |i: usize| { let c = self.text.char(i); c.is_alphanumeric() || c == '_' };
        let n = self.text.len_chars();
        if forward {
            while i < n && !is(i) { i += 1; }
            while i < n && is(i) { i += 1; }
        } else {
            while i > 0 && !is(i - 1) { i -= 1; }
            while i > 0 && is(i - 1) { i -= 1; }
        }
        i
    }
    fn matching(&self) -> Option<usize> { self.partner(self.cur) }
    /// The other bracket of the one at `from`.
    fn partner(&self, from: usize) -> Option<usize> {
        let c = self.text.get_char(from)?;
        let (other, forward) = match c { '(' => (')', true), '[' => (']', true), '{' => ('}', true),
            ')' => ('(', false), ']' => ('[', false), '}' => ('{', false), _ => return None };
        let mut depth = 0;
        let mut chars = self.text.chars_at(if forward { from } else { from + 1 });
        for k in 0..20_000 {
            let x = if forward { chars.next()? } else { chars.prev()? };
            if x == c { depth += 1; } else if x == other { depth -= 1; if depth == 0 { return Some(if forward { from + k } else { from - k }); } }
        }
        None
    }

    /// The word (unit 2) or line (unit 3) around a position, otherwise the position itself.
    fn unit_at(&self, i: usize, unit: u8) -> (usize, usize) {
        match unit {
            2 => {
                let word = |i: usize| self.text.get_char(i).is_some_and(is_word);
                let (mut a, mut b) = (i, i);
                while a > 0 && word(a - 1) { a -= 1; }
                while word(b) { b += 1; }
                (a, b)
            }
            3 => {
                let l = self.text.char_to_line(i);
                let next = if l + 1 < self.text.len_lines() { self.text.line_to_char(l + 1) } else { self.text.len_chars() };
                (self.text.line_to_char(l), next)
            }
            _ => (i, i),
        }
    }

    fn mouse(&mut self, ui: &mut egui::Ui, resp: &egui::Response, rect: Rect, ch: f32, cw: f32, gutter: f32) {
        let (pressed, secondary, down, pointer, mods, now) = ui.input(|i| (i.pointer.primary_pressed(),
            i.pointer.button_pressed(egui::PointerButton::Secondary), i.pointer.primary_down(), i.pointer.interact_pos(), i.modifiers, i.time));
        let clip = ui.clip_rect();
        if let Some(p) = pointer {
            let row = ((p.y.clamp(clip.top(), (clip.bottom() - 1.0).max(clip.top())) - rect.top()) / ch).max(0.0) as usize;
            let (l, want, at) = self.at_place(row, ((p.x - rect.left() - gutter) / cw).round().max(0.0) as usize);
            let in_gutter = p.x - clip.left() < gutter;
            if pressed && (resp.is_pointer_button_down_on() || resp.clicked()) {
                resp.request_focus();
                self.complete.clear();
                if in_gutter {
                    // the arrow column folds, the number column toggles a bookmark
                    if p.x - clip.left() > gutter - 2.5 * cw { self.toggle_fold(l); }
                    else if !self.marks.remove(&l) { self.marks.insert(l); }
                } else if mods.command && self.link_at(at).is_some() {
                    // Ctrl+click opens a web address
                    if let Some(url) = self.link_at(at) { let _ = crate::browse_url(&url); }
                } else {
                    let again = now - self.click.0 < 0.4 && self.click.1 == at;
                    let count = if again { self.click.2 % 3 + 1 } else { 1 };
                    self.click = (now, at, count);
                    if mods.command && count == 1 { self.extra.push((self.cur, self.anchor)); }
                    else if count == 1 { self.extra.clear(); }
                    self.unit = count;
                    self.drag = (l, want);
                    let (a, b) = self.unit_at(at, count);
                    if mods.shift { self.cur = at; } else { self.anchor = a; self.cur = b; }
                    self.origin = (a, b);
                    self.selecting = Some(resp.id);
                }
            } else if self.selecting == Some(resp.id) && down {
                if mods.alt {
                    // column selection
                    let (from, c0) = self.drag;
                    self.extra.clear();
                    for i in from.min(l)..=from.max(l) {
                        let s = self.text.line_to_char(i);
                        let pair = (s + want.min(self.len(i)), s + c0.min(self.len(i)));
                        if i == l { (self.cur, self.anchor) = pair; } else { self.extra.push(pair); }
                    }
                } else if self.unit == 1 {
                    self.cur = at;
                } else {
                    let (a, b) = self.unit_at(at, self.unit);
                    if a < self.origin.0 { self.anchor = self.origin.1; self.cur = a; }
                    else { self.anchor = self.origin.0; self.cur = b.max(self.origin.1); }
                }
                // keep scrolling while the pointer is outside the view
                let out = |v: f32, lo: f32, hi: f32| if v < lo { (lo - v).min(60.0) } else if v > hi { (hi - v).max(-60.0) } else { 0.0 };
                let delta = vec2(out(p.x, clip.left() + gutter, clip.right()), out(p.y, clip.top(), clip.bottom()));
                if delta != egui::Vec2::ZERO { ui.scroll_with_delta(delta); ui.ctx().request_repaint(); }
            }
            if secondary && resp.hovered() && !in_gutter {
                resp.request_focus();
                // a right click inside the selection keeps it
                let inside = self.carets().iter().any(|&(c, a)| c != a && at >= c.min(a) && at <= c.max(a));
                if !inside { self.cur = at; self.anchor = at; self.extra.clear(); }
                self.spelling = self.misspelled(at);
            }
        }
        if !down { self.selecting = None; }
        if resp.hovered() {
            let x = ui.input(|i| i.pointer.hover_pos()).map_or(0.0, |p| p.x - clip.left());
            ui.ctx().set_cursor_icon(if x < gutter { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Text });
        }
        resp.context_menu(|ui| self.menu(ui));
    }

    fn link_at(&self, at: usize) -> Option<String> {
        let line = self.text.char_to_line(at);
        if self.len(line) > LONG { return None; }
        let cells: Vec<String> = self.part(line, 0, LONG).chars().map(String::from).collect();
        crate::term::web_link(&cells, at - self.text.line_to_char(line)).map(|x| x.0)
    }
    /// The misspelled word at a position: its range, the word, and suggestions.
    fn misspelled(&mut self, at: usize) -> Option<(usize, usize, String, Vec<String>)> {
        let dict = crate::spell::get()?;
        let line = self.text.char_to_line(at);
        if self.len(line) > LONG || self.text.len_bytes() > BIG { return None; }
        let (start, state) = (self.text.line_to_char(line), self.state(line));
        let text = self.part(line, 0, LONG);
        let col = at - start;
        let (a, b, word) = crate::spell::mistakes(&dict, &LANGS[self.lang], &text, state).into_iter().find(|w| col >= w.0 && col <= w.1)?;
        let suggestions = dict.suggest(&word);
        Some((start + a, start + b, word, suggestions))
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(200.0);
        if let Some((a, b, word, suggestions)) = self.spelling.clone() {
            let mut picked = None;
            for s in &suggestions { if ui.button(s).clicked() { picked = Some(s.clone()); } }
            if suggestions.is_empty() { ui.weak("No suggestions"); }
            if ui.button(format!("Add \"{word}\" to dictionary")).clicked() { crate::spell::add(&word); self.spelling = None; ui.close_menu(); }
            if let Some(s) = picked {
                if b <= self.text.len_chars() { self.extra.clear(); (self.anchor, self.cur) = (a, b); self.replace(&s); }
                self.spelling = None;
                self.focus = true;
                ui.close_menu();
            }
            ui.separator();
        }
        let some = self.carets().iter().any(|&(c, a)| c != a);
        let edit = !self.readonly;
        let item = |ui: &mut egui::Ui, on: bool, name: &str, key: &str| {
            let hit = ui.add_enabled(on, egui::Button::new(name).shortcut_text(key)).clicked();
            if hit { ui.close_menu(); }
            hit
        };
        let mut done = false;
        if item(ui, some && edit, "Cut", "Ctrl+X") { ui.ctx().copy_text(self.copied()); self.replace(""); done = true; }
        if item(ui, some, "Copy", "Ctrl+C") { ui.ctx().copy_text(self.copied()); done = true; }
        if item(ui, edit, "Paste", "Ctrl+V") { if let Some(t) = crate::clip::get() { self.paste(&t); } done = true; }
        if item(ui, some && edit, "Delete", "Del") { self.replace(""); done = true; }
        ui.separator();
        if item(ui, true, "Select all", "Ctrl+A") { self.extra.clear(); self.anchor = 0; self.cur = self.text.len_chars(); done = true; }
        if item(ui, edit, "Undo", "Ctrl+Z") { self.history(false); done = true; }
        if item(ui, edit, "Redo", "Ctrl+Shift+Z") { self.history(true); done = true; }
        ui.separator();
        if item(ui, edit, "Toggle comment", "Ctrl+/") { self.toggle_comment(); done = true; }
        ui.menu_button("Highlight", |ui| {
            for (k, (name, _)) in HIGHLIGHTS.iter().enumerate() {
                if item(ui, true, name, if k == 0 { "Ctrl+Alt+H" } else { "" }) { self.highlight(k as u8); done = true; }
            }
            ui.separator();
            if item(ui, !self.highlights.is_empty(), "Remove all", "") { self.clear_highlights(); done = true; }
        });
        if item(ui, self.path.is_some(), "Copy full path", "") {
            let p = self.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
            self.note = Some(format!("Copied {p}"));
            ui.ctx().copy_text(p);
            done = true;
        }
        if item(ui, true, "Run in terminal", "Ctrl+Enter") { self.want_run = true; done = true; }
        if done { self.focus = true; }
    }

    /// Keeps the highlights on their text after any edit, undo or reload.
    fn follow_highlights(&mut self) {
        if self.highlights.is_empty() || self.highlighted.is_instance(&self.text) { return; }
        let (old, new) = (std::mem::replace(&mut self.highlighted, self.text.clone()), &self.text);
        let (n, m) = (old.len_chars(), new.len_chars());
        let head = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count();
        let (mut x, mut y, mut tail) = (old.chars_at(n), new.chars_at(m), 0);
        while tail < n.min(m) - head && x.prev() == y.prev() { tail += 1; }
        let (end, delta) = (n - tail, m as isize - n as isize);
        let moved = |i: usize| (i as isize + delta) as usize;
        self.highlights = std::mem::take(&mut self.highlights).into_iter().filter_map(|(a, b, colour)| {
            if b <= head { return Some((a, b, colour)); }
            if a >= end { return Some((moved(a), moved(b), colour)); }
            // typing inside a highlight makes it longer or shorter
            if a < head && b > end { return Some((a, moved(b), colour)); }
            // otherwise look for the same text near the change, the closest place first
            let (needle, len) = (old.slice(a..b).to_string(), b - a);
            let from = head.saturating_sub(len);
            let near = new.slice(from..(m - tail + len).min(m).max(from)).to_string();
            near.match_indices(&needle).map(|(at, _)| from + near[..at].chars().count())
                .min_by_key(|at| at.abs_diff(a)).map(|at| (at, at + len, colour))
        }).collect();
    }
    /// Highlights the selections, or the word at the cursor. The same again removes it.
    pub fn highlight(&mut self, colour: u8) {
        self.follow_highlights();
        for (c, a) in self.carets() {
            let (from, to) = if c == a { self.unit_at(c, 2) } else { (c.min(a), c.max(a)) };
            if from == to { continue; }
            let same = self.highlights.contains(&(from, to, colour));
            self.highlights.retain(|h| h.1 <= from || h.0 >= to);
            if !same { self.highlights.push((from, to, colour)); }
        }
        self.highlighted = self.text.clone();
    }
    pub fn clear_highlights(&mut self) { self.highlights.clear(); }

    /// Alt+Up and Alt+Down: moves the lines of the selection and keeps it selected.
    fn move_lines(&mut self, up: bool) {
        if self.readonly { return; }
        let (a, b) = self.range();
        let first = self.text.char_to_line(a);
        let last = self.text.char_to_line(if b > a { b - 1 } else { b });
        if (up && first == 0) || (!up && last + 1 >= self.text.len_lines()) { return; }
        let spot = |d: &Doc, c: usize| { let l = d.text.char_to_line(c); (l, c - d.text.line_to_char(l)) };
        let (cur, anchor) = (spot(self, self.cur), spot(self, self.anchor));
        self.op(if up { crate::ops::Op::Up } else { crate::ops::Op::Down });
        let back = |d: &Doc, (l, col): (usize, usize)| {
            let l = if up { l - 1 } else { l + 1 };
            if l >= d.text.len_lines() { d.text.len_chars() } else { d.text.line_to_char(l) + col.min(d.len(l)) }
        };
        (self.cur, self.anchor) = (back(self, cur), back(self, anchor));
    }

    /// The colour code around the cursor: character range and colour.
    fn color_at_cursor(&self) -> Option<(usize, usize, Color32)> {
        let line = self.text.char_to_line(self.cur);
        let (start, n) = (self.text.line_to_char(line), self.len(line));
        if n > LONG { return None; }
        let (col, text) = (self.cur - start, self.text.line(line).slice(..n).to_string());
        hex_colors(&text).into_iter().find(|c| col >= c.0 && col <= c.1).map(|c| (start + c.0, start + c.1, c.2))
    }
    /// Writes the chosen colour over the old one. A whole session of picking is one undo step.
    fn recolor(&mut self, color: Color32) {
        let Some((a, b, stepped)) = self.picking else { return };
        if self.readonly || b > self.text.len_chars() { return; }
        let old = self.text.slice(a..b).to_string();
        let upper = old.chars().any(|c| c.is_ascii_uppercase());
        let mut new = format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
        if old.len() == 9 { new += &old[7..].to_ascii_lowercase(); } // the alpha stays
        if upper { new = new.to_ascii_uppercase(); }
        if new.eq_ignore_ascii_case(&old) { return; }
        if stepped { self.rev += 1; } else { self.snapshot(); }
        self.jump = false;
        let line = self.text.char_to_line(a);
        self.touched(line);
        self.text.remove(a..b);
        self.text.insert(a, &new);
        self.extra.clear();
        (self.cur, self.anchor) = (a + 1, a + 1);
        self.widest = self.widest.max(self.len(line));
        self.picking = Some((a, a + new.len(), true));
    }
    /// A small square above the colour at the cursor; a click opens the picker.
    fn picker(&mut self, ui: &mut egui::Ui, resp: &egui::Response, pos: impl Fn(&Doc, usize) -> egui::Pos2, cw: f32, ch: f32, clip: Rect) {
        let id = resp.id.with("color");
        let popup = id.with("popup");
        let open = ui.memory(|m| m.is_popup_open(popup));
        if !open { self.picking = None; }
        let found = self.color_at_cursor();
        // the square stays while the mouse is on it, also when the editor just lost the keyboard to it
        let on_square = ui.ctx().read_response(id).is_some_and(|r| r.hovered() || r.is_pointer_button_down_on());
        if !open && !((resp.has_focus() || on_square) && self.cur == self.anchor) { return; }
        let Some((a, b, color)) = found else { return };
        let at = pos(self, a);
        if !clip.contains(at) { return; }
        let top = if at.y - ch < clip.top() { at.y + ch } else { at.y - ch };
        let square = Rect::from_min_size(pos2(at.x, top + 1.0), vec2(cw * 2.0, ch - 2.0));
        // sensing drags too keeps the press away from the text below
        let hit = ui.interact(square, id, egui::Sense::click_and_drag()).on_hover_text("Pick a colour");
        ui.painter().rect_filled(square, 3.0, color);
        ui.painter().rect_stroke(square, 3.0, (1.0, ui.visuals().text_color()));
        if hit.clicked() {
            self.picking = Some((a, b, false));
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        let mut chosen = None;
        egui::popup::popup_below_widget(ui, popup, &hit, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
            ui.set_min_width(230.0);
            ui.spacing_mut().slider_width = 200.0;
            let mut c = color;
            if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) { chosen = Some(c); }
        });
        if let Some(c) = chosen { self.recolor(c); ui.ctx().request_repaint(); }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let font = egui::FontId::monospace(FONT.load(Relaxed) as f32);
        let (cw, ch) = cell(ui, &font);
        let ch = (ch * 1.3).round(); // Zed-like line height
        self.row_h = ch;
        let pad = (ch - font.size * 1.2) / 2.0;
        let lines = self.text.len_lines();
        self.folds.retain(|f| f.1 < lines);
        self.marks.retain(|&m| m < lines);
        let digits = lines.to_string().len().max(3) as f32;
        let gutter = (digits + 5.0) * cw;
        let width = ui.clip_rect().width();
        self.wrap_w = if WRAP.load(Relaxed) && self.text.len_bytes() <= BIG { (((width - gutter) / cw) as usize).saturating_sub(3).max(10) } else { 0 };
        self.relayout();
        let rows = self.rows();
        let total = vec2(if self.wrap_w > 0 { width } else { gutter + (self.widest + 4) as f32 * cw }, rows as f32 * ch + ui.available_height() / 2.0);
        let (rect, resp) = ui.allocate_exact_size(total.max(ui.available_size()), egui::Sense::click_and_drag());
        if std::mem::take(&mut self.focus) { resp.request_focus(); }
        self.mouse(ui, &resp, rect, ch, cw, gutter);
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
            self.keys(ui);
        }
        let lines = self.text.len_lines();
        self.folds.retain(|f| f.1 < lines);
        self.relayout();
        let rows = self.rows();
        self.follow_highlights();
        let clip = ui.clip_rect();
        let first = ((clip.top() - rect.top()) / ch).max(0.0) as usize;
        let last = (first + (clip.height() / ch) as usize + 2).min(rows);
        let col0 = ((clip.left() - rect.left()) / cw).max(0.0) as usize;
        let cols = (clip.width() / cw) as usize + 2;
        let carets = self.carets();
        let current = self.text.char_to_line(self.cur);
        let v = ui.visuals().clone();
        let plain = v.text_color();
        let big = self.text.len_bytes() > BIG;
        let delim = (LANGS[self.lang].name == "CSV").then(|| crate::csv::delimiter(self));
        let x = |c: usize| rect.left() + gutter + c as f32 * cw;
        let text_area = Rect::from_min_max(pos2(clip.left() + gutter - 2.0, clip.top()), clip.max);
        let paint = ui.painter().with_clip_rect(text_area);
        // highlight the other places where the selected word appears
        let chosen = self.selection();
        let mut occur = std::mem::take(&mut self.occur);
        (occur.q, occur.case, occur.word) = (if chosen.len() > 1 && chosen.len() < 100 && chosen.chars().all(is_word) { chosen } else { String::new() }, true, true);
        occur.build();
        let mut shown: Vec<usize> = (first..last).map(|r| self.line_at(r)).collect();
        shown.dedup();
        for &i in &shown {
            let y = rect.top() + self.row_of(i) as f32 * ch;
            let segs = self.segs(i);
            let height = ch * segs.len() as f32;
            let start = self.text.line_to_char(i);
            let n = self.len(i);
            if i == current {
                let r = Rect::from_min_max(pos2(clip.left(), y), pos2(clip.right(), y + height));
                ui.painter().rect_filled(r, 0.0, v.faint_bg_color);
            }
            if let Some(&kind) = self.diff.get(&i) {
                let r = Rect::from_min_max(pos2(clip.left(), y), pos2(clip.right(), y + height));
                ui.painter().rect_filled(r, 0.0, theme::git(kind).gamma_multiply(0.22));
            }
            // a range of columns can cover several wrapped rows
            let blocks = |a: usize, b: usize| -> Vec<Rect> { segs.iter().enumerate().filter_map(|(k, &s)| {
                let (from, to) = (a.max(s), b.min(segs.get(k + 1).copied().unwrap_or(usize::MAX)));
                (from < to).then(|| Rect::from_min_max(pos2(x(from - s), y + k as f32 * ch), pos2(x(to - s), y + (k + 1) as f32 * ch)))
            }).collect() };
            let spot = |col: usize| { let k = segs.partition_point(|&s| s <= col) - 1; pos2(x(col - segs[k]), y + k as f32 * ch) };
            let line = if n <= LONG { self.part(i, 0, LONG) } else { String::new() };
            if n <= LONG {
                for (a, b) in self.search.hits(&line) { for r in blocks(a, b) { paint.rect_filled(r, 2.0, theme::mark(0.22)); } }
                for (a, b) in occur.hits(&line) { for r in blocks(a, b) { paint.rect_stroke(r, 2.0, (1.0, v.weak_text_color())); } }
            } else if self.search.active() {
                // in huge lines only the visible part is searched
                let from = col0.saturating_sub(100);
                for (a, b) in self.search.hits(&self.part(i, from, cols + 200)) { for r in blocks(from + a, from + b) { paint.rect_filled(r, 2.0, theme::mark(0.22)); } }
            }
            if RAINBOW.load(Relaxed) && n <= LONG && self.wrap_w == 0 {
                let step = match self.indent { Some(n) if n > 0 => n, _ => TAB.load(Relaxed) };
                for (level, (a, b)) in indent_levels(&line, step).enumerate() {
                    let c = crate::tabs::rgb(LEVELS[level % LEVELS.len()]).gamma_multiply(0.13);
                    paint.rect_filled(egui::Rect::from_min_max(egui::pos2(x(a), y), egui::pos2(x(b), y + height)), 0.0, c);
                }
            }
            if GUIDES.load(Relaxed) && n <= LONG && self.wrap_w == 0 {
                let step = match self.indent { Some(n) if n > 0 => n, Some(_) => 1, None => TAB.load(Relaxed) };
                let lead = line.len() - line.trim_start_matches(' ').len();
                for col in (step..lead).step_by(step) { paint.vline(x(col) + 0.5, y..=y + height, (1.0, v.widgets.noninteractive.bg_stroke.color)); }
            }
            if let Some(dict) = crate::spell::get().filter(|_| !big && !self.readonly && n <= LONG) {
                let state = self.state(i);
                for (a, b, _) in crate::spell::mistakes(&dict, &LANGS[self.lang], &line, state) {
                    for r in blocks(a, b) {
                        // a small zigzag under the word
                        let points = (0..=(r.width() / 2.0) as usize).map(|k| pos2(r.left() + k as f32 * 2.0, r.bottom() - if k % 2 == 0 { 0.5 } else { 2.5 })).collect();
                        paint.add(egui::Shape::line(points, egui::Stroke::new(1.0_f32, theme::git(crate::git::REMOVED))));
                    }
                }
            }
            for &(a, b, severity, _) in &self.problems {
                if a <= start + n && b >= start {
                    let color = theme::git(if severity == 1 { crate::git::REMOVED } else { crate::git::CHANGED });
                    let from = a.saturating_sub(start).min(n);
                    for r in blocks(from, b.saturating_sub(start).min(n).max(from + 1)) { paint.hline(r.x_range(), r.bottom() - 1.0, (2.0, color)); }
                }
            }
            for &(a, b, colour) in &self.highlights {
                if a <= start + n && b > start {
                    let end = if b - start > n { n + 1 } else { b - start };
                    let fill = crate::tabs::rgb(HIGHLIGHTS[colour as usize % HIGHLIGHTS.len()].1).gamma_multiply(0.38);
                    for r in blocks(a.saturating_sub(start), end) { paint.rect_filled(r, 2.0, fill); }
                }
            }
            for &(c, other) in &carets {
                let (a, b) = (c.min(other), c.max(other));
                if a < b && a <= start + n && b > start {
                    let end = if b - start > n { n + 1 } else { b - start };
                    for r in blocks(a.saturating_sub(start), end) { paint.rect_filled(r, 2.0, v.selection.bg_fill); }
                }
            }
            let off = if self.wrap_w > 0 { 0 } else { col0.saturating_sub(digits as usize) };
            let s = self.part(i, off, if self.wrap_w > 0 { usize::MAX / 2 } else { cols + 8 });
            for (at, _) in s.match_indices('#') {
                let hex: String = s[at + 1..].chars().take_while(char::is_ascii_hexdigit).collect();
                if hex.len() != 6 { continue; }
                if let Ok(rgb) = u32::from_str_radix(&hex, 16) {
                    let from = off + s[..at].chars().count();
                    let color = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
                    for r in blocks(from, from + 7) { paint.hline(r.x_range(), r.bottom() - 1.5, (3.0, color)); }
                }
            }
            let (job, at) = if big || n > LONG {
                (egui::text::LayoutJob::simple_singleline(s.clone(), font.clone(), plain), off)
            } else if let Some(delim) = delim {
                // the raw line, so that tabs still separate columns
                let raw = self.text.line(i).slice(..n).to_string();
                (crate::csv::job(&raw, delim, &font, plain), 0)
            } else {
                // highlight from the start of the line so strings stay correct when scrolled sideways
                let state = self.state(i);
                (syntax::job(&LANGS[self.lang], &line, state, &font, plain), 0)
            };
            if segs.len() == 1 {
                let g = paint.layout_job(job);
                paint.galley(pos2(x(at), y + pad), g, plain);
            } else {
                for (k, &from) in segs.iter().enumerate() {
                    let g = paint.layout_job(cut(&job, from, segs.get(k + 1).copied()));
                    paint.galley(pos2(x(0), y + k as f32 * ch + pad), g, plain);
                }
            }
            if self.blanks {
                for (k, c) in s.chars().enumerate() {
                    let raw = self.text.line(i).get_char(off + k);
                    if c == ' ' { paint.text(spot(off + k) + vec2(0.0, pad), egui::Align2::LEFT_TOP, if raw == Some('\t') { "→" } else { "·" }, font.clone(), v.weak_text_color()); }
                }
                if i + 1 < lines { paint.text(spot(n) + vec2(0.0, pad), egui::Align2::LEFT_TOP, "¬", font.clone(), v.weak_text_color()); }
            }
            if self.folds.iter().any(|f| f.0 == i) {
                paint.text(spot(n) + vec2(cw, pad), egui::Align2::LEFT_TOP, "⋯", font.clone(), v.weak_text_color());
            }
        }
        self.occur = occur;
        // both brackets: at the cursor, or else just before it
        let pair_at = [Some(self.cur), self.cur.checked_sub(1)].into_iter().flatten().find_map(|i| self.partner(i).map(|j| [i, j]));
        for i in pair_at.into_iter().flatten() {
            let (r, c) = self.place(i);
            if self.folds.iter().any(|f| { let l = self.text.char_to_line(i); l > f.0 && l <= f.1 }) { continue; }
            let spot = Rect::from_min_size(pos2(x(c), rect.top() + r as f32 * ch), vec2(cw, ch));
            paint.rect_filled(spot, 2.0, theme::accent().gamma_multiply(0.28));
            paint.rect_stroke(spot, 2.0, (1.5, theme::accent()));
        }
        let pos = |d: &Doc, c: usize| {
            let (r, col) = d.place(c);
            pos2(x(col), rect.top() + r as f32 * ch)
        };
        for &(c, _) in &carets {
            paint.rect_filled(Rect::from_min_size(pos(self, c), vec2(2.0, ch)), 0.0, theme::accent());
        }
        // gutter stays in place when scrolling sideways
        let left = clip.left();
        if !big { self.git.update(&self.text); }
        for &i in &shown {
            let y = rect.top() + self.row_of(i) as f32 * ch;
            let color = if i == current { plain } else { v.weak_text_color().gamma_multiply(0.7) };
            ui.painter().text(pos2(left + gutter - 3.0 * cw, y + pad), egui::Align2::RIGHT_TOP, i + 1, font.clone(), color);
            if self.marks.contains(&i) { ui.painter().circle_filled(pos2(left + 1.2 * cw, y + ch / 2.0), 3.5, theme::accent()); }
            // added, changed or removed since the last commit
            if let Some(&kind) = self.git.lines.get(&i) {
                let height = if kind == crate::git::REMOVED { 3.0 } else { ch * self.segs(i).len() as f32 };
                ui.painter().rect_filled(Rect::from_min_size(pos2(left + 1.0, y), vec2(3.0, height)), 0.0, theme::git(kind));
            }
            // changed since the last save
            if self.dirty && !self.saved.is_empty() && self.len(i) > 0 && !self.saved.contains(&hash(&self.text.line(i).to_string())) {
                ui.painter().rect_filled(Rect::from_min_size(pos2(left + gutter - 0.5 * cw - 3.0, y), vec2(3.0, ch * self.segs(i).len() as f32)), 0.0, Color32::from_rgb(222, 193, 132));
            }
            let folded = self.folds.iter().any(|f| f.0 == i);
            let opens = folded || (i + 1 < lines && self.indent_of(i).is_some_and(|a| self.indent_of(i + 1).is_some_and(|b| b > a)));
            if opens {
                ui.painter().text(pos2(left + gutter - 1.7 * cw, y + ch / 2.0), egui::Align2::CENTER_CENTER, if folded { "⏵" } else { "⏷" },
                    egui::FontId::proportional(9.0), v.weak_text_color());
            }
        }
        let caret = Rect::from_min_size(pos(self, self.cur), vec2(2.0, ch));
        if !self.complete.is_empty() && resp.has_focus() {
            let mut clicked = false;
            egui::Area::new(resp.id.with("complete")).order(egui::Order::Foreground).fixed_pos(caret.left_bottom()).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    for (k, w) in self.complete.iter().enumerate() {
                        if ui.selectable_label(k == self.pick, egui::RichText::new(w).monospace()).clicked() { self.pick = k; clicked = true; }
                    }
                });
            });
            if clicked { self.accept(); self.focus = true; }
        }
        if let Some(p) = resp.hover_pos().filter(|p| !self.problems.is_empty() && p.x > clip.left() + gutter) {
            let row = ((p.y - rect.top()) / ch).max(0.0) as usize;
            let (line, column, at) = self.at_place(row, ((p.x - rect.left() - gutter) / cw).max(0.0) as usize);
            // not in the empty space after a line or below the text
            let over = row < self.rows() && column <= self.len(line);
            let text: Vec<&str> = self.problems.iter().filter(|x| over && x.0 <= at && at <= x.1).map(|x| x.3.as_str()).collect();
            if !text.is_empty() { resp.clone().on_hover_text_at_pointer(text.join("\n")); }
        }
        self.picker(ui, &resp, |d, c| pos(d, c), cw, ch, clip);
        if std::mem::take(&mut self.jump) {
            ui.scroll_to_rect(caret.expand2(vec2(40.0, ch * 3.0)).translate(vec2(-gutter / 2.0, 0.0)).union(caret), None);
        }
    }
}

/// Real width and height of one character. Glyph positions are rounded to pixels when text is laid out,
/// so `glyph_width` alone makes carets and selections drift away from the letters.
pub fn cell(ui: &egui::Ui, font: &egui::FontId) -> (f32, f32) {
    let g = ui.painter().layout_no_wrap("m".repeat(64), font.clone(), Color32::WHITE);
    (g.size().x / 64.0, ui.fonts(|f| f.row_height(font)))
}

/// Colour codes in a line: (first column, end column, colour). #rgb, #rrggbb and #rrggbbaa.
pub fn hex_colors(line: &str) -> Vec<(usize, usize, Color32)> {
    let mut out = Vec::new();
    for (at, _) in line.match_indices('#') {
        let hex: String = line[at + 1..].chars().take_while(char::is_ascii_hexdigit).collect();
        let full = match hex.len() { 3 => hex.chars().flat_map(|c| [c, c]).collect(), 6 | 8 => hex[..6].to_string(), _ => continue };
        // "#add" or "#bad" after a letter is rarely a colour
        if line[at + 1 + hex.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_') { continue; }
        if hex.len() == 3 && !line[..at].trim_end().ends_with([':', '"', '\'', '=', ',', '(']) { continue; }
        let Ok(v) = u32::from_str_radix(&full, 16) else { continue };
        let from = line[..at].chars().count();
        out.push((from, from + 1 + hex.len(), crate::tabs::rgb(v)));
    }
    out
}

fn pair(c: char) -> Option<char> {
    match c { '(' => Some(')'), '[' => Some(']'), '{' => Some('}'), '"' => Some('"'), '\'' => Some('\''), _ => None }
}


#[cfg(test)]
mod tests {
    use super::*;
    fn doc(ext: &str, text: &str, anchor: usize, cur: usize) -> Doc {
        let mut d = Doc { path: Some(format!("a.{ext}").into()), text: Rope::from_str(text), cur, anchor, crlf: text.contains("\r\n"), ..Default::default() };
        d.mark_saved();
        d
    }
    #[test]
    fn comments_toggle_and_keep_the_selection() {
        for (ext, text, a, b, want) in [
            ("rs", "  let x;\n\n    y();\nz", 2, 19, "  // let x;\n\n  //   y();\nz"),
            ("rs", "ab\r\ncd\r\n", 0, 8, "// ab\r\n// cd\r\n"),
            ("py", "x = 1", 2, 2, "# x = 1"),
            ("html", "<b>é</b>  \n", 3, 4, "<!-- <b>é</b>   -->\n"),
            ("css", "a { }", 0, 5, "/* a { } */"),
            ("html", "<script>\nlet a;\n</script>", 9, 9, "<script>\n// let a;\n</script>"),
            ("html", "<style>\nb {}\n</style>\n<p>", 8, 8, "<style>\n/* b {} */\n</style>\n<p>"),
            ("html", "<script>\n</script>\n<p>", 19, 19, "<script>\n</script>\n<!-- <p> -->"),
        ] {
            let mut d = doc(ext, text, a, b);
            let sel = d.selection();
            d.toggle_comment();
            assert_eq!(d.text.to_string(), want);
            if a != b && !text.contains("\n\n") && !text.contains("\r") { assert_eq!(d.selection(), sel, "{want}"); }
            d.toggle_comment();
            assert_eq!(d.text.to_string().replace(' ', ""), text.replace(' ', ""));
            if ext != "html" { assert_eq!(d.text.to_string(), text); }
            assert!(d.cur <= d.text.len_chars() && d.anchor <= d.text.len_chars());
            assert_eq!((d.anchor, d.cur), (a, b), "{want}");
            d.history(false);
            d.history(false);
            assert_eq!(d.text.to_string(), text);
        }
    }
    #[test]
    fn replaces() {
        let s = Search::new("ab".into(), false, true);
        let mut d = doc("txt", "éab ab\nab abc\nab", 0, 0);
        d.find(&s, false);
        assert!(d.replace_one(&s, "xyz"));
        assert_eq!(d.text.to_string(), "éab xyz\nab abc\nab");
        assert!(!d.replace_one(&s, "xyz"));
        assert_eq!(d.replace_all(&s, "Q", Some((8, 14))), 1);
        assert_eq!(d.text.to_string(), "éab xyz\nQ abc\nab");
        assert_eq!(d.selection(), "Q abc");
        assert_eq!(d.replace_all(&s, "", None), 1);
        assert_eq!(d.text.to_string(), "éab xyz\nQ abc\n");
        d.history(false);
        assert_eq!(d.text.to_string(), "éab xyz\nQ abc\nab");
    }
}
#[cfg(test)]
mod bracket_tests {
    use super::*;
    #[test]
    fn brackets() {
        let mut d = Doc { text: Rope::from_str("é(a[{b}]c)x"), ..Default::default() };
        for (at, want) in [(1, Some(9)), (9, Some(1)), (3, Some(7)), (7, Some(3)), (4, Some(6)), (6, Some(4)), (0, None), (11, None)] {
            d.cur = at;
            assert_eq!(d.matching(), want, "{at}");
        }
    }
}
#[cfg(test)]
mod editing_tests {
    use super::*;
    #[test]
    fn highlights_follow_the_text() {
        let mut d = Doc { text: Rope::from_str("one two three"), anchor: 4, cur: 7, ..Default::default() };
        d.highlight(0);
        for (new, want) in [("X one two three", "two"), ("X one tXwo three", "tXwo"), ("Y X one tXwo three Z", "tXwo")] {
            d.text = Rope::from_str(new);
            d.follow_highlights();
            let (a, b, _) = d.highlights[0];
            assert_eq!(d.text.slice(a..b).to_string(), want);
        }
        d.text = Rope::from_str("gone");
        d.follow_highlights();
        assert!(d.highlights.is_empty());
    }
    #[test]
    fn moves_lines_and_keeps_the_selection() {
        let mut d = Doc { text: Rope::from_str("a\nbb\ncc\nd"), anchor: 2, cur: 7, ..Default::default() };
        d.move_lines(true);
        assert_eq!((d.text.to_string().as_str(), d.selection().as_str()), ("bb\ncc\na\nd", "bb\ncc"));
        d.move_lines(false);
        assert_eq!((d.text.to_string().as_str(), d.selection().as_str()), ("a\nbb\ncc\nd", "bb\ncc"));
    }
}
