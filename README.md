# Piotr: a small and lightweight code editor in Rust

<p align="center">
<img src="assets/logo.png" alt="Piotr logo" width="200">
</p>

One native program with an editor, a file panel and a terminal. Runs on Linux, Windows and macOS.

<p align="center">
  <img src="assets/piotr1.png" alt="Piotr editor" >
  <img src="assets/piotr2.png" alt="Piotr split view" >
</p>


## Features

**Editing**
- Multiple cursors, column selection, folding, bookmarks, bracket jump, word completion
- Line tools: sort, unique, trim, join, shuffle, move, duplicate, change case
- Highlighting for Rust, Python, JavaScript/TypeScript, C/C++, Java/C#, Go, Fortran, shell, SQL, HTML, CSS and more
- Indentation (tabs or spaces) detected per file, tabs/spaces conversion, optional word wrap, indent guides and indent rainbow (coloured levels)
- Matching brackets highlighted; put the cursor in a `#rrggbb` colour and click the square to pick another
- `F9` saves and runs the file in the terminal
- Highlight text on screen only, in four colors (right-click or `Ctrl+Alt+H`); kept while the tab is open
- `Alt+Up` / `Alt+Down` moves lines; `Tab` / `Shift+Tab` indents the selected block
- Web addresses in the terminal open in the browser with a click
- Compare two files side by side (`F7` / `Shift+F7` jump between differences)
- Open, edit and save files on another computer over SSH
- Optional language server support (off by default)
- Spell check (off by default) and keyboard macros
- Opens UTF-8, UTF-8 BOM, UTF-16 and Greek / Western code page files, and saves them the same way
- `Ctrl+click` opens a web address

**Project**
- File panel with new, rename, delete and search
- Find and replace in one file, the whole project or any folder (regular expressions supported)
- Symbol outline with icons and search, file type badges, command palette
- Git: branch, changed files, diffs of saved changes, and gutter marks against the last commit (needs `git` installed)
- Drag and drop files or folders onto the window

**Views**
- Recent files, reopen closed tab, `⏴` `⏵` tab arrows, all settings under **Help**
- Tabs with colors, split right or down, minimap, distraction-free mode
- Markdown preview, sortable CSV table, 31 color themes

**Terminal**
- Several terminals with scrollback and minimap
- `Ctrl+Enter` sends the line or selection, as one paste where the program supports it (IPython does)
- Click `src/main.rs:10:5` in compiler output to open that position

**Not losing work**
- Safe save: writes a temporary file, then renames it
- Files changed by other programs are reloaded, or you are asked if you have unsaved edits
- Unsaved tabs come back after closing or a crash

## Build from source

You need Rust 1.89 or newer from <https://rustup.rs> (`rustup update` if you already have it).
The first build takes a few minutes.

### Linux (Ubuntu/Debian)

```bash
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
cargo run --release
```

The system file windows need `xdg-desktop-portal`, which desktops such as GNOME and KDE include.

### Windows

1. Install Rust from <https://rustup.rs>.
2. When asked, install the Visual Studio C++ Build Tools (needs admin rights).
3. In the project folder: `cargo run --release`

### macOS

```bash
xcode-select --install
```

Then install Rust and run `cargo run --release`.

## Make one executable and install it

Each system needs its own binary. A Linux binary does not run on Windows or macOS.
The assets (logo) are inside the binary, so there is no data folder to copy.

### Linux

```bash
cargo build --release
install -Dm755 target/release/piotr ~/.local/bin/piotr
install -Dm644 assets/logo.png ~/.local/share/icons/hicolor/256x256/apps/piotr.png
mkdir -p ~/.local/share/applications
cat > ~/.local/share/applications/piotr.desktop <<END
[Desktop Entry]
Type=Application
Name=Piotr
Comment=Code editor
Exec=$HOME/.local/bin/piotr %f
Path=$HOME
Icon=piotr
Terminal=false
Categories=Development;TextEditor;
StartupWMClass=piotr
END
```

Piotr is now in the application menu. From a terminal, run `piotr path/to/project`
(if the command is not found, add `~/.local/bin` to your `PATH`).

The binary uses the system C library. It runs on the same or a newer distribution than the one
it was built on, so build on the oldest one you want to support.

### Windows

In PowerShell:

```powershell
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --release
```

The result is `target\release\piotr.exe`. It includes the C runtime, so other PCs do not need the
Visual C++ Redistributable. Copy it anywhere and double-click it. For the Start menu, put a shortcut in
`%APPDATA%\Microsoft\Windows\Start Menu\Programs`. Windows SmartScreen may warn about an unsigned program.

### macOS

Build an app bundle:

```bash
cargo build --release
APP=Piotr.app/Contents
mkdir -p $APP/MacOS $APP/Resources piotr.iconset
cp target/release/piotr $APP/MacOS/
for s in 16 32 128 256 512; do
  sips -z $s $s assets/logo.png --out piotr.iconset/icon_${s}x${s}.png
  sips -z $((s*2)) $((s*2)) assets/logo.png --out piotr.iconset/icon_${s}x${s}@2x.png
done
iconutil -c icns piotr.iconset -o $APP/Resources/piotr.icns
cat > $APP/Info.plist <<END
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Piotr</string>
  <key>CFBundleIdentifier</key><string>com.github.mixstam1821.piotr</string>
  <key>CFBundleExecutable</key><string>piotr</string>
  <key>CFBundleIconFile</key><string>piotr</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
END
codesign --force -s - Piotr.app
```

Drag `Piotr.app` to Applications. If the app was downloaded and macOS blocks it:
`xattr -dr com.apple.quarantine /Applications/Piotr.app`

Started from Finder, the project folder is `/` (open one with `Ctrl+Alt+O`, shown as Cmd+Option+O),
and "Open with" does not pass the file. Drag it onto the window instead.

### All three at once (GitHub Actions)

Save as `.github/workflows/release.yml`, commit `Cargo.lock`, then push a tag such as `v0.1.0`
or start it from the Actions tab. Download the results from the run page.

```yaml
name: release
on:
  workflow_dispatch:
  push:
    tags: ["v*"]
jobs:
  build:
    strategy:
      matrix:
        include:
          - { os: ubuntu-22.04, name: piotr-linux-x86_64 }
          - { os: windows-latest, name: piotr-windows-x86_64 }
          - { os: macos-latest, name: piotr-macos-universal }
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - run: rustup update stable
      - if: runner.os == 'Linux'
        run: |
          sudo apt-get update
          sudo apt-get install -y pkg-config libxkbcommon-dev libwayland-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev
          cargo build --release --locked
          tar -czf ${{ matrix.name }}.tar.gz -C target/release piotr
      - if: runner.os == 'Windows'
        shell: pwsh
        env:
          RUSTFLAGS: -C target-feature=+crt-static
        run: |
          cargo build --release --locked
          Compress-Archive target/release/piotr.exe ${{ matrix.name }}.zip
      - if: runner.os == 'macOS'
        run: |
          rustup target add x86_64-apple-darwin aarch64-apple-darwin
          cargo build --release --locked --target x86_64-apple-darwin
          cargo build --release --locked --target aarch64-apple-darwin
          lipo -create -output piotr target/x86_64-apple-darwin/release/piotr target/aarch64-apple-darwin/release/piotr
          codesign --force -s - piotr
          tar -czf ${{ matrix.name }}.tar.gz piotr
      - uses: actions/upload-artifact@v4
        with:
          name: ${{ matrix.name }}
          path: ${{ matrix.name }}.*
```

## Usage

```bash
piotr                  # the current folder
piotr path/to/project  # a folder or a file
```

### Keys

On macOS use Cmd instead of Ctrl and Option instead of Alt.

| Keys | Action |
|---|---|
| Ctrl+Shift+P / Ctrl+P | Command palette / go to file |
| Ctrl+G | Go to line (in the palette, `@` lists symbols) |
| Ctrl+N / Ctrl+Shift+N | New tab / new window |
| Ctrl+O / Ctrl+Alt+O | Open file / folder |
| Ctrl+S / Ctrl+Shift+S / Ctrl+W | Save / save as / close tab |
| Ctrl+Z / Ctrl+Shift+Z | Undo / redo |
| Ctrl+F / Ctrl+H | Find / replace |
| F3 / Shift+F3 | Next / previous match |
| Ctrl+Shift+F / Ctrl+Shift+H | Find / replace in files |
| Ctrl+D | Select next occurrence |
| Ctrl+click / Alt+drag | Add a cursor / column selection |
| Ctrl+Shift+D / Ctrl+/ | Duplicate lines / toggle comment |
| Ctrl+Space | Complete word |
| Ctrl+F2 / F2 | Toggle / next bookmark |
| Ctrl+Alt+F / A / U | Toggle fold / fold all / unfold all |
| Ctrl+Alt+B | Matching bracket |
| Alt+- / Alt+= | Back / forward after a jump |
| Alt+Left / Alt+Right | Previous / next tab |
| Ctrl+Enter | Run line or selection in the terminal |
| F9 | Run the file |
| F12 / F1 | Go to definition / documentation (language server) |
| Ctrl+J / Ctrl+Shift+T | Show terminal / new terminal |
| Ctrl+Shift+C / Ctrl+Shift+V | Copy / paste in the terminal |
| Ctrl+B / Ctrl+Alt+M | Sidebar / minimap |
| Alt+Z / Ctrl+Alt+W | Word wrap / show whitespace |
| Ctrl+M / F5 | Markdown or CSV view / open in browser |
| Ctrl `+` `-` `0` or Ctrl+wheel | Zoom |
| F11 | Distraction-free mode |
| Ctrl+Alt+R | Reopen closed tab |
| Ctrl+Shift+R / Ctrl+Shift+M | Record macro, stop / play it |

`Alt+Enter` in the find bar puts a cursor on every match. Right-click tabs and files for more actions.

## Settings

Choose **File → Settings and key bindings**, edit, and save. Changes apply at once.

```json
{
  "theme": "One Dark",
  "font_size": 14,
  "tab_size": 4,
  "minimap": false,
  "active_tab_first": true,
  "terminal": false,
  "word_wrap": false,
  "max_fps": 0,
  "keys": { "minimap": "ctrl+alt+m", "close_others": "ctrl+alt+x" }
}
```

`"max_fps"` limits how often the window is redrawn. `0` (the default) follows the screen; `60` uses
less CPU on 120 or 144 Hz screens.

Any of these can be bound under `"keys"` (`""` means no key):

`new new_window open_path open_folder type_path open_file save save_as type_save close_tab close_others
reload_file readonly copy_path settings find replace find_next find_prev find_files replace_files comment
goto_line goto_symbol back forward select_next duplicate complete bracket bookmark next_bookmark
clear_bookmarks diff fold fold_all unfold_all lf crlf sidebar terminal new_terminal close_terminal minimap
blanks wrap preview table split split_down move_pane zen browser themes run palette next_tab prev_tab
run_file definition hover lsp_restart guides rainbow reveal insert_date highlight clear_highlights
remote_open compare next_diff prev_diff open_recent help reopen_closed record_macro play_macro
play_macro_end spell macros`

Files are stored in your home folder: `.piotr_settings.json`, `.piotr_session` (open tabs) and
`.piotr_backup/` (unsaved text, **not encrypted**).

Other settings: `"file_icons": true`, `"indent_guides": false`, `"indent_rainbow": false`, `"trim_on_save": false`, and `"run"`,
which holds the `F9` command for each file extension (`{file}` is the file, `{stem}` the file without extension):

```json
"run": { "py": "uv run {file}" }
```

### Spell check

Off by default. Turn it on with **View → Toggle spell check**, or `"spell_check": true` to keep it on. Right-click an
underlined word for suggestions or to add it to your words (`~/.piotr_words`). In code only comments and strings are checked.

`"spell_language": "en_US,el_GR"` names Hunspell dictionaries (`.dic` and `.aff`). On Linux:
`sudo apt install hunspell-en-us hunspell-el`. On Windows and macOS put the two files in `~/.piotr_dictionaries/`.
The English dictionary takes a few MB of memory and the Greek one about 30 MB, only while spell check is on.
Greek words written all in capitals are not checked.

### Macros

`Ctrl+Shift+R` starts and stops recording; `Ctrl+Shift+M` plays it. **Edit → Play macro to end of file** repeats it on the
lines below. Typing, cursor keys, line operations and editing commands are recorded, mouse clicks are not. One `Ctrl+Z`
undoes a whole playback.

**Edit → Macros: save, keys…** saves the last recorded macro under a name and puts it on a key, for example `ctrl+alt+1`
or `f4`. Saved macros stay after you quit, in `~/.piotr_macros.json`. A paste inside a macro pastes what is in the
clipboard at that moment.

### Encodings

The encoding is shown in the status bar; click it to save in another one. A file that is not Unicode is read with
`"fallback_encoding"`: `"cp1253"` (Greek, the default) or `"cp1252"` (Western). Find in files and remote files handle UTF-8 only.

### Language servers

Off by default: nothing is started. Turn it on and only errors and warnings are shown; enable the rest as you like.

```json
"lsp": { "enabled": true, "diagnostics": true, "completion": true, "hover": true, "definition": true }
```

Install the servers yourself (`rust-analyzer`, `pylsp` with `pyflakes`, `clangd`, `gopls`, ...) and change them under
`"lsp": { "servers": { "py": ["pylsp"] } }`. Completion is on `Ctrl+Space`. A server is a separate program and can use
far more memory and CPU than Piotr (rust-analyzer especially); it may also run the project's build scripts, so enable
it only for code you trust. Files over 2 MB are not sent.

## Sessions

Piotr starts empty. Started in a folder (`cd project && piotr`, or `piotr path/to/project`) it opens that folder.
**File → Close folder** closes it.

**File → Save session** keeps the folder, open files, cursor places, bookmarks, split view and terminals under a name.
**File → Open session** brings them back. The session in use is saved by itself while you work and when you quit;
opening another folder ends it. Terminals start again in their folders (Linux: where you were; Windows and macOS: where they
started). Running programs and terminal output are not saved.

To reopen the last tabs at every start, set `"restore_tabs": true`. Unsaved text is always brought back.

## Remote files (SSH)

**File → Open remote file**, then `user@host:/path/to/file` (or `host:file`, relative to the home folder).
It uses the `ssh` program of your computer, with your keys and `~/.ssh/config`. It cannot type passwords, so set up a key first
(`ssh-copy-id user@host`). The server needs a Unix shell (Linux, macOS, BSD).

- You edit a local copy in `~/.piotr_remote`. `Ctrl+S` saves it, then uploads it.
- The file on the server is replaced only after the new one arrived complete.
- If the upload fails, a copy goes to `~/.piotr_remote/recovery/`, the tab stays marked unsaved, and `Ctrl+S` tries again.
- If someone else changed the file meanwhile, it is not overwritten: yours is saved next to it as `name.piotr-conflict-…`.
- The local copies are **not encrypted**.

## Windows graphics

Piotr normally draws with your graphics card. **Do not put a Mesa `opengl32.dll` next to `piotr.exe` unless Piotr does not start without it:**
Windows would use it instead of your driver, everything would be drawn by the CPU, and scrolling would cost several times more.

Only on a PC without a usable graphics driver (some virtual machines and remote desktops), keep that `opengl32.dll`
in the same folder. Piotr then sets `GALLIUM_DRIVER=llvmpipe` itself.
If a start fails, the reason is written to `piotr-error.txt` in your home folder.

## Limits

- No debugger or plugins; language server support is basic (no rename or code actions)
- Files are loaded whole into memory
- A tab character is drawn one column wide
- No highlighting for files over 5 MB or lines over 2000 characters; no word wrap over 5 MB
- The terminal keeps 5000 lines and does not rewrap them on resize
- Drag and drop does not work on native Wayland

## Development

```bash
cargo test
```
