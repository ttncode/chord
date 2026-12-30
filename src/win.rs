//! Windows glue: low-level keyboard hook, SendInput, foreground app lookup.
//!
//! Threads: the hook thread only runs `Machine` and hands effects over with `try_send`;
//! it never blocks, because Windows silently drops a hook that takes longer than ~1 s.
//! The main thread does everything slow (printing, SendInput, process lookup).

use std::cell::RefCell;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT,
    WPARAM,
};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint, MonitorFromWindow};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentThread, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    GetAsyncKeyState, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, FindWindowExW, FindWindowW, GetCursorPos, GetForegroundWindow, GetWindowRect, GetMessageW, GetWindowTextW, GetWindowThreadProcessId,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, IsWindowVisible, LLKHF_INJECTED, MSG, PostThreadMessageW, SetCursorPos, SetTimer, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_SYSKEYDOWN, WM_TIMER,
};
use windows::core::{HSTRING, PWSTR, w};

use crate::config::{self, Action, Hint, Mouse};
use crate::{hints, uia};
use crate::panel;
use crate::layout::Layout;
use crate::link::Part;
use crate::uia::Source;
use crate::window;
use crate::keys::{Key, parse_shortcut};
use crate::machine::{Effect, Machine, Picked, STORM_MAX, STALE_MS, STORM_WINDOW_MS, Storm, VK_CAPITAL, VK_ESCAPE, VK_LCONTROL, VK_RCONTROL, VK_SPACE, AfterRepeat, after_repeat, step, glide_direction, glide_speed};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CAPS: [Key; 1] = [Key { vk: VK_CAPITAL, extended: false }];
const ESC: [Key; 1] = [Key { vk: VK_ESCAPE, extended: false }];

/// Marks our own SendInput events so the hook skips exactly those (and not other tools' injected input).
const TAG: usize = 0x4348_4F52;

static EFFECTS: OnceLock<SyncSender<Effect>> = OnceLock::new();
static HOOK: AtomicIsize = AtomicIsize::new(0);
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// Set when a feedback loop is detected: from then on the hook passes every key untouched.
static STOPPED: AtomicBool = AtomicBool::new(false);
/// Tick count (KBDLLHOOKSTRUCT.time) of the last physical key event the hook saw, auto-repeats included.
static LAST_KEY_MS: AtomicU32 = AtomicU32::new(0);
const WM_RESET_HOOK: u32 = WM_APP + 10;
const REINSTALL_EVERY_MS: u32 = 5 * 60 * 1000;

thread_local! {
    static MACHINE: RefCell<Machine> = const { RefCell::new(Machine::new()) };
}

/// False if another chord process already holds the keyboard hook.
pub fn claim_single_instance() -> bool {
    unsafe {
        // The handle is leaked on purpose: the mutex must live as long as the process.
        let created = CreateMutexW(None, true, w!("Local\\chord-ttncode-single-instance"));
        created.is_ok() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Prints into the terminal chord was started from, if any. False when there is none (Start menu,
/// Explorer, sign-in), so the caller knows nobody will see console output.
pub fn attach_console() -> bool {
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return false;
        }
        // A GUI program starts without standard handles; point stdout and stderr at the console.
        if let Ok(out) = CreateFileW(
            w!("CONOUT$"),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        ) {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, out);
            let _ = SetStdHandle(STD_ERROR_HANDLE, out);
        }
        true
    }
}

/// A message box, for when there is no terminal to print to.
pub fn message(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("chord"), MB_OK | MB_ICONINFORMATION);
    }
}

/// One chord-mode session: the app it started in and the chords usable there, read once.
struct Session {
    app: String,
    title: String,
    files: Vec<config::ChordFile>,
    chords: Vec<(String, String)>,
    groups: Vec<(String, String)>,
}

impl Session {
    fn start(dir: &Path) -> Self {
        let (exe, title) = foreground();
        let (files, _) = config::load(dir);
        let chords = config::available(&files, &exe, &title);
        let groups = config::available_groups(&files, &exe, &title);
        Self { chords, groups, files, app: exe, title }
    }

    fn view(&self, buffer: &str) -> panel::View {
        let (rows, groups) = config::listed(&self.chords, &self.groups, buffer);
        panel::View {
            app: self.app.clone(),
            typed: buffer.to_string(),
            rows,
            groups,
            search: false,
            selected: None,
        }
    }

    fn search_view(&self, query: &str, selected: Option<usize>) -> panel::View {
        let rows = config::search(&self.chords, query);
        let (_, groups) = config::listed(&self.chords, &self.groups, query);
        panel::View { app: self.app.clone(), typed: query.to_string(), rows, groups, search: true, selected }
    }

    fn after_repeat(&self, ran: &Option<(String, String)>, buffer: &str) -> Option<AfterRepeat> {
        let ran = ran.as_ref().map(|(typed, chord)| (typed.as_str(), chord.as_str()));
        after_repeat(ran, buffer, |c| self.repeat_action(c).is_some(), |b| config::continues(&self.chords, b))
    }

    /// The action of `chord` if it is a `repeat` chord here.
    fn repeat_action(&self, chord: &str) -> Option<Action> {
        let found = config::resolve(&self.files, &self.app, &self.title, chord)?;
        found.chord.repeat.then_some(found.chord.action)
    }

    /// Length of the hint chord `chord` starts with (`;` in `;aj`), and its click kind.
    fn hint_prefix(&self, chord: &str) -> Option<(usize, Hint)> {
        config::hint_prefix(&self.files, &self.app, &self.title, chord)
    }
}

/// A `repeat` chord whose last letter is held: it runs again at `next` until the letter is let go.
struct Held {
    action: Action,
    next: Instant,
}

/// Held scrolling repeats one tap like a held arrow key in Chrome on a Mac: macOS key repeat
/// is 30 ms after about 225 ms; Chrome animates each step. Other actions repeat like a held key.
const SCROLL_DELAY: Duration = Duration::from_millis(225);
const SCROLL_EVERY: Duration = Duration::from_millis(30);
const SCROLL_STEP: i32 = window::TAP_STEP;
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(100);

impl Held {
    fn start(chord: &str, action: Action) -> Self {
        say!("  -> {chord} (held)");
        without_shift(|| run_action(&action));
        let delay = if matches!(action, Action::Mouse(_)) { SCROLL_DELAY } else { REPEAT_DELAY };
        Self { action, next: Instant::now() + delay }
    }

    fn tick(&mut self) {
        let smooth = match &self.action {
            Action::Mouse(m) => window::scroll(*m, SCROLL_STEP),
            _ => false,
        };
        if !smooth {
            without_shift(|| run_action(&self.action));
        }
        // From now, not from the missed deadline: a slow action must not queue a burst of catch-up runs.
        self.next = Instant::now() + if smooth { SCROLL_EVERY } else { REPEAT_EVERY };
    }
}

/// The pointer gliding while arrows are held in chord mode.
struct Glide {
    direction: (f64, f64),
    started: Instant,
    last: Instant,
    /// Kept in fractions: at low speed one tick moves less than a pixel.
    at: (f64, f64),
}

const GLIDE_EVERY: Duration = Duration::from_millis(8);
/// A tap moves this far at once, so short taps nudge the pointer by a few pixels.
const GLIDE_NUDGE: f64 = 3.0;

impl Glide {
    fn start(direction: (f64, f64)) -> Self {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        let now = Instant::now();
        let mut glide = Self { direction, started: now, last: now, at: (f64::from(p.x), f64::from(p.y)) };
        glide.step(GLIDE_NUDGE);
        glide
    }

    fn tick(&mut self) {
        let now = Instant::now();
        // shortcut: speed is in physical pixels, so it feels faster on a low-DPI screen; scale by DPI if it bothers.
        let speed = glide_speed(now.duration_since(self.started).as_millis() as u64);
        let distance = speed * now.duration_since(self.last).as_secs_f64();
        self.last = now;
        self.step(distance);
    }

    fn step(&mut self, distance: f64) {
        self.at.0 += self.direction.0 * distance;
        self.at.1 += self.direction.1 * distance;
        let (x, y) = (self.at.0.round() as i32, self.at.1.round() as i32);
        let mut p = POINT::default();
        window::move_pointer(x, y);
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        // Stopped at a screen edge (or the real mouse moved): carry on from where the pointer is.
        if (p.x - x).abs() > 1 || (p.y - y).abs() > 1 {
            self.at = (f64::from(p.x), f64::from(p.y));
        }
    }
}

/// Hint labels on screen: the letters typed after `key` pick a target.
struct Hints {
    key: String,
    kind: Mouse,
    area: RECT,
    targets: Vec<(hints::Rect, String)>,
    /// What to label again when Caps Lock asks for the next pick.
    hint: Hint,
    /// Targets are scroll areas: each label sits where the pointer will go.
    areas: bool,
    /// For `Mouse::Copy`: what each target copies.
    sources: Vec<(hints::Rect, Source)>,
    /// Labels still to check for something drawn over them; None once done.
    overlaps: Option<hints::Overlaps>,
    /// Labels of targets found covered, for those they held back.
    freed: Vec<String>,
    toast: Option<Toast>,
    /// Where each target's label goes.
    places: Vec<(hints::Rect, (i32, i32))>,
}

/// A notification toast labelled along with the taskbar.
struct Toast {
    window: HWND,
    area: RECT,
    /// Its targets, and where their labels go: Windows draws toasts above chord's overlay, so a label
    /// on the toast itself would be hidden.
    spots: Vec<(hints::Rect, (i32, i32))>,
}

impl Hints {
    fn scan(hwnd: HWND, key: &str, hint: Hint) -> Option<Self> {
        let kind = hint.click;
        if uia::DEBUG.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = std::fs::write("hints-debug.txt", "");
        }
        // Electron apps (Postman, Antigravity) build their accessibility tree only once asked, and
        // drop it again after a while unused: a read can fail or come back empty while it rebuilds.
        let areas = std::cell::Cell::new(false);
        let mut sources = Vec::new();
        let mut elements = Vec::new();
        let toast = if hint.taskbar { uia::toast_window() } else { None };
        let mut read = || {
            areas.set(false);
            if let Mouse::Copy(_) = kind {
                sources = hints::to_copy(uia::copy_sources(hwnd, &exe_of(hwnd).unwrap_or_default())?);
                return Ok(sources.iter().map(|&(r, _)| r).collect());
            }
            if kind == Mouse::Point {
                // Apps that scroll on their own report no scroll areas: label what's clickable instead,
                // and the pane holding the picked element is the one the wheel scrolls.
                let found = uia::scrollable_rects(hwnd).map(hints::areas);
                if matches!(&found, Ok(rects) if !rects.is_empty()) {
                    areas.set(true);
                    return found;
                }
            }
            elements = uia::clickable_rects(hwnd)?;
            if let Some((window, _)) = toast {
                elements.extend(uia::clickable_rects(window).unwrap_or_default());
            }
            Ok(hints::targets(elements.clone()))
        };
        let mut result = read();
        for wait in [300, 600] {
            if matches!(&result, Ok(rects) if !rects.is_empty()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(wait));
            result = read();
        }
        let rects = match result {
            Ok(rects) if !rects.is_empty() => rects,
            Ok(_) => {
                say!("  -> nothing to label here");
                return None;
            }
            Err(e) => {
                say!("  ! could not read this window's buttons: {e}");
                return None;
            }
        };
        let mut area = window_area(hwnd);
        let areas = areas.get();
        // Labels change after a drop, and so do their widths: check again until nothing drops.
        // Scroll area labels sit apart (see `spot`), so none drop.
        let mut rects = rects;
        let (labels, places) = loop {
            let labels = hints::labels(rects.len());
            let places = hints::place_labels(&rects, &panel::hint_sizes(area, &labels));
            if areas || places.len() == rects.len() {
                break (labels, places);
            }
            rects = places.into_iter().map(|(r, _)| r).collect();
        };
        let targets = rects.into_iter().zip(labels).collect::<Vec<_>>();
        let toast = toast.map(|(window, visible)| Toast::place_labels(window, visible, area, &targets));
        if let Some(toast) = &toast {
            // The overlay has to reach the labels too.
            let left = toast.spots.iter().map(|(_, (x, _))| *x).min().unwrap_or(area.left);
            area = RECT {
                left: area.left.min(left),
                top: area.top.min(toast.area.top),
                right: area.right.max(toast.area.right),
                bottom: area.bottom.max(toast.area.bottom),
            };
        }
        let pages = uia::web_pages(hwnd);
        let in_page = |r: hints::Rect| {
            let (x, y) = ((r.0 + r.2) / 2, (r.1 + r.3) / 2);
            pages.iter().any(|p| (p.0..p.2).contains(&x) && (p.1..p.3).contains(&y))
        };
        let overlaps = (!elements.is_empty()).then(|| hints::Overlaps::new(elements, in_page));
        Some(Self { key: key.to_string(), kind, area, targets, hint, areas, sources, overlaps, freed: Vec::new(), toast, places })
    }

    /// Checks one label (up to 0.2 s) and takes it off the screen when the page draws something over its
    /// element. Labels show before this: a page with a popup open can need seconds of checks.
    fn check_next(&mut self, typed: &str) {
        let Some(overlaps) = &mut self.overlaps else { return };
        let Some((target, element)) = overlaps.next() else {
            self.overlaps = None;
            return;
        };
        let shown = self.targets.iter().position(|&(r, _)| r == target);
        let takes_click = uia::takes_click(target, element);
        if !takes_click {
            overlaps.remove(element);
        }
        match shown {
            Some(i) if !takes_click => self.freed.push(self.targets.remove(i).1),
            None if takes_click => {
                let Some(places) = self.places_with(target) else { return };
                let Some(label) = self.freed.pop() else { return };
                self.targets.push((target, label));
                self.places = places;
            }
            _ => return,
        }
        self.show(typed);
    }

    /// Where the labels go with one more, on `target`; None when that one finds no room.
    fn places_with(&self, target: hints::Rect) -> Option<Vec<(hints::Rect, (i32, i32))>> {
        let label = self.freed.last()?;
        let (mut rects, mut labels): (Vec<_>, Vec<_>) = self.targets.iter().cloned().unzip();
        rects.push(target);
        labels.push(label.clone());
        let places = hints::place_labels(&rects, &panel::hint_sizes(self.area, &labels));
        (places.len() == rects.len()).then_some(places)
    }

    fn show(&self, typed: &str) {
        // Labels sit on each element's top-left corner, so they don't hide its text.
        let visible = self
            .targets
            .iter()
            .filter(|(_, label)| label.starts_with(typed))
            .map(|&(r, ref label)| {
                let around_toast = self.toast.as_ref().and_then(|t| t.spot(r));
                let (x, y) = around_toast.unwrap_or_else(|| if self.areas { self.spot(r) } else { self.place(r) });
                (POINT { x, y }, label.clone())
            })
            .collect();
        panel::show_hints(self.area, visible, typed);
    }

    fn place(&self, r: hints::Rect) -> (i32, i32) {
        self.places.iter().find(|(target, _)| *target == r).map_or((r.0, r.1), |&(_, place)| place)
    }

    fn spot(&self, r: hints::Rect) -> (i32, i32) {
        hints::spot(r, &self.targets.iter().map(|&(r, _)| r).collect::<Vec<_>>())
    }

    /// Labels are letters only: a symbol typed on them starts another chord (`;` then `'`).
    fn starts_other_chord(&self, typed: &str) -> bool {
        typed.ends_with(|c: char| c.is_ascii_punctuation())
    }

    fn has(&self, label: &str) -> bool {
        self.targets.iter().any(|(_, l)| l == label)
    }

    fn click(&self, label: &str) {
        match self.targets.iter().find(|(_, l)| l == label) {
            // The click would land on the app behind it.
            Some(&(r, _)) if self.toast.as_ref().is_some_and(|t| t.spot(r).is_some() && !t.still_there()) => {
                say!("  -> the notification is gone");
            }
            Some(&(r, _)) => {
                let (x, y) = if self.areas { self.spot(r) } else { ((r.0 + r.2) / 2, (r.1 + r.3) / 2) };
                if uia::DEBUG.load(std::sync::atomic::Ordering::Relaxed) {
                    say!("  -> {label} at ({x}, {y}): {}", uia::describe_at(x, y));
                }
                match self.kind {
                    Mouse::Drag => window::drag_at(x, y),
                    Mouse::Point => {
                        window::move_pointer(x, y);
                        // A picked area is the choice: the next scroll must not aim at a bigger one.
                        let front = unsafe { GetForegroundWindow() };
                        *AIMED.lock().unwrap_or_else(|e| e.into_inner()) = Some((front.0 as isize, (x, y), uia::focused_terminal_pane(front)));
                    }
                    Mouse::Hover => window::move_pointer(x, y),
                    Mouse::Copy(part) => self.copy(r, part),
                    click => click_and_return(x, y, click),
                }
            }
            None => say!("  -> no hint '{label}'"),
        }
    }

    fn copy(&self, target: hints::Rect, part: Part) {
        match self.sources.iter().find(|(r, _)| *r == target) {
            Some((_, Source::Address(address))) => window::copy_link(address, part),
            Some((_, Source::ShellItem(file))) => match uia::select(file) {
                Ok(()) => window::copy_selected(part),
                Err(e) => say!("  ! could not select the file: {e}"),
            },
            Some((_, Source::EditorItem)) => copy_from_editor(target, part),
            None => {}
        }
    }
}

impl Toast {
    fn place_labels(window: HWND, visible: hints::Rect, taskbar: RECT, targets: &[(hints::Rect, String)]) -> Self {
        let area = window_area(window);
        let on_toast = |r: hints::Rect| r.0 >= area.left && r.1 >= area.top && r.2 <= area.right && r.3 <= area.bottom;
        let (rects, labels): (Vec<_>, Vec<_>) = targets.iter().filter(|&&(r, _)| on_toast(r)).cloned().unzip();

        let spots = hints::around_toast(&rects, &panel::hint_sizes(taskbar, &labels), visible);
        Self { window, area, spots: rects.into_iter().zip(spots).collect() }
    }

    fn spot(&self, target: hints::Rect) -> Option<(i32, i32)> {
        self.spots.iter().find(|(r, _)| *r == target).map(|&(_, spot)| spot)
    }

    /// Toasts leave by themselves after a few seconds, and the next one can have another size.
    fn still_there(&self) -> bool {
        !window::is_cloaked(self.window) && window_area(self.window) == self.area
    }
}

fn window_area(hwnd: HWND) -> RECT {
    let mut area = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut area) };
    area
}

/// Copies through the right-click menu of the file at `row` in a VS Code app: only the app knows the
/// path, which can be on another machine (WSL, SSH).
fn copy_from_editor(row: hints::Rect, part: Part) {
    let editor = unsafe { GetForegroundWindow() };
    click_and_return((row.0 + row.2) / 2, (row.1 + row.3) / 2, Mouse::RightClick);
    // shortcut: English menu names only; add other languages if asked.
    let entry = if part == Part::RelativePath { "Copy Relative Path" } else { "Copy Path" };
    let Some((x, y)) = uia::menu_entry_at(editor, entry) else {
        send_combo(&ESC);
        say!("  -> no \"{entry}\" in this item's menu");
        return;
    };
    // VS Code ignores clicks on a menu that has just opened.
    std::thread::sleep(MENU_READY);
    let path = window::text_copied_by(|| click_and_return(x, y, Mouse::Click));
    match path {
        Some(path) if part == Part::Name => window::copy_link(&path, part),
        Some(path) if part == Part::RelativePath => window::copy(&path.replace('\\', "/")),
        Some(_) => {}
        None => {
            send_combo(&ESC);
            say!("  -> the app copied nothing");
        }
    }
}

const MENU_READY: Duration = Duration::from_millis(250);
const CLICK_WAIT: Duration = Duration::from_millis(100);
/// From a label's click until the window is worth labelling again.
const PICK_SETTLE: Duration = Duration::from_millis(250);

/// Clicks at (`x`, `y`) and puts the pointer back where it was.
fn click_and_return(x: i32, y: i32, click: Mouse) {
    let mut from = POINT::default();
    let _ = unsafe { GetCursorPos(&mut from) };

    window::move_pointer(x, y);
    without_shift(|| window::mouse(click));

    // Apps that open a menu at GetCursorPos read it only when they handle the click.
    // shortcut: fixed wait; a slower app opens its menu at the old spot, raise it if that shows up.
    std::thread::sleep(CLICK_WAIT);
    // Not `move_pointer`: its absolute coordinates round, and the pointer would creep click by click.
    let _ = unsafe { SetCursorPos(from.x, from.y) };

    // The click may have changed what is under the unmoved pointer.
    *AIMED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn run(chords_dir: PathBuf) {
    unsafe {
        // Physical pixels everywhere, so UI Automation rectangles, the cursor and the overlay agree.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let (tx, rx) = sync_channel(64);
    EFFECTS.set(tx).expect("run() called twice");
    std::thread::spawn(hook_thread);
    panel::start(chords_dir.clone());

    // If chord was killed (or crashed) while Caps Lock was held, the keyboard left the light flipped.
    resync_caps_light();
    say!("chord running. Chord files: {}", chords_dir.display());
    let (files, errors) = config::load(&chords_dir);
    for f in &files {
        say!("  loaded {} \"{}\" ({} chords)", f.file, f.name, f.chords.len());
    }
    print_errors(&errors);
    say!("  Hold Caps Lock, then hold Space, type a chord, release Space.");
    say!("  Emergency exit: Ctrl + Space + Esc (or Ctrl+C here).");

    let mut session: Option<Session> = None;
    // Something ran since `session` was read: another window may be in front, with other chords.
    let mut acted = false;
    let mut hints: Option<Hints> = None;
    let mut buffer = String::new();
    let mut picked = Picked::default();
    // The label pick made last, and when: Caps Lock with nothing typed after it labels the window again.
    let mut last_pick: Option<(Hint, Instant)> = None;
    // The last chord run with Caps Lock or Shift: (the hook's letters, the part after a pick).
    let mut kept: Option<(String, String)> = None;
    let mut storm = Storm::default();
    let started = Instant::now();
    let mut held: Option<Held> = None;
    // (typed letters, chord) of the repeat chord run last, so releasing Space doesn't run it once more.
    let mut ran: Option<(String, String)> = None;
    // Open search: its text, the highlighted row, and the window in front when it opened.
    let mut search: Option<(String, Option<usize>, HWND)> = None;
    let mut glide: Option<Glide> = None;
    loop {
        // A release can miss the hook (lock, an admin window in front): then no effect ends these.
        // A held key auto-repeats, so a silent keyboard means it was let go. GetAsyncKeyState can't
        // tell: keys the hook swallows (Space, arrows) never reach it and always read as up.
        if unsafe { GetTickCount() }.wrapping_sub(LAST_KEY_MS.load(Ordering::Relaxed)) > STALE_MS {
            held = None;
            glide = None;
        }
        let effect = match (&mut held, &mut glide) {
            (None, Some(g)) => match rx.recv_timeout(GLIDE_EVERY) {
                Ok(effect) => effect,
                Err(RecvTimeoutError::Timeout) => {
                    g.tick();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            },
            (Some(h), _) => match rx.recv_timeout(h.next.saturating_duration_since(Instant::now())) {
                Ok(effect) => effect,
                Err(RecvTimeoutError::Timeout) => {
                    h.tick();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            },
            (None, None) if hints.as_ref().is_some_and(|h| h.overlaps.is_some()) => match rx.recv_timeout(Duration::ZERO) {
                Ok(effect) => effect,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(h) = &mut hints {
                        let typed = buffer.strip_prefix(h.key.as_str()).unwrap_or_default().to_string();
                        h.check_next(&typed);
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            },
            // Duration::MAX makes recv_timeout wait like recv.
            (None, None) => match rx.recv_timeout(if search.is_some() { Duration::from_millis(250) } else { Duration::MAX }) {
                Ok(effect) => effect,
                Err(RecvTimeoutError::Timeout) => {
                    // Search swallows the keyboard, so it closes once the user moves to another window.
                    if search.as_ref().is_some_and(|(_, _, w)| *w != unsafe { GetForegroundWindow() }) {
                        search = None;
                        panel::hide();
                        reset_hook();
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            },
        };
        held = None;
        if !matches!(effect, Effect::Glide(_)) {
            glide = None;
        }
        let ours = matches!(effect, Effect::ToggleCaps | Effect::ResyncCapsLight | Effect::Fire(_) | Effect::FireKeep(_));
        if ours && storm.hit(started.elapsed().as_millis() as u64) {
            stop_for_loop();
        }
        match effect {
            Effect::KeyUp => {}
            Effect::Enter => {
                window::put_down();
                ran = None;
                search = None;
                buffer.clear();
                picked = Picked::default();
                end_hints(&mut hints);
                let s = Session::start(&chords_dir);
                panel::show(s.view(""));
                session = Some(s);
                acted = false;
                show("");
            }
            Effect::Show(chord) | Effect::Erase(chord) => {
                let typed_letter = matches!(effect, Effect::Show(_));
                buffer = picked.typed(chord.as_str()).to_string();
                show(&buffer);
                if let Some(h) = &hints {
                    match buffer.strip_prefix(h.key.as_str()) {
                        // No label starts with another one, so a whole label needs no Space release.
                        Some(typed) if typed_letter && h.has(typed) => {
                            last_pick = Some((h.hint, Instant::now()));
                            click_hint(&mut hints, &buffer);
                            picked.pick();
                            buffer.clear();
                            ran = None;
                            acted = true;
                            continue;
                        }
                        Some(typed) if typed_letter && h.starts_other_chord(typed) => {
                            end_hints(&mut hints);
                            picked.restart();
                            buffer = picked.after(chord.as_str()).to_string();
                            show(&buffer);
                        }
                        Some(typed) => {
                            h.show(typed);
                            continue;
                        }
                        None => end_hints(&mut hints),
                    }
                }
                let next = session.as_ref().filter(|_| typed_letter).and_then(|s| s.after_repeat(&ran, &buffer));
                if next == Some(AfterRepeat::NewChord) {
                    picked.restart();
                    buffer = picked.after(chord.as_str()).to_string();
                    ran = None;
                    show(&buffer);
                }
                if typed_letter && buffer.len() == 1 && acted {
                    session = Some(Session::start(&chords_dir));
                    acted = false;
                }
                let Some(s) = &session else { continue };
                let candidate = match next {
                    Some(AfterRepeat::Rerun(chord)) => chord,
                    _ => buffer.clone(),
                };
                if let Some(action) = s.repeat_action(&candidate).filter(|_| typed_letter) {
                    panel::show(s.view(&candidate));
                    // Tap only: a held key would flicker the window through every frame of its layout.
                    if matches!(action, Action::Window(_)) {
                        say!("  -> {candidate}");
                        without_shift(|| run_action(&action));
                    } else {
                        held = Some(Held::start(&candidate, action));
                    }
                    ran = Some((buffer.clone(), candidate));
                    acted = true;
                    continue;
                }
                // Exactly a hint chord: show its labels.
                hints = match s.hint_prefix(&buffer) {
                    Some((len, kind)) if len == buffer.len() => {
                        let opened = open_hints(&buffer, "", kind);
                        if opened.is_none() {
                            // Nothing to pick: `/ms` then `j` still scrolls, and Caps Lock looks again.
                            last_pick = Some((kind, Instant::now()));
                            picked.pick();
                            buffer.clear();
                        }
                        opened
                    }
                    _ => None,
                };
                if hints.is_none() {
                    panel::show(s.view(&buffer));
                }
            }
            Effect::FireKeep(letters) => {
                let letters = letters.as_str();
                let mut chord = match &kept {
                    Some((raw, chord)) if picked.is_empty() && raw == letters => chord.clone(),
                    _ => picked.after(letters).to_string(),
                };
                acted = true;
                // A Caps tap ran (and cleared) the typed letters; Shift + letter keeps them.
                if chord == buffer {
                    // `jj` ran `j` twice: Caps runs `j` again.
                    if let Some((_, repeated)) = ran.take().filter(|(typed, _)| *typed == chord) {
                        chord = repeated;
                    }
                    buffer.clear();
                    picked = Picked::default();
                } else {
                    match session.as_ref().and_then(|s| s.after_repeat(&ran, &chord)) {
                        Some(AfterRepeat::Rerun(swapped)) => chord = swapped,
                        Some(AfterRepeat::NewChord) => {
                            chord = chord.split_off(buffer.len());
                            buffer.clear();
                            picked.pick();
                            ran = None;
                        }
                        None => {}
                    }
                }
                kept = Some((letters.to_string(), chord.clone()));
                let Some(s) = &session else { continue };
                if let (true, Some((hint, at))) = (chord.is_empty(), last_pick) {
                    // The click may still be changing the window.
                    std::thread::sleep(PICK_SETTLE.saturating_sub(at.elapsed()));
                    end_hints(&mut hints);
                    hints = open_hints("", "", hint);
                    if hints.is_none() {
                        panel::show(s.view(""));
                    }
                    continue;
                }
                let chord = chord.as_str();
                let open = hints.as_ref().filter(|h| chord.starts_with(h.key.as_str())).map(|h| h.hint);
                match open.or_else(|| s.hint_prefix(chord).map(|(_, hint)| hint)) {
                    // Caps repeat or Shift on a hint chord or a label pick: click the label if labels
                    // are up, then show fresh labels for the next pick (the click may change the window).
                    Some(kind) => {
                        last_pick = Some((kind, Instant::now()));
                        if click_hint(&mut hints, chord) {
                            std::thread::sleep(PICK_SETTLE.saturating_sub(CLICK_WAIT));
                        }
                        let key = s.hint_prefix(&buffer).map_or(0, |(len, _)| len);
                        hints = open_hints(&buffer[..key], &buffer[key..], kind);
                        if hints.is_none() {
                            panel::show(s.view(&buffer));
                        }
                    }
                    None => {
                        end_hints(&mut hints);
                        fire(&chords_dir, chord);
                        panel::show(s.view(&buffer));
                    }
                }
                show(&buffer);
            }
            Effect::Search(query) => {
                window::put_down();
                let Some(s) = &session else { continue };
                let window = search.take().map_or_else(|| unsafe { GetForegroundWindow() }, |(_, _, w)| w);
                let mut view = s.search_view(query.as_str(), None);
                view.selected = (!view.rows.is_empty()).then_some(0);
                search = Some((query.as_str().to_string(), view.selected, window));
                panel::show(view);
            }
            Effect::Move { down } => {
                let (Some(s), Some((query, selected, _))) = (&session, &mut search) else { continue };
                let mut view = s.search_view(query, None);
                *selected = step(*selected, view.rows.len(), down);
                view.selected = *selected;
                panel::show(view);
            }
            Effect::Glide(arrows) => {
                let direction = glide_direction(arrows);
                match &mut glide {
                    _ if direction == (0.0, 0.0) => glide = None,
                    // A second arrow turns the glide without losing its speed.
                    Some(g) => g.direction = direction,
                    None => {
                        // The list would cover the pointer it is moving.
                        panel::hide_now();
                        glide = Some(Glide::start(direction));
                    }
                }
            }
            Effect::Pick => {
                panel::hide();
                let (Some(s), Some((query, Some(i), _))) = (&session, search.take()) else { continue };
                let Some((chord, _)) = s.search_view(&query, None).rows.into_iter().nth(i) else { continue };
                if s.hint_prefix(&chord).is_some() {
                    // shortcut: label chords need Space held to type the label, so search only shows their keys.
                    say!("  -> {chord} shows labels: hold Caps Lock + Space and type it");
                } else {
                    fire(&chords_dir, &chord);
                }
                window::put_down();
            }
            Effect::Cancel => {
                window::put_down();
                search = None;
                panel::hide();
                end_hints(&mut hints);
                say!("  (cancelled)");
            }
            Effect::Fire(letters) => {
                panel::hide();
                let chord = picked.after(letters.as_str());
                let hint_chord = session.as_ref().is_some_and(|s| s.hint_prefix(chord).is_some());
                let copies = hints.as_ref().filter(|h| h.key == chord).and_then(|h| if let Mouse::Copy(part) = h.kind { Some(part) } else { None });
                if chord.is_empty() || ran.take().is_some_and(|(typed, _)| typed == chord) {
                    // Already ran: a label once it was typed, a repeat chord while its letter was held.
                    // Or a label chord that found nothing to label.
                } else if let Some(part) = copies {
                    end_hints(&mut hints);
                    window::copy_selected(part);
                } else if !click_hint(&mut hints, chord) {
                    if hint_chord {
                        say!("  -> no labels on screen to pick from");
                    } else {
                        fire(&chords_dir, chord);
                    }
                }
                // Space is up: a window carried to another desktop lands there.
                window::put_down();
            }
            Effect::Drop => {
                if window::carrying() {
                    window::mouse(Mouse::Drag);
                }
            }
            Effect::CancelDrag => cancel_drag(),
            Effect::ToggleCaps => send_combo(&CAPS),
            Effect::ResyncCapsLight => resync_caps_light(),
            Effect::Quit => {
                cancel_drag();
                window::put_down();
                say!("\nemergency exit");
                panel::remove_tray();
                std::process::exit(0);
            }
        }
    }
}

/// Ends a `drag` without dropping what it carries: Esc for the app, then the button up.
fn cancel_drag() {
    if !window::carrying() {
        return;
    }
    // Quitting (Ctrl+Space+Esc) holds Ctrl, and Ctrl+Esc would open the Start menu.
    for vk in [VK_LCONTROL, VK_RCONTROL] {
        if unsafe { GetAsyncKeyState(i32::from(vk)) } < 0 {
            unsafe { SendInput(&[key_input(vk, 0, KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32) };
        }
    }
    send_combo(&ESC);
    // The app must see Esc before the button comes up, or it takes that as a drop.
    std::thread::sleep(Duration::from_millis(100));
    if window::carrying() {
        window::mouse(Mouse::Drag);
    }
}

/// Hides the panel, then labels the window in front (or the taskbar and any notification toast); `key` is the typed part before the label.
fn open_hints(key: &str, typed: &str, hint: Hint) -> Option<Hints> {
    panel::hide_now();
    let hwnd = match hint.taskbar {
        true => find_taskbar()?,
        false if window::desktop_in_front() => find_desktop_icons()?,
        false => unsafe { GetForegroundWindow() },
    };
    let hints = Hints::scan(hwnd, key, hint)?;
    hints.show(typed);
    Some(hints)
}

/// The window holding the desktop's icons. Windows can move them from `Progman` to a `WorkerW`, and
/// `Progman` still comes to the front, empty.
fn find_desktop_icons() -> Option<HWND> {
    for class in [w!("Progman"), w!("WorkerW")] {
        let mut desktop = HWND::default();
        while let Ok(next) = unsafe { FindWindowExW(None, desktop, class, None) } {
            desktop = next;
            if unsafe { FindWindowExW(desktop, None, w!("SHELLDLL_DefView"), None) }.is_ok() {
                return Some(desktop);
            }
        }
    }
    say!("  -> no desktop icons found");
    None
}

// shortcut: main screen only; other monitors' taskbars are Shell_SecondaryTrayWnd (and a SmoothShell each), add them if asked.
fn find_taskbar() -> Option<HWND> {
    let taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok()?;
    if unsafe { IsWindowVisible(taskbar) }.as_bool() {
        return Some(taskbar);
    }

    Some(find_smooth_bar().unwrap_or(taskbar))
}

/// The bar of Smooth (github.com/fursonek/smooth) on the main screen. While it replaces the taskbar, the
/// first `Shell_TrayWnd` is a hidden, empty one of its own.
fn find_smooth_bar() -> Option<HWND> {
    let main_screen = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut bar = HWND::default();
    loop {
        // The title matters: an untitled SmoothShell window only draws, and reports no buttons.
        bar = unsafe { FindWindowExW(None, bar, w!("SmoothShell"), w!("Smooth")) }.ok()?;
        let on_main_screen = unsafe { MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST) } == main_screen;
        if on_main_screen && unsafe { IsWindowVisible(bar) }.as_bool() {
            return Some(bar);
        }
    }
}

fn end_hints(hints: &mut Option<Hints>) {
    if hints.take().is_some() {
        panel::hide_hints();
    }
}

/// True when hints were showing: the chord was a hint pick (clicked or not) and must not run as a chord.
fn click_hint(hints: &mut Option<Hints>, chord: &str) -> bool {
    let Some(h) = hints.take() else { return false };
    panel::hide_hints();
    match chord.strip_prefix(h.key.as_str()) {
        Some("") => say!("  -> no hint typed"),
        Some(label) => h.click(label),
        None => return false,
    }
    true
}

fn show(buffer: &str) {
    let mut out = std::io::stdout();
    let _ = write!(out, "\r\x1b[2K[chord] {buffer}");
    let _ = out.flush();
}

fn print_errors(errors: &[String]) {
    for e in errors {
        say!("  ! {e}");
    }
}

// shortcut: files are re-read when chord mode starts and on every fire; cache and watch them if that ever shows up as lag.
fn fire(dir: &Path, chord: &str) {
    let (exe, title) = foreground();
    let (files, errors) = config::load(dir);
    let Some(found) = config::resolve(&files, &exe, &title, chord) else {
        say!("  -> no chord '{chord}' for {exe} \"{title}\"");
        print_errors(&errors);
        return;
    };
    say!("  -> {} ({exe})", found.chord.name);
    print_errors(&errors);
    if !found.shadowed.is_empty() {
        say!("  ! '{chord}' is also in {}; {} wins", found.shadowed.join(", "), found.file.file);
    }
    without_shift(|| run_action(&found.chord.action));
}

fn run_action(action: &Action) {
    match action {
        Action::Shortcut(combos) => {
            for (i, combo) in combos.iter().enumerate() {
                if i > 0 {
                    std::thread::sleep(Duration::from_millis(30));
                }
                send_combo(combo);
            }
        }
        Action::Palette(text) => {
            let shortcut = |s| parse_shortcut(s).expect("built-in shortcut").remove(0);
            send_combo(&shortcut("ctrl+shift+p"));
            // shortcut: fixed wait for the palette; if it opens later, the text lands in the editor. Upgrade to a UI Automation wait in the hints phase.
            std::thread::sleep(Duration::from_millis(400));
            type_text(text);
            std::thread::sleep(Duration::from_millis(50));
            send_combo(&shortcut("enter"));
        }
        Action::CopyPath => window::copy_selected(Part::Path),
        Action::Shell(command) => run_shell(command),
        Action::Focus { exe, launch } => {
            if !window::focus_app(exe, exe_of) {
                match launch {
                    Some(command) => run_shell(command),
                    None => say!("  ! {exe} has no open window"),
                }
            }
        }
        Action::Mouse(action) => {
            if matches!(action, Mouse::ScrollUp | Mouse::ScrollDown | Mouse::ScrollLeft | Mouse::ScrollRight) {
                aim_wheel();
            }
            window::mouse(*action)
        }
        Action::Window(layout @ (Layout::PreviousDesktop | Layout::NextDesktop)) => {
            let (step, keys) = if *layout == Layout::NextDesktop { (1, "win+ctrl+right") } else { (-1, "win+ctrl+left") };
            window::move_to_desktop(step, || send_combo(&parse_shortcut(keys).expect("built-in shortcut").remove(0)));
        }
        Action::Window(Layout::Move) => window::start_move(),
        Action::Window(Layout::FromTab) => match uia::move_tab_to_new_window(unsafe { GetForegroundWindow() }) {
            Ok(true) => {}
            moved => {
                // Closes the tab's menu, and its submenu if that was open.
                send_combo(&parse_shortcut("esc").expect("built-in shortcut").remove(0));
                send_combo(&parse_shortcut("esc").expect("built-in shortcut").remove(0));
                say!("  -> the tab can't move to a new window{}", moved.err().map_or(String::new(), |e| format!(": {e}")));
            }
        },
        Action::Window(layout) => window::snap(*layout),
        // Hint chords never get here: `run` handles them while typing.
        Action::Hints(_) => {}
    }
}

/// (window, pointer, focused terminal pane) `aim_wheel` last checked, or a label pick chose: tapping `j`
/// again doesn't scan again, and a picked terminal pane stays until the focus moves to another.
static AIMED: std::sync::Mutex<Option<(isize, (i32, i32), Option<hints::Rect>)>> = std::sync::Mutex::new(None);

/// The wheel scrolls what is under the pointer, not what has focus: a pointer resting on a page header,
/// a sidebar or another window scrolls nothing. Moves it onto the biggest scroll area of the window in
/// front, unless it is already on one. In Windows Terminal, onto the pane with the focus: Alt+arrows
/// switch panes and leave the pointer on the old one.
fn aim_wheel() {
    let mut p = POINT::default();
    let hwnd = unsafe {
        let _ = GetCursorPos(&mut p);
        GetForegroundWindow()
    };
    let pane = uia::focused_terminal_pane(hwnd);
    let mut checked = AIMED.lock().unwrap_or_else(|e| e.into_inner());
    // `move_pointer` rounds: the pointer can rest a pixel off.
    let rests_at = |(x, y): (i32, i32)| (x - p.x).abs() <= 1 && (y - p.y).abs() <= 1;
    if checked.is_some_and(|(window, at, focused)| window == hwnd.0 as isize && rests_at(at) && focused == pane) {
        return;
    }
    if pane.is_none() && uia::scrolls_at(hwnd, p) {
        *checked = Some((hwnd.0 as isize, (p.x, p.y), pane));
        return;
    }
    // Terminal panes report no scroll pattern, so the scan would find none.
    let found = pane.map_or_else(|| uia::scrollable_rects(hwnd), |pane| Ok(vec![(pane, hints::MAIN)]));
    // An empty read may be a browser still building its tree: check again next time.
    let Ok(rects) = found else { return };
    if rects.is_empty() {
        return;
    }
    let (x, y) = hints::aim(rects, (p.x, p.y)).unwrap_or((p.x, p.y));
    window::move_pointer(x, y);
    *checked = Some((hwnd.0 as isize, (x, y), pane));
}

fn run_shell(command: &str) {
    window::front_next_window();
    let spawned = std::process::Command::new("cmd")
        .raw_arg(config::cmd_line(command))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    if let Err(e) = spawned {
        say!("  ! could not run `{command}`: {e}");
    }
}

/// The Shift trick leaves Shift physically held; lift it (tagged, so the hook ignores it) so `gd`
/// sends F12, not Shift+F12, and a hint click isn't a Shift+click. Pressed again afterwards.
fn without_shift(action: impl FnOnce()) {
    let held: Vec<u16> = [0xA0u16, 0xA1].into_iter().filter(|&vk| unsafe { GetAsyncKeyState(vk as i32) } < 0).collect();
    let send = |vk: u16, up: bool| {
        let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
        unsafe { SendInput(&[key_input(vk, 0, flags)], size_of::<INPUT>() as i32) };
    };
    held.iter().for_each(|&vk| send(vk, true));
    action();
    held.iter().for_each(|&vk| send(vk, false));
}

/// Asks the hook thread to forget all key state and reinstall the hook (after unlock or sleep).
pub fn reset_hook() {
    let thread = HOOK_THREAD.load(Ordering::Acquire);
    if thread != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread, WM_RESET_HOOK, WPARAM(0), LPARAM(0));
        }
    }
}

/// Windows silently drops a hook that is ever too slow; reinstalling now and then revives it.
fn install_hook() {
    unsafe {
        let module = GetModuleHandleW(None).expect("GetModuleHandleW");
        let old = HOOK.load(Ordering::Acquire);
        if old != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(old as *mut _));
        }
        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), HINSTANCE(module.0), 0) {
            Ok(h) => HOOK.store(h.0 as isize, Ordering::Release),
            Err(e) => {
                say!("could not install keyboard hook: {e}");
                std::process::exit(1);
            }
        }
    }
}

fn hook_thread() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        HOOK_THREAD.store(GetCurrentThreadId(), Ordering::Release);
        install_hook();
        let _ = SetTimer(HWND::default(), 0, REINSTALL_EVERY_MS, None);
        // The hook only runs while this thread pumps messages.
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            match msg.message {
                WM_TIMER => install_hook(),
                WM_RESET_HOOK => {
                    MACHINE.with_borrow_mut(|m| m.reset());
                    install_hook();
                }
                _ => {}
            }
        }
    }
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && !STOPPED.load(Ordering::Relaxed) {
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        // Remote desktop and VM clients sync Caps Lock by injecting it: handling that would toggle
        // Caps again, they sync again, and the loop floods input until the machine hangs.
        let leave_caps = event.vkCode == VK_CAPITAL as u32
            && ((event.flags & LLKHF_INJECTED).0 != 0
                || (down && exe_of(unsafe { GetForegroundWindow() }).is_some_and(|e| config::remote_client(&e))));
        if event.dwExtraInfo != TAG && !leave_caps {
            LAST_KEY_MS.store(event.time, Ordering::Relaxed);
            // A panic must not unwind into Windows; on panic the key just passes through.
            let decision = catch_unwind(AssertUnwindSafe(|| {
                MACHINE.with_borrow_mut(|m| {
                    let vk = event.vkCode as u16;
                    if down && (vk == VK_SPACE || vk == VK_CAPITAL) {
                        m.sync_modifiers(|k| unsafe { GetAsyncKeyState(k as i32) } < 0);
                    }
                    m.carrying = window::carrying();
                    m.key_at(vk, down, event.time)
                })
            }));
            if let Ok(decision) = decision {
                if let (Some(effect), Some(tx)) = (decision.effect, EFFECTS.get()) {
                    // Never block here: if the main thread is stuck, drop the effect, not the hook.
                    let _ = tx.try_send(effect);
                }
                if decision.block {
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) }
}

fn key_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: TAG,
            },
        },
    }
}

/// Another program keeps feeding our own input back to us. Let go of the keyboard first, so the loop
/// ends even while the message waits for OK, then quit.
fn stop_for_loop() -> ! {
    STOPPED.store(true, Ordering::SeqCst);
    cancel_drag();
    window::put_down();
    let (exe, _) = foreground();
    say!("\nstopped: feedback loop with {exe}");
    panel::remove_tray();
    message(&format!(
        "chord stopped itself: it had to act {STORM_MAX} times in {} seconds while {exe} was in front, \
         faster than anyone types. Another program is sending chord's keys back to it.\n\n\
         Start chord again from the Start menu. If this keeps happening, quit the other program or tell \
         the chord project which one it was.",
        STORM_WINDOW_MS / 1000
    ));
    std::process::exit(1);
}

/// Toggles Caps Lock twice: the state ends where it was, and Windows rewrites the light each time.
fn resync_caps_light() {
    send_combo(&CAPS);
    // Back to back, the keyboard can drop the second light command while the first is still in
    // flight, leaving the light on with Caps off.
    std::thread::sleep(Duration::from_millis(60));
    send_combo(&CAPS);
}

/// Presses `keys` in order, then releases them in reverse, as one SendInput call.
fn send_combo(keys: &[Key]) {
    let flags = |k: &Key| if k.extended { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|k| key_input(k.vk, 0, flags(k)))
        .chain(keys.iter().rev().map(|k| key_input(k.vk, 0, flags(k) | KEYEVENTF_KEYUP)))
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

/// Types text as Unicode characters, so the keyboard layout and IME can't change it.
fn type_text(text: &str) {
    let inputs: Vec<INPUT> = text
        .encode_utf16()
        .flat_map(|unit| {
            [
                key_input(0, unit, KEYEVENTF_UNICODE),
                key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
            ]
        })
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

/// Lowercase process file name (e.g. "antigravity ide.exe") and window title of the foreground window.
fn foreground() -> (String, String) {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut buf = [0u16; 512];
        let len = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
        let title = String::from_utf16_lossy(&buf[..len]);
        (exe_of(hwnd).unwrap_or_default(), title)
    }
}

fn exe_of(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let result =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        result.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        Some(path.rsplit('\\').next()?.to_lowercase())
    }
}
