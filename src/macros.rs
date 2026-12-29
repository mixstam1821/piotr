//! Keyboard macros: what you type and run while recording can be played again.
use crate::{ops::{Op, OPS}, App};
use eframe::egui::{self, Event};
use serde_json::{json, Value};
use std::sync::Mutex;

#[derive(Clone)]
pub enum Step { Input(Event), Command(&'static str), Op(Op) }

#[derive(Default)]
struct State { recording: bool, steps: Vec<Step> }
static STATE: Mutex<State> = Mutex::new(State { recording: false, steps: Vec::new() });

/// Commands that change the text or move the cursor.
const COMMANDS: &[&str] = &["comment", "duplicate", "select_next", "find_next", "find_prev", "bracket", "bookmark", "next_bookmark", "highlight", "insert_date"];

pub fn recording() -> bool { STATE.lock().unwrap().recording }
pub fn record(step: Step) { let mut s = STATE.lock().unwrap(); if s.recording && s.steps.len() < 10_000 { s.steps.push(step); } }
pub fn command(name: &str) { if let Some(&c) = COMMANDS.iter().find(|c| **c == name) { record(Step::Command(c)); } }

pub struct Saved { pub name: String, pub key: String, pub steps: Vec<Step> }

fn file() -> std::path::PathBuf { crate::home().join(".piotr_macros.json") }

pub fn saved() -> Vec<Saved> {
    let Ok(text) = std::fs::read_to_string(file()) else { return Vec::new() };
    parse(&text)
}

fn parse(text: &str) -> Vec<Saved> {
    let all: Vec<Value> = serde_json::from_str(text).unwrap_or_default();
    all.iter().filter_map(|m| Some(Saved { name: m["name"].as_str()?.into(), key: m["key"].as_str().unwrap_or("").into(),
        steps: m["steps"].as_array()?.iter().filter_map(step_of).collect() })).collect()
}

fn json_of(all: &[Saved]) -> String {
    let all: Vec<Value> = all.iter().map(|m| json!({ "name": m.name, "key": m.key, "steps": m.steps.iter().filter_map(value_of).collect::<Vec<_>>() })).collect();
    serde_json::to_string(&all).unwrap_or_default()
}

fn write(all: &[Saved]) -> std::io::Result<()> {
    let text = json_of(all);
    crate::files::safe_write(&file(), |w| w.write_all(text.as_bytes()))
}

fn value_of(step: &Step) -> Option<Value> {
    Some(match step {
        Step::Command(c) => json!({ "command": c }),
        Step::Op(op) => json!({ "op": OPS.iter().find(|o| std::mem::discriminant(&o.1) == std::mem::discriminant(op))?.0 }),
        Step::Input(Event::Text(t)) => json!({ "text": t }),
        // the clipboard is read when the macro is played, so it is not written to the file
        Step::Input(Event::Paste(_)) => json!({ "do": "paste" }),
        Step::Input(Event::Copy) => json!({ "do": "copy" }),
        Step::Input(Event::Cut) => json!({ "do": "cut" }),
        Step::Input(Event::Key { key, modifiers: m, .. }) => json!({ "key": key.name(), "ctrl": m.command || m.ctrl, "shift": m.shift, "alt": m.alt }),
        Step::Input(_) => return None,
    })
}

fn step_of(v: &Value) -> Option<Step> {
    if let Some(c) = v["command"].as_str() { return COMMANDS.iter().find(|x| **x == c).map(|c| Step::Command(c)); }
    if let Some(name) = v["op"].as_str() { return OPS.iter().find(|o| o.0 == name).map(|o| Step::Op(o.1)); }
    if let Some(t) = v["text"].as_str() { return Some(Step::Input(Event::Text(t.into()))); }
    match v["do"].as_str() {
        Some("paste") => return Some(Step::Input(Event::Paste(String::new()))),
        Some("copy") => return Some(Step::Input(Event::Copy)),
        Some("cut") => return Some(Step::Input(Event::Cut)),
        _ => {}
    }
    let key = egui::Key::from_name(v["key"].as_str()?)?;
    let on = |k: &str| v[k].as_bool().unwrap_or(false);
    let modifiers = egui::Modifiers { alt: on("alt"), ctrl: on("ctrl"), shift: on("shift"), mac_cmd: cfg!(target_os = "macos") && on("ctrl"), command: on("ctrl") };
    Some(Step::Input(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }))
}

impl App {
    pub fn record_macro(&mut self) {
        let mut s = STATE.lock().unwrap();
        s.recording = !s.recording;
        if s.recording { s.steps.clear(); }
        self.status = if s.recording { "Recording a macro: type and use commands, then stop".into() } else { format!("Macro recorded: {} steps", s.steps.len()) };
        self.docs[self.at].focus = true;
    }

    /// Plays the macro once, or on every line down to the end of the file. One undo takes it all back.
    pub fn play_macro(&mut self, to_end: bool) {
        let steps = STATE.lock().unwrap().steps.clone();
        self.run_macro(steps, to_end);
    }

    pub fn play_saved(&mut self, name: &str, to_end: bool) {
        match saved().into_iter().find(|m| m.name == name) {
            Some(m) => self.run_macro(m.steps, to_end),
            None => self.status = format!("There is no saved macro \"{name}\""),
        }
    }

    fn run_macro(&mut self, steps: Vec<Step>, to_end: bool) {
        if recording() { self.status = "Stop recording first".into(); return; }
        if steps.is_empty() { self.status = "No macro to play: record one first".into(); return; }
        let ctx = self.ctx.clone();
        let id = self.docs[self.at].id;
        let mut clipboard = None;
        let before = self.docs[self.at].undo_begin();
        let mut times = 0;
        loop {
            let d = &self.docs[self.at];
            // lines from the cursor to the end
            let left = d.text.len_lines() - d.text.char_to_line(d.cur);
            for step in &steps {
                self.play(step, &ctx, &mut clipboard);
                if self.docs[self.at].id != id { return; }
            }
            times += 1;
            let d = &self.docs[self.at];
            // go on only while the macro gets closer to the end
            let now = d.text.len_lines() - d.text.char_to_line(d.cur);
            // and not on the empty line after the last line break
            let at_end = now == 1 && d.text.line(d.text.len_lines() - 1).len_chars() == 0;
            if !to_end || times >= 10_000 || now >= left || at_end { break; }
        }
        self.docs[self.at].undo_end(before);
        self.docs[self.at].focus = true;
        if to_end { self.status = format!("Macro played {times} times"); }
    }

    /// Puts the keys of the saved macros next to the other shortcuts.
    pub fn bind_macros(&mut self) {
        for m in saved() {
            let Some((mods, key)) = crate::config::chord(&m.key) else { continue };
            let id = format!("macro:{}", m.name);
            self.keys.retain(|k| k.0 != id);
            self.keys.push((id, mods, key));
        }
        // chords with Shift or Alt must be checked first
        self.keys.sort_by_key(|(_, m, _)| !(m.shift || m.alt));
    }

    /// Saves the recorded macro under a name, on a key if one is given.
    pub fn save_macro(&mut self, name: &str, key: &str) -> Result<(), String> {
        let (name, key) = (name.trim(), key.trim().to_lowercase());
        if recording() { return Err("Stop recording first".into()); }
        let steps = STATE.lock().unwrap().steps.clone();
        if steps.is_empty() { return Err("Record a macro first (Ctrl+Shift+R)".into()); }
        if name.is_empty() { return Err("Give it a name".into()); }
        let id = format!("macro:{name}");
        if !key.is_empty() {
            let (mods, k) = crate::config::chord(&key).ok_or("This is not a key. Examples: ctrl+alt+1, alt+q, f4")?;
            // a plain letter would stop you from typing it
            if !(mods.command || mods.alt || (k.name().starts_with('F') && k.name().len() > 1)) { return Err("Use Ctrl or Alt with it, or a function key".into()); }
            if let Some(other) = self.keys.iter().find(|x| x.1 == mods && x.2 == k && x.0 != id) { return Err(format!("{key} is already used by {}", other.0)); }
        }
        let mut all = saved();
        all.retain(|m| m.name != name);
        all.push(Saved { name: name.into(), key, steps });
        write(&all).map_err(|e| e.to_string())?;
        self.keys.retain(|k| k.0 != id);
        self.bind_macros();
        self.status = format!("Macro \"{name}\" saved");
        Ok(())
    }

    pub fn delete_macro(&mut self, name: &str) {
        let mut all = saved();
        all.retain(|m| m.name != name);
        if let Err(e) = write(&all) { self.status = e.to_string(); return; }
        let id = format!("macro:{name}");
        self.keys.retain(|k| k.0 != id);
    }

    fn play(&mut self, step: &Step, ctx: &egui::Context, clipboard: &mut Option<String>) {
        match step {
            Step::Command(c) => self.act(c),
            Step::Op(op) => self.docs[self.at].op(*op),
            Step::Input(e) => {
                let d = &mut self.docs[self.at];
                match e {
                    Event::Copy => *clipboard = Some(d.copy_text()),
                    Event::Cut => { *clipboard = Some(d.copy_text()); d.cut(); }
                    // what the macro copied, or else what is in the clipboard now
                    Event::Paste(t) => { let t = clipboard.clone().or_else(crate::clip::get).unwrap_or_else(|| t.clone()); d.paste(&t); }
                    e => d.input(e.clone(), ctx),
                }
            }
        }
        if let Some(t) = clipboard { if matches!(step, Step::Input(Event::Copy | Event::Cut)) { ctx.copy_text(t.clone()); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_macros_read_back() {
        let key = Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::SHIFT };
        let steps = vec![Step::Input(Event::Text("# \"α".into())), Step::Input(key), Step::Input(Event::Cut), Step::Command("comment"), Step::Op(Op::Upper)];
        let text = json_of(&[Saved { name: "x".into(), key: "ctrl+alt+1".into(), steps }]);
        let back = parse(&text);
        assert_eq!(back[0].steps.len(), 5);
        assert_eq!(json_of(&back), text);
    }
}
