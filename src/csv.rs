//! CSV files: a color per column in the editor, and a read-only table with sorting.
use crate::{doc, theme};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Sense};

const MAX_BYTES: usize = 20_000_000;

/// The separator: a tab for .tsv, otherwise the most common candidate in the first line.
pub fn delimiter(d: &doc::Doc) -> char {
    if d.path.as_ref().and_then(|p| p.extension()).is_some_and(|e| e.eq_ignore_ascii_case("tsv")) { return '\t'; }
    let mut count = [0usize; 4];
    let mut quoted = false;
    for c in d.text.line(0).chars().take(10_000) {
        if c == '"' { quoted = !quoted; }
        if !quoted { if let Some(i) = [',', ';', '\t', '|'].iter().position(|x| *x == c) { count[i] += 1; } }
    }
    let best = (0..4).rev().max_by_key(|&i| count[i]).unwrap_or(0);
    [',', ';', '\t', '|'][best]
}

fn color(column: usize, plain: Color32) -> Color32 {
    match column % 7 { 0 => plain, k => theme::code(['f', 's', 'k', 'n', 't', 'h'][k - 1]).unwrap_or(plain) }
}

/// One editor line, colored by column.
pub fn job(line: &str, delim: char, font: &FontId, plain: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let (mut column, mut start, mut quoted) = (0, 0, false);
    let mut add = |text: &str, column: usize| job.append(&text.replace('\t', " "), 0.0, egui::TextFormat::simple(font.clone(), color(column, plain)));
    for (i, c) in line.char_indices() {
        if c == '"' { quoted = !quoted; }
        if c == delim && !quoted {
            add(&line[start..i], column);
            add(&line[i..i + c.len_utf8()], 0);
            start = i + c.len_utf8();
            column += 1;
        }
    }
    add(&line[start..], column);
    job
}

/// Rows of cells, each with the line it starts on. Quoted cells may contain separators, quotes and new lines.
fn parse(text: &str, delim: char) -> Vec<(usize, Vec<String>)> {
    let mut rows = Vec::new();
    let (mut row, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    let (mut line, mut first) = (0, 0);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' { line += 1; }
        if quoted {
            if c != '"' { cell.push(c); }
            else if chars.peek() == Some(&'"') { cell.push('"'); chars.next(); }
            else { quoted = false; }
        } else if c == '"' && cell.is_empty() { quoted = true; }
        else if c == delim { row.push(std::mem::take(&mut cell)); }
        else if c == '\n' {
            row.push(std::mem::take(&mut cell));
            if row.len() > 1 || !row[0].is_empty() { rows.push((first, std::mem::take(&mut row))); }
            row.clear();
            first = line;
        } else if c != '\r' { cell.push(c); }
    }
    if !cell.is_empty() || !row.is_empty() { row.push(cell); rows.push((first, row)); }
    rows
}

#[derive(Default)]
pub struct Table {
    key: Option<(doc::Id, u64, char)>,
    head: Vec<String>, rows: Vec<(usize, Vec<String>)>, widths: Vec<usize>,
    order: Vec<usize>, sort: Option<(usize, bool)>,
}

impl Table {
    fn load(&mut self, d: &doc::Doc) {
        let delim = delimiter(d);
        let key = (d.id, d.rev, delim);
        if self.key == Some(key) { return; }
        // the sort stays while the same file is edited
        let sort = if self.key.is_some_and(|k| k.0 == d.id) { self.sort } else { None };
        let mut rows = parse(d.text.to_string().trim_start_matches('\u{feff}'), delim);
        self.head = if rows.is_empty() { Vec::new() } else { rows.remove(0).1 };
        let columns = rows.iter().map(|r| r.1.len()).max().unwrap_or(0).max(self.head.len());
        self.head.resize(columns, String::new());
        self.widths = (0..columns).map(|c| rows.iter().take(500).filter_map(|r| r.1.get(c)).map(|s| s.chars().count())
            .chain([self.head[c].chars().count() + 2]).max().unwrap_or(0).clamp(4, 40)).collect();
        self.rows = rows;
        self.key = Some(key);
        self.sort = sort.filter(|s| s.0 < columns);
        self.arrange();
    }

    /// Numbers by value, then text without regard to case. Empty cells are always last.
    fn arrange(&mut self) {
        self.order = (0..self.rows.len()).collect();
        let Some((column, down)) = self.sort else { return };
        let comma = self.key.is_some_and(|k| k.2 == ';');
        let keys: Vec<(u8, f64, String)> = self.rows.iter().map(|r| {
            let s = r.1.get(column).map_or("", |s| s.trim());
            let number = if comma { s.replace(',', ".").parse::<f64>() } else { s.parse::<f64>() };
            match number { _ if s.is_empty() => (2, 0.0, String::new()), Ok(n) => (0, n, String::new()), Err(_) => (1, 0.0, s.to_lowercase()) }
        }).collect();
        self.order.sort_by(|&a, &b| {
            let (a, b) = (&keys[a], &keys[b]);
            let by = a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)).then_with(|| a.2.cmp(&b.2));
            if down && a.0 != 2 && b.0 != 2 { by.reverse() } else { by }
        });
    }

    /// Draws the table. Returns a line number after a double click on a row.
    pub fn ui(&mut self, ui: &mut egui::Ui, d: &doc::Doc) -> Option<usize> {
        if d.text.len_bytes() > MAX_BYTES { ui.label("File too large for the table view"); return None; }
        self.load(d);
        let font = FontId::monospace(doc::FONT.load(std::sync::atomic::Ordering::Relaxed) as f32);
        let (cw, ch) = doc::cell(ui, &font);
        let row_h = (ch * 1.5).round();
        let number = (self.rows.len().to_string().len() as f32 + 2.0) * cw;
        let widths: Vec<f32> = self.widths.iter().map(|w| (*w as f32 + 2.0) * cw).collect();
        let size = vec2(number + widths.iter().sum::<f32>(), (self.rows.len() + 1) as f32 * row_h);
        let (mut jump, mut clicked) = (None, None);
        egui::ScrollArea::both().id_salt(("table", d.id)).auto_shrink(false).drag_to_scroll(false).show(ui, |ui| {
            let (area, resp) = ui.allocate_exact_size(size.max(ui.available_size()), Sense::click());
            let clip = ui.clip_rect();
            let v = ui.visuals().clone();
            let line = v.widgets.noninteractive.bg_stroke;
            let p = ui.painter();
            let first = ((clip.top() - area.top()) / row_h).max(0.0) as usize;
            let last = (first + (clip.height() / row_h) as usize + 2).min(self.order.len());
            let cell_text = |p: &egui::Painter, r: Rect, s: &str, color: Color32| {
                let s: String = s.chars().take(((r.width() / cw) as usize).saturating_sub(1)).map(|c| if c.is_control() { ' ' } else { c }).collect();
                p.text(pos2(r.left() + cw, r.center().y), Align2::LEFT_CENTER, s, font.clone(), color);
            };
            let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
            for k in first..last {
                let (at, cells) = &self.rows[self.order[k]];
                let y = area.top() + (k + 1) as f32 * row_h;
                let whole = Rect::from_min_max(pos2(clip.left(), y), pos2(clip.right(), y + row_h));
                if resp.hovered() && pointer.is_some_and(|q| whole.contains(q)) { p.rect_filled(whole, 0.0, v.faint_bg_color); if resp.double_clicked() { jump = Some(*at); } }
                let mut x = area.left() + number;
                for (c, w) in widths.iter().enumerate() {
                    if x < clip.right() && x + w > clip.left() {
                        cell_text(p, Rect::from_min_size(pos2(x, y), vec2(*w, row_h)), cells.get(c).map_or("", |s| s.as_str()), color(c, v.text_color()));
                    }
                    x += w;
                }
                p.text(pos2(area.left() + number - cw, y + row_h / 2.0), Align2::RIGHT_CENTER, k + 1, font.clone(), v.weak_text_color());
                p.hline(clip.x_range(), y + row_h - 0.5, line);
            }
            // the header stays at the top
            let top = clip.top();
            p.rect_filled(Rect::from_min_max(pos2(clip.left(), top), pos2(clip.right(), top + row_h)), 0.0, v.panel_fill);
            let mut x = area.left() + number;
            for (c, w) in widths.iter().enumerate() {
                let r = Rect::from_min_size(pos2(x, top), vec2(*w, row_h));
                let hit = ui.interact(r.intersect(clip), ui.id().with(("column", c)), Sense::click());
                if hit.hovered() { p.rect_filled(r, 0.0, v.widgets.hovered.weak_bg_fill); }
                let arrow = match self.sort { Some((s, down)) if s == c => if down { "⏷ " } else { "⏶ " }, _ => "" };
                cell_text(p, r, &format!("{arrow}{}", self.head[c]), color(c, v.strong_text_color()));
                p.vline(x, clip.y_range(), line);
                if hit.clicked() { clicked = Some(c); }
                hit.on_hover_text(format!("{}\nClick to sort", self.head[c]));
                x += w;
            }
            p.vline(x, clip.y_range(), line);
            p.hline(clip.x_range(), top + row_h - 0.5, line);
        });
        if let Some(c) = clicked {
            // ascending, descending, file order
            self.sort = match self.sort { Some((s, false)) if s == c => Some((c, true)), Some((s, true)) if s == c => None, _ => Some((c, false)) };
            self.arrange();
        }
        jump
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_and_sorts() {
        let rows = parse("a,b\r\n\"x,\"\"y\"\"\nz\",2\n\n3,\n", ',');
        assert_eq!(rows, vec![(0, vec!["a".into(), "b".into()]), (1, vec!["x,\"y\"\nz".into(), "2".into()]), (4, vec!["3".into(), "".into()])]);
        let mut d = doc::Doc::default();
        d.text = ropey::Rope::from_str("n;v\na;2,5\nb;\nc;10\nd;-1");
        let mut t = Table::default();
        t.load(&d);
        t.sort = Some((1, false)); t.arrange();
        assert_eq!(t.order, vec![3, 0, 2, 1]);
        t.sort = Some((1, true)); t.arrange();
        assert_eq!(t.order, vec![2, 0, 3, 1]);
    }
}
