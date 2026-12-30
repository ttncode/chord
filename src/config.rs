//! Chord files: TOML text → validated chords, and chord lookup by app, window title and letters.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use crate::keys::{Combo, parse_shortcut};
use crate::layout::{self, Layout};
use crate::link::Part;
use crate::machine::CHORD_CHARS;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Shortcut(Vec<Combo>),
    Shell(String),
    Palette(String),
    /// Bring the app's window to the front (next window if it's already in front); `launch` runs if it isn't open.
    Focus { exe: String, launch: Option<String> },
    Mouse(Mouse),
    /// Label the clickable elements in the window; the letters typed after the chord pick one.
    Hints(Hint),
    /// Moves and resizes the window in front.
    Window(Layout),
    /// Copies the paths of the files selected in File Explorer.
    CopyPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hint {
    pub click: Mouse,
    /// Label the taskbar and any notification toast instead of the window in front.
    pub taskbar: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouse {
    Click,
    RightClick,
    DoubleClick,
    TripleClick,
    MiddleClick,
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    /// The mouse's side buttons.
    Back,
    Forward,
    /// Only moves the pointer: what `hints = "scroll"` does with the picked area.
    Point,
    /// Only moves the pointer onto the picked element, so it shows its hover state or tooltip.
    Hover,
    /// Presses the left button and keeps it down; run again to let go (drag and drop).
    Drag,
    /// Copies this part of the picked file's path or link's address.
    Copy(Part),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chord {
    pub name: String,
    pub action: Action,
    /// Runs as soon as its last letter is pressed, and again and again while that letter is held.
    pub repeat: bool,
}

#[derive(Debug, Clone)]
pub struct ChordFile {
    pub file: String,
    pub name: String,
    /// Lowercase process file name; `None` for a global file.
    pub app: Option<String>,
    /// Lowercase substring the window title must contain.
    pub title: Option<String>,
    pub chords: BTreeMap<String, Chord>,
    /// Chords set to `false`: nothing runs for them where this file applies.
    pub off: BTreeSet<String>,
    /// Shipped inside the program: every file of the user's wins over it.
    pub default: bool,
    /// Chords whose key has `( … )` regex parts, compiled; the chord itself is in `chords` under the same key.
    pub patterns: Vec<(String, regex::Regex)>,
    /// Chord prefix → group name (`"/w"` → `"Window"`), shown in the panel as a reminder.
    pub groups: BTreeMap<String, String>,
}

/// `None` only when the TOML itself can't be parsed. Every error starts with `"{file}: "`.
pub fn parse_file(file: &str, text: &str) -> (Option<ChordFile>, Vec<String>) {
    // Notepad saves UTF-8 with a BOM, which the TOML parser rejects.
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let table = match text.parse::<toml::Table>() {
        Ok(table) => table,
        Err(e) => return (None, vec![format!("{file}: {}", e.to_string().trim_end())]),
    };

    let mut errors = Vec::new();
    let mut err = |msg: String| errors.push(format!("{file}: {msg}"));

    for key in table.keys() {
        if !matches!(key.as_str(), "name" | "app" | "title" | "groups" | "chords") {
            err(format!("unknown field '{key}'"));
        }
    }
    let string = |key: &str, err: &mut dyn FnMut(String)| match table.get(key) {
        None => None,
        Some(toml::Value::String(s)) => Some(s.clone()),
        Some(_) => {
            err(format!("'{key}' must be a string"));
            None
        }
    };
    let name = string("name", &mut err).unwrap_or_else(|| {
        err("missing 'name'".into());
        String::new()
    });
    let app = string("app", &mut err).map(|s| s.to_lowercase());
    let title = string("title", &mut err).map(|s| s.to_lowercase());

    let mut chords = BTreeMap::new();
    let mut patterns = Vec::new();
    let mut off = BTreeSet::new();
    match table.get("chords") {
        Some(toml::Value::Table(entries)) => {
            for (key, value) in entries {
                if value.as_bool() == Some(false) {
                    match compile_pattern(key) {
                        Ok(None) => {
                            off.insert(key.clone());
                        }
                        Ok(Some(_)) => err(format!("chord '{key}': only a chord without ( ) can be false")),
                        Err(msg) => err(format!("chord '{key}': {msg}")),
                    }
                    continue;
                }
                match parse_chord(key, value) {
                    Ok((chord, pattern)) => {
                        chords.insert(key.clone(), chord);
                        patterns.extend(pattern.map(|p| (key.clone(), p)));
                    }
                    Err(msg) => err(format!("chord '{key}': {msg}")),
                }
            }
        }
        Some(_) => err("'chords' must be a table".into()),
        None => err("missing [chords]".into()),
    }

    let mut groups = BTreeMap::new();
    match table.get("groups") {
        Some(toml::Value::Table(entries)) => {
            for (key, value) in entries {
                match value {
                    toml::Value::String(name) => {
                        groups.insert(key.clone(), name.clone());
                    }
                    _ => err(format!("group '{key}' must be a string")),
                }
            }
        }
        Some(_) => err("'groups' must be a table".into()),
        None => {}
    }

    (Some(ChordFile { file: file.into(), name, app, title, chords, off, default: false, patterns, groups }), errors)
}

pub struct Resolved<'a> {
    pub file: &'a ChordFile,
    /// With pattern captures already filled in.
    pub chord: Chord,
    /// Other files in the same priority tier that also define this chord (they lose).
    pub shadowed: Vec<&'a str>,
}

/// Priority: the user's files, then the defaults; within each app + title, app only, title only, global.
/// Within a tier the first file by name wins.
pub fn resolve<'a>(files: &'a [ChordFile], exe: &str, title: &str, chord: &str) -> Option<Resolved<'a>> {
    let (exe, title) = (exe.to_lowercase(), title.to_lowercase());
    let tier = |f: &ChordFile| tier(f, &exe, &title);
    // Within a tier an exact chord (kind 0) beats a pattern (kind 1).
    let lookup = |f: &ChordFile| -> Option<(u8, Option<Chord>)> {
        if f.off.contains(chord) {
            return Some((0, None));
        }
        if let Some(found) = f.chords.get(chord) {
            return Some((0, Some(found.clone())));
        }
        f.patterns.iter().find_map(|(key, re)| Some((1, Some(fill_chord(&f.chords[key], &re.captures(chord)?)))))
    };
    // Labels and `repeat` chords start on their last letter, so a longer chord could never be typed.
    let runs_at_once = |c: &Chord| c.repeat || matches!(c.action, Action::Hints(_));
    let users_longer_chord = || {
        let longer = |key: &String| key.len() > chord.len() && key.starts_with(chord);
        files.iter().any(|f| !f.default && tier(f).is_some() && f.chords.keys().any(longer))
    };
    let mut hits: Vec<_> = files
        .iter()
        .filter_map(|f| {
            let (kind, found) = lookup(f)?;
            Some(((f.default, tier(f)?, kind), f, found))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.file.cmp(&b.1.file)));
    let mut hits = hits.into_iter();
    let (best, file, found) = hits.next()?;
    let chord = found?;
    if file.default && runs_at_once(&chord) && users_longer_chord() {
        return None;
    }
    let shadowed = hits.filter(|h| h.0 == best).map(|h| h.1.file.as_str()).collect();
    Some(Resolved { file, chord, shadowed })
}

/// How strongly `f` applies to this window (0 best), `None` if it doesn't. `exe` and `title` are lowercase.
fn tier(f: &ChordFile, exe: &str, title: &str) -> Option<u8> {
    let title_match = f.title.as_ref().map(|t| title.contains(t.as_str()));
    match (&f.app, title_match) {
        (Some(app), Some(true)) if app == exe => Some(0),
        (Some(app), None) if app == exe => Some(1),
        (None, Some(true)) => Some(2),
        (None, None) => Some(3),
        _ => None,
    }
}

/// Every group usable in this window as `(prefix, group name)`, sorted by prefix; the best tier names a prefix.
pub fn available_groups(files: &[ChordFile], exe: &str, title: &str) -> Vec<(String, String)> {
    let (exe, title) = (exe.to_lowercase(), title.to_lowercase());
    let mut applying: Vec<_> = files.iter().filter_map(|f| Some((tier(f, &exe, &title)?, f))).collect();
    applying.sort_by(|a, b| (a.1.default, a.0).cmp(&(b.1.default, b.0)).then_with(|| a.1.file.cmp(&b.1.file)));
    let mut groups = BTreeMap::new();
    for (_, f) in applying {
        for (key, name) in &f.groups {
            groups.entry(key.clone()).or_insert_with(|| name.clone());
        }
    }
    groups.into_iter().collect()
}

/// Every chord usable in this window as `(chord, chord name)`, sorted by chord; each chord's winner per `resolve`.
pub fn available(files: &[ChordFile], exe: &str, title: &str) -> Vec<(String, String)> {
    let keys: BTreeSet<&String> = files.iter().flat_map(|f| f.chords.keys()).collect();
    keys.into_iter()
        .filter_map(|key| resolve(files, exe, title, key).map(|r| (key.clone(), r.chord.name.clone())))
        .collect()
}

/// The chords and groups the panel lists while `buffer` is typed. A pattern chord compares only its
/// literal part before the first `(`. A group stays listed until its whole prefix is typed: by then
/// its chords are the rows.
pub fn listed(chords: &[(String, String)], groups: &[(String, String)], buffer: &str) -> (Vec<(String, String)>, Vec<(String, String)>) {
    let rows = chords
        .iter()
        .filter(|(chord, _)| match chord.split_once('(') {
            Some((prefix, _)) => prefix.starts_with(buffer) || buffer.starts_with(prefix),
            None => chord.starts_with(buffer),
        })
        .cloned()
        .collect();
    let groups = groups.iter().filter(|(prefix, _)| prefix.starts_with(buffer) && prefix != buffer).cloned().collect();
    (rows, groups)
}

/// What releasing Space does now, for the status pill: the name of the chord typed, or how many of `rows`
/// (from `listed`) still match.
pub fn status(rows: &[(String, String)], typed: &str) -> String {
    let runs = |chord: &str| match chord.split_once('(') {
        Some((literal, _)) => typed.len() > literal.len(),
        None => chord == typed,
    };
    match rows.iter().find(|(chord, _)| runs(chord)) {
        Some((_, name)) => name.clone(),
        None if rows.is_empty() => "No chord".into(),
        None => format!("{} chords", rows.len()),
    }
}

/// True when a chord starts with `buffer`: more letters can still finish it. Unlike `listed`, letters
/// past a pattern's literal part don't count.
pub fn continues(chords: &[(String, String)], buffer: &str) -> bool {
    chords.iter().any(|(chord, _)| chord.split('(').next().is_some_and(|literal| literal.starts_with(buffer)))
}

/// The `(chord, name)` rows where every word of `query` is in the chord or its name, ignoring case.
pub fn search(chords: &[(String, String)], query: &str) -> Vec<(String, String)> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    chords.iter()
        .filter(|(chord, name)| {
            let text = format!("{chord} {}", name.to_lowercase());
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .cloned()
        .collect()
}

/// The hint chord a chord starts with (`;` in `;aj`): its length and what it labels. The rest is a label.
pub fn hint_prefix(files: &[ChordFile], exe: &str, title: &str, chord: &str) -> Option<(usize, Hint)> {
    chord.char_indices().map(|(i, c)| i + c.len_utf8()).find_map(|end| {
        match resolve(files, exe, title, &chord[..end])?.chord.action {
            Action::Hints(hint) => Some((end, hint)),
            _ => None,
        }
    })
}

/// The default chord files, built into the program so an update brings new chords.
const DEFAULTS: [(&str, &str); 8] = [
    ("global.toml", include_str!("../chords/global.toml")),
    ("antigravity.toml", include_str!("../chords/antigravity.toml")),
    ("windows-terminal.toml", include_str!("../chords/windows-terminal.toml")),
    ("lazyvim.toml", include_str!("../chords/lazyvim.toml")),
    ("excel.toml", include_str!("../chords/excel.toml")),
    ("chrome.toml", include_str!("../chords/chrome.toml")),
    ("firefox.toml", include_str!("../chords/firefox.toml")),
    ("explorer.toml", include_str!("../chords/explorer.toml")),
];

/// Remote desktop and VM windows: their own machine runs its own chord, and they sync Caps Lock
/// back to this one, so chord here must leave Caps alone while they are in front.
pub fn remote_client(exe: &str) -> bool {
    // shortcut: fixed list of the common clients; make it a chord-file setting if users need others.
    ["mstsc.exe", "msrdc.exe", "vmconnect.exe", "vmware.exe", "vmplayer.exe", "virtualboxvm.exe"].contains(&exe)
}

/// Where chord files live when `--chords` isn't given: a `chords` folder in the current folder
/// (portable zip, development) wins; otherwise the per-user folder, e.g. `%APPDATA%\chord\chords`.
pub fn default_dir(local: &std::path::Path, per_user: Option<std::path::PathBuf>) -> std::path::PathBuf {
    match per_user {
        Some(dir) if !local.is_dir() => dir,
        _ => local.to_path_buf(),
    }
}

/// The parsed default files, for `resolve` to fall back on.
fn defaults() -> Vec<ChordFile> {
    static FILES: LazyLock<Vec<ChordFile>> = LazyLock::new(|| {
        let parse = |(name, text): (&str, &str)| parse_file(&format!("default {name}"), text).0;
        DEFAULTS.into_iter().filter_map(parse).map(|f| ChordFile { default: true, ..f }).collect()
    });
    FILES.clone()
}

/// Creates `dir` with an example file when it doesn't exist yet. An existing folder is never touched.
pub fn create_with_example(dir: &std::path::Path) -> std::io::Result<()> {
    if dir.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join("my-chords.toml"), include_str!("../assets/my-chords.toml"))
}

/// The user's chord files in `dir` and the defaults behind them, with the errors in the user's files.
pub fn load(dir: &std::path::Path) -> (Vec<ChordFile>, Vec<String>) {
    let (mut files, errors) = load_dir(dir);
    files.extend(defaults());
    (files, errors)
}

/// Every `*.toml` directly in `dir`, sorted by file name. A missing directory is an error, not a panic.
fn load_dir(dir: &std::path::Path) -> (Vec<ChordFile>, Vec<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => return (vec![], vec![format!("{}: {e}", dir.display())]),
    };
    let mut paths: Vec<_> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "toml"))
        .collect();
    paths.sort();

    let mut files = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let (file, file_errors) = parse_file(&name, &text);
                files.extend(file);
                errors.extend(file_errors);
            }
            Err(e) => errors.push(format!("{name}: {e}")),
        }
    }
    (files, errors)
}

/// Arguments for `cmd` that run a `shell` action exactly as written.
/// `/S` makes cmd strip only the outer quotes we add, never quotes inside the command.
pub fn cmd_line(command: &str) -> String {
    format!("/S /C \"{command}\"")
}

/// Chord key → anchored regex when it has `( … )` parts. Text outside parentheses is literal
/// and limited to chord letters; text inside is regex syntax.
fn compile_pattern(key: &str) -> Result<Option<regex::Regex>, String> {
    if !key.contains('(') {
        if key.is_empty() || !key.chars().all(|c| CHORD_CHARS.contains(c)) {
            return Err(format!("only these characters are allowed: {CHORD_CHARS}"));
        }
        return Ok(None);
    }
    let mut pattern = String::from("^");
    let mut depth = 0;
    for c in key.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 && !CHORD_CHARS.contains(c) => {
                return Err(format!("'{c}' outside ( ) must be one of {CHORD_CHARS}"));
            }
            _ => {}
        }
        if depth == 0 && c != ')' {
            pattern.push_str(&regex::escape(&c.to_string()));
        } else {
            pattern.push(c);
        }
    }
    pattern.push('$');
    regex::Regex::new(&pattern).map(Some).map_err(|e| format!("bad pattern: {e}"))
}

/// `$1`…`$9` in `text` → the pattern's captures.
fn fill(text: &str, captures: &regex::Captures) -> String {
    (1..captures.len()).rev().fold(text.to_string(), |text, n| {
        text.replace(&format!("${n}"), captures.get(n).map_or("", |m| m.as_str()))
    })
}

fn fill_chord(chord: &Chord, captures: &regex::Captures) -> Chord {
    let action = match &chord.action {
        Action::Shell(s) => Action::Shell(fill(s, captures)),
        Action::Palette(s) => Action::Palette(fill(s, captures)),
        other => other.clone(),
    };
    Chord { name: fill(&chord.name, captures), action, repeat: chord.repeat }
}

fn parse_chord(key: &str, value: &toml::Value) -> Result<(Chord, Option<regex::Regex>), String> {
    let pattern = compile_pattern(key)?;
    let toml::Value::Table(fields) = value else {
        return Err("must be a table like { name = \"…\", shortcut = \"…\" }".into());
    };
    let mut name = None;
    let mut actions = Vec::new();
    let mut launch = None;
    let mut on = None;
    let mut repeat = false;
    for (field, value) in fields {
        if field == "repeat" {
            repeat = value.as_bool().ok_or("'repeat' must be true or false")?;
            continue;
        }
        let toml::Value::String(s) = value else {
            return Err(format!("'{field}' must be a string"));
        };
        match field.as_str() {
            "name" => name = Some(s.clone()),
            "shortcut" => actions.push(Action::Shortcut(parse_shortcut(s)?)),
            "shell" => actions.push(Action::Shell(s.clone())),
            "palette" => actions.push(Action::Palette(s.clone())),
            "copy" if s == "path" => actions.push(Action::CopyPath),
            "copy" => return Err(format!("unknown copy '{s}' (path)")),
            "focus" => actions.push(Action::Focus { exe: s.to_lowercase(), launch: None }),
            "launch" => launch = Some(s.clone()),
            "on" => on = Some(s.clone()),
            "hints" => {
                let click = match s.as_str() {
                    "click" => Mouse::Click,
                    "right-click" => Mouse::RightClick,
                    "double-click" => Mouse::DoubleClick,
                    "middle-click" => Mouse::MiddleClick,
                    "scroll" => Mouse::Point,
                    "drag" => Mouse::Drag,
                    "hover" => Mouse::Hover,
                    "copy-path" => Mouse::Copy(Part::Path),
                    "copy-relative-path" => Mouse::Copy(Part::RelativePath),
                    "copy-name" => Mouse::Copy(Part::Name),
                    other => return Err(format!("hints \"{other}\" must be click, right-click, double-click, middle-click, scroll, drag, hover, copy-path, copy-relative-path or copy-name")),
                };
                actions.push(Action::Hints(Hint { click, taskbar: false }));
            }
            "window" => actions.push(Action::Window(
                Layout::parse(s).ok_or_else(|| format!("window \"{s}\" must be {}", layout::NAMES))?,
            )),
            "mouse" => actions.push(Action::Mouse(match s.as_str() {
                "click" => Mouse::Click,
                "right-click" => Mouse::RightClick,
                "double-click" => Mouse::DoubleClick,
                "triple-click" => Mouse::TripleClick,
                "middle-click" => Mouse::MiddleClick,
                "scroll-up" => Mouse::ScrollUp,
                "scroll-down" => Mouse::ScrollDown,
                "scroll-left" => Mouse::ScrollLeft,
                "scroll-right" => Mouse::ScrollRight,
                "back" => Mouse::Back,
                "forward" => Mouse::Forward,
                "drag" => Mouse::Drag,
                other => return Err(format!(
                    "mouse \"{other}\" must be click, right-click, double-click, triple-click, middle-click, scroll-up, scroll-down, scroll-left, scroll-right, back, forward or drag"
                )),
            })),
            other => return Err(format!("unknown field '{other}'")),
        }
    }
    let name = name.ok_or("missing 'name'")?;
    if let Some(command) = launch {
        match actions.as_mut_slice() {
            [Action::Focus { launch, .. }] => *launch = Some(command),
            _ => return Err("'launch' only goes together with 'focus'".into()),
        }
    }
    if let Some(target) = on {
        match (actions.as_mut_slice(), target.as_str()) {
            ([Action::Hints(hint)], "taskbar") => hint.taskbar = true,
            ([Action::Hints(_)], other) => return Err(format!("on \"{other}\" must be taskbar")),
            _ => return Err("'on' only goes together with 'hints'".into()),
        }
    }
    match <[Action; 1]>::try_from(actions) {
        Ok([action]) => Ok((Chord { name, action, repeat }, pattern)),
        Err(_) => Err("needs exactly one of 'shortcut', 'shell', 'palette', 'focus', 'mouse', 'hints', 'window', 'copy'".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> ChordFile {
        let (file, errors) = parse_file("x.toml", text);
        assert_eq!(errors, Vec::<String>::new());
        file.expect("file")
    }


    #[test]
    fn search_matches_every_word_in_the_chord_or_its_name() {
        let chords = vec![
            ("gd".to_string(), "Go to Downloads".to_string()),
            ("/ms".to_string(), "Mouse: pick scroll area".to_string()),
        ];
        let keys = |q| search(&chords, q).into_iter().map(|(c, _)| c).collect::<Vec<_>>();
        assert_eq!(keys("down"), ["gd"]);
        assert_eq!(keys("scroll mouse"), ["/ms"]);
        assert_eq!(keys("/m"), ["/ms"]);
        assert_eq!(keys(""), ["gd", "/ms"]);
        assert!(keys("zzz").is_empty());
    }
    #[test]
    fn panel_lists_what_the_typed_letters_can_still_become() {
        let row = |key: &str| (key.to_string(), String::new());
        let chords = [row("gd"), row("gr"), row("w(\\d+)"), row("x")];
        let groups = [row("g"), row("w")];
        assert_eq!(listed(&chords, &groups, ""), (chords.to_vec(), groups.to_vec()));
        // A group's whole prefix typed: its chords are the rows, the group itself goes.
        assert_eq!(listed(&chords, &groups, "g"), (vec![row("gd"), row("gr")], vec![]));
        // A pattern chord stays while the typed letters run past its literal part.
        assert_eq!(listed(&chords, &groups, "w12"), (vec![row("w(\\d+)")], vec![]));
        assert_eq!(listed(&chords, &groups, "q"), (vec![], vec![]));
    }

    #[test]
    fn the_status_names_the_chord_typed_or_counts_the_rest() {
        let row = |chord: &str, name: &str| (chord.to_string(), name.to_string());
        let rows = [row("/t", "Terminal"), row("/td", "Duplicate")];
        assert_eq!(status(&rows, "/t"), "Terminal");
        assert_eq!(status(&rows, "/"), "2 chords");
        assert_eq!(status(&[], "/tz"), "No chord");
        assert_eq!(status(&[row("(\\d+)g", "Go to line")], "12"), "Go to line");
    }

    #[test]
    fn a_chord_continues_only_while_a_longer_one_fits() {
        let chords = [("jx".to_string(), String::new()), ("(\\d+)g".to_string(), String::new())];
        assert!(continues(&chords, "jx"));
        assert!(!continues(&chords, "j;"));
    }

    #[test]
    fn parses_all_action_kinds() {
        let f = ok(r#"
            name = "Test"
            [chords]
            gd = { name = "Go to definition", shortcut = "f12" }
            "/t" = { name = "Terminal", shell = "wt" }
            ca = { name = "Collapse", palette = "Collapse Folders in Explorer" }
        "#);
        assert_eq!(f.chords.len(), 3);
        assert_eq!(f.chords["gd"].action, Action::Shortcut(parse_shortcut("f12").unwrap()));
        assert_eq!(f.chords["/t"].action, Action::Shell("wt".into()));
        assert_eq!(f.chords["ca"].action, Action::Palette("Collapse Folders in Explorer".into()));
        assert_eq!(f.chords["gd"].name, "Go to definition");
    }

    #[test]
    fn app_and_title_lowercased() {
        let f = ok(r#"
            name = "T"
            app = "Antigravity IDE.exe"
            title = "NVim"
            [chords]
        "#);
        assert_eq!(f.app.as_deref(), Some("antigravity ide.exe"));
        assert_eq!(f.title.as_deref(), Some("nvim"));
    }

    #[test]
    fn bad_chord_skipped_others_kept() {
        let (f, errors) = parse_file("x.toml", r#"
            name = "T"
            [chords]
            gd = { name = "ok", shortcut = "f12" }
            xx = { name = "typo", shorcut = "f1" }
            yy = { name = "two", shortcut = "f1", shell = "wt" }
            zz = { name = "none" }
            "A!" = { name = "letters", shortcut = "f1" }
            bb = { name = "bad key", shortcut = "ctrl+foo" }
        "#);
        let f = f.expect("file");
        assert_eq!(f.chords.keys().collect::<Vec<_>>(), vec!["gd"]);
        assert_eq!(errors.len(), 5, "{errors:?}");
        for key in ["xx", "yy", "zz", "A!", "bb"] {
            assert!(errors.iter().any(|e| e.contains(&format!("'{key}'"))), "no error for {key}: {errors:?}");
        }
    }

    #[test]
    fn syntax_error_rejects_file() {
        let (f, errors) = parse_file("x.toml", "name = ");
        assert!(f.is_none());
        assert_eq!(errors.len(), 1);
        assert!(errors[0].starts_with("x.toml: "), "{errors:?}");
    }

    #[test]
    fn unknown_top_level_key_is_error() {
        let (_, errors) = parse_file("x.toml", "nmae = \"X\"\n[chords]\n");
        assert!(errors.iter().any(|e| e.contains("nmae")), "{errors:?}");
    }

    #[test]
    fn cmd_line_keeps_inner_quotes() {
        let command = r#""C:\Program Files\X\x.exe" --open "a b""#;
        assert_eq!(cmd_line(command), format!("/S /C \"{command}\""));
    }

    #[test]
    fn utf8_bom_is_ignored() {
        ok("\u{FEFF}name = \"T\"\n[chords]\n");
    }

    /// One-chord file; `header` holds optional `app = …` / `title = …` lines.
    fn file(name: &str, header: &str, chord: &str) -> ChordFile {
        let text = format!("name = \"{name}\"\n{header}\n[chords]\n\"{chord}\" = {{ name = \"{name}\", shell = \"x\" }}\n");
        let (f, errors) = parse_file(name, &text);
        assert!(errors.is_empty(), "{errors:?}");
        f.unwrap()
    }

    fn winner<'a>(files: &'a [ChordFile], exe: &str, title: &str, chord: &str) -> Option<&'a str> {
        resolve(files, exe, title, chord).map(|r| r.file.file.as_str())
    }

    #[test]
    fn app_beats_global() {
        let files = [file("ed.toml", "app = \"code.exe\"", "gd"), file("g.toml", "", "gd")];
        assert_eq!(winner(&files, "code.exe", "", "gd"), Some("ed.toml"));
        assert_eq!(winner(&files, "notepad.exe", "", "gd"), Some("g.toml"));
    }

    #[test]
    fn app_case_insensitive() {
        let files = [file("a.toml", "app = \"Antigravity IDE.exe\"", "gd")];
        assert_eq!(winner(&files, "antigravity ide.exe", "", "gd"), Some("a.toml"));
        assert_eq!(winner(&files, "Antigravity IDE.exe", "", "gd"), Some("a.toml"));
    }

    #[test]
    fn title_beats_app_only() {
        let files = [
            file("vim.toml", "app = \"windowsterminal.exe\"\ntitle = \"nvim\"", "fe"),
            file("wt.toml", "app = \"windowsterminal.exe\"", "fe"),
        ];
        assert_eq!(winner(&files, "windowsterminal.exe", "README.md - NVIM", "fe"), Some("vim.toml"));
        assert_eq!(winner(&files, "windowsterminal.exe", "pwsh", "fe"), Some("wt.toml"));
    }

    #[test]
    fn title_unicode_case_insensitive() {
        let files = [file("v.toml", "title = \"việt\"", "/v")];
        assert_eq!(winner(&files, "notepad.exe", "VIỆT NAM", "/v"), Some("v.toml"));
    }

    #[test]
    fn global_title_beats_plain_global() {
        let files = [file("a.toml", "", "/e"), file("b.toml", "title = \"notes\"", "/e")];
        assert_eq!(winner(&files, "notepad.exe", "My Notes", "/e"), Some("b.toml"));
        assert_eq!(winner(&files, "notepad.exe", "Other", "/e"), Some("a.toml"));
    }

    #[test]
    fn same_tier_duplicate_reports_shadowed() {
        let files = [file("a.toml", "", "/e"), file("b.toml", "", "/e")];
        let r = resolve(&files, "notepad.exe", "", "/e").unwrap();
        assert_eq!(r.file.file, "a.toml");
        assert_eq!(r.shadowed, vec!["b.toml"]);
    }

    #[test]
    fn unknown_chord_is_none() {
        let files = [file("a.toml", "", "/e")];
        assert!(resolve(&files, "notepad.exe", "", "zz").is_none());
    }

    #[test]
    fn groups_come_from_files_that_apply_app_first() {
        let parse = |name: &str, text: &str| {
            let (f, errors) = parse_file(name, text);
            assert!(errors.is_empty(), "{errors:?}");
            f.unwrap()
        };
        let files = [
            parse("ag.toml", "name = \"A\"\napp = \"code.exe\"\n[groups]\n\"/w\" = \"Code windows\"\nm = \"Menu\"\n[chords]\n"),
            parse("g.toml", "name = \"G\"\n[groups]\n\"/w\" = \"Window\"\n\"/d\" = \"Desktop\"\n[chords]\n"),
            parse("np.toml", "name = \"N\"\napp = \"notepad.exe\"\n[groups]\nx = \"Other\"\n[chords]\n"),
        ];
        let pairs = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(available_groups(&files, "code.exe", ""), pairs(&[("/d", "Desktop"), ("/w", "Code windows"), ("m", "Menu")]));
        assert_eq!(available_groups(&files, "cmd.exe", ""), pairs(&[("/d", "Desktop"), ("/w", "Window")]));
    }

    #[test]
    fn group_name_must_be_a_string() {
        let (_, errors) = parse_file("x.toml", "name = \"X\"\n[groups]\n\"/w\" = 1\n[chords]\n");
        assert_eq!(errors, vec!["x.toml: group '/w' must be a string"]);
    }

    #[test]
    fn available_lists_winning_chords_sorted() {
        let files = [
            file("ag.toml", "app = \"code.exe\"", "gd"),
            file("g.toml", "", "gd"),
            file("h.toml", "", "/e"),
            file("other.toml", "app = \"notepad.exe\"", "xx"),
        ];
        let list: Vec<(String, String)> = available(&files, "code.exe", "");
        assert_eq!(
            list,
            vec![("/e".to_string(), "h.toml".to_string()), ("gd".to_string(), "ag.toml".to_string())]
        );
    }

    fn global(chords: &str) -> ChordFile {
        let (f, errors) = parse_file("g.toml", &format!("name = \"G\"\n[chords]\n{chords}\n"));
        assert!(errors.is_empty(), "{errors:?}");
        f.unwrap()
    }

    #[test]
    fn pattern_chord_matches_and_fills_captures() {
        let files = [global(r#"'/g(\d+)' = { name = "Go to line $1", shell = "echo $1" }"#)];
        let r = resolve(&files, "x.exe", "", "/g42").unwrap();
        assert_eq!(r.chord.name, "Go to line 42");
        assert_eq!(r.chord.action, Action::Shell("echo 42".into()));
    }

    #[test]
    fn pattern_literal_part_is_literal() {
        let files = [global(r#"'.(a+)' = { name = "x", shell = "x" }"#)];
        assert!(resolve(&files, "x.exe", "", ".aa").is_some());
        assert!(resolve(&files, "x.exe", "", "za").is_none());
        assert!(resolve(&files, "x.exe", "", ".ab").is_none());
    }

    #[test]
    fn exact_chord_beats_pattern() {
        let files = [global(
            r#"'/g(\d+)' = { name = "pattern", shell = "p" }
"/g1" = { name = "exact", shell = "e" }"#,
        )];
        assert_eq!(resolve(&files, "x.exe", "", "/g1").unwrap().chord.name, "exact");
    }

    #[test]
    fn bad_patterns_are_errors() {
        let (_, errors) = parse_file(
            "g.toml",
            "name = \"G\"\n[chords]\n'/g(\\d+' = { name = \"x\", shell = \"x\" }\n'Q(a)' = { name = \"x\", shell = \"x\" }\n",
        );
        assert_eq!(errors.len(), 2, "{errors:?}");
    }

    #[test]
    fn focus_and_mouse_actions_parse() {
        let f = global(
            r#""/a" = { name = "A", focus = "Antigravity IDE.exe", launch = "start x" }
"/b" = { name = "B", focus = "wt.exe" }
"/c" = { name = "C", mouse = "double-click" }"#,
        );
        assert_eq!(
            f.chords["/a"].action,
            Action::Focus { exe: "antigravity ide.exe".into(), launch: Some("start x".into()) }
        );
        assert_eq!(f.chords["/b"].action, Action::Focus { exe: "wt.exe".into(), launch: None });
        assert_eq!(f.chords["/c"].action, Action::Mouse(Mouse::DoubleClick));
    }

    #[test]
    fn tab_and_find_chords_mean_the_same_in_every_app() {
        let files = with_defaults(&[]);
        let name = |exe: &str, title: &str, chord: &str| resolve(&files, exe, title, chord).map(|found| found.chord.name.clone());
        for exe in ["chrome.exe", "firefox.exe", "antigravity ide.exe", "windowsterminal.exe"] {
            assert!(name(exe, "", "/tr").is_some_and(|n| n.starts_with("Reopen closed tab")), "{exe}");
        }
        // Ctrl+Shift+T toggles a table's total row there.
        assert_eq!(name("excel.exe", "", "/tr"), None);
        assert_eq!(name("windowsterminal.exe", "", "tn"), None);
        for (exe, title) in [("antigravity ide.exe", ""), ("windowsterminal.exe", "nvim")] {
            assert!(name(exe, title, "fg").is_some_and(|n| n.starts_with("Show Source Control")), "{exe}");
        }
    }

    #[test]
    fn mouse_side_buttons_and_horizontal_scroll_parse() {
        let f = global(
            r#""/1" = { name = "1", mouse = "back" }
"/2" = { name = "2", mouse = "forward" }
"/3" = { name = "3", mouse = "scroll-left" }
"/4" = { name = "4", mouse = "scroll-right" }"#,
        );
        assert_eq!(f.chords["/1"].action, Action::Mouse(Mouse::Back));
        assert_eq!(f.chords["/2"].action, Action::Mouse(Mouse::Forward));
        assert_eq!(f.chords["/3"].action, Action::Mouse(Mouse::ScrollLeft));
        assert_eq!(f.chords["/4"].action, Action::Mouse(Mouse::ScrollRight));
    }

    #[test]
    fn launch_without_focus_and_unknown_mouse_are_errors() {
        let (_, errors) = parse_file(
            "g.toml",
            "name = \"G\"\n[chords]\n\"/a\" = { name = \"x\", shell = \"x\", launch = \"y\" }\n\"/b\" = { name = \"x\", mouse = \"tickle\" }\n",
        );
        assert_eq!(errors.len(), 2, "{errors:?}");
    }

    #[test]
    fn hints_action_parses() {
        let f = global(r#"";" = { name = "Click", hints = "click" }"#);
        assert_eq!(f.chords[";"].action, Action::Hints(Hint { click: Mouse::Click, taskbar: false }));
        let f = global(r#""[" = { name = "New tab", hints = "middle-click" }"#);
        assert_eq!(f.chords["["].action, Action::Hints(Hint { click: Mouse::MiddleClick, taskbar: false }));
        let f = global(r#""/ms" = { name = "Scroll area", hints = "scroll" }"#);
        assert_eq!(f.chords["/ms"].action, Action::Hints(Hint { click: Mouse::Point, taskbar: false }));
        let f = global(r#""=" = { name = "Drag", hints = "drag" }"#);
        assert_eq!(f.chords["="].action, Action::Hints(Hint { click: Mouse::Drag, taskbar: false }));
        let f = global(r#""/mo" = { name = "Hover", hints = "hover" }"#);
        assert_eq!(f.chords["/mo"].action, Action::Hints(Hint { click: Mouse::Hover, taskbar: false }));
        let copies = |chord: &str| hint_prefix(&defaults(), "chrome.exe", "", chord);
        assert_eq!(copies("cpras"), Some((3, Hint { click: Mouse::Copy(Part::RelativePath), taskbar: false })));
    }

    #[test]
    fn triple_click_parses() {
        let f = global(r#""/m3" = { name = "Triple", mouse = "triple-click" }"#);
        assert_eq!(f.chords["/m3"].action, Action::Mouse(Mouse::TripleClick));
    }

    #[test]
    fn window_parses_and_rejects_unknown_layouts() {
        let f = global(r#""/wh" = { name = "Left", window = "left" }"#);
        assert_eq!(f.chords["/wh"].action, Action::Window(Layout::Left));
        let (_, errors) = parse_file("g.toml", "name = \"G\"\n[chords]\n\"/w\" = { name = \"x\", window = \"middle\" }\n");
        assert!(errors[0].starts_with("g.toml: chord '/w': window \"middle\" must be left, right,"), "{errors:?}");
    }

    #[test]
    fn copy_parses_only_path() {
        let (file, errors) = parse_file("a.toml", "name = \"a\"\n[chords]\ncp = { name = \"P\", copy = \"path\" }\nx = { name = \"X\", copy = \"name\" }");
        assert_eq!(file.unwrap().chords["cp"].action, Action::CopyPath);
        assert_eq!(errors, ["a.toml: chord 'x': unknown copy 'name' (path)"]);
    }

    #[test]
    fn repeat_parses_and_must_be_true_or_false() {
        let f = global(r#""j" = { name = "Down", mouse = "scroll-down", repeat = true }
"/e" = { name = "Explorer", shortcut = "win+e" }"#);
        assert!(f.chords["j"].repeat);
        assert!(!f.chords["/e"].repeat);
        let (_, errors) = parse_file("g.toml", "name = \"G\"\n[chords]\n\"j\" = { name = \"x\", shell = \"x\", repeat = \"yes\" }\n");
        assert_eq!(errors, vec!["g.toml: chord 'j': 'repeat' must be true or false"]);
    }

    #[test]
    fn hints_on_taskbar_parses_and_on_needs_hints() {
        let f = global(r#""/b" = { name = "Taskbar", hints = "click", on = "taskbar" }"#);
        assert_eq!(f.chords["/b"].action, Action::Hints(Hint { click: Mouse::Click, taskbar: true }));
        let (_, errors) = parse_file(
            "g.toml",
            "name = \"G\"\n[chords]\n\"/a\" = { name = \"x\", shell = \"x\", on = \"taskbar\" }\n\"/b\" = { name = \"x\", hints = \"click\", on = \"desk\" }\n",
        );
        assert_eq!(
            errors,
            vec![
                "g.toml: chord '/a': 'on' only goes together with 'hints'",
                "g.toml: chord '/b': on \"desk\" must be taskbar",
            ]
        );
    }

    #[test]
    fn hint_prefix_finds_the_hint_chord_at_the_start() {
        let files = vec![global(
            r#"";" = { name = "Click", hints = "click" }
"'" = { name = "Right", hints = "right-click" }
"/e" = { name = "Explorer", shortcut = "win+e" }"#,
        )];
        let find = |chord| hint_prefix(&files, "x.exe", "", chord);
        let hint = |click| Hint { click, taskbar: false };
        assert_eq!(find(";"), Some((1, hint(Mouse::Click))));
        assert_eq!(find(";aj"), Some((1, hint(Mouse::Click))));
        assert_eq!(find("'s"), Some((1, hint(Mouse::RightClick))));
        assert_eq!(find("/e"), None);
        assert_eq!(find(""), None);
    }

    #[test]
    fn missing_dir_is_error_not_panic() {
        let (files, errors) = load_dir(std::path::Path::new("/no/such/dir"));
        assert!(files.is_empty());
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn local_chords_folder_wins_over_the_per_user_one() {
        let local = std::env::temp_dir().join(format!("chord-test-local-{}", std::process::id()));
        let per_user = std::path::PathBuf::from("per-user");
        assert_eq!(default_dir(&local, Some(per_user.clone())), per_user);
        std::fs::create_dir_all(&local).unwrap();
        assert_eq!(default_dir(&local, Some(per_user)), local);
        assert_eq!(default_dir(&local, None), local);
        std::fs::remove_dir_all(&local).unwrap();
    }

    #[test]
    fn an_example_is_written_once_into_a_new_folder() {
        let dir = std::env::temp_dir().join(format!("chord-test-example-{}", std::process::id())).join("chords");
        create_with_example(&dir).unwrap();
        let (files, errors) = load(&dir);
        assert_eq!((files.len(), errors), (1 + DEFAULTS.len(), vec![]));
        std::fs::remove_file(dir.join("my-chords.toml")).unwrap();
        create_with_example(&dir).unwrap();
        assert!(!dir.join("my-chords.toml").exists(), "an existing folder must not be refilled");
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn default_files_have_no_errors() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/chords"));
        let (files, errors) = load_dir(dir);
        assert_eq!(errors, Vec::<String>::new());
        assert_eq!(files.len(), DEFAULTS.len());
        let gd = resolve(&files, "antigravity ide.exe", "", "gd").unwrap();
        assert_eq!(gd.chord.action, Action::Shortcut(parse_shortcut("f12").unwrap()));
        let next_sheet = resolve(&files, "excel.exe", "", "tn").unwrap();
        assert_eq!(next_sheet.chord.action, Action::Shortcut(parse_shortcut("ctrl+pagedown").unwrap()));
    }

    #[test]
    fn remote_clients_are_recognised_by_exe() {
        for exe in ["mstsc.exe", "msrdc.exe", "vmconnect.exe", "vmware.exe", "vmplayer.exe", "virtualboxvm.exe"] {
            assert!(remote_client(exe), "{exe}");
        }
        for exe in ["", "explorer.exe", "chrome.exe", "mstsc.exe.bak"] {
            assert!(!remote_client(exe), "{exe}");
        }
    }

    fn with_defaults(user: &[&str]) -> Vec<ChordFile> {
        let mut files: Vec<ChordFile> = user.iter().map(|text| ok(text)).collect();
        files.extend(defaults());
        files
    }

    fn name_of(files: &[ChordFile], exe: &str, chord: &str) -> Option<String> {
        resolve(files, exe, "", chord).map(|r| r.chord.name)
    }

    #[test]
    fn default_chords_are_found_by_what_they_do() {
        let chords = available(&defaults(), "chrome.exe", "");
        let found = |query: &str| search(&chords, query).into_iter().map(|(chord, _)| chord).collect::<Vec<_>>();
        assert_eq!(found("copy"), ["cpa", "cpf", "cpr"]);
        assert_eq!(found("tab new window"), ["/tw"]);
        assert_eq!(found("email"), ["/o"]);
        assert_eq!(found("downloads"), ["/ed"]);
    }

    #[test]
    fn a_default_chord_works_when_the_users_files_lack_it() {
        let files = with_defaults(&["name = 'Mine'\n[chords]\ngg = { name = 'Mine', shortcut = 'f1' }"]);
        assert_eq!(name_of(&files, "chrome.exe", "/tj").as_deref(), Some("Next tab"));
        assert_eq!(name_of(&files, "excel.exe", "/tj").as_deref(), Some("Next sheet"));
        assert_eq!(name_of(&files, "chrome.exe", "gg").as_deref(), Some("Mine"));
    }

    #[test]
    fn a_users_chord_beats_every_default_even_an_apps_own() {
        let files = with_defaults(&["name = 'Mine'\n[chords]\n'/tn' = { name = 'Mine', shortcut = 'f1' }"]);
        let found = resolve(&files, "windowsterminal.exe", "", "/tn").unwrap();
        assert_eq!((found.chord.name.as_str(), found.shadowed.len()), ("Mine", 0));
        assert_eq!(available(&files, "windowsterminal.exe", "").iter().find(|(c, _)| c == "/tn").unwrap().1, "Mine");
    }

    #[test]
    fn false_turns_a_default_off() {
        let everywhere = with_defaults(&["name = 'Mine'\n[chords]\n'/tx' = false"]);
        assert_eq!(name_of(&everywhere, "chrome.exe", "/tx"), None);
        assert_eq!(name_of(&everywhere, "windowsterminal.exe", "/tx"), None);
        assert!(!available(&everywhere, "chrome.exe", "").iter().any(|(c, _)| c == "/tx"));

        let in_excel = with_defaults(&["name = 'Mine'\napp = 'excel.exe'\n[chords]\n'/tx' = false"]);
        assert_eq!(name_of(&in_excel, "excel.exe", "/tx"), None);
        assert_eq!(name_of(&in_excel, "chrome.exe", "/tx").as_deref(), Some("Close tab"));
    }

    #[test]
    fn false_needs_a_plain_chord() {
        let (_, errors) = parse_file("x.toml", "name = 'Mine'\n[chords]\n'g(a)' = false\n'É' = false");
        assert_eq!(errors.len(), 2, "{errors:?}");
    }

    #[test]
    fn a_default_that_runs_at_once_gives_way_to_a_users_longer_chord() {
        // `j` scrolls and `]` shows labels on the first letter: `jk` and `]d` could never be typed.
        let files = with_defaults(&["name = 'Mine'\n[chords]\njk = { name = 'Mine', shortcut = 'f1' }\n']d' = { name = 'Mine', shortcut = 'f1' }"]);
        assert_eq!(name_of(&files, "chrome.exe", "j"), None);
        assert_eq!(hint_prefix(&files, "chrome.exe", "", "]d"), None);
        assert_eq!(name_of(&files, "chrome.exe", "k").as_deref(), Some("Scroll up (hold)"));
        // `/t` runs only when Space is let go, so longer chords don't hide it.
        let files = with_defaults(&["name = 'Mine'\n[chords]\n'/tz' = { name = 'Mine', shortcut = 'f1' }"]);
        assert_eq!(name_of(&files, "chrome.exe", "/t").as_deref(), Some("Open Windows Terminal"));
    }

    #[test]
    fn a_full_copy_of_the_defaults_resolves_as_it_did_without_them() {
        let (copy, _) = load_dir(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/chords")));
        let mut both = copy.clone();
        both.extend(defaults());
        for (exe, title) in [("chrome.exe", ""), ("windowsterminal.exe", ""), ("windowsterminal.exe", "nvim"), ("excel.exe", ""), ("antigravity ide.exe", "")] {
            assert_eq!(available(&both, exe, title), available(&copy, exe, title), "{exe} {title}");
        }
    }
}
