//! Safe saving, changes made on disk by other programs, hot exit and jump history.
use crate::{config, doc, doc::Doc, App};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

/// Modification time and size, to notice changes made outside the editor.
pub type Stamp = Option<(u64, u64)>;

pub fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64, m.len()))
}

/// Writes a temporary file and renames it over the target, so a crash never leaves half a file.
/// Symlinks and permissions are kept.
pub fn safe_write(path: &Path, put: impl Fn(&mut dyn Write) -> io::Result<()>) -> io::Result<()> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let old = std::fs::metadata(&target).ok();
    if old.as_ref().is_some_and(|m| m.permissions().readonly()) { return Err(io::Error::new(io::ErrorKind::PermissionDenied, "The file is read-only")); }
    let save = |f: std::fs::File| -> io::Result<()> {
        let mut w = BufWriter::new(f);
        put(&mut w)?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()
    };
    let tmp = target.with_file_name(format!(".piotr-tmp-{}", std::process::id()));
    let f = match std::fs::File::create(&tmp) {
        Ok(f) => f,
        // a writable file in a folder that is not
        Err(e) if old.is_some() && e.kind() == io::ErrorKind::PermissionDenied => return save(std::fs::File::create(&target)?),
        Err(e) => return Err(e),
    };
    // renaming would break hard links or change the owner: then write in place
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Some(a), Ok(b)) = (&old, f.metadata()) {
            if a.nlink() > 1 || a.uid() != b.uid() || a.gid() != b.gid() {
                let _ = std::fs::remove_file(&tmp);
                return save(std::fs::File::create(&target)?);
            }
        }
    }
    let done = old.map_or(Ok(()), |m| f.set_permissions(m.permissions())).and_then(|_| save(f)).and_then(|_| std::fs::rename(&tmp, &target));
    if done.is_err() { let _ = std::fs::remove_file(&tmp); }
    done
}

fn backups() -> PathBuf {
    PathBuf::from(std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()).join(".piotr_backup")
}

/// Held while this editor runs. The system releases it on exit, also after a crash.
pub fn lock() -> Option<std::fs::File> {
    std::fs::create_dir_all(backups()).ok()?;
    let f = std::fs::File::create(backups().join(format!("{}.lock", std::process::id()))).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

/// Another running editor holds this lock file.
fn held(lock: &Path) -> bool {
    std::fs::File::options().read(true).write(true).open(lock).is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

/// A place to return to.
#[derive(Clone, PartialEq)]
pub struct Spot { id: doc::Id, path: Option<PathBuf>, cur: usize }

impl App {
    /// Writes all unsaved tabs, only when something changed.
    pub fn backup(&mut self) -> io::Result<()> {
        let dirty: Vec<&Doc> = self.docs.iter().filter(|d| d.dirty).collect();
        let key: Vec<_> = dirty.iter().map(|d| (d.id, d.rev, d.path.clone())).collect();
        if key == self.backed { return Ok(()); }
        let dir = backups();
        let file = dir.join(format!("{}.json", std::process::id()));
        if dirty.is_empty() {
            let _ = std::fs::remove_file(file);
        } else {
            std::fs::create_dir_all(&dir)?;
            #[cfg(unix)]
            std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            let list: Vec<_> = dirty.iter().map(|d| serde_json::json!({ "path": d.path, "text": d.text.to_string(), "disk": d.disk })).collect();
            let data = serde_json::to_vec(&list)?;
            safe_write(&file, |w| w.write_all(&data))?;
        }
        self.backed = key;
        Ok(())
    }

    /// Brings back the unsaved tabs of editors that are no longer running.
    pub fn restore(&mut self) {
        let mut used = Vec::new();
        for file in std::fs::read_dir(backups()).into_iter().flatten().flatten().map(|e| e.path()) {
            if file.extension().is_none_or(|e| e != "json") || held(&file.with_extension("lock")) { continue; }
            let Some(list) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Vec<serde_json::Value>>(&b).ok()) else { continue };
            for v in list {
                let Some(text) = v["text"].as_str() else { continue };
                let path = v["path"].as_str().map(PathBuf::from);
                let at = path.as_ref().and_then(|p| self.docs.iter().position(|d| d.path.as_ref() == Some(p) && !d.dirty)).unwrap_or_else(|| {
                    let d = path.clone().and_then(|p| Doc::open(p).ok()).unwrap_or_else(|| { let mut d = Doc::default(); d.path = path.clone(); d });
                    self.docs.push(d);
                    self.docs.len() - 1
                });
                let d = &mut self.docs[at];
                d.set_text(text);
                d.dirty = true;
                d.disk = serde_json::from_value(v["disk"].clone()).unwrap_or(None);
                self.at = at;
            }
            used.push(file);
        }
        if used.is_empty() { return; }
        // the empty starting tab is not needed
        if self.docs.len() > 1 && self.docs[0].path.is_none() && !self.docs[0].dirty { self.docs.remove(0); self.at = self.at.saturating_sub(1); }
        // old backups go only after the new one is written
        if self.backup().is_ok() {
            let own = backups().join(format!("{}.json", std::process::id()));
            for f in used { if f != own { let _ = std::fs::remove_file(f.with_extension("lock")); let _ = std::fs::remove_file(f); } }
        }
    }

    /// Reloads clean tabs that changed on disk, and asks about edited ones.
    pub fn check_disk(&mut self) {
        let mut changed = false;
        for i in 0..self.docs.len() {
            let d = &mut self.docs[i];
            let Some(p) = d.path.clone() else { continue };
            let now = stamp(&p);
            if now == d.disk { continue; }
            // deleted: the text stays in the tab as unsaved
            if now.is_none() { d.disk = None; d.dirty = true; changed = true; continue; }
            let Ok((text, enc)) = crate::encoding::read(&p, d.enc) else { d.disk = now; self.status = format!("{} changed and cannot be read as text", d.name()); continue };
            if d.text == text.as_str() { d.disk = now; d.dirty = false; d.mark_clean(); }
            else if !d.dirty { d.set_text(&text); d.enc = enc; d.disk = now; d.mark_clean(); self.status = format!("Reloaded {}", d.name()); }
            else { if self.conflict.is_none() { self.conflict = Some(d.id); } continue; }
            changed = true;
            if p == config::path() { self.reload = true; }
        }
        if changed { self.git_stale = true; }
    }

    /// The answer to "changed on disk".
    pub fn resolve(&mut self, id: doc::Id, take_disk: bool) {
        let Some(d) = self.docs.iter_mut().find(|d| d.id == id) else { return };
        let Some(p) = d.path.clone() else { return };
        d.disk = stamp(&p);
        if take_disk {
            match crate::encoding::read(&p, d.enc) {
                Ok((t, enc)) => { d.set_text(&t); d.enc = enc; d.mark_clean(); }
                Err(e) => self.status = e.to_string(),
            }
        }
    }

    fn here(&self) -> Spot { let d = &self.docs[self.at]; Spot { id: d.id, path: d.path.clone(), cur: d.cur } }

    /// Call before a jump.
    pub fn mark_jump(&mut self) {
        let s = self.here();
        if self.back.last() != Some(&s) { self.back.push(s); }
        if self.back.len() > 100 { self.back.remove(0); }
        self.forward.clear();
    }

    pub fn travel(&mut self, back: bool) {
        let here = self.here();
        while let Some(s) = if back { self.back.pop() } else { self.forward.pop() } {
            if s == here { continue; }
            match self.docs.iter().position(|d| d.id == s.id) {
                Some(i) => self.at = i,
                None => { let Some(p) = s.path.filter(|p| p.is_file()) else { continue }; self.open(p); }
            }
            if back { self.forward.push(here); } else { self.back.push(here); }
            let d = &mut self.docs[self.at];
            let cur = s.cur.min(d.text.len_chars());
            d.goto(d.text.char_to_line(cur));
            (d.cur, d.anchor, d.focus) = (cur, cur, true);
            self.table = false;
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sees_a_held_lock() {
        let p = std::env::temp_dir().join(format!("piotr-lock-{}", std::process::id()));
        let f = std::fs::File::create(&p).unwrap();
        f.try_lock().unwrap();
        assert!(held(&p));
        drop(f);
        assert!(!held(&p));
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn saves_safely_and_detects_indentation() {
        let dir = std::env::temp_dir().join(format!("piotr-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.go");
        std::fs::write(&file, "func a() {\n\tb()\n}\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o750)).unwrap();
            let link = dir.join("link");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            safe_write(&link, |w| w.write_all(b"x:\n    y:\n")).unwrap();
            assert!(link.is_symlink());
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o750);
        }
        let mut d = Doc::open(file.clone()).unwrap();
        #[cfg(unix)]
        assert_eq!(d.indent, Some(4));
        d.set_text("a:\n\tb\n");
        assert_eq!(d.indent, Some(0));
        d.history(false);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), d.text.to_string());
        assert!(eframe::egui::Key::from_name("-").is_some() && eframe::egui::Key::from_name("=").is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
