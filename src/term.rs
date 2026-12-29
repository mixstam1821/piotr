//! Terminals in tabs, with scrollback, scrollbar, minimap and mouse selection.
use crate::{clip, tabs};
use eframe::egui::{self, pos2, vec2, Color32, Event, Key, Modifiers, Rect, Stroke};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

type Writer = Arc<Mutex<Box<dyn Write + Send>>>;
/// (line counted from the oldest line of history, column)
type Pos = (usize, usize);

const HISTORY: usize = 5000;
const FONT: f32 = 13.0;

enum Req { New, Close, Goto(PathBuf, usize, usize) }

/// `path:line[:column]` as printed by cargo, rustc and most compilers.
fn location(t: &str) -> Option<(&str, usize, usize)> {
    let t = t.trim_matches(|c| "()[]<>'\",;".contains(c)).trim_end_matches(':');
    let (head, last) = t.rsplit_once(':')?;
    let n = last.parse().ok()?;
    if let Some((path, l)) = head.rsplit_once(':') { if let Ok(l) = l.parse() { return Some((path, l, n)); } }
    Some((head, n, 1))
}

pub struct Term {
    parser: Arc<Mutex<vt100::Parser>>, writer: Writer, master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>, size: (u16, u16), shell: String,
    changes: Arc<AtomicU64>, dead: Arc<AtomicBool>, color: Option<Color32>,
    sel: Option<(Pos, Pos)>, selecting: bool, last_click: (f64, Pos), wheel: f32,
    map: Vec<(u16, u16)>, map_changes: u64, map_time: f64, focus: bool, focused: bool,
    /// the shell, and the folder it started in
    pid: Option<u32>, start: std::path::PathBuf,
}

impl Drop for Term {
    fn drop(&mut self) { let _ = self.killer.kill(); }
}

fn pty(rows: u16, cols: u16) -> PtySize { PtySize { rows, cols, pixel_width: 0, pixel_height: 0 } }

/// Number of lines in the history. The view position is left unchanged.
fn history(p: &mut vt100::Parser) -> usize {
    let at = p.screen().scrollback();
    p.set_scrollback(usize::MAX);
    let n = p.screen().scrollback();
    p.set_scrollback(at);
    n
}

/// The characters of one line, one entry per column.
fn line(p: &mut vt100::Parser, i: usize, hist: usize) -> Vec<String> {
    let at = p.screen().scrollback();
    let back = hist.saturating_sub(i);
    p.set_scrollback(back);
    let row = (i + back - hist) as u16;
    let cols = p.screen().size().1;
    let out = (0..cols).map(|c| match p.screen().cell(row, c) {
        Some(cell) if cell.is_wide_continuation() => String::new(),
        Some(cell) if !cell.contents().is_empty() => cell.contents(),
        _ => " ".into(),
    }).collect();
    p.set_scrollback(at);
    out
}

impl Term {
    fn new(ctx: egui::Context, cwd: &Path) -> Option<Self> {
        let pair = native_pty_system().openpty(pty(24, 100)).ok()?;
        let shell: String = if cfg!(windows) { "powershell.exe".into() } else { std::env::var("SHELL").unwrap_or("bash".into()) };
        let mut cmd = CommandBuilder::new(&shell);
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        let mut child = pair.slave.spawn_command(cmd).ok()?;
        drop(pair.slave);
        let killer = child.clone_killer();
        let pid = child.process_id();
        let mut reader = pair.master.try_clone_reader().ok()?;
        let writer: Writer = Arc::new(Mutex::new(pair.master.take_writer().ok()?));
        let parser = Arc::new(Mutex::new(vt100::Parser::new(24, 100, HISTORY)));
        let changes = Arc::new(AtomicU64::new(1));
        let dead = Arc::new(AtomicBool::new(false));
        let (p, w, n, c) = (parser.clone(), writer.clone(), changes.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(len) = reader.read(&mut buf) {
                if len == 0 { break; }
                let reply = {
                    let mut p = p.lock().unwrap();
                    p.process(&buf[..len]);
                    // Windows ConPTY waits for a cursor position reply
                    buf[..len].windows(4).any(|x| x == b"\x1b[6n").then(|| p.screen().cursor_position())
                };
                if let Some((r, col)) = reply { let _ = write!(w.lock().unwrap(), "\x1b[{};{}R", r + 1, col + 1); }
                n.fetch_add(1, Relaxed);
                c.request_repaint();
            }
        });
        let gone = dead.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            gone.store(true, Relaxed);
            ctx.request_repaint();
        });
        let shell = Path::new(&shell).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or("shell".into());
        Some(Self { parser, writer, master: pair.master, killer, size: (24, 100), shell, changes, dead, color: None,
            sel: None, selecting: false, last_click: (0.0, (0, 0)), wheel: 0.0, map: Vec::new(), map_changes: 0, map_time: 0.0,
            focus: true, focused: false, pid, start: cwd.into() })
    }

    fn write(&self, s: &str) {
        let mut w = self.writer.lock().unwrap();
        let _ = w.write_all(s.as_bytes());
        let _ = w.flush();
    }

    /// Input from the user: jumps back to the prompt.
    pub fn send(&mut self, s: &str) {
        if s.is_empty() { return; }
        self.parser.lock().unwrap().set_scrollback(0);
        self.sel = None;
        self.write(s);
    }

    fn paste(&mut self, t: &str) {
        let t = t.replace("\r\n", "\r").replace('\n', "\r");
        let bracketed = self.parser.lock().unwrap().screen().bracketed_paste();
        if bracketed { self.send(&format!("\x1b[200~{t}\x1b[201~")); } else { self.send(&t); }
    }

    /// Runs code. It goes as one paste, so that REPLs such as IPython do not indent it a second time.
    pub fn run(&mut self, code: &str) {
        let code = code.replace("\r\n", "\n");
        let code = code.trim_end();
        // an indented selection starts at the margin
        let cut = code.lines().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
        let text = code.lines().map(|l| l.get(cut..).unwrap_or("")).collect::<Vec<_>>().join("\n");
        self.paste(&text);
        // an indented last line needs one more Enter to close the block
        let open = text.contains('\n') && text.lines().last().is_some_and(|l| l.starts_with([' ', '\t']));
        self.send(if open { "\r\r" } else { "\r" });
    }

    fn title(&self) -> String {
        let t = self.parser.lock().unwrap().screen().title().to_string();
        // shells usually report "user@host: directory"
        let t = t.rsplit(": ").next().unwrap_or("").trim();
        if t.is_empty() { self.shell.clone() } else { format!("{t} — {}", self.shell) }
    }

    fn scroll(&mut self, lines: isize) {
        let mut p = self.parser.lock().unwrap();
        let at = p.screen().scrollback() as isize;
        p.set_scrollback((at + lines).max(0) as usize);
    }

    fn resize(&mut self, rows: u16, cols: u16) {
        if (rows, cols) == self.size { return; }
        self.size = (rows, cols);
        let _ = self.master.resize(pty(rows, cols));
        let mut p = self.parser.lock().unwrap();
        let (old, _) = p.screen().size();
        let (r, c) = p.screen().cursor_position();
        // vt100 cuts rows off the bottom when shrinking, so move the top lines into history first
        if r >= rows && !p.screen().alternate_screen() {
            let excess = r + 1 - rows;
            let feed = format!("\x1b[{old};1H{}\x1b[{};{}H", "\n".repeat(excess as usize), r - excess + 1, c + 1);
            p.process(feed.as_bytes());
        }
        p.set_size(rows, cols);
        drop(p);
        self.changes.fetch_add(1, Relaxed);
    }

    fn selected(&self) -> String {
        let Some((a, b)) = self.sel else { return String::new() };
        let (a, b) = (a.min(b), a.max(b));
        let mut p = self.parser.lock().unwrap();
        let hist = history(&mut p);
        let last = (hist + p.screen().size().0 as usize).saturating_sub(1);
        let mut out = Vec::new();
        for i in a.0..=b.0.min(last) {
            let cells = line(&mut p, i, hist);
            let from = if i == a.0 { a.1.min(cells.len()) } else { 0 };
            let to = if i == b.0 { b.1.min(cells.len()) } else { cells.len() };
            out.push(cells[from..to.max(from)].concat().trim_end().to_string());
        }
        out.join("\n")
    }

    fn select_all(&mut self) {
        let mut p = self.parser.lock().unwrap();
        let end = history(&mut p) + p.screen().size().0 as usize;
        self.sel = Some(((0, 0), (end, 0)));
    }

    fn clear(&mut self) {
        *self.parser.lock().unwrap() = vt100::Parser::new(self.size.0, self.size.1, HISTORY);
        self.changes.fetch_add(1, Relaxed);
        self.send("\x0c");
    }

    fn keys(&mut self, ui: &egui::Ui) {
        let (events, held) = ui.input(|i| (i.events.clone(), i.modifiers));
        let mut skip_text = false;
        for e in events {
            match e {
                Event::Text(t) => if !std::mem::take(&mut skip_text) { self.send(&t); },
                Event::Paste(t) => self.paste(&t),
                // Ctrl+Shift+C copies, Ctrl+C interrupts
                Event::Copy => if held.shift { ui.ctx().copy_text(self.selected()); } else { self.send("\x03"); },
                Event::Cut => self.send("\x18"),
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    let page = self.size.0 as isize - 1;
                    if m.shift && matches!(key, Key::PageUp | Key::PageDown | Key::Home | Key::End) {
                        self.scroll(match key { Key::PageUp => page, Key::PageDown => -page, Key::Home => HISTORY as isize, _ => -(HISTORY as isize) });
                        continue;
                    }
                    let name = key.name();
                    let letter = (name.len() == 1).then(|| name.as_bytes()[0]).filter(u8::is_ascii_alphabetic);
                    if let Some(l) = letter {
                        if m.ctrl && !m.alt { if !matches!(l, b'C' | b'X' | b'V') { self.send(&((l - b'A' + 1) as char).to_string()); } }
                        else if m.alt && !m.ctrl { self.send(&format!("\x1b{}", (if m.shift { l } else { l.to_ascii_lowercase() }) as char)); skip_text = true; }
                        continue;
                    }
                    let app = self.parser.lock().unwrap().screen().application_cursor();
                    let s = special(key, m, app);
                    self.send(&s);
                }
                _ => {}
            }
        }
    }

    /// Line lengths for the minimap, rebuilt at most four times a second.
    fn update_map(&mut self, ui: &egui::Ui) {
        let (changes, now) = (self.changes.load(Relaxed), ui.input(|i| i.time));
        if changes == self.map_changes { return; }
        if now - self.map_time < 0.25 { ui.ctx().request_repaint_after(std::time::Duration::from_millis(260)); return; }
        (self.map_changes, self.map_time) = (changes, now);
        self.map.clear();
        let mut p = self.parser.lock().unwrap();
        let at = p.screen().scrollback();
        let hist = history(&mut p);
        let (rows, cols) = p.screen().size();
        let mut next = 0;
        while next < hist + rows as usize {
            let back = hist.saturating_sub(next);
            p.set_scrollback(back);
            let first = hist - back;
            for (i, s) in p.screen().rows(0, cols).take(rows as usize).enumerate() {
                if first + i >= self.map.len() {
                    let indent = s.chars().take_while(|c| *c == ' ').count() as u16;
                    self.map.push((indent, s.trim_end().chars().count() as u16));
                }
            }
            next = first + rows as usize;
        }
        p.set_scrollback(at);
    }

    fn ui(&mut self, ui: &mut egui::Ui, minimap: bool, cwd: &Path) -> Option<Req> {
        let mut req = None;
        let font = egui::FontId::monospace(FONT);
        let (cw, ch) = crate::doc::cell(ui, &font);
        let ch = (ch * 1.15).round();
        let v = ui.visuals().clone();
        let (full, _) = ui.allocate_exact_size(ui.available_size().max(vec2(100.0, ch * 2.0)), egui::Sense::hover());
        let bar = Rect::from_min_max(pos2(full.right() - 11.0, full.top()), full.max);
        let map_width = if minimap { 70.0 } else { 0.0 };
        let map = Rect::from_min_max(pos2(bar.left() - map_width, full.top()), pos2(bar.left(), full.bottom()));
        let rect = Rect::from_min_max(full.min + vec2(10.0, 4.0), pos2(map.left() - 4.0, full.bottom() - 4.0));
        self.resize(((rect.height() / ch) as u16).max(2), ((rect.width() / cw) as u16).max(20));
        let (rows, cols) = (self.size.0 as usize, self.size.1 as usize);

        let id = ui.id().with("terminal");
        let resp = ui.interact(Rect::from_min_max(full.min, pos2(map.left(), full.bottom())), id, egui::Sense::click_and_drag());
        let (pressed, secondary, down, pointer, now, shift) = ui.input(|i| (i.pointer.primary_pressed(),
            i.pointer.button_pressed(egui::PointerButton::Secondary), i.pointer.primary_down(), i.pointer.interact_pos(), i.time, i.modifiers.shift));
        if std::mem::take(&mut self.focus) || resp.clicked() || resp.drag_started() || (resp.hovered() && (pressed || secondary)) {
            resp.request_focus();
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            self.wheel += ui.input(|i| i.smooth_scroll_delta.y);
            let lines = (self.wheel / ch) as isize;
            if lines != 0 {
                self.wheel -= lines as f32 * ch;
                let (full_screen, app) = { let p = self.parser.lock().unwrap(); (p.screen().alternate_screen(), p.screen().application_cursor()) };
                if full_screen {
                    // programs like less or vim scroll with the arrow keys
                    let key = special(if lines > 0 { Key::ArrowUp } else { Key::ArrowDown }, Modifiers::NONE, app);
                    self.write(&key.repeat(lines.unsigned_abs()));
                } else { self.scroll(lines); }
            }
        }
        let (hist, mut offset) = {
            let mut p = self.parser.lock().unwrap();
            let h = history(&mut p);
            (h, p.screen().scrollback())
        };

        // mouse selection
        if let Some(m) = pointer {
            let top = hist - offset;
            let row = ((m.y - rect.top()) / ch).floor().clamp(0.0, rows as f32 - 1.0) as usize;
            let at: Pos = (top + row, ((m.x - rect.left()) / cw).round().clamp(0.0, cols as f32) as usize);
            if pressed && (resp.is_pointer_button_down_on() || resp.clicked()) {
                let double = now - self.last_click.0 < 0.4 && self.last_click.1 == at;
                self.last_click = (now, at);
                if double {
                    let cells = line(&mut self.parser.lock().unwrap(), at.0, hist);
                    let word = |i: usize| cells.get(i).is_some_and(|s| !s.trim().is_empty() && !"\"'()[]{}<>|;".contains(s.as_str()));
                    let (mut a, mut b) = (at.1, at.1);
                    while a > 0 && word(a - 1) { a -= 1; }
                    while word(b) { b += 1; }
                    self.sel = Some(((at.0, a), (at.0, b)));
                    self.selecting = false;
                } else {
                    self.sel = match self.sel { Some((a, _)) if shift => Some((a, at)), _ => Some((at, at)) };
                    self.selecting = true;
                }
            } else if self.selecting {
                if let Some((a, _)) = self.sel { self.sel = Some((a, at)); }
                if m.y < rect.top() { self.scroll(1); ui.ctx().request_repaint(); }
                if m.y > rect.bottom() { self.scroll(-1); ui.ctx().request_repaint(); }
            }
        }
        if !down { self.selecting = false; }
        // a click on file:line:column opens the file there
        let mut link = None;
        if let Some(m) = resp.hover_pos().filter(|m| rect.contains(*m)) {
            let row = ((m.y - rect.top()) / ch) as usize;
            let col = ((m.x - rect.left()) / cw) as usize;
            let cells = line(&mut self.parser.lock().unwrap(), hist - offset + row, hist);
            let part = |i: usize| cells.get(i).is_some_and(|s| s != " ");
            if let Some((url, a, b)) = web_link(&cells, col) {
                link = Some((row, a, b));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if resp.clicked() && !shift { let _ = crate::browse_url(&url); }
            } else if part(col) {
                let (mut a, mut b) = (col, col);
                while a > 0 && part(a - 1) { a -= 1; }
                while part(b) { b += 1; }
                if let Some((p, l, c)) = location(&cells[a..b].concat()) {
                    let p = cwd.join(p);
                    if p.is_file() {
                        link = Some((row, a, b));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if resp.clicked() && !shift { req = Some(Req::Goto(p, l, c)); }
                    }
                }
            }
        }
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
            self.keys(ui);
        }
        self.focused = resp.has_focus();
        resp.context_menu(|ui| {
            ui.set_min_width(190.0);
            if ui.add(egui::Button::new("Copy").shortcut_text("Ctrl+Shift+C")).clicked() { ui.ctx().copy_text(self.selected()); self.focus = true; ui.close_menu(); }
            if ui.add(egui::Button::new("Paste").shortcut_text("Ctrl+Shift+V")).clicked() {
                if let Some(t) = clip::get() { self.paste(&t); }
                self.focus = true; ui.close_menu();
            }
            if ui.button("Select all").clicked() { self.select_all(); self.focus = true; ui.close_menu(); }
            if ui.button("Clear").clicked() { self.clear(); self.focus = true; ui.close_menu(); }
            ui.separator();
            if ui.button("New terminal").clicked() { req = Some(Req::New); ui.close_menu(); }
            if ui.button("Close terminal").clicked() { req = Some(Req::Close); ui.close_menu(); }
        });

        // scrollbar
        let total = (hist + rows) as f32;
        let drag = ui.interact(bar, id.with("bar"), egui::Sense::click_and_drag());
        if let Some(m) = drag.interact_pointer_pos() {
            self.focus = true;
            let top = (m.y - bar.top()) / bar.height() * total - rows as f32 / 2.0;
            self.parser.lock().unwrap().set_scrollback((hist as f32 - top).clamp(0.0, hist as f32) as usize);
        }
        // minimap
        if minimap {
            self.update_map(ui);
            let area = ui.interact(map, id.with("map"), egui::Sense::click_and_drag());
            let step = (self.map.len() / (map.height() / 2.0).max(1.0) as usize + 1).max(1);
            if let Some(m) = area.interact_pointer_pos() {
                self.focus = true;
                let l = ((m.y - map.top()) / 2.0).max(0.0) as usize * step;
                self.parser.lock().unwrap().set_scrollback((hist + rows / 2).saturating_sub(l).min(hist));
            }
        }

        let p = self.parser.lock().unwrap();
        offset = p.screen().scrollback();
        let first = hist - offset.min(hist);
        if minimap {
            let painter = ui.painter_at(map);
            let step = (self.map.len() / (map.height() / 2.0).max(1.0) as usize + 1).max(1);
            let color = v.weak_text_color().gamma_multiply(0.6);
            let key = (&self.map, step, color, [map.left(), map.top(), map.right(), map.bottom()].map(f32::to_bits));
            tabs::cached(&painter, "terminal map lines", key, |out| {
                for (y, (indent, len)) in self.map.iter().step_by(step).enumerate() {
                    let y = map.top() + y as f32 * 2.0 + 1.0;
                    if len > indent { out.push(egui::Shape::hline(map.left() + 3.0 + (*indent as f32 * 0.6).min(64.0)..=map.left() + 3.0 + (*len as f32 * 0.6).min(64.0), y, (1.0, color))); }
                }
            });
            let y = map.top() + (first / step) as f32 * 2.0;
            painter.rect_filled(Rect::from_min_size(pos2(map.left(), y), vec2(map.width(), (rows / step) as f32 * 2.0 + 2.0)), 0.0, v.widgets.noninteractive.fg_stroke.color.gamma_multiply(0.08));
        }
        ui.painter().vline(bar.left(), bar.y_range(), v.widgets.noninteractive.bg_stroke);
        let height = (bar.height() * rows as f32 / total).max(24.0).min(bar.height());
        let y = bar.top() + (bar.height() - height) * if hist == 0 { 0.0 } else { first as f32 / hist as f32 };
        let strength = if drag.hovered() || drag.dragged() { 0.7 } else { 0.4 };
        ui.painter().rect_filled(Rect::from_min_size(pos2(bar.left() + 2.0, y), vec2(8.0, height)), 3.0, v.weak_text_color().gamma_multiply(strength));

        // the screen
        let painter = ui.painter_at(rect);
        let plain = v.text_color();
        let screen = p.screen();
        let sel = self.sel.map(|(a, b)| (a.min(b), a.max(b)));
        for r in 0..rows {
            let y = rect.top() + r as f32 * ch;
            let text_y = y + (ch - FONT * 1.2) / 2.0;
            let mut job = egui::text::LayoutJob::default();
            let mut from = 0;
            let mut texts = Vec::new();
            for c in 0..cols {
                let Some(cell) = screen.cell(r as u16, c as u16) else { continue };
                if cell.is_wide_continuation() { continue; }
                let mut fg = ansi(cell.fgcolor(), plain, cell.bold(), v.dark_mode);
                let mut bg = ansi(cell.bgcolor(), Color32::TRANSPARENT, false, v.dark_mode);
                if cell.inverse() { (fg, bg) = (if bg == Color32::TRANSPARENT { v.extreme_bg_color } else { bg }, fg); }
                if bg != Color32::TRANSPARENT {
                    let w = if cell.is_wide() { 2.0 } else { 1.0 };
                    painter.rect_filled(Rect::from_min_size(pos2(rect.left() + c as f32 * cw, y), vec2(cw * w, ch)), 0.0, bg);
                }
                // empty cells, most of a screen, need no text of their own
                if !cell.has_contents() && !cell.underline() && job.sections.last().is_none_or(|l| l.format.underline.width == 0.0) {
                    if let Some(last) = job.sections.last_mut() { job.text.push(' '); last.byte_range.end = job.text.len(); }
                    continue;
                }
                let mut format = egui::TextFormat::simple(font.clone(), fg);
                if cell.underline() { format.underline = Stroke::new(1.0_f32, fg); }
                let s = cell.contents();
                // symbols can be wider or narrower than a cell: place each one on its own column
                let odd = !s.is_ascii();
                if odd && !job.is_empty() { texts.push((from, std::mem::take(&mut job))); }
                if job.is_empty() { from = c; }
                let text = if s.is_empty() { " " } else { s.as_str() };
                match job.sections.last_mut() {
                    Some(last) if last.format == format => { job.text.push_str(text); last.byte_range.end = job.text.len(); }
                    _ => job.append(text, 0.0, format),
                }
                if odd { texts.push((from, std::mem::take(&mut job))); }
            }
            if !job.is_empty() { texts.push((from, job)); }
            if let Some((a, b)) = sel {
                let i = first + r;
                if a < b && i >= a.0 && i <= b.0 {
                    let from = if i == a.0 { a.1 } else { 0 };
                    let to = if i == b.0 { b.1 } else { cols };
                    painter.rect_filled(Rect::from_min_max(pos2(rect.left() + from as f32 * cw, y), pos2(rect.left() + to as f32 * cw, y + ch)), 0.0, v.selection.bg_fill);
                }
            }
            for (c, job) in texts { painter.galley(pos2(rect.left() + c as f32 * cw, text_y), painter.layout_job(job), plain); }
        }
        if let Some((r, a, b)) = link {
            painter.hline(rect.left() + a as f32 * cw..=rect.left() + b as f32 * cw, rect.top() + (r + 1) as f32 * ch - 1.0, (1.0, crate::theme::accent()));
        }
        if offset == 0 && !screen.hide_cursor() {
            let (r, c) = screen.cursor_position();
            let at = Rect::from_min_size(rect.min + vec2(c as f32 * cw, r as f32 * ch), vec2(cw, ch));
            let color = crate::theme::accent();
            if self.focused { painter.rect_filled(at, 0.0, color.gamma_multiply(0.6)); } else { painter.rect_stroke(at, 0.0, (1.0, color)); }
        }
        req
    }
}

/// The web address under a column: (address, first column, end column).
pub fn web_link(cells: &[String], col: usize) -> Option<(String, usize, usize)> {
    let chars: Vec<char> = cells.iter().map(|s| s.chars().next().unwrap_or(' ')).collect();
    let starts = |i: usize, p: &str| p.chars().enumerate().all(|(k, c)| chars.get(i + k) == Some(&c));
    (0..=col.min(chars.len().checked_sub(1)?)).rev().filter(|&i| starts(i, "http://") || starts(i, "https://")).find_map(|a| {
        let mut b = a;
        while chars.get(b).is_some_and(|c| !c.is_whitespace() && !"\"'<>`".contains(*c)) { b += 1; }
        // punctuation after an address is not part of it
        while b > a && ".,;:!?)]}".contains(chars[b - 1]) && !(chars[b - 1] == ')' && chars[a..b - 1].contains(&'(')) { b -= 1; }
        let url: String = chars[a..b].iter().collect();
        // servers print 0.0.0.0 when they listen everywhere, a browser needs a real address
        (col < b).then(|| (url.replacen("//0.0.0.0", "//localhost", 1).replacen("//[::]", "//localhost", 1), a, b))
    })
}

fn special(key: Key, m: Modifiers, app: bool) -> String {
    let arrow = |c: char| if m.ctrl { format!("\x1b[1;5{c}") } else if m.alt { format!("\x1b[1;3{c}") }
        else if m.shift { format!("\x1b[1;2{c}") } else if app { format!("\x1bO{c}") } else { format!("\x1b[{c}") };
    let s = match key {
        Key::ArrowUp => return arrow('A'), Key::ArrowDown => return arrow('B'),
        Key::ArrowRight => return arrow('C'), Key::ArrowLeft => return arrow('D'),
        Key::Home => return arrow('H'), Key::End => return arrow('F'),
        Key::Enter => "\r", Key::Escape => "\x1b",
        Key::Backspace => if m.ctrl { "\x08" } else if m.alt { "\x1b\x7f" } else { "\x7f" },
        Key::Tab => if m.shift { "\x1b[Z" } else { "\t" },
        Key::Space => if m.ctrl { "\0" } else { "" },
        Key::Insert => "\x1b[2~", Key::Delete => "\x1b[3~", Key::PageUp => "\x1b[5~", Key::PageDown => "\x1b[6~",
        Key::F1 => "\x1bOP", Key::F2 => "\x1bOQ", Key::F3 => "\x1bOR", Key::F4 => "\x1bOS",
        Key::F5 => "\x1b[15~", Key::F6 => "\x1b[17~", Key::F7 => "\x1b[18~", Key::F8 => "\x1b[19~",
        Key::F9 => "\x1b[20~", Key::F10 => "\x1b[21~", Key::F11 => "\x1b[23~", Key::F12 => "\x1b[24~",
        _ => "",
    };
    s.into()
}

fn ansi(c: vt100::Color, default: Color32, bold: bool, dark: bool) -> Color32 {
    // readable on a light background
    const LIGHT: [u32; 16] = [0x3c3836, 0xb3261e, 0x4f7a1c, 0x9a6700, 0x2a62b8, 0x8f3f9b, 0x1f7a80, 0x6b6c70,
        0x7c6f64, 0xc8372d, 0x5f8f22, 0xb07a00, 0x3b78d4, 0xa44fb0, 0x26929a, 0x242529];
    const BASE: [u32; 16] = [0x3f4451, 0xd07277, 0xa1c181, 0xdec184, 0x73ade9, 0xb477cf, 0x6eb4bf, 0xdce0e5,
        0x5d636f, 0xea858b, 0xb8db96, 0xf5d898, 0x8fc4ff, 0xd48ee8, 0x85d0db, 0xfafafa];
    match c {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        // bold text uses the bright variant
        vt100::Color::Idx(i @ 0..=15) => tabs::rgb(if dark { BASE } else { LIGHT }[if bold && i < 8 { i + 8 } else { i } as usize]),
        vt100::Color::Idx(i @ 16..=231) => {
            let n = i - 16;
            let v = |x: u8| if x == 0 { 0 } else { 55 + x * 40 };
            Color32::from_rgb(v(n / 36), v(n / 6 % 6), v(n % 6))
        }
        vt100::Color::Idx(i) => Color32::from_gray(8 + (i - 232) * 10),
    }
}

/// All open terminals.
#[derive(Default)]
pub struct Terms { list: Vec<Term>, at: usize, pub max: bool,
    /// a clicked file position: path, line, column
    pub goto: Option<(PathBuf, usize, usize)> }

impl Terms {
    pub fn add(&mut self, ctx: &egui::Context, cwd: &Path) -> bool {
        let Some(t) = Term::new(ctx.clone(), cwd) else { return false };
        self.list.push(t);
        self.at = self.list.len() - 1;
        true
    }
    pub fn is_empty(&self) -> bool { self.list.is_empty() }
    /// Where each terminal is now. Only Linux can tell; elsewhere it is where the terminal started.
    pub fn folders(&self) -> Vec<PathBuf> {
        self.list.iter().map(|t| t.pid.filter(|_| cfg!(target_os = "linux")).and_then(|p| std::fs::read_link(format!("/proc/{p}/cwd")).ok()).unwrap_or_else(|| t.start.clone())).collect()
    }
    pub fn focused(&self) -> bool { self.list.get(self.at).is_some_and(|t| t.focused) }
    pub fn blur(&mut self) { for t in &mut self.list { t.focused = false; t.focus = false; } }
    pub fn focus(&mut self) { if let Some(t) = self.list.get_mut(self.at) { t.focus = true; } }
    pub fn active(&mut self) -> Option<&mut Term> { self.list.get_mut(self.at) }
    pub fn close_active(&mut self) { self.close(self.at); }
    fn close(&mut self, i: usize) {
        if i >= self.list.len() { return; }
        self.list.remove(i);
        if self.at > i { self.at -= 1; }
        self.at = self.at.min(self.list.len().saturating_sub(1));
        self.focus();
    }

    /// Draws the terminal panel. Returns true when the panel should be hidden.
    pub fn ui(&mut self, ui: &mut egui::Ui, cwd: &Path, minimap: bool) -> bool {
        let mut hide = false;
        let mut i = 0;
        while i < self.list.len() {
            if self.list[i].dead.load(Relaxed) { self.close(i); hide = self.list.is_empty(); } else { i += 1; }
        }
        let items: Vec<tabs::Tab> = self.list.iter().enumerate().map(|(i, t)| tabs::Tab { movable: false, id: egui::Id::new(Arc::as_ptr(&t.parser) as usize), title: if self.list.len() > 1 { format!("{}: {}", i + 1, t.title()) } else { t.title() }, dirty: false, color: t.color, path: None }).collect();
        let front = ui.visuals().extreme_bg_color;
        let mut action = None;
        egui::Frame::none().fill(ui.visuals().panel_fill).show(ui, |ui| ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.x = 4.0;
            action = tabs::strip(ui, "terminals", &items, self.at, front, 64.0);
            if ui.add(egui::Button::new(if self.max { "⏷" } else { "⏶" }).frame(false)).on_hover_text("Maximize or restore").clicked() { self.max = !self.max; }
            if ui.add(egui::Button::new("—").frame(false)).on_hover_text("Hide panel (Ctrl+J)").clicked() { hide = true; }
        }));
        match action {
            Some(tabs::Action::Select(i)) => { self.at = i; self.focus(); }
            Some(tabs::Action::Close(i)) => { self.close(i); hide |= self.list.is_empty(); }
            Some(tabs::Action::CloseOthers(i)) => { let keep = self.list.swap_remove(i); self.list = vec![keep]; self.at = 0; }
            Some(tabs::Action::Color(i, c)) => self.list[i].color = c,
            Some(tabs::Action::Move(a, b)) => { self.list.swap(a, b); self.at = b; ui.ctx().request_repaint(); }
            Some(tabs::Action::New) => { self.add(ui.ctx(), cwd); }
            _ => {}
        }
        let at = self.at;
        match self.list.get_mut(at).and_then(|t| t.ui(ui, minimap, cwd)) {
            Some(Req::Goto(p, l, c)) => self.goto = Some((p, l, c)),
            Some(Req::New) => { self.add(ui.ctx(), cwd); }
            Some(Req::Close) => { self.close(at); hide |= self.list.is_empty(); }
            None => {}
        }
        hide
    }
}

#[cfg(test)]
mod link_tests {
    #[test]
    fn finds_web_links() {
        let cells: Vec<String> = "Serving (http://0.0.0.0:8000/) now".chars().map(String::from).collect();
        assert_eq!(super::web_link(&cells, 12), Some(("http://localhost:8000/".into(), 9, 29)));
        assert_eq!(super::web_link(&cells, 2), None);
        assert_eq!(super::web_link(&cells, 30), None);
    }
}
