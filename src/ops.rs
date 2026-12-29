use crate::doc::Doc;

#[derive(Clone, Copy)]
pub enum Op { Duplicate, Delete, Up, Down, Upper, Lower, Sort, SortDesc, Unique, NoBlank, Trim, Reverse, Shuffle, Join, Title, ToSpaces, ToTabs }

pub const OPS: [(&str, Op); 17] = [("Duplicate lines", Op::Duplicate), ("Delete lines", Op::Delete),
    ("Move lines up", Op::Up), ("Move lines down", Op::Down),
    ("Selection to UPPERCASE", Op::Upper), ("Selection to lowercase", Op::Lower),
    ("Sort lines ascending", Op::Sort), ("Sort lines descending", Op::SortDesc), ("Remove duplicate lines", Op::Unique),
    ("Remove blank lines", Op::NoBlank), ("Trim trailing spaces", Op::Trim),
    ("Reverse lines", Op::Reverse), ("Shuffle lines", Op::Shuffle), ("Join lines", Op::Join), ("Selection to Title Case", Op::Title),
    ("Indentation: tabs to spaces", Op::ToSpaces), ("Indentation: spaces to tabs", Op::ToTabs)];

impl Doc {
    pub fn op(&mut self, op: Op) {
        if self.readonly { return; }
        let (a, b) = (self.cur.min(self.anchor), self.cur.max(self.anchor));
        if let Op::Title = op {
            let s = self.selection();
            let mut start = true;
            let out: String = s.chars().map(|c| {
                let r = if start { c.to_uppercase().to_string() } else { c.to_lowercase().to_string() };
                start = !c.is_alphanumeric();
                r
            }).collect();
            if !s.is_empty() { self.replace(&out); }
            return;
        }
        if let Op::Upper | Op::Lower = op {
            let s = self.selection();
            if !s.is_empty() {
                self.replace(&if matches!(op, Op::Upper) { s.to_uppercase() } else { s.to_lowercase() });
            }
            return;
        }
        if let Op::ToSpaces | Op::ToTabs = op {
            let width = match self.indent { Some(n) if n > 0 => n, _ => crate::doc::TAB.load(std::sync::atomic::Ordering::Relaxed) };
            let old = self.text.to_string();
            let new: String = old.split_inclusive('\n').map(|l| {
                let body = l.trim_start_matches([' ', '\t']);
                let columns = l[..l.len() - body.len()].chars().fold(0, |n, c| if c == '\t' { n + width - n % width } else { n + 1 });
                let lead = if matches!(op, Op::ToSpaces) { " ".repeat(columns) } else { "\t".repeat(columns / width) + &" ".repeat(columns % width) };
                lead + body
            }).collect();
            if new != old {
                let line = self.text.char_to_line(self.cur);
                self.set_text(&new);
                self.goto(line);
            }
            self.indent = Some(if matches!(op, Op::ToSpaces) { width } else { 0 });
            return;
        }
        self.extra.clear();
        let n = self.text.len_lines();
        let mut first = self.text.char_to_line(a);
        let mut last = self.text.char_to_line(if b > a { b - 1 } else { b });
        // without a selection these work on the whole document
        if a == b && matches!(op, Op::Sort | Op::SortDesc | Op::Unique | Op::NoBlank | Op::Trim | Op::Reverse | Op::Shuffle) { first = 0; last = n - 1; }
        // moving includes the neighbor line in the edited block
        if matches!(op, Op::Up) { if first == 0 { return; } first -= 1; }
        if matches!(op, Op::Join) && first == last { if last + 1 >= n { return; } last += 1; }
        if matches!(op, Op::Down) { if last + 1 >= n { return; } last += 1; }
        let start = self.text.line_to_char(first);
        let end = if last + 1 < n { self.text.line_to_char(last + 1) } else { self.text.len_chars() };
        let block = self.text.slice(start..end).to_string();
        let newline = block.ends_with('\n');
        let mut lines: Vec<String> = block.strip_suffix('\n').unwrap_or(&block).split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect();
        match op {
            Op::Duplicate => { let copy = lines.clone(); lines.extend(copy); }
            Op::Delete => lines.clear(),
            Op::Up => lines.rotate_left(1),
            Op::Down => lines.rotate_right(1),
            Op::Sort => lines.sort(),
            Op::SortDesc => { lines.sort(); lines.reverse(); }
            Op::Unique => { let mut seen = std::collections::HashSet::new(); lines.retain(|l| seen.insert(l.clone())); }
            Op::NoBlank => lines.retain(|l| !l.trim().is_empty()),
            Op::Trim => for l in &mut lines { l.truncate(l.trim_end().len()); },
            Op::Reverse => lines.reverse(),
            Op::Shuffle => {
                let mut x = std::time::UNIX_EPOCH.elapsed().map_or(1, |d| d.as_nanos() as u64) | 1;
                for i in (1..lines.len()).rev() {
                    x ^= x << 13; x ^= x >> 7; x ^= x << 17;
                    lines.swap(i, (x % (i as u64 + 1)) as usize);
                }
            }
            Op::Join => {
                let joined = lines.iter().enumerate().map(|(i, l)| if i == 0 { l.trim_end() } else { l.trim() }).collect::<Vec<_>>().join(" ");
                lines = vec![joined];
            }
            _ => {}
        }
        let mut out = lines.join(self.eol());
        if newline && !lines.is_empty() { out.push_str(self.eol()); }
        self.anchor = start;
        self.cur = end;
        self.replace(&out);
        self.cur = start.min(self.text.len_chars());
        self.anchor = self.cur;
    }
}
