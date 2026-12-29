//! A small Language Server Protocol client. Nothing here runs unless "lsp": {"enabled": true} is set.
//! Each server is one child process with a reader and a writer thread, so the window never waits for it.
use eframe::egui;
use ropey::Rope;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MAX_BYTES: usize = 2_000_000; // larger files are not sent to a server
const PAUSE: Duration = Duration::from_millis(400); // wait for a pause in typing

#[derive(Clone, Default, PartialEq)]
pub struct Cfg {
    pub enabled: bool, pub diagnostics: bool, pub completion: bool, pub hover: bool, pub definition: bool,
    /// file extension to the command and its arguments
    pub servers: HashMap<String, Vec<String>>,
}

/// Positions are (line, UTF-16 column), as in the protocol.
pub struct Diag { pub from: (usize, usize), pub to: (usize, usize), pub severity: u8, pub message: String }

#[derive(Clone, Copy, PartialEq)]
pub enum Ask { Completion, Hover, Definition }

pub enum Reply { Completion(Vec<String>), Hover(String), Definition(PathBuf, usize, usize), Nothing(Ask) }

/// What the editor knows about one open file.
pub struct Open<'a> { pub path: &'a Path, pub text: &'a Rope, pub rev: u64 }

struct Sent { version: i64, key: (u64, usize), changed: Option<((u64, usize), Instant)> }

struct Server {
    child: Child, tx: mpsc::Sender<Value>, rx: mpsc::Receiver<Value>,
    ready: bool, open: HashMap<PathBuf, Sent>, next: i64,
    pending: Option<(i64, Ask)>, ext: String,
}

impl Drop for Server {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

#[derive(Default)]
pub struct Lsp {
    pub cfg: Cfg,
    servers: HashMap<Vec<String>, Option<Server>>,
    pub diagnostics: HashMap<PathBuf, Vec<Diag>>,
}

pub fn uri(p: &Path) -> String {
    let mut s = p.to_string_lossy().replace('\\', "/");
    if !s.starts_with('/') { s.insert(0, '/'); }
    let mut out = String::from("file://");
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~:".contains(&b) { out.push(b as char); } else { out += &format!("%{b:02X}"); }
    }
    out
}

pub fn path_of(uri: &str) -> Option<PathBuf> {
    let s = uri.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let hex = (s[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match hex { Some(b) => { out.push(b); i += 3; } None => { out.push(s[i]); i += 1; } }
    }
    let mut s = String::from_utf8(out).ok()?;
    // "/C:/x" is "C:\x" on Windows
    if cfg!(windows) { if s.as_bytes().get(2) == Some(&b':') { s.remove(0); } s = s.replace('/', "\\"); }
    Some(s.into())
}

/// Character index to protocol position.
pub fn position(text: &Rope, at: usize) -> (usize, usize) {
    let line = text.char_to_line(at);
    (line, text.char_to_utf16_cu(at) - text.char_to_utf16_cu(text.line_to_char(line)))
}

/// Protocol position to character index, kept inside the text.
pub fn index(text: &Rope, (line, col): (usize, usize)) -> usize {
    if line >= text.len_lines() { return text.len_chars(); }
    let start = text.char_to_utf16_cu(text.line_to_char(line));
    text.utf16_cu_to_char((start + col).min(text.len_utf16_cu()))
}

fn frame(w: &mut impl Write, v: &Value) -> std::io::Result<()> {
    let body = v.to_string();
    write!(w, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    w.flush()
}

fn read_frame(r: &mut impl BufRead) -> Option<Value> {
    let mut len = 0;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 { return None; }
        let line = line.trim();
        if line.is_empty() { break; }
        if let Some(n) = line.strip_prefix("Content-Length:") { len = n.trim().parse::<usize>().ok()?; }
    }
    if len == 0 || len > 64_000_000 { return None; }
    let mut body = vec![0; len];
    r.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

impl Server {
    fn start(command: &[String], ext: &str, root: &Path, ctx: &egui::Context) -> std::io::Result<Self> {
        let mut cmd = Command::new(&command[0]);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        let mut child = cmd.args(&command[1..]).current_dir(root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let (mut stdin, stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
        let (tx, out) = mpsc::channel::<Value>();
        std::thread::spawn(move || for v in out { if frame(&mut stdin, &v).is_err() { break; } });
        let (got, rx) = mpsc::channel();
        let (answer, ctx) = (tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut r = BufReader::new(stdout);
            while let Some(v) = read_frame(&mut r) {
                let method = v["method"].as_str();
                // requests from the server must be answered, or some servers stop
                if let (Some(m), false) = (method, v["id"].is_null()) {
                    let result = if m == "workspace/configuration" { Value::Array(vec![Value::Null; v["params"]["items"].as_array().map_or(0, Vec::len)]) } else { Value::Null };
                    let _ = answer.send(json!({ "jsonrpc": "2.0", "id": v["id"], "result": result }));
                } else if method.is_none_or(|m| m == "textDocument/publishDiagnostics") {
                    if got.send(v).is_err() { break; }
                    ctx.request_repaint();
                }
            }
            ctx.request_repaint();
        });
        let _ = tx.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "processId": std::process::id(), "rootUri": uri(root),
            "workspaceFolders": [{ "uri": uri(root), "name": "project" }],
            "capabilities": { "textDocument": {
                "publishDiagnostics": {},
                "completion": { "completionItem": { "snippetSupport": false } },
                "hover": { "contentFormat": ["plaintext", "markdown"] },
                "definition": {} } } } }));
        Ok(Server { child, tx, rx, ready: false, open: HashMap::new(), next: 2, pending: None, ext: ext.into() })
    }

    fn notify(&self, method: &str, params: Value) { let _ = self.tx.send(json!({ "jsonrpc": "2.0", "method": method, "params": params })); }

    /// Opens the file or sends its new text. `now` skips the typing pause.
    fn sync(&mut self, d: &Open, now: bool) -> Option<Duration> {
        let key = (d.rev, d.text.len_bytes());
        let id = uri(d.path);
        let Some(s) = self.open.get_mut(d.path) else {
            let language = match self.ext.as_str() { "rs" => "rust", "py" => "python", "js" => "javascript", "ts" => "typescript", "h" => "c", "cc" | "hpp" => "cpp", "sh" => "shellscript", "f90" => "fortran", e => e }.to_string();
            self.open.insert(d.path.into(), Sent { version: 1, key, changed: None });
            self.notify("textDocument/didOpen", json!({ "textDocument": { "uri": id, "languageId": language, "version": 1, "text": d.text.to_string() } }));
            return None;
        };
        if s.key == key { s.changed = None; return None; }
        let since = match s.changed { Some((k, t)) if k == key => t, _ => { let t = Instant::now(); s.changed = Some((key, t)); t } };
        if !now && since.elapsed() < PAUSE { return Some(PAUSE - since.elapsed()); }
        s.version += 1;
        (s.key, s.changed) = (key, None);
        let version = s.version;
        self.notify("textDocument/didChange", json!({ "textDocument": { "uri": id, "version": version }, "contentChanges": [{ "text": d.text.to_string() }] }));
        // many servers check the file again only when told that it was saved
        None
    }
}

fn diags(list: &Value) -> Vec<Diag> {
    let at = |p: &Value| (p["line"].as_u64().unwrap_or(0) as usize, p["character"].as_u64().unwrap_or(0) as usize);
    list.as_array().into_iter().flatten().take(500).map(|d| Diag {
        from: at(&d["range"]["start"]), to: at(&d["range"]["end"]),
        severity: d["severity"].as_u64().unwrap_or(1) as u8,
        message: d["message"].as_str().unwrap_or("").chars().take(600).collect(),
    }).collect()
}

/// The text of a hover result, which comes in several shapes.
fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(plain).collect::<Vec<_>>().join("\n"),
        Value::Object(o) => o.get("value").map(plain).unwrap_or_default(),
        _ => String::new(),
    }
}

fn reply(ask: Ask, result: &Value) -> Reply {
    match ask {
        Ask::Completion => {
            let items = result.get("items").unwrap_or(result);
            let mut all: Vec<(&str, String)> = items.as_array().into_iter().flatten().filter_map(|i| {
                let word = i["textEdit"]["newText"].as_str().or(i["insertText"].as_str()).or(i["label"].as_str())?;
                // only the name: servers may add arguments or snippet marks
                let word: String = word.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '!').collect();
                (!word.is_empty()).then(|| (i["sortText"].as_str().or(i["label"].as_str()).unwrap_or(""), word))
            }).collect();
            all.sort_by(|a, b| a.0.cmp(b.0));
            Reply::Completion(all.into_iter().map(|x| x.1).collect())
        }
        Ask::Hover => {
            let text: String = plain(&result["contents"]).lines().filter(|l| !l.starts_with("```")).take(30).collect::<Vec<_>>().join("\n").chars().take(2000).collect();
            if text.trim().is_empty() { Reply::Nothing(ask) } else { Reply::Hover(text.trim().into()) }
        }
        Ask::Definition => {
            let first = result.as_array().and_then(|a| a.first()).unwrap_or(result);
            let id = first["uri"].as_str().or(first["targetUri"].as_str());
            let start = if first["range"].is_null() { &first["targetSelectionRange"]["start"] } else { &first["range"]["start"] };
            match id.and_then(path_of) {
                Some(p) => Reply::Definition(p, start["line"].as_u64().unwrap_or(0) as usize, start["character"].as_u64().unwrap_or(0) as usize),
                None => Reply::Nothing(ask),
            }
        }
    }
}

fn extension(p: &Path) -> String { p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase() }

impl Lsp {
    /// New settings. Running servers stop when they are no longer wanted.
    pub fn configure(&mut self, cfg: Cfg) {
        if cfg == self.cfg { return; }
        self.stop();
        self.cfg = cfg;
    }
    pub fn stop(&mut self) { self.servers.clear(); self.diagnostics.clear(); }

    fn server(&mut self, path: &Path) -> Option<&mut Server> {
        let command = self.cfg.servers.get(&extension(path))?;
        self.servers.get_mut(command)?.as_mut()
    }

    /// Call once per frame: starts servers, sends changes and collects answers.
    pub fn update(&mut self, docs: &[Open], root: &Path, ctx: &egui::Context, status: &mut String) -> Option<Reply> {
        if !self.cfg.enabled { return None; }
        for d in docs {
            if d.text.len_bytes() > MAX_BYTES { continue; }
            let ext = extension(d.path);
            let Some(command) = self.cfg.servers.get(&ext).filter(|c| !c.is_empty()) else { continue };
            if self.servers.contains_key(command) { continue; }
            // a server that failed stays as None, so it is not started again and again
            let server = match Server::start(command, &ext, root, ctx) {
                Ok(s) => Some(s),
                Err(e) => { *status = format!("LSP: cannot start {}: {e}", command[0]); None }
            };
            self.servers.insert(command.clone(), server);
        }
        let mut answer = None;
        for (command, slot) in &mut self.servers {
            let Some(s) = slot else { continue };
            loop {
                let v = match s.rx.try_recv() {
                    Ok(v) => v,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => { *status = format!("LSP: {} stopped", command[0]); *slot = None; break; }
                };
                if v["method"] == "textDocument/publishDiagnostics" {
                    if let (true, Some(p)) = (self.cfg.diagnostics, v["params"]["uri"].as_str().and_then(path_of)) { self.diagnostics.insert(p, diags(&v["params"]["diagnostics"])); }
                } else if v["id"] == 1 && !s.ready {
                    s.ready = true;
                    s.notify("initialized", json!({}));
                    ctx.request_repaint();
                } else if let Some((id, ask)) = s.pending {
                    if v["id"] == id { s.pending = None; answer = Some(reply(ask, &v["result"])); }
                }
            }
            let Some(s) = slot else { continue };
            if !s.ready { continue; }
            let mine: Vec<&Open> = docs.iter().filter(|d| d.text.len_bytes() <= MAX_BYTES && self.cfg.servers.get(&extension(d.path)) == Some(command)).collect();
            let gone: Vec<PathBuf> = s.open.keys().filter(|p| !mine.iter().any(|d| d.path == p.as_path())).cloned().collect();
            for p in gone {
                s.open.remove(&p);
                self.diagnostics.remove(&p);
                s.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri(&p) } }));
            }
            for d in mine { if let Some(wait) = s.sync(d, false) { ctx.request_repaint_after(wait); } }
        }
        answer
    }

    pub fn saved(&mut self, path: &Path) {
        if let Some(s) = self.server(path) { if s.open.contains_key(path) { s.notify("textDocument/didSave", json!({ "textDocument": { "uri": uri(path) } })); } }
    }

    /// Sends a question about a position. The answer arrives through `update`.
    pub fn ask(&mut self, ask: Ask, d: &Open, at: usize) -> bool {
        let on = self.cfg.enabled && match ask { Ask::Completion => self.cfg.completion, Ask::Hover => self.cfg.hover, Ask::Definition => self.cfg.definition };
        if !on || d.text.len_bytes() > MAX_BYTES { return false; }
        let (line, col) = position(d.text, at);
        let Some(s) = self.server(d.path).filter(|s| s.ready) else { return false };
        s.sync(d, true);
        let id = s.next;
        s.next += 1;
        s.pending = Some((id, ask));
        let method = match ask { Ask::Completion => "textDocument/completion", Ask::Hover => "textDocument/hover", Ask::Definition => "textDocument/definition" };
        let _ = s.tx.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": { "textDocument": { "uri": uri(d.path) }, "position": { "line": line, "character": col } } }));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions_and_uris() {
        let t = Rope::from_str("a\né😀x\n");
        assert_eq!(position(&t, 4), (1, 3));
        assert_eq!(index(&t, (1, 3)), 4);
        assert_eq!(index(&t, (9, 0)), t.len_chars());
        let p = Path::new(if cfg!(windows) { "C:\\a b\\é.rs" } else { "/a b/é.rs" });
        assert_eq!(path_of(&uri(p)).as_deref(), Some(p));
        let mut buf = Vec::new();
        frame(&mut buf, &json!({"id": 1})).unwrap();
        assert_eq!(read_frame(&mut &buf[..]).unwrap()["id"], 1);
    }
    /// Talks to a real server. Run with: cargo test -- --ignored (needs pylsp installed).
    #[test]
    #[ignore]
    fn talks_to_pylsp() {
        let dir = std::env::temp_dir().join(format!("piotr-lsp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.py");
        let text = Rope::from_str("def hello():\n    pass\n\nhel\nhello()\nundefined_name\n");
        std::fs::write(&file, text.to_string()).unwrap();
        let mut l = Lsp::default();
        l.configure(Cfg { enabled: true, diagnostics: true, completion: true, hover: true, definition: true, servers: [("py".to_string(), vec!["pylsp".to_string()])].into() });
        let ctx = egui::Context::default();
        let mut status = String::new();
        let doc = || [Open { path: &file, text: &text, rev: 0 }];
        let mut wait = |l: &mut Lsp, done: &dyn Fn(&Lsp, &Option<Reply>) -> bool| {
            for _ in 0..400 {
                let r = l.update(&doc(), &dir, &ctx, &mut status);
                if done(l, &r) { return r; }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("no answer: {status}");
        };
        wait(&mut l, &|l, _| l.diagnostics.get(&file).is_some_and(|d| !d.is_empty()));
        let at = |line: usize, col: usize| text.line_to_char(line) + col;
        assert!(l.ask(Ask::Completion, &doc()[0], at(3, 3)));
        assert!(matches!(wait(&mut l, &|_, r| r.is_some()), Some(Reply::Completion(c)) if c.iter().any(|w| w == "hello")));
        assert!(l.ask(Ask::Definition, &doc()[0], at(4, 2)));
        assert!(matches!(wait(&mut l, &|_, r| r.is_some()), Some(Reply::Definition(p, 0, _)) if p.file_name() == file.file_name()));
        assert!(l.ask(Ask::Hover, &doc()[0], at(4, 2)));
        assert!(matches!(wait(&mut l, &|_, r| r.is_some()), Some(Reply::Hover(_))));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
