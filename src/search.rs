//! Text search for the find bar and for searching in files.
use regex::{Regex, RegexBuilder};
use std::sync::Arc;

#[derive(Default, Clone)]
pub struct Search { pub q: String, pub case: bool, pub word: bool, pub regex: bool, re: Option<Arc<Regex>>, built: Option<Key>, pub error: bool }

pub type Key = (String, bool, bool, bool);

impl Search {
    pub fn new(q: String, case: bool, word: bool) -> Self {
        let mut s = Search { q, case, word, ..Default::default() };
        s.build();
        s
    }
    pub fn key(&self) -> Key { (self.q.clone(), self.case, self.word, self.regex) }
    /// Compiles the query again if it changed.
    pub fn build(&mut self) {
        if self.built.as_ref().is_some_and(|b| b.0 == self.q && (b.1, b.2, b.3) == (self.case, self.word, self.regex)) { return; }
        self.built = Some(self.key());
        self.re = None;
        self.error = false;
        if self.q.is_empty() { return; }
        let mut p = if self.regex { self.q.clone() } else { regex::escape(&self.q) };
        if self.word {
            // a boundary only matters next to a letter: "f(" is found in "f(x)"
            let edge = |c: Option<char>| self.regex || c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            let (a, b) = (edge(self.q.chars().next()), edge(self.q.chars().last()));
            p = format!("{}(?:{p}){}", if a { r"\b{start-half}" } else { "" }, if b { r"\b{end-half}" } else { "" });
        }
        match RegexBuilder::new(&p).case_insensitive(!self.case).build() {
            Ok(r) => self.re = Some(Arc::new(r)),
            Err(_) => self.error = true,
        }
    }
    pub fn active(&self) -> bool { self.re.is_some() }
    /// Quick test for a whole file. Regular expressions are only tested line by line, because of ^ and $.
    pub fn maybe(&self, text: &str) -> bool { self.regex || self.re.as_ref().is_some_and(|r| r.is_match(text)) }

    /// Char ranges of all matches in one line.
    pub fn hits(&self, line: &str) -> Vec<(usize, usize)> {
        let Some(re) = &self.re else { return Vec::new() };
        let line = line.trim_end_matches(['\n', '\r']);
        let mut chars = Chars::new(line);
        re.find_iter(line).filter(|m| !m.is_empty()).map(|m| (chars.at(m.start()), chars.at(m.end()))).collect()
    }

    /// Replaces the matches of one line that `keep` accepts. Returns the new line and the number of replacements.
    pub fn replace(&self, line: &str, with: &str, keep: impl Fn(usize, usize) -> bool) -> (String, usize) {
        let Some(re) = &self.re else { return (line.to_string(), 0) };
        let body = line.trim_end_matches(['\n', '\r']);
        let with = if self.regex { with.replace("\\n", "\n").replace("\\t", "\t") } else { with.to_string() };
        let mut chars = Chars::new(body);
        let (mut out, mut done, mut count) = (String::new(), 0, 0);
        let mut one = |a: usize, b: usize, put: &mut dyn FnMut(&mut String)| {
            if a == b || !keep(chars.at(a), chars.at(b)) { return; }
            out.push_str(&body[done..a]);
            put(&mut out);
            done = b;
            count += 1;
        };
        if self.regex {
            // $1 and $name insert groups
            for c in re.captures_iter(body) { let m = c.get(0).unwrap(); one(m.start(), m.end(), &mut |o| c.expand(&with, o)); }
        } else {
            for m in re.find_iter(body) { one(m.start(), m.end(), &mut |o| o.push_str(&with)); }
        }
        out.push_str(&line[done..]);
        (out, count)
    }
}

/// Turns increasing byte positions into char positions.
struct Chars<'a> { s: &'a str, byte: usize, char: usize, ascii: bool }
impl<'a> Chars<'a> {
    fn new(s: &'a str) -> Self { Chars { s, byte: 0, char: 0, ascii: s.is_ascii() } }
    fn at(&mut self, byte: usize) -> usize {
        if self.ascii { return byte; }
        self.char += self.s[self.byte..byte].chars().count();
        self.byte = byte;
        self.char
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn re(q: &str) -> Search { let mut s = Search { q: q.into(), regex: true, ..Default::default() }; s.build(); s }
    #[test]
    fn finds_and_replaces() {
        assert_eq!(Search::new("ab".into(), false, false).hits("é AB ab\r\n"), vec![(2, 4), (5, 7)]);
        assert_eq!(Search::new("ab".into(), true, true).hits("abc ab"), vec![(4, 6)]);
        assert_eq!(Search::new("f(".into(), true, true).hits("f(x) gf("), vec![(0, 2)]);
        assert_eq!(Search::new("a.b".into(), true, false).replace("a.b axb\r\n", "$1", |_, _| true), ("$1 axb\r\n".into(), 1));
        assert_eq!(re(r"(\w+)=(\w+)$").replace("é k=v\n", "${2}=$1", |_, _| true), ("é v=k\n".into(), 1));
        assert_eq!(re("x*").hits("abc"), vec![]);
        assert!(re("(").error);
        assert_eq!(re("a").replace("aéa", "b", |a, _| a > 0), ("aéb".into(), 1));
    }
}
