//! Git through the installed `git` program: status, the committed text of a file, diffs and gutter marks.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn run(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("git");
    // without this a console window flashes on Windows
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    // no optional locks: a refresh must not get in the way of a commit in the terminal
    let out = cmd.arg("--no-optional-locks").arg("-C").arg(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8(out.stdout).ok())?
}

pub fn status(root: &Path) -> String { run(root, &["status", "--porcelain=v1", "-z", "--branch", "--untracked-files=all"]).unwrap_or_default() }

pub fn branch(status: &str) -> Option<&str> { status.split('\0').next()?.strip_prefix("## ")?.split("...").next() }

/// (two letter state, path from the top of the repository)
pub fn entries(status: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut it = status.split('\0');
    while let Some(e) = it.next() {
        let (Some(code), Some(path)) = (e.get(..2), e.get(3..)) else { continue };
        if code == "##" { continue; }
        // a rename is followed by the old name
        if code.contains(['R', 'C']) { it.next(); }
        out.push((code, path));
    }
    out
}

pub fn head(root: &Path) -> String { run(root, &["rev-parse", "HEAD"]).unwrap_or_default() }

pub fn top(root: &Path) -> PathBuf { run(root, &["rev-parse", "--show-toplevel"]).map_or(root.into(), |s| s.trim_end().into()) }

/// The file as in the last commit. None when it is not in it.
pub fn committed(file: &Path) -> Option<String> {
    let name = format!("HEAD:./{}", file.file_name()?.to_str()?);
    run(file.parent()?, &["show", &name])
}

/// Saved changes of a file since the last commit.
pub fn diff(top: &Path, file: &Path) -> Option<String> {
    run(top, &["diff", "--no-color", "--no-ext-diff", "HEAD", "--", file.to_str()?])
}

/// Changed blocks as (old start, old length, new start, new length). Myers' algorithm.
pub fn hunks(a: &[u64], b: &[u64]) -> Vec<(usize, usize, usize, usize)> {
    let p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let s = a[p..].iter().rev().zip(b[p..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[p..a.len() - s], &b[p..b.len() - s]);
    let (n, m) = (a.len() as isize, b.len() as isize);
    if n == 0 && m == 0 { return Vec::new(); }
    let all = vec![(p, a.len(), p, b.len())];
    if n == 0 || m == 0 { return all; }
    // very different texts count as one block
    let max = (n + m).min(1000);
    let at = |k: isize| (k + max + 1) as usize;
    let mut v = vec![0isize; 2 * max as usize + 3];
    let mut trace = Vec::new();
    let down = |v: &[isize], k: isize, d: isize| k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]);
    let found = 'search: {
        for d in 0..=max {
            trace.push(v.clone());
            for k in (-d..=d).step_by(2) {
                let mut x = if down(&v, k, d) { v[at(k + 1)] } else { v[at(k - 1)] + 1 };
                while x < n && x - k < m && a[x as usize] == b[(x - k) as usize] { x += 1; }
                v[at(k)] = x;
                if x >= n && x - k >= m { break 'search Some(d); }
            }
        }
        None
    };
    let Some(found) = found else { return all };
    let (mut x, mut y) = (n, m);
    let mut edits = Vec::new();
    for d in (1..=found).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let insert = down(v, k, d);
        let pk = if insert { k + 1 } else { k - 1 };
        (x, y) = (v[at(pk)], v[at(pk)] - pk);
        edits.push((insert, x as usize, y as usize));
    }
    let mut out: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (insert, x, y) in edits.into_iter().rev() {
        let (x, y) = (x + p, y + p);
        if out.last().is_none_or(|h| (h.0 + h.1, h.2 + h.3) != (x, y)) { out.push((x, 0, y, 0)); }
        if let Some(h) = out.last_mut() { if insert { h.3 += 1; } else { h.1 += 1; } }
    }
    out
}

pub fn hashes(text: &ropey::Rope) -> Vec<u64> { text.lines().map(|l| crate::doc::hash(l.to_string().trim_end_matches(['\r', '\n']))).collect() }

pub const ADDED: u8 = 1;
pub const CHANGED: u8 = 2;
pub const REMOVED: u8 = 3;

/// Gutter marks of one document against the last commit.
#[derive(Default)]
pub struct Marks { base: Option<Vec<u64>>, done: Option<ropey::Rope>, pub loaded: bool, pub lines: HashMap<usize, u8> }

impl Marks {
    pub fn set_base(&mut self, text: Option<String>) {
        self.loaded = true;
        let base = text.map(|t| hashes(&ropey::Rope::from_str(&t)));
        if base != self.base { self.base = base; self.done = None; self.lines.clear(); }
    }
    /// Compares again after an edit.
    pub fn update(&mut self, text: &ropey::Rope) {
        let Some(base) = &self.base else { return };
        // the first test is instant, the second reads both texts
        if self.done.as_ref().is_some_and(|d| d.is_instance(text) || d == text) { return; }
        self.done = Some(text.clone()); // rope clones are cheap
        self.lines.clear();
        for (_, old, start, new) in hunks(base, &hashes(text)) {
            if new == 0 { self.lines.insert(start.min(text.len_lines() - 1), REMOVED); }
            for j in 0..new { self.lines.insert(start + j, if j < old { CHANGED } else { ADDED }); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diffs_and_reads_status() {
        assert_eq!(hunks(&[1, 2, 3], &[1, 2, 3]), vec![]);
        assert_eq!(hunks(&[1, 2, 3], &[1, 9, 3]), vec![(1, 1, 1, 1)]);
        assert_eq!(hunks(&[1, 2, 3, 4], &[0, 1, 2, 4]), vec![(0, 0, 0, 1), (2, 1, 3, 0)]);
        assert_eq!(hunks(&[], &[1]), vec![(0, 0, 0, 1)]);
        let s = "## main...origin/main\0 M a b.rs\0R  new\0old\0?? x\0";
        assert_eq!(branch(s), Some("main"));
        assert_eq!(entries(s), vec![(" M", "a b.rs"), ("R ", "new"), ("??", "x")]);
    }
    #[test]
    fn reads_a_real_repository() {
        let dir = std::env::temp_dir().join(format!("piotr-git-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "one\ntwo\n").unwrap();
        for args in [&["init", "-q"][..], &["add", "."], &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x"]] { run(&dir, args).unwrap(); }
        let mut m = Marks::default();
        m.set_base(committed(&file));
        m.update(&ropey::Rope::from_str("one\r\n2!!\r\nnew\r\n"));
        assert_eq!((m.lines.get(&0), m.lines.get(&1), m.lines.get(&2)), (None, Some(&CHANGED), Some(&ADDED)));
        std::fs::write(&file, "one\n2\n").unwrap();
        assert_eq!(entries(&status(&dir)), vec![(" M", "a.txt")]);
        assert!(diff(&top(&dir), &file).unwrap().contains("+2"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
