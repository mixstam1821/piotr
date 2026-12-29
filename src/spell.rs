//! Spell check with the Hunspell dictionaries of the system. Off by default: nothing is read until it is on.
use crate::{encoding, syntax};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}};

pub static ON: AtomicBool = AtomicBool::new(false);

struct Affix { flag: u16, strip: String, cond: Vec<(bool, Vec<char>)>, cross: bool }

/// One language: the words with their flags, and the rules that make other forms of them.
#[derive(Default)]
struct Language {
    /// the dictionary as one string, and where each line starts, sorted by word: a small fraction of a hash map
    text: String, lines: Vec<u32>, kind: String, suffix: HashMap<String, Vec<Affix>>, prefix: HashMap<String, Vec<Affix>>, greek: bool }

#[derive(Default)]
pub struct Dict { languages: Vec<Language>, own: HashSet<String>, pub missing: Vec<String>,
    /// words already looked up, so that scrolling costs almost nothing
    seen: Mutex<HashMap<String, bool>> }

struct State { wanted: String, dict: Option<Arc<Dict>> }
static STATE: Mutex<State> = Mutex::new(State { wanted: String::new(), dict: None });

fn words_file() -> PathBuf { crate::home().join(".piotr_words") }

/// The dictionary, when spell check is on and it has been read. Reading happens in another thread.
pub fn get() -> Option<Arc<Dict>> { if ON.load(Relaxed) { STATE.lock().unwrap().dict.clone() } else { None } }

/// Starts reading the languages of `wanted` ("en_US,el_GR"), once. Turning spell check off frees them.
pub fn load(wanted: &str, ctx: &eframe::egui::Context) {
    let mut s = STATE.lock().unwrap();
    if !ON.load(Relaxed) { s.wanted.clear(); s.dict = None; return; }
    if s.wanted == wanted { return; }
    s.wanted = wanted.into();
    s.dict = None;
    let (wanted, ctx) = (wanted.to_string(), ctx.clone());
    std::thread::spawn(move || {
        let mut d = Dict::default();
        for name in wanted.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            match find(name).and_then(|(dic, aff)| Language::read(&dic, aff.as_deref())) { Some(l) => d.languages.push(l), None => d.missing.push(name.into()) }
        }
        d.own = std::fs::read_to_string(words_file()).unwrap_or_default().lines().map(String::from).collect();
        let mut s = STATE.lock().unwrap();
        if s.wanted == wanted { s.dict = Some(Arc::new(d)); }
        ctx.request_repaint();
    });
}

fn find(name: &str) -> Option<(PathBuf, Option<PathBuf>)> {
    let home = crate::home();
    let folders = [home.join(".piotr_dictionaries"), "/usr/share/hunspell".into(), "/usr/share/myspell".into(), "/usr/share/myspell/dicts".into(), home.join("Library/Spelling"), "/Library/Spelling".into()];
    for f in folders {
        let dic = f.join(format!("{name}.dic"));
        if dic.is_file() { let aff = f.join(format!("{name}.aff")); return Some((dic, aff.is_file().then_some(aff))); }
    }
    // a plain list of words
    let list = PathBuf::from("/usr/share/dict/words");
    (name.starts_with("en") && list.is_file()).then_some((list, None))
}

/// Dictionary files name their own encoding.
fn text_of(p: &Path, set: &str) -> Option<String> {
    let bytes = std::fs::read(p).ok()?;
    Some(if set.eq_ignore_ascii_case("UTF-8") { String::from_utf8_lossy(&bytes).into_owned() }
        // ISO 8859-7 differs from cp1253 in two places that matter: Ά and the quotes
        else if set.ends_with("8859-7") { bytes.iter().map(|&b| if b == 0xB6 { 'Ά' } else { encoding::of_byte(b, true) }).collect() }
        else { bytes.iter().map(|&b| encoding::of_byte(b, false)).collect() })
}

fn flags(s: &str, kind: &str) -> Box<[u16]> {
    match kind {
        "num" => s.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
        "long" => s.as_bytes().chunks(2).map(|c| c.iter().fold(0, |n, &b| n << 8 | b as u16)).collect(),
        _ => s.chars().map(|c| c as u16).collect(),
    }
}

/// "[^aeiou]y" as a list of (negated, characters); an empty list of characters is ".".
fn condition(s: &str) -> Vec<(bool, Vec<char>)> {
    let mut out = Vec::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '[' {
            let mut set: Vec<char> = it.by_ref().take_while(|&c| c != ']').collect();
            let not = set.first() == Some(&'^');
            if not { set.remove(0); }
            out.push((not, set));
        } else { out.push((false, if c == '.' { Vec::new() } else { vec![c] })); }
    }
    out
}

fn fits(cond: &[(bool, Vec<char>)], chars: impl Iterator<Item = char>) -> bool {
    let mut chars = chars;
    cond.iter().all(|(not, set)| chars.next().is_some_and(|c| set.is_empty() || set.contains(&c) != *not))
}

impl Language {
    fn read(dic: &Path, aff: Option<&Path>) -> Option<Language> {
        let mut l = Language::default();
        let head = aff.and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
        let set = String::from_utf8_lossy(&head).lines().find_map(|x| x.strip_prefix("SET ")).map_or("UTF-8", str::trim).to_string();
        let mut kind = String::new();
        if let Some(aff) = aff {
            let mut cross = HashMap::new();
            for line in text_of(aff, &set)?.lines() {
                let p: Vec<&str> = line.split_whitespace().collect();
                match p.as_slice() {
                    ["FLAG", k, ..] => kind = k.to_string(),
                    [t @ ("SFX" | "PFX"), flag, yes @ ("Y" | "N"), _] => { cross.insert((t.to_string(), flag.to_string()), *yes == "Y"); }
                    [t @ ("SFX" | "PFX"), flag, strip, add, rest @ ..] => {
                        let zero = |s: &str| if s == "0" { String::new() } else { s.to_string() };
                        let add = zero(add.split('/').next().unwrap_or(""));
                        let rule = Affix { flag: flags(flag, &kind).first().copied().unwrap_or(0), strip: zero(strip),
                            cond: condition(rest.first().filter(|c| **c != ".").copied().unwrap_or("")), cross: cross.get(&(t.to_string(), flag.to_string())).copied().unwrap_or(false) };
                        (if *t == "SFX" { &mut l.suffix } else { &mut l.prefix }).entry(add).or_default().push(rule);
                    }
                    _ => {}
                }
            }
        }
        l.text = text_of(dic, &set)?;
        l.text.shrink_to_fit();
        let mut at = 0;
        for line in l.text.split_inclusive('\n') {
            if !line.trim().is_empty() { l.lines.push(at as u32); }
            at += line.len();
        }
        l.lines.shrink_to_fit();
        let text = l.text.as_str();
        l.lines.sort_unstable_by_key(|&at| entry(text, at).0);
        l.kind = kind;
        l.greek = l.lines.iter().step_by(l.lines.len() / 200 + 1).filter(|&&at| entry(&l.text, at).0.chars().any(greek)).count() * 2 > l.lines.len().min(200) / 2;
        Some(l)
    }
    fn has(&self, word: &str, flag: Option<u16>, also: Option<u16>) -> bool {
        let first = self.lines.partition_point(|&at| entry(&self.text, at).0 < word);
        self.lines[first..].iter().map(|&at| entry(&self.text, at)).take_while(|e| e.0 == word).any(|(_, f)| {
            if flag.is_none() && also.is_none() { return true; }
            let f = flags(f, &self.kind);
            flag.is_none_or(|x| f.contains(&x)) && also.is_none_or(|x| f.contains(&x))
        })
    }
    /// The word, or a word with a suffix rule. `prefix` is the flag of a prefix already removed.
    fn stem(&self, word: &str, prefix: Option<u16>) -> bool {
        if self.has(word, prefix, None) { return true; }
        word.char_indices().map(|x| x.0).chain([word.len()]).any(|i| self.suffix.get(&word[i..]).is_some_and(|rules| rules.iter().any(|r| {
            if prefix.is_some() && !r.cross { return false; }
            let stem = format!("{}{}", &word[..i], r.strip);
            let skip = stem.chars().count().checked_sub(r.cond.len());
            skip.is_some_and(|n| fits(&r.cond, stem.chars().skip(n))) && self.has(&stem, Some(r.flag), prefix)
        })))
    }
    fn check(&self, word: &str) -> bool {
        if self.stem(word, None) { return true; }
        word.char_indices().map(|x| x.0).skip(1).chain([word.len()]).any(|i| self.prefix.get(&word[..i]).is_some_and(|rules| rules.iter().any(|r| {
            let stem = format!("{}{}", r.strip, &word[i..]);
            fits(&r.cond, stem.chars()) && self.stem(&stem, Some(r.flag))
        })))
    }
}

/// The word and the flags of the line that starts at `at`.
fn entry(text: &str, at: u32) -> (&str, &str) {
    let line = &text[at as usize..];
    let line = &line[..line.find(['\n', '\r', '\t', ' ']).unwrap_or(line.len())];
    line.split_once('/').unwrap_or((line, ""))
}

fn greek(c: char) -> bool { matches!(c as u32, 0x370..=0x3FF | 0x1F00..=0x1FFF) }

impl Dict {
    /// Also true when no dictionary covers the alphabet of the word.
    pub fn ok(&self, word: &str) -> bool {
        if let Some(&known) = self.seen.lock().unwrap().get(word) { return known; }
        let ok = self.look_up(word);
        let mut seen = self.seen.lock().unwrap();
        if seen.len() > 50_000 { seen.clear(); }
        seen.insert(word.into(), ok);
        ok
    }
    fn look_up(&self, word: &str) -> bool {
        let is_greek = word.chars().any(greek);
        let mut with = self.languages.iter().filter(|l| l.greek == is_greek).peekable();
        if with.peek().is_none() || self.own.contains(word) { return true; }
        // Greek capitals carry no accents, so they cannot be looked up
        if is_greek && word.chars().all(|c| !c.is_lowercase()) { return true; }
        let lower = word.to_lowercase();
        let mut forms = vec![word.to_string()];
        if word.chars().next().is_some_and(char::is_uppercase) {
            forms.push(lower.clone());
            // NASA, ATHENS
            if word.chars().all(|c| !c.is_lowercase()) { let mut c = lower.chars(); forms.extend(c.next().map(|f| f.to_uppercase().chain(c).collect::<String>())); }
        }
        self.own.contains(&lower) || with.any(|l| forms.iter().any(|f| l.check(f)))
    }
    /// Words one typing mistake away.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let letters = if word.chars().any(greek) { "αβγδεζηθικλμνξοπρσςτυφχψωάέήίόύώϊϋ" } else { "abcdefghijklmnopqrstuvwxyz'" };
        let c: Vec<char> = word.chars().collect();
        let n = c.len();
        if n > 30 { return Vec::new(); }
        let mut tries: Vec<Vec<char>> = Vec::new();
        for i in 0..n.saturating_sub(1) { let mut w = c.clone(); w.swap(i, i + 1); tries.push(w); }
        for i in 0..n { for l in letters.chars() { let mut w = c.clone(); w[i] = l; tries.push(w); } }
        for i in 0..n { let mut w = c.clone(); w.remove(i); tries.push(w); }
        for i in 0..=n { for l in letters.chars() { let mut w = c.clone(); w.insert(i, l); tries.push(w); } }
        let mut out: Vec<String> = Vec::new();
        for w in tries {
            let w: String = w.into_iter().collect();
            if w != word && w.chars().count() > 1 && !out.contains(&w) && self.ok(&w) { out.push(w); if out.len() == 6 { break; } }
        }
        out
    }
}

/// Remembers a word for good.
pub fn add(word: &str) {
    let mut s = STATE.lock().unwrap();
    let Some(old) = s.dict.take() else { return };
    let mut d = Arc::try_unwrap(old).unwrap_or_else(|a| {
        // someone is still drawing with it: keep it, and read the files again later
        s.dict = Some(a);
        Dict::default()
    });
    if s.dict.is_none() { d.own.insert(word.into()); d.seen.lock().unwrap().clear(); s.dict = Some(Arc::new(d)); } else { s.wanted.clear(); }
    let mut all = std::fs::read_to_string(words_file()).unwrap_or_default();
    all += word;
    all.push('\n');
    let _ = std::fs::write(words_file(), all);
}

/// Words of a piece of text, as (first column, end column). Names from code are left alone.
fn words(text: &str) -> Vec<(usize, usize, String)> {
    let c: Vec<char> = text.chars().collect();
    let part = |i: usize| c[i].is_alphanumeric() || c[i] == '_' || (matches!(c[i], '\'' | '’') && i > 0 && c[i - 1].is_alphabetic() && c.get(i + 1).is_some_and(|x| x.is_alphabetic()));
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        // addresses and paths are not words
        let end = (i..c.len()).find(|&k| c[k].is_whitespace()).unwrap_or(c.len());
        let chunk: String = c[i..end].iter().collect();
        if chunk.contains("://") || chunk.matches('/').count() > 1 || chunk.contains('@') { i = end + 1; continue; }
        while i < end {
            if !part(i) { i += 1; continue; }
            let a = i;
            while i < end && part(i) { i += 1; }
            let w: String = c[a..i].iter().map(|&x| if x == '’' { '\'' } else { x }).collect();
            let plain = w.chars().all(|x| x.is_alphabetic() || x == '\'');
            let camel = w.chars().skip(1).any(char::is_uppercase) && w.chars().any(char::is_lowercase);
            let dotted = a > 0 && c[a - 1] == '.' && a > 1 && c[a - 2].is_alphanumeric();
            if plain && !camel && !dotted && i - a > 1 { out.push((a, i, w)); }
        }
        i = end + 1;
    }
    out
}

/// The misspelled words of one line. In code only comments and strings are checked.
pub fn mistakes(d: &Dict, lang: &syntax::Lang, line: &str, state: u8) -> Vec<(usize, usize, String)> {
    let prose = matches!(lang.name, "Plain Text" | "Markdown");
    let mut found = words(line);
    if !prose {
        let mut spans = Vec::new();
        let mut at = 0;
        syntax::lex(lang, line, state, |n, kind| { if matches!(kind, 'c' | 's') { spans.push((at, at + n)); } at += n; });
        let cols: Vec<usize> = line.char_indices().map(|x| x.0).collect();
        found.retain(|w| spans.iter().any(|&(a, b)| cols.get(w.0).is_some_and(|&x| x >= a && x < b)));
    }
    found.retain(|w| !d.ok(&w.2));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_words_and_rules() {
        let dir = std::env::temp_dir().join(format!("piotr-spell-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t.aff"), "SET UTF-8\nSFX S Y 2\nSFX S y ies [^aeiou]y\nSFX S 0 s [^y]\nPFX U Y 1\nPFX U 0 un .\n").unwrap();
        std::fs::write(dir.join("t.dic"), "4\nfly/S\ncat/SU\nparis\nThe\n").unwrap();
        let l = Language::read(&dir.join("t.dic"), Some(&dir.join("t.aff"))).unwrap();
        let d = Dict { languages: vec![l], ..Default::default() };
        for good in ["fly", "flies", "cats", "Cats", "uncat", "uncats", "PARIS", "The", "καλά"] { assert!(d.ok(good), "{good}"); }
        for bad in ["flys", "caties", "unfly", "dog", "the"] { assert!(!d.ok(bad), "{bad}"); }
        assert!(d.suggest("cta").contains(&"cat".to_string()));
        let rust = &syntax::LANGS[1];
        let bad: Vec<String> = mistakes(&d, rust, "let dgo = \"cta\"; // dgo camelCase my_var http://x.yz", 0).into_iter().map(|x| x.2).collect();
        assert_eq!(bad, ["cta", "dgo"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
