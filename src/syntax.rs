// built-in highlighting: one small table per language, no grammars, no dependencies
use eframe::egui::{self, Color32};

pub struct Lang { pub name: &'static str, exts: &'static str, pub line: &'static str, pub block: (&'static str, &'static str), triple: bool, nocase: bool, words: &'static str }

const C: (&str, &str) = ("/*", "*/");
const NO: (&str, &str) = ("", "");
macro_rules! lang { ($n:expr, $e:expr, $l:expr, $b:expr, $t:expr, $i:expr, $w:expr) => { Lang { name: $n, exts: $e, line: $l, block: $b, triple: $t, nocase: $i, words: $w } } }

pub static LANGS: &[Lang] = &[
    lang!("Plain Text", "txt log", "", NO, false, false, ""),
    lang!("Rust", "rs", "//", C, false, false, "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while"),
    lang!("Python", "py pyw pyi", "#", NO, true, false, "and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield match case self"),
    lang!("JavaScript", "js mjs cjs jsx ts tsx", "//", C, false, false, "async await break case catch class const continue default delete do else enum export extends false finally for from function if implements import in instanceof interface let new null of return static super switch this throw true try type typeof undefined var void while yield"),
    lang!("C/C++", "c h cpp hpp cc hh cu ino", "//", C, false, false, "auto bool break case catch char class const constexpr continue default delete do double else enum extern false float for goto if inline int long namespace new nullptr operator private protected public return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while include define ifdef ifndef endif"),
    lang!("Java/C#", "java cs kt scala", "//", C, false, false, "abstract async await bool boolean break byte case catch char class const continue default do double else enum extends false final finally float for foreach fun if implements import in int interface long namespace new null override package private protected public return short static string struct super switch this throw throws true try using val var virtual void while"),
    lang!("Go", "go", "//", C, false, false, "break case chan const continue default defer else fallthrough false for func go goto if import interface map nil package range return select struct switch true type var string int float64 bool error"),
    lang!("Fortran", "f f90 f95 f03 f08 for ftn", "!", NO, false, true, "allocatable allocate call case character common complex contains cycle deallocate dimension do double else elseif end enddo endif exit external function if implicit in inout integer intent interface intrinsic logical module none only open out parameter pointer precision print private program public read real return save select stop subroutine then type use where while write close"),
    lang!("Shell", "sh bash zsh ps1", "#", NO, false, false, "if then else elif fi for while do done case esac function in return local export echo exit source set unset"),
    lang!("TOML/YAML", "toml yaml yml ini cfg conf properties env", "#", NO, true, false, "true false null yes no on off"),
    lang!("JSON", "json jsonc cuda-session", "//", C, false, false, "true false null"),
    lang!("SQL", "sql", "--", C, false, true, "select from where insert into values update set delete create table drop alter join left right inner outer on group by order having limit as and or not null primary key distinct union index view with case when then end count sum avg min max"),
    lang!("Lua", "lua", "--", ("--[[", "]]"), false, false, "and break do else elseif end false for function goto if in local nil not or repeat return then true until while"),
    lang!("HTML/XML", "html htm xml svg vue svelte", "", ("<!--", "-->"), false, false, "html head body div span script style link meta title table tr td ul ol li a p img input button form class id href src"),
    lang!("CSS", "css scss less", "", C, false, false, "important media import from to root hover focus active"),
    lang!("Pascal", "pas pp lpr dpr", "//", ("{", "}"), false, true, "and array begin case class const constructor destructor div do downto else end except file finally for function goto if implementation in inherited interface is mod nil not object of on or packed procedure program property raise record repeat set shl shr string then to try type unit until uses var while with xor"),
    lang!("Markdown", "md markdown", "", ("<!--", "-->"), false, false, ""),
    lang!("CSV", "csv tsv", "", NO, false, false, ""),
    lang!("Diff", "diff patch", "", NO, false, false, ""),
];

pub fn detect(path: Option<&std::path::Path>, first: &str) -> usize {
    let ext = path.and_then(|p| p.extension()).and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let by = |n: &str| LANGS.iter().position(|l| l.name == n).unwrap_or(0);
    if !ext.is_empty() { if let Some(i) = LANGS.iter().position(|l| l.exts.split(' ').any(|e| e == ext)) { return i; } }
    if first.starts_with("#!") { return by(if first.contains("python") { "Python" } else { "Shell" }); }
    0
}

// state carried between lines: 0 code, 1 block comment, 2 """ string, 3 ''' string
fn closer(l: &Lang, state: u8) -> (&'static str, u8) {
    match state { 1 => (l.block.1, 1), 2 => ("\"\"\"", 2), _ => ("'''", 3) }
}

/// Calls `emit(byte_len, kind)` for each token and returns the state at the end of the line.
pub fn lex(l: &Lang, s: &str, mut state: u8, mut emit: impl FnMut(usize, char)) -> u8 {
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.chars().next().unwrap();
        let (end, kind) = if state != 0 {
            let (close, st) = closer(l, state);
            let kind = if st == 1 { 'c' } else { 's' };
            match rest.find(close) { Some(p) => { state = 0; (p + close.len(), kind) } None => (rest.len(), kind) }
        } else if !l.block.0.is_empty() && rest.starts_with(l.block.0) {
            state = 1;
            (l.block.0.len(), 'c')
        } else if !l.line.is_empty() && rest.starts_with(l.line) {
            (rest.len(), 'c')
        } else if l.triple && (rest.starts_with("\"\"\"") || rest.starts_with("'''")) {
            state = if c == '"' { 2 } else { 3 };
            (3, 's')
        } else if c == '"' || c == '`' || (c == '\'' && (l.name != "Rust" || rest.chars().nth(2) == Some('\'') || rest.starts_with("'\\"))) {
            let mut esc = false;
            let end = rest.char_indices().skip(1).find(|&(_, x)| { let hit = x == c && !esc; esc = x == '\\' && !esc; hit });
            (end.map(|x| x.0 + 1).unwrap_or(if l.name == "Plain Text" || l.name == "Markdown" { 1 } else { rest.len() }), if l.name == "Plain Text" || l.name == "Markdown" { 'p' } else { 's' })
        } else if c.is_alphanumeric() || c == '_' {
            let e = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
            let w = &rest[..e];
            let is_word = l.words.split(' ').any(|k| if l.nocase { k.eq_ignore_ascii_case(w) } else { k == w });
            let kind = if is_word { 'k' } else if c.is_ascii_digit() { 'n' } else if rest[e..].starts_with('(') { 'f' }
                else if c.is_uppercase() && w.chars().any(char::is_lowercase) && !l.name.starts_with("Plain") && l.name != "Markdown" { 't' } else { 'p' };
            (e, kind)
        } else { (c.len_utf8(), 'o') };
        emit(end, kind);
        i += end;
    }
    state
}

pub fn job(l: &Lang, s: &str, state: u8, font: &egui::FontId, plain: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    if l.name == "Diff" {
        let color = match s.chars().next() { Some('+') => crate::theme::git(1), Some('-') => crate::theme::git(3), Some('@') => crate::theme::accent(), _ => plain };
        job.append(s, 0.0, egui::TextFormat::simple(font.clone(), color));
        return job;
    }
    let heading = l.name == "Markdown" && s.starts_with('#');
    let mut at = 0;
    lex(l, s, state, |n, kind| {
        let color = crate::theme::code(if heading { 'h' } else { kind }).unwrap_or(plain);
        match job.sections.last_mut() {
            Some(last) if last.format.color == color => { job.text.push_str(&s[at..at + n]); last.byte_range.end = job.text.len(); }
            _ => job.append(&s[at..at + n], 0.0, egui::TextFormat::simple(font.clone(), color)),
        }
        at += n;
    });
    job
}
