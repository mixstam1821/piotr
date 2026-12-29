//! Named sessions: the folder, open files, cursor positions and terminals, to continue later.
//! Running programs and terminal output cannot be saved.
use crate::{doc::Doc, tabs, App};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn dir() -> PathBuf { crate::home().join(".piotr_sessions") }

/// A name that is safe as a file name on every system.
pub fn clean(name: &str) -> String {
    name.trim().trim_start_matches('.').chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).take(80).collect()
}

fn file(name: &str) -> PathBuf { dir().join(format!("{name}.json")) }

pub fn list() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned())).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

pub fn delete(name: &str) -> std::io::Result<()> { std::fs::remove_file(file(name)) }

impl App {
    fn session_text(&self) -> String {
        let files: Vec<Value> = self.docs.iter().filter_map(|d| {
            let path = d.path.as_ref()?;
            let line = d.text.char_to_line(d.cur.min(d.text.len_chars()));
            Some(json!({
                "path": path, "line": line, "column": d.cur.saturating_sub(d.text.line_to_char(line)), "pane": d.pane,
                "color": d.color.map(|c| [c.r(), c.g(), c.b()]), "bookmarks": d.marks,
            }))
        }).collect();
        let shown = |pane| self.shown(pane).and_then(|i| self.docs[i].path.clone());
        json!({
            "folder": self.folder_open().then(|| self.root.clone()), "files": files,
            "active": self.docs[self.at].path, "shown": [shown(0), shown(1)],
            "split": self.split, "vertical": self.panes.vertical,
            "terminals": self.terms.folders(), "show_terminal": self.show_term,
        }).to_string()
    }

    /// Saves under a new name, and keeps saving there.
    pub fn save_session_as(&mut self, name: &str) {
        let name = clean(name);
        if name.is_empty() { return; }
        self.session = Some(name);
        self.session_saved.clear();
        self.status = match self.autosave_session() { Ok(()) => format!("Session saved: {}", self.session.as_deref().unwrap_or_default()), Err(e) => format!("Cannot save the session: {e}") };
    }

    /// Writes the session in use, when something in it changed.
    pub fn autosave_session(&mut self) -> std::io::Result<()> {
        let Some(name) = &self.session else { return Ok(()) };
        let text = self.session_text();
        if text == self.session_saved { return Ok(()); }
        std::fs::create_dir_all(dir())?;
        crate::files::safe_write(&file(name), |w| w.write_all(text.as_bytes()))?;
        self.session_saved = text;
        Ok(())
    }

    /// Saves the session in use and stops using it.
    pub fn leave_session(&mut self) -> bool {
        if let Err(e) = self.autosave_session() { self.status = format!("Cannot save the session: {e}"); return false; }
        self.session = None;
        self.session_saved.clear();
        true
    }

    /// Closes every tab that has nothing unsaved.
    fn close_saved_tabs(&mut self) {
        self.docs.retain(|d| d.dirty);
        if self.docs.is_empty() { self.docs.push(Doc::default()); }
        for d in &mut self.docs { d.pane = 0; d.diff.clear(); }
        self.at = 0;
        self.docs[0].focus = true;
        (self.split, self.preview, self.table, self.compare, self.closing, self.conflict) = (false, false, false, None, None, None);
        self.panes.shown = [None, None];
        self.back.clear();
        self.forward.clear();
    }

    pub fn close_folder(&mut self) {
        if !self.leave_session() { return; }
        self.close_saved_tabs();
        self.root = PathBuf::new();
        self.index.items.clear();
        self.files.clear();
        self.git.clear();
        self.git_head.clear();
        self.git_stale = true;
        let kept = self.docs.iter().filter(|d| d.dirty).count();
        self.status = if kept == 0 { "Folder closed".into() } else { format!("Folder closed. {kept} unsaved tabs stay open") };
    }

    pub fn open_session(&mut self, name: &str, ctx: &eframe::egui::Context) {
        if self.docs.iter().any(|d| d.dirty) { self.status = "Save or close your unsaved files before opening a session".into(); return; }
        // read it first: nothing is closed when it cannot be read
        let value = match std::fs::read(file(name)).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())) {
            Ok(v) => v,
            Err(e) => { self.status = format!("Cannot open the session: {e}"); return; }
        };
        if !self.leave_session() { return; }
        self.close_saved_tabs();
        self.terms = Default::default();
        self.index.items.clear();
        self.files.clear();
        self.git.clear();
        self.git_head.clear();
        self.git_stale = true;
        self.root = value["folder"].as_str().map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_default();

        let path = |v: &Value| v.as_str().map(PathBuf::from);
        let mut missing = 0;
        for f in value["files"].as_array().into_iter().flatten() {
            let Some(p) = path(&f["path"]) else { continue };
            if !p.is_file() { missing += 1; continue; }
            self.open(p.clone());
            let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(p.as_path())) else { missing += 1; continue };
            let d = &mut self.docs[i];
            let number = |v: &Value| v.as_u64().unwrap_or(0) as usize;
            let line = number(&f["line"]).min(d.text.len_lines() - 1);
            d.goto(line);
            d.cur += number(&f["column"]).min(d.len(line));
            d.anchor = d.cur;
            d.marks = f["bookmarks"].as_array().into_iter().flatten().map(number).filter(|&l| l < d.text.len_lines()).collect();
            d.color = serde_json::from_value::<[u8; 3]>(f["color"].clone()).ok().map(|[r, g, b]| tabs::rgb((r as u32) << 16 | (g as u32) << 8 | b as u32));
            d.pane = (number(&f["pane"]) as u8).min(1);
            self.label_remote(i);
        }
        let find = |app: &App, v: &Value| path(v).and_then(|p| app.docs.iter().position(|d| d.path.as_deref() == Some(p.as_path())));
        self.split = value["split"].as_bool().unwrap_or(false) && self.docs.iter().any(|d| d.pane == 1) && self.docs.iter().any(|d| d.pane == 0);
        if !self.split { for d in &mut self.docs { d.pane = 0; } }
        self.panes.vertical = value["vertical"].as_bool().unwrap_or(true);
        for pane in 0..2 { self.panes.shown[pane] = find(self, &value["shown"][pane]).map(|i| self.docs[i].id); }
        self.at = find(self, &value["active"]).unwrap_or(0);
        self.docs[self.at].focus = true;

        for folder in value["terminals"].as_array().into_iter().flatten().filter_map(path) {
            let folder = if folder.is_dir() { folder } else { self.work_dir() };
            self.terms.add(ctx, Path::new(&folder));
        }
        self.show_term = value["show_terminal"].as_bool().unwrap_or(false) && !self.terms.is_empty();
        // typing goes to the editor, not to a terminal
        self.terms.blur();
        self.session = Some(name.into());
        self.session_saved.clear();
        self.status = if missing == 0 { format!("Session opened: {name}") } else { format!("Session opened: {name}. {missing} files no longer exist") };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_are_safe_files() {
        assert_eq!(super::clean("  ../a/b:c  "), "_a_b_c");
        assert_eq!(super::clean("..."), "");
        assert_eq!(super::clean("Δοκιμή 1"), "Δοκιμή 1");
    }
}
