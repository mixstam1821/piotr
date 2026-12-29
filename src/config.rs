use eframe::egui::{Key, Modifiers};
use std::collections::HashMap;
use std::path::PathBuf;

pub const DEFAULT: &str = r#"{
  "theme": "One Dark",
  "font_size": 14,
  "tab_size": 4,
  "minimap": false,
  "active_tab_first": true,
  "terminal": false,
  "word_wrap": false,
  "max_fps": 0,
  "file_icons": true,
  "indent_guides": false,
  "indent_rainbow": false,
  "trim_on_save": false,
  "restore_tabs": false,
  "spell_check": false,
  "spell_language": "en_US,el_GR",
  "fallback_encoding": "cp1253",
  "lsp": {
    "enabled": false,
    "diagnostics": true,
    "completion": false,
    "hover": false,
    "definition": false,
    "servers": {
      "rs": ["rust-analyzer"], "py": ["pylsp"], "c": ["clangd"], "h": ["clangd"], "cpp": ["clangd"],
      "go": ["gopls"], "js": ["typescript-language-server", "--stdio"], "ts": ["typescript-language-server", "--stdio"]
    }
  },
  "run": {
    "py": "python3 {file}", "rs": "cargo run", "js": "node {file}", "sh": "bash {file}", "go": "go run {file}",
    "c": "gcc -Wall {file} -o {stem} && ./{stem}", "cpp": "g++ -Wall {file} -o {stem} && ./{stem}", "f90": "gfortran {file} -o {stem} && ./{stem}"
  },
  "keys": {
    "save": "ctrl+s", "run": "ctrl+enter", "terminal": "ctrl+j", "close_tab": "ctrl+w",
    "palette": "ctrl+shift+p", "open_file": "ctrl+p", "goto_line": "ctrl+g",
    "select_next": "ctrl+d", "duplicate": "ctrl+shift+d", "preview": "ctrl+m",
    "browser": "f5", "zen": "f11",
    "new": "ctrl+n", "new_window": "ctrl+shift+n", "open_path": "ctrl+o", "save_as": "ctrl+shift+s", "sidebar": "ctrl+b",
    "find": "ctrl+f", "replace": "ctrl+h", "find_next": "f3", "find_prev": "shift+f3",
    "complete": "ctrl+space", "bookmark": "ctrl+f2", "next_bookmark": "f2", "fold": "ctrl+alt+f",
    "fold_all": "ctrl+alt+a", "unfold_all": "ctrl+alt+u", "bracket": "ctrl+alt+b",
    "new_terminal": "ctrl+shift+t", "comment": "ctrl+/", "open_folder": "ctrl+alt+o",
    "find_files": "ctrl+shift+f", "replace_files": "ctrl+shift+h", "next_tab": "alt+right", "prev_tab": "alt+left", "blanks": "ctrl+alt+w",
    "minimap": "ctrl+alt+m", "wrap": "alt+z", "back": "alt+-", "forward": "alt+=",
    "type_path": "", "type_save": "", "close_others": "", "reload_file": "", "readonly": "", "settings": "",
    "goto_symbol": "", "clear_bookmarks": "", "lf": "", "crlf": "", "close_terminal": "", "table": "",
    "split": "", "split_down": "", "move_pane": "", "copy_path": "", "themes": "", "diff": "",
    "run_file": "f9", "definition": "f12", "hover": "f1", "guides": "", "rainbow": "", "reveal": "", "insert_date": "", "highlight": "ctrl+alt+h", "clear_highlights": "",
    "save_session": "", "open_session": "", "close_folder": "", "open_recent": "", "help": "", "reopen_closed": "ctrl+alt+r", "record_macro": "ctrl+shift+r", "play_macro": "ctrl+shift+m", "play_macro_end": "", "spell": "", "macros": "",
    "remote_open": "", "compare": "", "next_diff": "f7", "prev_diff": "shift+f7"
  }
}
"#;

pub struct Config { pub spell: bool, pub spell_languages: String, pub greek: bool, pub theme: String, pub font: u32, pub tab: usize, pub minimap: bool, pub terminal: bool, pub tab_first: bool, pub wrap: bool, pub max_fps: u32,
    pub icons: bool, pub guides: bool, pub rainbow: bool, pub trim: bool, pub restore: bool, pub lsp: crate::lsp::Cfg, pub run: HashMap<String, String>,
    pub keys: Vec<(String, Modifiers, Key)> }

pub fn path() -> PathBuf {
    PathBuf::from(std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default()).join(".piotr_settings.json")
}

pub fn chord(s: &str) -> Option<(Modifiers, Key)> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for part in s.split('+') {
        match part.trim().to_lowercase().as_str() {
            "ctrl" | "cmd" => m = m | Modifiers::COMMAND,
            "shift" => m = m | Modifiers::SHIFT,
            "alt" => m = m | Modifiers::ALT,
            p => {
                let mut c = p.chars();
                let name: String = c.next()?.to_uppercase().chain(c).collect();
                key = Key::from_name(&name);
            }
        }
    }
    Some((m, key?))
}

/// Changes the theme in the settings file and leaves the rest of the file as it is.
pub fn save_theme(name: &str) {
    let _ = load(); // creates the file
    let Ok(s) = std::fs::read_to_string(path()) else { return };
    let Some(k) = s.find("\"theme\"") else { return };
    let mut quotes = s[k + 7..].match_indices('"').map(|q| k + 7 + q.0);
    if let (Some(a), Some(b)) = (quotes.next(), quotes.next()) { let new = format!("{}{name}{}", &s[..a + 1], &s[b..]); let _ = crate::files::safe_write(&path(), |w| w.write_all(new.as_bytes())); }
}

pub fn load() -> Result<Config, String> {
    let file = path();
    if !file.exists() { let _ = std::fs::write(&file, DEFAULT); }
    let base: serde_json::Value = serde_json::from_str(DEFAULT).map_err(|e| e.to_string())?;
    let user: serde_json::Value = match std::fs::read_to_string(file) {
        Ok(s) => serde_json::from_str(&s).map_err(|e| format!("Settings: {e}"))?,
        Err(_) => base.clone(),
    };
    let get = |k: &str| user.get(k).unwrap_or(&base[k]).clone();
    let mut keys = Vec::new();
    // any command can be bound, also one without a default
    let names: std::collections::BTreeSet<&String> = [&base, &user].iter().filter_map(|v| v["keys"].as_object()).flat_map(|o| o.keys()).collect();
    for name in names {
        let text = user["keys"][name.as_str()].as_str().or(base["keys"][name.as_str()].as_str()).unwrap_or("");
        if let Some((m, k)) = chord(text) { keys.push((name.clone(), m, k)); }
    }
    // chords with Shift or Alt must be checked first
    keys.sort_by_key(|(_, m, _)| !(m.shift || m.alt));
    // inside "lsp" and "run" each entry is taken from the user's file, or else from the defaults
    let lsp = |k: &str| user["lsp"].get(k).unwrap_or(&base["lsp"][k]).as_bool().unwrap_or(false);
    let merged = |a: &serde_json::Value, b: &serde_json::Value| -> serde_json::Map<String, serde_json::Value> {
        let mut all = a.as_object().cloned().unwrap_or_default();
        all.extend(b.as_object().cloned().unwrap_or_default());
        all
    };
    let text = |v: &serde_json::Value| v.as_str().map(String::from);
    let servers = merged(&base["lsp"]["servers"], &user["lsp"]["servers"]).into_iter()
        .filter_map(|(k, v)| Some((k, v.as_array()?.iter().filter_map(text).collect()))).collect();
    Ok(Config {
        spell: get("spell_check").as_bool().unwrap_or(false),
        spell_languages: get("spell_language").as_str().unwrap_or("en_US").into(),
        greek: get("fallback_encoding").as_str() != Some("cp1252"),
        icons: get("file_icons").as_bool().unwrap_or(true),
        guides: get("indent_guides").as_bool().unwrap_or(false),
        rainbow: get("indent_rainbow").as_bool().unwrap_or(false),
        trim: get("trim_on_save").as_bool().unwrap_or(false),
        restore: get("restore_tabs").as_bool().unwrap_or(false),
        lsp: crate::lsp::Cfg { enabled: lsp("enabled"), diagnostics: lsp("diagnostics"), completion: lsp("completion"), hover: lsp("hover"), definition: lsp("definition"), servers },
        run: merged(&base["run"], &user["run"]).into_iter().filter_map(|(k, v)| Some((k, text(&v)?))).collect(),
        theme: get("theme").as_str().unwrap_or("One Dark").into(),
        font: get("font_size").as_u64().unwrap_or(14).clamp(8, 40) as u32,
        tab: get("tab_size").as_u64().unwrap_or(4).clamp(1, 16) as usize,
        minimap: get("minimap").as_bool().unwrap_or(false),
        tab_first: get("active_tab_first").as_bool().unwrap_or(true),
        terminal: get("terminal").as_bool().unwrap_or(false),
        wrap: get("word_wrap").as_bool().unwrap_or(false),
        max_fps: get("max_fps").as_u64().unwrap_or(0).min(1000) as u32,
        keys,
    })
}
