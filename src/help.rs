//! The help page: every setting and key. Keys show what is bound now, so it follows your settings file.
use crate::{config, theme};

/// (name, possible values, what it does). The defaults are read from config::DEFAULT.
const SETTINGS: &[(&str, &str, &str)] = &[
    ("theme", "a theme name, see below", "colors"),
    ("font_size", "8 - 40", "size of the editor text"),
    ("tab_size", "1 - 16", "width of one indentation step"),
    ("minimap", "true | false", "small overview at the right"),
    ("active_tab_first", "true | false", "the tab you edit moves to the front"),
    ("terminal", "true | false", "show the terminal at start"),
    ("word_wrap", "true | false", "wrap long lines"),
    ("max_fps", "0 - 1000", "limit of redraws per second, 0 = no limit"),
    ("file_icons", "true | false", "badges in the file panel"),
    ("indent_guides", "true | false", "lines at each indentation step"),
    ("indent_rainbow", "true | false", "colored indentation (not with word wrap)"),
    ("trim_on_save", "true | false", "remove spaces at line ends when saving"),
    ("restore_tabs", "true | false", "open the last files again at start"),
    ("spell_check", "true | false", "underline spelling mistakes (comments and strings in code)"),
    ("spell_language", "\"en_US,el_GR\"", "Hunspell dictionaries: system ones, or .dic and .aff files in ~/.piotr_dictionaries"),
    ("fallback_encoding", "\"cp1253\" | \"cp1252\"", "code page for files that are not Unicode"),
    ("lsp.enabled", "true | false", "use language servers"),
    ("lsp.diagnostics", "true | false", "errors and warnings"),
    ("lsp.completion", "true | false", "completion from the server"),
    ("lsp.hover", "true | false", "documentation (F1)"),
    ("lsp.definition", "true | false", "go to definition (F12)"),
    ("lsp.servers", "\"ext\": [\"program\", \"args\"]", "server for each file type"),
    ("run", "\"ext\": \"command\"", "Run this file; {file} and {stem} are replaced"),
    ("keys", "\"command\": \"ctrl+shift+x\"", "shortcuts, see below"),
];

/// Commands that have a shortcut but no menu entry.
const UNLISTED: &[(&str, &str)] = &[("palette", "Command palette"), ("duplicate", "Duplicate line or selection"), ("find_next", "Find next"), ("find_prev", "Find previous"), ("next_tab", "Next tab"), ("prev_tab", "Previous tab")];

const FIXED: &[(&str, &str)] = &[("Ctrl+C / X / V", "copy, cut, paste"), ("Ctrl+Z / Ctrl+Shift+Z", "undo, redo"), ("Ctrl+A", "select all"), ("Alt+Up / Down", "move lines"),
    ("Tab / Shift+Tab", "indent, outdent"), ("Ctrl+Left / Right", "jump by word"), ("Ctrl+click", "add a cursor, or open a web address"), ("Alt+drag", "column selection"), ("Edit > Macros", "save a macro and give it a key; or \"macro:name\" under \"keys\"")];

fn default_of(all: &serde_json::Value, name: &str) -> String {
    let value = name.split('.').fold(all, |v, k| &v[k]);
    if value.is_object() { "see the settings file".into() } else { value.to_string() }
}

/// `commands` is (label, name); `shortcut` gives what is bound to a name now.
pub fn text(commands: &[(&str, &str)], shortcut: impl Fn(&str) -> String) -> String {
    let all: serde_json::Value = serde_json::from_str(config::DEFAULT).unwrap_or_default();
    let mut out = format!("# Settings and keys\n\nSettings file: {}\nOpen it with File > Settings and key bindings. Save it, and the changes apply at once.\n\n## Settings\n\n", config::path().display());
    for (name, values, what) in SETTINGS {
        out += &format!("{name:<18} {what}\n{:<18} values: {values}    default: {}\n", "", default_of(&all, name));
    }
    out += "\n## Keys\n\nName in \"keys\"      Shortcut now      What it does\n";
    for &(label, name) in UNLISTED.iter().map(|x| (x.1, x.0)).collect::<Vec<_>>().iter().chain(commands) {
        let key = shortcut(name);
        out += &format!("{name:<19} {:<17} {label}\n", if key.is_empty() { "-" } else { &key });
    }
    out += "\nWrite a shortcut as ctrl, shift or alt, then +, then the key: \"ctrl+alt+s\". \"\" means none.\n\n## Fixed keys\n\n";
    for (key, what) in FIXED { out += &format!("{key:<24} {what}\n"); }
    out += "\n## Themes\n\n";
    for t in theme::THEMES { out += &format!("{}\n", t.name); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A new setting or command must also appear on the help page.
    #[test]
    fn help_lists_everything() {
        let all: serde_json::Value = serde_json::from_str(config::DEFAULT).unwrap();
        for name in all.as_object().unwrap().keys() {
            assert!(SETTINGS.iter().any(|s| s.0.split('.').next() == Some(name)), "setting {name}");
        }
        for name in all["keys"].as_object().unwrap().keys() {
            assert!(UNLISTED.iter().chain(&[]).any(|x| x.0 == name) || crate::COMMANDS.iter().any(|c| c.1 == name), "key {name}");
        }
    }
}
