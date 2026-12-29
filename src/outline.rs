//! Symbols for the outline, and the small letter badges used there and in the file panel.
//! The badges are drawn shapes: no image files, no icon font.
use crate::tabs::rgb;
use eframe::egui::{self, vec2, Align2, Color32, FontId, Sense};

#[derive(Clone)]
pub struct Sym { pub line: usize, pub name: String, pub kind: char, pub depth: u8 }

/// f function, c class, s struct, e enum, t trait or interface, i impl, m module, k constant, y type, M macro, h heading
fn keyword(lang: &str, word: &str) -> Option<char> {
    Some(match (lang, word) {
        (_, "fn" | "def" | "function" | "func" | "subroutine" | "procedure") => 'f',
        (_, "class") => 'c',
        (_, "struct") => 's',
        (_, "enum") => 'e',
        (_, "trait" | "interface") => 't',
        (_, "impl") => 'i',
        (_, "module" | "program" | "namespace") => 'm',
        ("Rust", "mod") => 'm',
        ("Rust" | "Go" | "JavaScript", "type") => 'y',
        ("Fortran", "type") => 's',
        ("Rust" | "Go" | "JavaScript", "const" | "static") => 'k',
        ("Rust", "macro_rules!") => 'M',
        _ => return None,
    })
}

const MODIFIERS: [&str; 16] = ["pub", "pub(crate)", "pub(super)", "async", "unsafe", "export", "default", "static", "public", "private", "protected", "abstract", "final", "recursive", "pure", "local"];

/// The symbol that a line declares: (kind, text to show).
fn declared(lang: &str, line: &str) -> Option<(char, String)> {
    let top = !line.starts_with([' ', '\t']);
    let t = line.trim();
    let tidy = |s: &str| s.trim_end_matches(['{', ':', ' ', '=', ';']).to_string();
    if lang == "Markdown" {
        let level = t.chars().take_while(|c| *c == '#').count();
        let name = t[level..].trim();
        return (level > 0 && level <= 6 && t[level..].starts_with(' ') && !name.is_empty()).then(|| ('h', name.to_string()));
    }
    if lang == "TOML/YAML" {
        return (top && t.starts_with('[') && t.ends_with(']')).then(|| ('m', t.to_string()));
    }
    let mut rest = t;
    loop {
        let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let lower = word.to_ascii_lowercase();
        // "impl<T>" is still an impl
        let base = lower.split('<').next().unwrap_or("");
        let after = after.trim_start();
        if let Some(kind) = keyword(lang, base) {
            // "static fn", "const fn" and the like: the next word decides
            let next = after.split_whitespace().next().unwrap_or("");
            if matches!(base, "const" | "static") && keyword(lang, next).is_some() { rest = after; continue; }
            // a constant deep inside a function is noise, and "type = 3" declares nothing
            if kind == 'k' && !top { return None; }
            let first = after.chars().next();
            let named = first.is_some_and(|c| c.is_alphabetic() || c == '_' || (c == '(' && lang == "Go") || c == ':' || c == '<');
            if !named && base != "impl" { return None; }
            let mut name = after;
            if kind == 'k' { name = name.split(['=', ':']).next().unwrap_or(name); }
            if kind == 'y' { name = name.split('=').next().unwrap_or(name); }
            let name = tidy(name);
            return (!name.is_empty()).then_some((kind, name));
        }
        if MODIFIERS.contains(&lower.as_str()) && !after.is_empty() { rest = after; continue; }
        break;
    }
    // C has no keyword for a function: "int name(args) {" without indentation
    if lang == "C/C++" || lang == "Java/C#" {
        let control = ["if", "for", "while", "switch", "else", "return", "do", "case", "#", "//", "/*", "*"];
        let head = t.split('(').next().unwrap_or("");
        let body = t.ends_with('{') || (top && t.ends_with(')'));
        if body && head.len() < t.len() && !head.contains('=') && head.split_whitespace().count() >= 2
            && !control.iter().any(|k| head.split_whitespace().next() == Some(k) || head.starts_with('#') || head.starts_with('/'))
            && (top || lang == "Java/C#") { return Some(('f', tidy(t))); }
    }
    if lang == "Shell" && top {
        if let Some((name, _)) = t.split_once("()") { if !name.is_empty() && !name.contains(' ') { return Some(('f', name.into())); } }
    }
    None
}

/// Collects symbols from (line number, text) pairs. The depth follows the indentation.
pub fn scan<'a>(lang: &str, lines: impl Iterator<Item = (usize, std::borrow::Cow<'a, str>)>) -> Vec<Sym> {
    let mut out = Vec::new();
    let mut open: Vec<usize> = Vec::new(); // indentation of the enclosing symbols
    let mut fence = false;
    for (line, text) in lines {
        if lang == "Markdown" && text.trim_start().starts_with("```") { fence = !fence; }
        if fence { continue; }
        let Some((kind, name)) = declared(lang, &text) else { continue };
        let indent = if kind == 'h' { text.chars().take_while(|c| *c == '#').count() } else { text.len() - text.trim_start().len() };
        while open.last().is_some_and(|&i| i >= indent) { open.pop(); }
        out.push(Sym { line, name, kind, depth: open.len().min(8) as u8 });
        open.push(indent);
    }
    out
}

pub fn symbol_badge(kind: char) -> (&'static str, Color32) {
    let (s, c) = match kind {
        'f' => ("f", 0x73ade9), 'c' => ("C", 0xdec184), 's' => ("S", 0xd9925b), 'e' => ("E", 0xa1c181), 't' => ("T", 0x6eb4bf),
        'i' => ("I", 0xb477cf), 'm' => ("M", 0x8a93a5), 'k' => ("K", 0xe58fb4), 'y' => ("Y", 0x6eb4bf), 'M' => ("!", 0xd07277), _ => ("#", 0xd07277),
    };
    (s, rgb(c))
}

pub fn file_badge(name: &str) -> (&'static str, Color32) {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |x| x.1);
    let (s, c) = match ext {
        "rs" => ("rs", 0xd9925b), "py" | "pyw" | "pyi" => ("py", 0x73ade9), "ipynb" => ("nb", 0xd9925b),
        "js" | "mjs" | "cjs" | "jsx" => ("js", 0xdec184), "ts" | "tsx" => ("ts", 0x5b8fd9),
        "c" => ("c", 0x6eb4bf), "h" | "hpp" | "hh" => ("h", 0xb477cf), "cpp" | "cc" | "cu" => ("c+", 0x6eb4bf),
        "java" | "kt" | "scala" => ("jv", 0xd07277), "cs" => ("c#", 0xa1c181), "go" => ("go", 0x6eb4bf),
        "f" | "f90" | "f95" | "f03" | "f08" | "for" | "ftn" => ("f", 0xb477cf),
        "sh" | "bash" | "zsh" | "ps1" => ("$", 0xa1c181), "sql" => ("sq", 0xe58fb4), "lua" => ("lu", 0x5b79e3),
        "html" | "htm" | "xml" | "svg" | "vue" | "svelte" => ("<>", 0xd07277), "css" | "scss" | "less" => ("#", 0x73ade9),
        "md" | "markdown" => ("md", 0x8fc4ff), "json" | "jsonc" => ("{}", 0xdec184),
        "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "env" | "properties" => ("=", 0xacb2be),
        "csv" | "tsv" => ("cv", 0xa1c181), "txt" | "log" => ("tx", 0x8a93a5), "lock" => ("lk", 0x8a93a5),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" | "tif" | "tiff" => ("im", 0xb477cf),
        "zip" | "gz" | "tar" | "xz" | "7z" => ("zp", 0xbf956a), "pdf" => ("pd", 0xd07277), "nc" | "h5" | "hdf" | "grib" | "parquet" => ("db", 0x6eb4bf),
        _ => ("·", 0x8a93a5),
    };
    (s, rgb(c))
}

/// Draws a badge as the next item of a row.
pub fn badge(ui: &mut egui::Ui, (text, color): (&str, Color32)) {
    let (r, _) = ui.allocate_exact_size(vec2(16.0, 14.0), Sense::hover());
    if !ui.is_rect_visible(r) { return; }
    ui.painter().rect_filled(r, 3.0, color.gamma_multiply(0.18));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, text, FontId::monospace(9.5), color);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(lang: &str, text: &str) -> Vec<(usize, char, String, u8)> {
        scan(lang, text.lines().map(Into::into).enumerate()).into_iter().map(|s| (s.line, s.kind, s.name, s.depth)).collect()
    }
    #[test]
    fn finds_symbols() {
        assert_eq!(run("Rust", "pub struct A;\nimpl A {\n    pub(crate) const fn new() {\n        const X: u8 = 1;\n    }\n}\nconst N: u8 = 2;"),
            vec![(0, 's', "A".into(), 0), (1, 'i', "A".into(), 0), (2, 'f', "new()".into(), 1), (6, 'k', "N".into(), 0)]);
        assert_eq!(run("Python", "class A:\n    async def f(self):\n        type = 3\n"), vec![(0, 'c', "A".into(), 0), (1, 'f', "f(self)".into(), 1)]);
        assert_eq!(run("C/C++", "static int add(int a, int b)\n{\n    if (a) {\n}\nint main(void) {"),
            vec![(0, 'f', "static int add(int a, int b)".into(), 0), (4, 'f', "int main(void)".into(), 0)]);
        assert_eq!(run("Markdown", "# A\n```\n# not\n```\n## B"), vec![(0, 'h', "A".into(), 0), (4, 'h', "B".into(), 1)]);
    }
}
