//! Editing files on another computer with the system's `ssh`. Nothing here runs unless a remote file is opened.
//!
//! A remote file is a local copy in ~/.piotr_remote. Saving writes the copy first, then uploads it:
//! into a temporary file, which replaces the original only when it arrived complete. When that fails,
//! or the original was changed by someone else, your text is kept under another name.
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;

const MAX_BYTES: usize = 50_000_000;

#[derive(Clone)]
pub struct File { pub host: String, pub path: String, /// checksum of the version on the server that the copy came from
    base: u32 }

pub enum Event {
    Opened(PathBuf),
    Saved(PathBuf),
    /// the message, and the file that needs attention
    Failed(Option<PathBuf>, String),
}

enum Done { Opened(PathBuf, File, io::Result<Vec<u8>>), Saved(PathBuf, Vec<u8>, io::Result<String>) }

#[derive(Default)]
pub struct Remotes {
    pub files: HashMap<PathBuf, File>,
    busy: HashSet<PathBuf>, again: HashSet<PathBuf>,
    channel: Option<(mpsc::Sender<Done>, mpsc::Receiver<Done>)>,
    pub dir: PathBuf,
}

/// The checksum that the `cksum` program prints.
pub fn cksum(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = (i as u32) << 24;
        for _ in 0..8 { c = if c & 0x8000_0000 != 0 { (c << 1) ^ 0x04C1_1DB7 } else { c << 1 }; }
        *slot = c;
    }
    let step = |c: u32, b: u8| (c << 8) ^ table[((c >> 24) as u8 ^ b) as usize];
    let mut c = data.iter().fold(0, |c, &b| step(c, b));
    let mut n = data.len();
    while n > 0 { c = step(c, n as u8); n >>= 8; }
    !c
}

/// "user@host:/path/file" or "host:file". One letter before the colon is a Windows drive.
pub fn parse(address: &str) -> Option<(String, String)> {
    let (host, path) = address.trim().split_once(':')?;
    let bad = host.len() < 2 || host.starts_with('-') || host.contains(|c: char| c.is_whitespace() || c == '/' || c == '\\');
    // paths start in the home folder, so "~/" is not needed
    let path = path.strip_prefix("~/").unwrap_or(path);
    (!bad && !path.is_empty() && !path.ends_with('/')).then(|| (host.into(), path.into()))
}

fn quote(s: &str) -> String { format!("'{}'", s.replace('\'', "'\\''")) }

/// The script that puts standard input into `path`. It prints OK, or CONFLICT and where the text went.
fn upload_script(path: &str, len: usize, base: u32, stamp: u64) -> String {
    let path = if path.starts_with('-') { format!("./{path}") } else { path.into() };
    format!(r#"f={f}
[ -L "$f" ] && f=$(readlink -f "$f")
if [ -e "$f" ] && [ ! -w "$f" ]; then echo "the file is read-only" >&2; exit 1; fi
t="$f.piotr-tmp-$$"
if [ -e "$f" ]; then cp -p "$f" "$t" || exit 1; fi
cat > "$t" || {{ rm -f "$t"; exit 1; }}
[ "$(wc -c < "$t")" -eq {len} ] || {{ rm -f "$t"; echo "incomplete transfer" >&2; exit 1; }}
if [ -e "$f" ] && [ "$(cksum < "$f" | cut -d' ' -f1)" != {base} ]; then
  c="$f.piotr-conflict-{stamp}"; mv -f "$t" "$c" && echo "CONFLICT $c"
else
  mv -f "$t" "$f" && echo OK
fi"#, f = quote(&path))
}

fn ssh(host: &str, script: &str, input: &[u8]) -> io::Result<Vec<u8>> {
    let mut cmd = Command::new("ssh");
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    // never ask for a password (there is nowhere to type it), and notice a dead connection in seconds
    cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3", "--", host])
        .arg(format!("sh -c {}", quote(script))).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut stdin = child.stdin.take().expect("piped");
    let data = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&data));
    let out = child.wait_with_output()?;
    let sent = writer.join().map_err(|_| io::Error::other("upload stopped"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(io::Error::other(if why.is_empty() { format!("ssh ended with {}", out.status) } else { why }));
    }
    sent?;
    Ok(out.stdout)
}

fn now() -> u64 { std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs()) }

impl Remotes {
    pub fn new(dir: PathBuf) -> Self {
        let mut r = Remotes { dir, ..Default::default() };
        let list = std::fs::read(r.dir.join("index.json")).ok().and_then(|b| serde_json::from_slice::<Vec<serde_json::Value>>(&b).ok());
        for v in list.into_iter().flatten() {
            let (Some(local), Some(host), Some(path), Some(base)) = (v["local"].as_str(), v["host"].as_str(), v["path"].as_str(), v["base"].as_u64()) else { continue };
            r.files.insert(local.into(), File { host: host.into(), path: path.into(), base: base as u32 });
        }
        r
    }

    fn remember(&self) {
        let list: Vec<_> = self.files.iter().map(|(local, f)| serde_json::json!({ "local": local, "host": f.host, "path": f.path, "base": f.base })).collect();
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(data) = serde_json::to_vec(&list) { let _ = crate::files::safe_write(&self.dir.join("index.json"), |w| w.write_all(&data)); }
    }

    /// The local copy differs from what the server is known to have.
    pub fn unsent(&self, local: &Path) -> bool {
        self.files.get(local).is_some_and(|f| std::fs::read(local).is_ok_and(|b| cksum(&b) != f.base))
    }

    /// Keeps a text under a new name that nothing overwrites.
    pub fn keep(&self, local: &Path, data: &[u8]) -> io::Result<PathBuf> {
        let dir = self.dir.join("recovery");
        std::fs::create_dir_all(&dir)?;
        let name = local.file_name().unwrap_or_default().to_string_lossy();
        let (stem, ext) = name.rsplit_once('.').map_or((name.as_ref(), String::new()), |(s, e)| (s, format!(".{e}")));
        let (at, mut n) = (now(), 0);
        let mut to = dir.join(format!("{stem}.{at}{ext}"));
        while to.exists() { n += 1; to = dir.join(format!("{stem}.{at}-{n}{ext}")); }
        std::fs::write(&to, data)?;
        Ok(to)
    }

    fn sender(&mut self) -> mpsc::Sender<Done> { self.channel.get_or_insert_with(mpsc::channel).0.clone() }

    /// Downloads a file in the background.
    pub fn open(&mut self, host: String, path: String, ctx: &eframe::egui::Context) {
        let mut h = DefaultHasher::new();
        (&host, &path).hash(&mut h);
        let local = self.dir.join(format!("{:016x}", h.finish())).join(path.rsplit('/').next().unwrap_or("file").replace([':', '*', '?', '"', '<', '>', '|', '\\'], "_"));
        let (tx, ctx) = (self.sender(), ctx.clone());
        std::thread::spawn(move || {
            let p = if path.starts_with('-') { format!("./{path}") } else { path.clone() };
            let data = ssh(&host, &format!("[ -f {q} ] || {{ echo 'no such file' >&2; exit 1; }}; cat {q}", q = quote(&p)), &[]);
            let _ = tx.send(Done::Opened(local, File { host, path, base: 0 }, data));
            ctx.request_repaint();
        });
    }

    /// Uploads the local copy. A save during an upload is sent after it.
    pub fn upload(&mut self, local: &Path, ctx: &eframe::egui::Context) {
        let Some(f) = self.files.get(local).cloned() else { return };
        if !self.busy.insert(local.into()) { self.again.insert(local.into()); return; }
        let (tx, ctx, local) = (self.sender(), ctx.clone(), local.to_path_buf());
        std::thread::spawn(move || {
            let (data, result) = match std::fs::read(&local) {
                Ok(data) => {
                    let script = upload_script(&f.path, data.len(), f.base, now());
                    let result = ssh(&f.host, &script, &data).map(|o| String::from_utf8_lossy(&o).trim().to_string());
                    (data, result)
                }
                Err(e) => (Vec::new(), Err(e)),
            };
            let _ = tx.send(Done::Saved(local, data, result));
            ctx.request_repaint();
        });
    }

    pub fn busy(&self) -> usize { self.busy.len() }

    /// Finished transfers. `edited` tells whether a copy has changes that are only in the editor.
    pub fn poll(&mut self, edited: impl Fn(&Path) -> bool, ctx: &eframe::egui::Context) -> Vec<Event> {
        let done: Vec<Done> = self.channel.as_ref().map(|c| c.1.try_iter().collect()).unwrap_or_default();
        let mut out = Vec::new();
        for d in done {
            match d {
                Done::Opened(_, f, Err(e)) => out.push(Event::Failed(None, format!("Cannot open {}:{}: {e}", f.host, f.path))),
                Done::Opened(local, mut f, Ok(data)) => {
                    if data.len() > MAX_BYTES || std::str::from_utf8(&data).is_err() {
                        out.push(Event::Failed(None, "Remote file is too large or not UTF-8 text".into()));
                        continue;
                    }
                    if edited(&local) { out.push(Event::Opened(local)); continue; }
                    // never write over changes that did not reach the server
                    if self.unsent(&local) {
                        match std::fs::read(&local).and_then(|old| self.keep(&local, &old)) {
                            Ok(to) => out.push(Event::Failed(None, format!("Your changes that were not uploaded are kept in {}", to.display()))),
                            Err(e) => { out.push(Event::Failed(None, format!("Cannot keep your unsent changes, so nothing was replaced: {e}"))); continue; }
                        }
                    }
                    f.base = cksum(&data);
                    let written = std::fs::create_dir_all(local.parent().unwrap_or(&self.dir)).and_then(|_| crate::files::safe_write(&local, |w| w.write_all(&data)));
                    match written {
                        Ok(()) => { self.files.insert(local.clone(), f); self.remember(); out.push(Event::Opened(local)); }
                        Err(e) => out.push(Event::Failed(None, e.to_string())),
                    }
                }
                Done::Saved(local, data, result) => {
                    self.busy.remove(&local);
                    let ok = matches!(&result, Ok(s) if s == "OK");
                    if ok {
                        if let Some(f) = self.files.get_mut(&local) { f.base = cksum(&data); }
                        self.remember();
                        out.push(Event::Saved(local.clone()));
                        if self.again.remove(&local) { self.upload(&local, ctx); }
                        continue;
                    }
                    self.again.remove(&local);
                    let kept = self.keep(&local, &data).map_or_else(|e| format!("could not write a recovery copy ({e})"), |p| format!("copy kept in {}", p.display()));
                    let why = match result {
                        Ok(s) => match s.strip_prefix("CONFLICT ") {
                            Some(there) => format!("The file on the server was changed by someone else. Yours is there as {there}"),
                            None => format!("Upload failed: unexpected answer {s}"),
                        },
                        Err(e) => format!("Upload failed: {e}. Press Ctrl+S to try again"),
                    };
                    out.push(Event::Failed(Some(local), format!("{why}; {kept}")));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_addresses() {
        assert_eq!(parse("me@box:/etc/a b"), Some(("me@box".into(), "/etc/a b".into())));
        assert_eq!(parse("box:~/x.py"), Some(("box".into(), "x.py".into())));
        for bad in ["C:\\x", "-oProxyCommand=x:y", "box:", "a b:c", "box:/dir/", "plain"] { assert_eq!(parse(bad), None, "{bad}"); }
    }
    /// The upload script, run by the local shell: complete, cut off and conflicting transfers.
    #[cfg(target_os = "linux")]
    #[test]
    fn upload_never_damages_the_file() {
        let dir = std::env::temp_dir().join(format!("piotr-up-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a 'b'.txt");
        std::fs::write(&file, "old\n").unwrap();
        let run = |script: String, input: &[u8]| {
            let mut c = Command::new("sh").arg("-c").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
            c.stdin.take().unwrap().write_all(input).unwrap();
            let o = c.wait_with_output().unwrap();
            (o.status.success(), String::from_utf8(o.stdout).unwrap())
        };
        let path = file.to_str().unwrap();
        // the connection drops half way: the original stays
        assert!(!run(upload_script(path, 100, cksum(b"old\n"), 1), b"half").0);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "old\n");
        assert_eq!(run(upload_script(path, 4, cksum(b"old\n"), 1), b"new\n").1, "OK\n");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new\n");
        // someone else changed it: ours goes next to it
        assert!(run(upload_script(path, 5, cksum(b"old\n"), 7), b"mine\n").1.starts_with("CONFLICT "));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new\n");
        assert_eq!(std::fs::read_to_string(format!("{path}.piotr-conflict-7")).unwrap(), "mine\n");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
