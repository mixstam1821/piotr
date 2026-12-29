// multiple cursors: the main one is (cur, anchor), the others live in `extra`
use crate::doc::Doc;

impl Doc {
    pub fn carets(&self) -> Vec<(usize, usize)> {
        std::iter::once((self.cur, self.anchor)).chain(self.extra.iter().copied()).collect()
    }
    fn sorted(&self) -> Vec<(usize, usize, bool)> {
        let mut v: Vec<_> = self.carets().into_iter().enumerate().map(|(i, (c, a))| (c, a, i == 0)).collect();
        v.sort_by_key(|x| x.0.min(x.1));
        v
    }
    pub fn copied(&self) -> String {
        let parts: Vec<String> = self.sorted().iter()
            .map(|&(c, a, _)| self.text.slice(c.min(a)..c.max(a)).to_string()).collect();
        parts.join("\n")
    }
    /// Replaces each selection with its own part, from first to last.
    pub fn replace_each(&mut self, parts: &[String]) {
        let all = self.sorted();
        let lo = all.first().map_or(0, |x| x.0.min(x.1)).min(self.text.len_chars());
        let edit = self.text.char_to_line(lo);
        let lines = self.text.len_lines();
        self.touched(edit);
        self.extra.clear();
        let (mut shift, mut done) = (0isize, 0usize);
        for ((c, a, main), s) in all.into_iter().zip(parts) {
            let lo = ((c.min(a) as isize + shift).max(0) as usize).max(done);
            let hi = ((c.max(a) as isize + shift).max(0) as usize).max(lo);
            self.text.remove(lo..hi);
            self.text.insert(lo, s);
            let len = s.chars().count();
            done = lo + len;
            shift += len as isize - (hi - lo) as isize;
            if main { self.cur = done; self.anchor = done; } else { self.extra.push((done, done)); }
            for l in self.text.char_to_line(lo)..=self.text.char_to_line(done) { self.widest = self.widest.max(self.len(l)); }
        }
        // bookmarks follow their lines, folds open when the line count changes
        let delta = self.text.len_lines() as isize - lines as isize;
        if delta != 0 {
            self.folds.clear();
            self.marks = self.marks.iter().map(|&m| if m > edit { (m as isize + delta).max(edit as isize) as usize } else { m }).collect();
        }
    }
    pub fn paste(&mut self, t: &str) {
        if self.readonly { return; }
        let t = &t.replace("\r\n", "\n").replace('\n', self.eol());
        let lines: Vec<String> = t.lines().map(String::from).collect();
        if !self.extra.is_empty() && lines.len() == self.extra.len() + 1 {
            self.snapshot();
            self.replace_each(&lines);
        } else {
            self.replace(t);
        }
    }
    /// Ctrl+D: select the word, then add the next occurrence each time.
    pub fn select_next(&mut self) {
        let word = |d: &Doc, i: usize| d.text.get_char(i).is_some_and(|c| c.is_alphanumeric() || c == '_');
        if self.cur == self.anchor {
            let (mut a, mut b) = (self.cur, self.cur);
            while a > 0 && word(self, a - 1) { a -= 1; }
            while word(self, b) { b += 1; }
            self.anchor = a;
            self.cur = b;
            return;
        }
        let old = (self.cur, self.anchor);
        let q = self.selection();
        let s = crate::search::Search::new(q.clone(), true, false);
        self.cur = old.0.max(old.1);
        self.find(&s, false);
        let start = self.cur.min(self.anchor);
        let taken = start == old.0.min(old.1) || self.extra.iter().any(|&(c, a)| c.min(a) == start);
        if taken || self.selection() != q {
            (self.cur, self.anchor) = old;
        } else {
            self.extra.push(old);
        }
    }
}
