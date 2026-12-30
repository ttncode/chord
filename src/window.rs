//! Window focus, window layouts and mouse actions.

use std::path::Path;
use std::time::{Duration, Instant};

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
    GetAsyncKeyState, SendInput, VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetForegroundWindow, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SetCursorPos, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow, GetClassNameW, GetWindowLongW, GetWindowRect, GWL_EXSTYLE, IsZoomed, WS_EX_TOOLWINDOW, SW_HIDE, SW_MAXIMIZE, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, GetCursorPos, PostMessageW, SC_MOVE, WM_SYSCOMMAND,
};
use windows::Win32::Foundation::{E_FAIL, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSIDFromProgID, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPPARAMS, IDispatch,
};
use windows::Win32::System::Ole::GetActiveObject;
use windows::core::{BSTR, GUID, Interface, PCWSTR, VARIANT, w};

use crate::link::{self, Part};
use crate::config::Mouse;
use crate::layout::{self, Layout};

const WHEEL_STEP: i32 = 120;
pub const TAP_STEP: i32 = 48;
const XBUTTON1: i32 = 1;
const XBUTTON2: i32 = 2;

/// Brings `exe`'s window to the front, or its next window when one is already in front.
/// Returns false when the app has no window.
pub fn focus_app(exe: &str, exe_of: impl Fn(HWND) -> Option<String>) -> bool {
    let windows: Vec<HWND> = app_windows().into_iter().filter(|&h| exe_of(h).as_deref() == Some(exe)).collect();
    let Some(&first) = windows.first() else { return false };
    let current = unsafe { GetForegroundWindow() };
    // Front to back: the bottom-most one has waited longest, so taking it each time visits every window.
    let target = if windows.contains(&current) { *windows.last().unwrap_or(&first) } else { first };
    bring_to_front(target);
    true
}

pub fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// Top-level windows a user would switch to with Alt+Tab, front to back.
fn app_windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        if is_switchable(hwnd) {
            list.push(hwnd);
        }
        true.into()
    }
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

fn is_switchable(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
            return false;
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()) {
            return false;
        }
        // Tauri's single-instance helper is a visible, titled tool window: focusing it does nothing and skips `launch`.
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
        !is_cloaked(hwnd)
    }
}

/// UWP and other-desktop windows stay "visible" while cloaked.
pub fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, size_of::<u32>() as u32) };
    cloaked != 0
}

/// SetForegroundWindow is refused unless we "own" the last input, so send an empty mouse event first
/// (komorebi and GlazeWM do the same), then verify and retry.
fn bring_to_front(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        for _ in 0..5 {
            send_mouse(&[MOUSEEVENTF_MOVE], 0);
            let _ = SetForegroundWindow(hwnd);
            if GetForegroundWindow() == hwnd {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Call before starting a program: its window comes to the front once it opens. Windows leaves it behind
/// the one in use, as a background program (chord) started it. Not when the user moved on meanwhile.
pub fn front_next_window() {
    let from = unsafe { GetForegroundWindow() }.0 as isize;
    let open: Vec<isize> = app_windows().into_iter().map(|w| w.0 as isize).collect();
    std::thread::spawn(move || {
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            if unsafe { GetForegroundWindow() }.0 as isize != from {
                return;
            }
            if let Some(new) = app_windows().into_iter().find(|w| !open.contains(&(w.0 as isize))) {
                return bring_to_front(new);
            }
        }
    });
}

/// The left button is down. Reads the real state, so a physical click in between can't leave a
/// `drag` the wrong way round.
pub fn dragging() -> bool {
    unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0 }
}

static CARRYING: AtomicBool = AtomicBool::new(false);

/// A `drag` pressed the left button and it is still down. A release by anything else (the real mouse,
/// a click chord) ends the drag for good, or the next physical press would count as one.
pub fn carrying() -> bool {
    if !dragging() {
        CARRYING.store(false, Ordering::Relaxed);
    }
    CARRYING.load(Ordering::Relaxed)
}

/// Presses the left button at (`x`, `y`), or slides there and lets go when it is already down.
/// Apps start a drag only after the pointer moves a few pixels with the button down, and take a drop
/// only where the pointer hovered first: one jump does neither.
pub fn drag_at(x: i32, y: i32) {
    let step = |x, y| {
        move_pointer(x, y);
        std::thread::sleep(Duration::from_millis(15));
    };
    if !dragging() {
        step(x, y);
        mouse(Mouse::Drag);
        for dx in [2, 4, 6, 8, 10] {
            step(x + dx, y);
        }
        return;
    }
    let mut from = POINT::default();
    let _ = unsafe { GetCursorPos(&mut from) };
    const STEPS: i32 = 12;
    for i in 1..=STEPS {
        step(from.x + (x - from.x) * i / STEPS, from.y + (y - from.y) * i / STEPS);
    }
    std::thread::sleep(Duration::from_millis(100));
    mouse(Mouse::Drag);
}

pub fn mouse(action: Mouse) {
    match action {
        Mouse::Click => send_mouse(&[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP], 0),
        Mouse::RightClick => send_mouse(&[MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP], 0),
        Mouse::MiddleClick => send_mouse(&[MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP], 0),
        Mouse::DoubleClick => send_mouse(
            &[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP],
            0,
        ),
        Mouse::TripleClick => send_mouse(
            &[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP],
            0,
        ),
        Mouse::ScrollUp | Mouse::ScrollDown | Mouse::ScrollLeft | Mouse::ScrollRight => {
            // Chrome scrolls 100px a notch and 40px an arrow press; a tap should match the arrow.
            scroll(action, TAP_STEP);
        }
        Mouse::Back => send_mouse(&[MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP], XBUTTON1),
        Mouse::Forward => send_mouse(&[MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP], XBUTTON2),
        Mouse::Drag => {
            let down = !dragging();
            send_mouse(&[if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP }], 0);
            // After the press: the hook thread's `carrying` forgets a drag whose button is still up.
            CARRYING.store(down, Ordering::Relaxed);
        }
        Mouse::Point | Mouse::Hover | Mouse::Copy(_) => {}
    }
}

/// Scrolls by `amount` (120 = one wheel notch) in `action`'s direction; false if `action` isn't a scroll.
pub fn scroll(action: Mouse, amount: i32) -> bool {
    // Horizontal wheel: positive scrolls right.
    let (flag, sign) = match action {
        Mouse::ScrollUp => (MOUSEEVENTF_WHEEL, 1),
        Mouse::ScrollDown => (MOUSEEVENTF_WHEEL, -1),
        Mouse::ScrollLeft => (MOUSEEVENTF_HWHEEL, -1),
        Mouse::ScrollRight => (MOUSEEVENTF_HWHEEL, 1),
        _ => return false,
    };
    if flag == MOUSEEVENTF_HWHEEL && foreground_class() == "XLMAIN" {
        // A held key sends parts of a notch; Excel scrolls whole columns, so carry the rest.
        static REST: AtomicI32 = AtomicI32::new(0);
        let total = REST.load(Ordering::Relaxed) + amount;
        REST.store(total % WHEEL_STEP, Ordering::Relaxed);
        if total >= WHEEL_STEP {
            excel_scroll(sign * total / WHEEL_STEP);
        }
        return true;
    }
    send_mouse(&[flag], sign * amount);
    true
}

pub fn desktop_in_front() -> bool {
    matches!(foreground_class().as_str(), "Progman" | "WorkerW")
}

fn foreground_class() -> String {
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(GetForegroundWindow(), &mut class) } as usize;
    String::from_utf16_lossy(&class[..len])
}

/// Scrolls the active Excel window `columns` columns right (negative: left) with its own SmallScroll:
/// Excel ignores the horizontal wheel, and its grid ignores scroll bar messages too.
fn excel_scroll(columns: i32) {
    let scroll = || -> windows::core::Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut app = None;
            GetActiveObject(&CLSIDFromProgID(w!("Excel.Application"))?, None, &mut app)?;
            let app: IDispatch = app.ok_or(windows::core::Error::from(E_FAIL))?.cast()?;
            let active = object(&dispatch(&app, w!("ActiveWindow"), DISPATCH_PROPERTYGET, &mut [])?)?;
            // SmallScroll(Down, Up, ToRight, ToLeft); COM takes arguments last first.
            let mut args = [VARIANT::from((-columns).max(0)), VARIANT::from(columns.max(0)), VARIANT::from(0), VARIANT::from(0)];
            dispatch(&active, w!("SmallScroll"), DISPATCH_METHOD, &mut args)?;
            Ok(())
        }
    };
    if let Err(e) = scroll() {
        say!("  ! could not scroll Excel: {e}");
    }
}

/// Full paths of the files selected in the Explorer window in front.
fn explorer_selection() -> windows::core::Result<Vec<String>> {
    let front = unsafe { GetForegroundWindow() }.0 as i64;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let shell: IDispatch = CoCreateInstance(&CLSIDFromProgID(w!("Shell.Application"))?, None, CLSCTX_ALL)?;
        let windows = object(&dispatch(&shell, w!("Windows"), DISPATCH_METHOD, &mut [])?)?;
        for window in each(&windows)? {
            if i64::try_from(&dispatch(&window, w!("HWND"), DISPATCH_PROPERTYGET, &mut [])?)? != front {
                continue;
            }
            // shortcut: Windows 11 lists each tab of the window; the first one counts, find the active tab if asked.
            return selected_in(&window);
        }
    }
    Ok(Vec::new())
}

unsafe fn selected_in(window: &IDispatch) -> windows::core::Result<Vec<String>> {
    unsafe {
        let view = object(&dispatch(window, w!("Document"), DISPATCH_PROPERTYGET, &mut [])?)?;
        let selected = object(&dispatch(&view, w!("SelectedItems"), DISPATCH_METHOD, &mut [])?)?;
        each(&selected)?
            .iter()
            .map(|file| Ok(BSTR::try_from(&dispatch(file, w!("Path"), DISPATCH_PROPERTYGET, &mut [])?)?.to_string()))
            .collect()
    }
}

/// Copies `part` of the paths of the files selected in Explorer, one per line.
pub fn copy_selected(part: Part) {
    match explorer_selection() {
        Ok(paths) if paths.is_empty() => say!("  -> no file selected in File Explorer"),
        Ok(paths) => {
            let copied: Vec<String> = paths.iter().map(|path| link::copied(path, part, project_folder)).collect();
            copy(&copied.join("\r\n"));
        }
        Err(e) => say!("  ! could not read File Explorer's selection: {e}"),
    }
}

/// Copies `part` of a link's address or a file's path.
pub fn copy_link(link: &str, part: Part) {
    copy(&link::copied(link, part, project_folder));
}

/// The nearest folder around `path` (or `path` itself) that holds a Git repository.
fn project_folder(path: &str) -> Option<String> {
    let folder = Path::new(path).ancestors().find(|folder| folder.join(".git").exists())?;
    folder.to_str().map(str::to_string)
}

pub fn copy(text: &str) {
    if let Err(e) = copy_text(text) {
        say!("  ! could not copy: {e}");
    }
}

const CF_UNICODETEXT: u32 = 13;

fn copy_text(text: &str) -> windows::core::Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
        std::ptr::copy_nonoverlapping(wide.as_ptr(), GlobalLock(memory).cast(), wide.len());
        let _ = GlobalUnlock(memory);
        open_clipboard()?;
        // Windows owns the memory from here on.
        let copied = EmptyClipboard().and_then(|()| SetClipboardData(CF_UNICODETEXT, HANDLE(memory.0)).map(|_| ()));
        let _ = CloseClipboard();
        copied
    }
}

/// Another program (a clipboard history) can hold the clipboard for a moment.
fn open_clipboard() -> windows::core::Result<()> {
    let mut opened = Ok(());
    for _ in 0..10 {
        opened = unsafe { OpenClipboard(HWND::default()) };
        if opened.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    opened
}

/// The text `copying` puts on the clipboard, once the app in front has done so.
pub fn text_copied_by(copying: impl FnOnce()) -> Option<String> {
    let before = unsafe { GetClipboardSequenceNumber() };
    copying();
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        if unsafe { GetClipboardSequenceNumber() } != before {
            return clipboard_text();
        }
    }
    None
}

fn clipboard_text() -> Option<String> {
    open_clipboard().ok()?;
    unsafe {
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|memory| {
            let memory = HGLOBAL(memory.0);
            let text = PCWSTR(GlobalLock(memory).cast()).to_string().ok();
            let _ = GlobalUnlock(memory);
            text
        });
        let _ = CloseClipboard();
        text
    }
}

/// The items of a COM automation collection.
unsafe fn each(collection: &IDispatch) -> windows::core::Result<Vec<IDispatch>> {
    unsafe {
        let count = i32::try_from(&dispatch(collection, w!("Count"), DISPATCH_PROPERTYGET, &mut [])?)?;
        // An Explorer window that is closing is an empty item.
        Ok((0..count).filter_map(|i| object(&dispatch(collection, w!("Item"), DISPATCH_METHOD, &mut [VARIANT::from(i)]).ok()?).ok()).collect())
    }
}

/// The COM object in `value`: windows-rs converts only VT_UNKNOWN, but automation hands back VT_DISPATCH.
unsafe fn object(value: &VARIANT) -> windows::core::Result<IDispatch> {
    const VT_DISPATCH: u16 = 9;
    unsafe {
        let raw = &value.as_raw().Anonymous.Anonymous;
        if raw.vt != VT_DISPATCH {
            return Err(windows::core::Error::from(E_FAIL));
        }
        Ok(IDispatch::from_raw_borrowed(&raw.Anonymous.pdispVal).ok_or(windows::core::Error::from(E_FAIL))?.clone())
    }
}

/// Calls `name` on a COM automation object (property get or method) with positional `args`.
unsafe fn dispatch(target: &IDispatch, name: PCWSTR, flags: DISPATCH_FLAGS, args: &mut [VARIANT]) -> windows::core::Result<VARIANT> {
    const LOCALE_USER_DEFAULT: u32 = 0x0400;
    let mut id = 0;
    unsafe {
        target.GetIDsOfNames(&GUID::zeroed(), &name, 1, LOCALE_USER_DEFAULT, &mut id)?;
        let params = DISPPARAMS { rgvarg: args.as_mut_ptr(), cArgs: args.len() as u32, ..Default::default() };
        let mut result = VARIANT::default();
        target.Invoke(id, &GUID::zeroed(), LOCALE_USER_DEFAULT, flags, &params, Some(&mut result), None, None)?;
        Ok(result)
    }
}

/// Puts the pointer at screen point (`x`, `y`). SetCursorPos alone isn't mouse input: a pointer hidden
/// while typing stays hidden, and hover menus don't notice it. So a real move follows; SetCursorPos
/// stays because SendInput lands later, and callers read the position back at once.
pub fn move_pointer(x: i32, y: i32) {
    unsafe {
        let _ = SetCursorPos(x, y);
    }
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
        )
    };
    // Absolute moves count 0..=65535 across the whole virtual desktop.
    let input = |x: i32, y: i32| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: (i64::from(x - left) * 65535 / i64::from(width - 1)) as i32,
                dy: (i64::from(y - top) * 65535 / i64::from(height - 1)) as i32,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // A move onto the spot SetCursorPos already set is no movement, and Windows ignores it: step 1 px
    // aside first so the pointer is shown again.
    let aside = if x > left { x - 1 } else { x + 1 };
    unsafe { SendInput(&[input(aside, y), input(x, y)], size_of::<INPUT>() as i32) };
}

/// One SendInput call with these mouse events at the current pointer position.
pub fn send_mouse(events: &[MOUSE_EVENT_FLAGS], wheel: i32) {
    let inputs: Vec<INPUT> = events
        .iter()
        .map(|&flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: wheel as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        })
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

/// (window, layout, frame index, where the window ended up) of the last `snap`, so running the same
/// layout again on that window steps to its next frame.
static LAST_SNAP: Mutex<Option<(isize, Layout, usize, layout::Rect)>> = Mutex::new(None);

/// Moves the window in front to `layout` on the monitor it is on.
pub fn snap(layout: Layout) {
    let Some(hwnd) = movable_front() else { return };
    unsafe {
        if layout == Layout::Maximize {
            let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            return;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let w = info.rcWork;
        let work = layout::Rect { left: w.left, top: w.top, right: w.right, bottom: w.bottom };
        let mut last = LAST_SNAP.lock().unwrap_or_else(|e| e.into_inner());
        let previous = last.filter(|(h, ..)| *h == hwnd.0 as isize).map(|(_, l, i, at)| (l, i, at));
        let index = layout::next_frame(layout, previous, outer_rect(hwnd));
        let target = layout::place(layout.frames()[index], work, GetDpiForWindow(hwnd).max(96) as i32);
        move_visible(hwnd, target);
        *last = Some((hwnd.0 as isize, layout, index, outer_rect(hwnd)));
    }
}

/// The window in front, unless it is the desktop or the taskbar: those are windows too, and moving
/// or hiding them breaks the shell until sign-out.
/// Starts Windows' own keyboard Move on the window in front (its system menu's Move).
pub fn start_move() {
    let Some(hwnd) = movable_front() else { return };
    unsafe {
        // Move is greyed out on a maximized window.
        if IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_MOVE as usize), LPARAM(0));
    }
}

fn movable_front() -> Option<HWND> {
    let hwnd = unsafe { GetForegroundWindow() };
    let shell = matches!(foreground_class().as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd");
    (!hwnd.is_invalid() && !shell).then_some(hwnd)
}

/// The window being carried to another desktop, hidden.
struct Carried {
    hwnd: isize,
    switched_at: Instant,
    /// The desktop it was picked up from, if Windows says.
    from: Option<GUID>,
    /// Desktops moved right (negative: left) since it was picked up.
    steps: i32,
}

static CARRIED: Mutex<Option<Carried>> = Mutex::new(None);
/// How long a desktop switch takes to finish; a window shown sooner lands on the old desktop.
const SWITCH_SETTLE: Duration = Duration::from_millis(300);

/// Picks up the window in front (hides it) and runs `switch`, which moves `step` desktops right
/// (negative: left). Windows shows a window that reappears on the desktop in view, so `put_down`
/// drops it there; until then more switches carry it along without a flicker per step. Windows' own
/// move API refuses other apps' windows, and the internal one changes with every Windows build.
pub fn move_to_desktop(step: i32, switch: impl FnOnce()) {
    let mut carried = CARRIED.lock().unwrap_or_else(|e| e.into_inner());
    if carried.is_none() {
        let Some(hwnd) = movable_front() else { return };
        let from = desktop_of(hwnd);
        let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            say!("  ! could not pick up the window in front (an app running as administrator?)");
        } else {
            *carried = Some(Carried { hwnd: hwnd.0 as isize, switched_at: Instant::now(), from, steps: 0 });
        }
    }
    switch();
    if let Some(c) = carried.as_mut() {
        c.switched_at = Instant::now();
        c.steps += step;
    }
}

/// Shows the carried window on the desktop in view and brings it to the front. Must run whenever
/// chord mode ends: until then the window is hidden, with no taskbar button.
pub fn put_down() {
    let Some(carried) = CARRIED.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    std::thread::sleep(SWITCH_SETTLE.saturating_sub(carried.switched_at.elapsed()));
    let hwnd = HWND(carried.hwnd as *mut _);
    let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    if carried.steps != 0 && !wait_until_moved(hwnd, carried.from) {
        // The last desktop has no next one, so this also happens at either end.
        say!("  ! the window is still on the desktop it was picked up from");
    }
    bring_to_front(hwnd);
}

/// Windows 11 moves a re-shown window to the desktop in view a moment after `ShowWindow`, and
/// activating it sooner sends it back. Waits up to 1 second for `hwnd` to leave `from`; false if it
/// did not. True when Windows doesn't say where it is.
fn wait_until_moved(hwnd: HWND, from: Option<GUID>) -> bool {
    let Some(from) = from else { return true };
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if desktop_of(hwnd).is_none_or(|now_on| now_on != from) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The virtual desktop `hwnd` is on, if Windows says.
fn desktop_of(hwnd: HWND) -> Option<GUID> {
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let manager: IVirtualDesktopManager = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok()?;
        manager.GetWindowDesktopId(hwnd).ok()
    }
}

fn outer_rect(hwnd: HWND) -> layout::Rect {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut r) };
    layout::Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// Windows 10/11 windows carry invisible resize borders (~7px left, right, bottom): placing the outer
/// rectangle leaves gaps between snapped windows, so this places the visible frame on `to` instead.
unsafe fn move_visible(hwnd: HWND, to: layout::Rect) {
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe {
        if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetWindowPos(hwnd, HWND::default(), to.left, to.top, to.right - to.left, to.bottom - to.top, flags);
        let mut visible = RECT::default();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut visible as *mut _ as *mut _, size_of::<RECT>() as u32).is_err() {
            return;
        }
        let outer = outer_rect(hwnd);
        let (l, t) = (visible.left - outer.left, visible.top - outer.top);
        let (r, b) = (outer.right - visible.right, outer.bottom - visible.bottom);
        if l != 0 || t != 0 || r != 0 || b != 0 {
            let (x, y) = (to.left - l, to.top - t);
            let _ = SetWindowPos(hwnd, HWND::default(), x, y, to.right + r - x, to.bottom + b - y, flags);
        }
    }
}
