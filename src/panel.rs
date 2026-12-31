//! The chord panel (a Spotlight-style window that never takes focus), the hint labels and the tray icon.
//! All live on one GUI thread; other threads talk to it only through the `pub fn`s here.
//! Both windows are layered and drawn on a `Canvas`, so they get antialiased corners, shadows and fades.
//! The panel moves on springs (`style::Motion`), one frame per screen refresh and none while it rests.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, DT_VCENTER, DeleteObject, GetMonitorInfoW, HFONT, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetForegroundWindow, GetMessageW, GetSystemMetrics, HICON, HMENU, HWND_TOPMOST, IDI_APPLICATION,
    IsWindowVisible, KillTimer, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, PBT_APMRESUMEAUTOMATIC,
    PM_REMOVE, PeekMessageW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SPI_GETCLIENTAREAANIMATION,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SendMessageW, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WTS_SESSION_UNLOCK,
};
use windows::core::{PCSTR, PCWSTR, w};

use crate::autostart;
use crate::canvas::{self, Canvas};
use crate::style::{self, Motion, Palette, Rgb};

const WM_PANEL: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const WM_HINTS: u32 = WM_APP + 3;
const ID_OPEN: usize = 1;
const ID_AUTOSTART: usize = 2;
const ID_QUIT: usize = 3;
const ID_UPDATE: usize = 4;
const PANEL_HIDE: usize = 0;
const PANEL_SHOW: usize = 1;
const PANEL_HIDE_NOW: usize = 2;
const TIMER: usize = 1;
/// How often an animation moves on while a menu's own message loop runs, or when DWM has no frame to wait for.
const FRAME_MS: u32 = 15;

/// What the panel shows: the app, the letters typed so far, and the chords that still match.
#[derive(Clone)]
pub struct View {
    pub app: String,
    pub typed: String,
    pub rows: Vec<(String, String)>,
    /// Chord groups (`"/w"`, `"Window"`) whose prefix starts with what was typed, for the reminder line.
    pub groups: Vec<(String, String)>,
    /// `typed` is search text (Tab), not chord keys.
    pub search: bool,
    /// Row highlighted in search, counted in `rows`.
    pub selected: Option<usize>,
}

static PANEL: AtomicIsize = AtomicIsize::new(0);
static OVERLAY: AtomicIsize = AtomicIsize::new(0);
static TRAY_ICON: AtomicIsize = AtomicIsize::new(0);
static HINTS: Mutex<(RECT, Vec<(POINT, String)>, String)> =
    Mutex::new((RECT { left: 0, top: 0, right: 0, bottom: 0 }, Vec::new(), String::new()));
static VIEW: Mutex<View> = Mutex::new(View { app: String::new(), typed: String::new(), rows: Vec::new(), groups: Vec::new(), search: false, selected: None });
static CHORDS_DIR: OnceLock<PathBuf> = OnceLock::new();
/// Explorer broadcasts this after it restarts; tray icons must be added again.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// The panel on screen; GUI thread only.
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

/// What the panel says, drawn once at its full size. While the panel moves or changes size, each frame
/// shows it through the panel's outline of that moment.
struct Card {
    canvas: Canvas,
    /// Where it belongs on the screen.
    at: POINT,
    radius: i32,
    selection: Option<Selection>,
    monitor: HMONITOR,
    colors: &'static Palette,
}

/// The highlighted row: the band shows `canvas`, the same card with every row highlighted.
struct Selection {
    canvas: Canvas,
    /// In the card.
    band: RECT,
}

struct Shown {
    card: Card,
    /// Horizontal centre, top, width, height, corner radius (pixels) and opacity (0–1).
    outline: Motion<6>,
    /// Top of the highlighted band in the card.
    band: Motion<1>,
    leaving: bool,
    /// Frames are still to be drawn.
    moving: bool,
}

fn panel() -> Option<HWND> {
    match PANEL.load(Ordering::Acquire) {
        0 => None,
        h => Some(HWND(h as *mut _)),
    }
}

/// Starts the GUI thread. `chords_dir` is what the tray's "Open chords folder" opens.
pub fn start(chords_dir: PathBuf) {
    let _ = CHORDS_DIR.set(chords_dir);
    std::thread::spawn(|| unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = w!("chord-panel");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        });
        // Click-through as well, so a mouse chord at the pointer never lands on the panel.
        let layered = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let Ok(hwnd) =
            CreateWindowExW(layered, class, w!("chord"), WS_POPUP, 0, 0, 1, 1, HWND::default(), HMENU::default(), module, None)
        else {
            return;
        };
        PANEL.store(hwnd.0 as isize, Ordering::Release);
        let overlay_class = w!("chord-hints");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(overlay_proc),
            hInstance: module.into(),
            lpszClassName: overlay_class,
            ..Default::default()
        });
        if let Ok(overlay) = CreateWindowExW(
            layered,
            overlay_class,
            w!("chord hints"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            HWND::default(),
            HMENU::default(),
            module,
            None,
        ) {
            OVERLAY.store(overlay.0 as isize, Ordering::Release);
        }
        add_tray(hwnd);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Release);
        // Unlock events arrive as WM_WTSSESSION_CHANGE; resume as WM_POWERBROADCAST (top-level windows get it).
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);

        let mut msg = MSG::default();
        loop {
            if panel_moving() {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    // The timer is for menus only: here it would draw between two screen refreshes.
                    if msg.message != WM_TIMER {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                panel_tick(hwnd);
                // One frame per screen refresh; a timer alone stutters on fast screens.
                if DwmFlush().is_err() {
                    std::thread::sleep(Duration::from_millis(FRAME_MS.into()));
                }
            } else if GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else {
                break;
            }
        }
    });
}

/// Shows the panel with this view. Safe from any thread.
pub fn show(view: View) {
    *VIEW.lock().unwrap_or_else(|e| e.into_inner()) = view;
    post(WM_PANEL, PANEL_SHOW);
}

/// Hides the panel at once and waits until it's gone (before a hint scan, so it doesn't cover targets).
pub fn hide_now() {
    if let Some(hwnd) = panel() {
        unsafe {
            SendMessageW(hwnd, WM_PANEL, WPARAM(PANEL_HIDE_NOW), LPARAM(0));
        }
    }
}

/// Fades the panel out.
pub fn hide() {
    post(WM_PANEL, PANEL_HIDE);
}

/// Shows hint labels with their top-left corner at these screen points over `area` (the target window);
/// `typed` is the part of every label already typed. Safe from any thread.
pub fn show_hints(area: RECT, labels: Vec<(POINT, String)>, typed: &str) {
    *HINTS.lock().unwrap_or_else(|e| e.into_inner()) = (area, labels, typed.to_string());
    post(WM_HINTS, 1);
}

pub fn hide_hints() {
    post(WM_HINTS, 0);
}

fn post(msg: u32, wparam: usize) {
    if let Some(hwnd) = panel() {
        unsafe {
            let _ = PostMessageW(hwnd, msg, WPARAM(wparam), LPARAM(0));
        }
    }
}

fn overlay() -> Option<HWND> {
    match OVERLAY.load(Ordering::Acquire) {
        0 => None,
        h => Some(HWND(h as *mut _)),
    }
}

/// Removes the tray icon; call before exiting so no dead icon stays behind.
pub fn remove_tray() {
    if let Some(hwnd) = panel() {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(hwnd));
        }
    }
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let icon = match TRAY_ICON.load(Ordering::Acquire) {
        0 => unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() },
        h => HICON(h as *mut _),
    };
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    for (dst, src) in data.szTip.iter_mut().zip("chord".encode_utf16()) {
        *dst = src;
    }
    data
}

fn add_tray(hwnd: HWND) {
    refresh_tray_icon();
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &tray_data(hwnd));
    }
}

/// A ⌘ glyph in the taskbar's text colour, like a macOS menu-bar template icon.
fn refresh_tray_icon() {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let color = if light_theme(w!("SystemUsesLightTheme")) { Rgb(0, 0, 0) } else { style::WHITE };
    let Some(mut canvas) = Canvas::new(size, size) else { return };
    let font = canvas::font(&["Segoe UI Symbol"], size, 400, true);
    canvas.glyph(RECT { left: 0, top: 0, right: size, bottom: size }, "\u{2318}", font, color, DT_CENTER | DT_VCENTER);
    unsafe {
        let _ = DeleteObject(font);
    }
    if let Some(icon) = canvas.into_icon() {
        let old = TRAY_ICON.swap(icon.0 as isize, Ordering::AcqRel);
        if old != 0 {
            unsafe {
                let _ = DestroyIcon(HICON(old as *mut _));
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Acquire) {
        add_tray(hwnd);
        return LRESULT(0);
    }
    match msg {
        WM_PANEL => {
            match wparam.0 {
                PANEL_SHOW => {
                    let search = VIEW.lock().unwrap_or_else(|e| e.into_inner()).search;
                    if let Some(card) = if search { render_panel() } else { render_pill() } {
                        panel_show(hwnd, card);
                    }
                }
                PANEL_HIDE => panel_hide(hwnd),
                _ => panel_hide_now(hwnd),
            }
            LRESULT(0)
        }
        WM_TIMER => {
            panel_tick(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // Light/dark switches arrive here; the panel reads the theme each time it is shown.
            refresh_tray_icon();
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &tray_data(hwnd));
            }
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE if wparam.0 as u32 == WTS_SESSION_UNLOCK => {
            crate::win::reset_hook();
            LRESULT(0)
        }
        WM_POWERBROADCAST if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC => {
            crate::win::reset_hook();
            LRESULT(1)
        }
        WM_HINTS => {
            if let Some(overlay) = overlay() {
                if wparam.0 == 1 {
                    if let Some((canvas, at)) = render_hints() {
                        // No animation: labels are waited for, unlike the panel.
                        canvas.present(overlay, at, 1.0);
                        show_window(overlay);
                    }
                } else {
                    unsafe {
                        let _ = ShowWindow(overlay, SW_HIDE);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP {
                tray_menu(hwnd);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Shows `card`; the outline moves over from what is on screen now.
fn panel_show(hwnd: HWND, card: Card) {
    SHOWN.with_borrow_mut(|slot| {
        let now = Instant::now();
        let place = card.outline();
        let band_place = card.selection.as_ref().map(|s| [s.band.top as f32]);
        let before = slot.take().filter(|shown| shown.card.monitor == card.monitor && motion());

        let mut outline = before.as_ref().map_or_else(|| Motion::still(if motion() { card.hidden() } else { place }), |shown| shown.outline);
        outline.go(now, place, style::ARRIVE);
        let mut band = before
            .filter(|shown| shown.card.selection.is_some())
            .map_or_else(|| Motion::still(band_place.unwrap_or_default()), |shown| shown.band);
        band.go(now, band_place.unwrap_or_default(), style::ARRIVE);

        let shown = slot.insert(Shown { card, outline, band, leaving: false, moving: true });
        present(hwnd, shown, now);
    });
    show_window(hwnd);
    unsafe { SetTimer(hwnd, TIMER, FRAME_MS, None) };
}

fn panel_hide(hwnd: HWND) {
    let leaving = motion()
        && SHOWN.with_borrow_mut(|slot| {
            let Some(shown) = slot else { return false };
            shown.outline.go(Instant::now(), shown.card.hidden_at_full_width(), style::LEAVE);
            shown.leaving = true;
            shown.moving = true;
            true
        });
    if leaving {
        unsafe { SetTimer(hwnd, TIMER, FRAME_MS, None) };
    } else {
        panel_hide_now(hwnd);
    }
}

fn panel_hide_now(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(hwnd, TIMER);
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    SHOWN.set(None);
}

fn panel_moving() -> bool {
    SHOWN.with_borrow(|slot| slot.as_ref().is_some_and(|shown| shown.moving))
}

/// Draws the animation's next frame, and ends it once everything has arrived.
fn panel_tick(hwnd: HWND) {
    let gone = SHOWN.with_borrow_mut(|slot| {
        let Some(shown) = slot.as_mut().filter(|shown| shown.moving) else { return false };
        let now = Instant::now();
        let [.., opacity] = shown.outline.at(now);
        if shown.leaving && opacity < 0.01 {
            return true;
        }

        present(hwnd, shown, now);
        if shown.outline.settled(now) && shown.band.settled(now) {
            shown.moving = false;
            unsafe {
                let _ = KillTimer(hwnd, TIMER);
            }
        }
        false
    });
    if gone {
        panel_hide_now(hwnd);
    }
}

fn show_window(hwnd: HWND) {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
        }
    }
}

impl Card {
    /// Its outline at rest, as `Shown::outline` has it.
    fn outline(&self) -> [f32; 6] {
        let (width, height) = (self.canvas.width as f32, self.canvas.height as f32);
        [self.at.x as f32 + width / 2.0, self.at.y as f32, width, height, self.radius as f32, 1.0]
    }

    fn hidden_at_full_width(&self) -> [f32; 6] {
        let [center, top, width, height, radius, _] = self.outline();
        [center, top + scale(self.monitor)(style::RISE) as f32, width, height, radius, 0.0]
    }

    fn hidden(&self) -> [f32; 6] {
        let [center, top, width, height, radius, opacity] = self.hidden_at_full_width();
        [center, top, width * style::APPEAR_WIDTH, height, radius, opacity]
    }
}

fn present(hwnd: HWND, shown: &Shown, now: Instant) {
    if let Some((canvas, at, opacity)) = render_frame(shown, now) {
        canvas.present(hwnd, at, opacity);
    }
}

/// The panel as it is at `now`, where it goes on the screen and its opacity: shadow, border and
/// background around the outline, the card inside.
fn render_frame(shown: &Shown, now: Instant) -> Option<(Canvas, POINT, f32)> {
    let card = &shown.card;
    let s = scale(card.monitor);
    let [center, top, width, height, radius, opacity] = shown.outline.at(now);
    let (width, height) = ((width.round() as i32).max(2), (height.round() as i32).max(2));
    let radius = (radius.round() as i32).min(width / 2).min(height / 2).max(1);
    let left = (center - width as f32 / 2.0).round() as i32;
    let margin = s(style::SHADOW_BLUR) + s(style::SHADOW_DROP);
    let mut canvas = Canvas::new(width + 2 * margin, height + 2 * margin)?;

    let edge = RECT { left: margin, top: margin, right: margin + width, bottom: margin + height };
    let inner = RECT { left: edge.left + 1, top: edge.top + 1, right: edge.right - 1, bottom: edge.bottom - 1 };
    canvas.shadow(edge, radius, s(style::SHADOW_BLUR), s(style::SHADOW_DROP), card.colors.shadow);
    canvas.round_rect(edge, radius, card.colors.border);
    canvas.round_rect(inner, radius - 1, card.colors.background);

    // Placed by the centre, not by the edges, so the text stands still while the outline grows around it.
    let card_left = (center - card.canvas.width as f32 / 2.0).round() as i32;
    let at = POINT { x: margin + card_left - left, y: margin };
    canvas.paste(&card.canvas, at, inner, radius - 1, inner);
    if let Some(Selection { canvas: highlighted, band }) = &card.selection {
        let [band_top] = shown.band.at(now);
        let band_top = at.y + band_top.round() as i32;
        let band = RECT { left: at.x + band.left, top: band_top, right: at.x + band.right, bottom: band_top + band.bottom - band.top };
        canvas.paste(highlighted, at, band, s(style::KEYCAP_RADIUS), inner);
    }

    Some((canvas, POINT { x: left - margin, y: top.round() as i32 - margin }, opacity.clamp(0.0, 1.0)))
}

/// Windows' "Animation effects" setting (off when the user asked for reduced motion).
fn motion() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    on.as_bool()
}

/// Reads a Personalize value; true (light) when it's missing, as on older Windows.
fn light_theme(value: PCWSTR) -> bool {
    let mut data = 1u32;
    let mut size = size_of::<u32>() as u32;
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut _ as *mut _),
            Some(&mut size),
        );
    }
    data != 0
}

fn palette() -> &'static Palette {
    if light_theme(w!("AppsUseLightTheme")) { &style::LIGHT } else { &style::DARK }
}

fn scale(monitor: HMONITOR) -> impl Fn(i32) -> i32 {
    let (mut x, mut y) = (96u32, 96u32);
    unsafe {
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    let dpi = x.max(96) as i32;
    move |value| value * dpi / 96
}

/// Deletes the fonts it made when dropped.
struct Fonts(Vec<HFONT>);

impl Fonts {
    fn make(&mut self, faces: &[&str], size: i32, weight: i32) -> HFONT {
        let font = canvas::font(faces, size, weight, false);
        self.0.push(font);
        font
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in &self.0 {
            unsafe {
                let _ = DeleteObject(*font);
            }
        }
    }
}

/// The monitor the user is working on, and its area without the taskbar.
fn work_area() -> (HMONITOR, RECT) {
    let monitor = unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    (monitor, info.rcWork)
}

/// The status shown while a chord is typed: the typed keys and what they run, or the app in front.
/// At the bottom centre, away from the tabs, address bars and menus at the top.
fn render_pill() -> Option<Card> {
    let view = VIEW.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let colors = palette();
    let (monitor, work) = work_area();
    let s = scale(monitor);
    let mut fonts = Fonts(Vec::new());
    let symbol = fonts.make(&["Segoe UI Symbol"], s(14), 400);
    let mono = fonts.make(style::MONO_FONTS, s(14), 600);
    let body = fonts.make(style::UI_FONTS, s(14), 400);

    let label = if view.typed.is_empty() {
        view.app.strip_suffix(".exe").unwrap_or(&view.app).to_string()
    } else {
        crate::config::status(&view.rows, &view.typed)
    };
    let ruler = Canvas::new(1, 1)?;
    let (pad, icon_width, gap) = (s(14), s(22), s(10));
    let keys_width = if view.typed.is_empty() { 0 } else { ruler.measure(&view.typed, mono) + gap };
    let wanted = 2 * pad + icon_width + keys_width + ruler.measure(&label, body);
    let (width, height) = (wanted.min(s(style::PANEL_WIDTH)).min(work.right - work.left - 2 * pad), s(style::PILL_HEIGHT));

    let mut canvas = Canvas::new(width, height)?;
    let pill = RECT { left: 0, top: 0, right: width, bottom: height };
    canvas.round_rect(pill, 0, colors.background);

    let icon = RECT { left: pill.left + pad, right: pill.left + pad + icon_width, ..pill };
    canvas.text(icon, "\u{2318}", symbol, colors.secondary, DT_LEFT | DT_VCENTER);
    let keys = RECT { left: icon.right, right: pill.right - pad, ..pill };
    canvas.text(keys, &view.typed, mono, colors.accent, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS);
    let name = RECT { left: keys.left + keys_width, ..keys };
    canvas.text(name, &label, body, colors.text, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS);

    let left = work.left + (work.right - work.left - width) / 2;
    let top = work.bottom - s(style::PILL_BOTTOM) - height;
    Some(Card { canvas, at: POINT { x: left, y: top }, radius: height / 2, selection: None, monitor, colors })
}

/// Spotlight layout, centred near the top of the monitor the user is working on: the search text
/// large in a header, then one row per chord with its keys in a keycap.
fn render_panel() -> Option<Card> {
    let view = VIEW.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let colors = palette();
    let (monitor, work) = work_area();
    let s = scale(monitor);
    let (pad, header, row, gap) = (s(style::PANEL_PADDING), s(style::HEADER_HEIGHT), s(style::ROW_HEIGHT), s(6));
    let width = s(style::PANEL_WIDTH).min(work.right - work.left - 2 * pad);
    let margin = s(style::SHADOW_BLUR) + s(style::SHADOW_DROP);
    let top = work.top + (work.bottom - work.top) / 5;

    let room = ((work.bottom - top - margin - header - 2 * gap) / row).max(1) as usize;
    let mut rows: Vec<(String, String)> = view.rows.clone();
    // The last line holds "N more" / "No chord …" on the left and the groups on the right.
    let keep = if !view.groups.is_empty() || rows.len() > room { room - 1 } else { room };
    let first = crate::machine::first_shown(view.selected, keep);
    let more = rows.len().saturating_sub(keep);
    rows.drain(..first.min(rows.len()));
    rows.truncate(keep);
    let footer = more > 0 || rows.is_empty() || !view.groups.is_empty();
    let lines = (rows.len() + usize::from(footer)) as i32;
    let height = header + 1 + 2 * gap + lines * row;

    let mut fonts = Fonts(Vec::new());
    let query = fonts.make(style::UI_FONTS, s(20), 400);
    let small = fonts.make(style::UI_FONTS, s(12), 400);
    let body = fonts.make(style::UI_FONTS, s(14), 400);
    let mono = fonts.make(style::MONO_FONTS, s(13), 600);
    let symbol = fonts.make(&["Segoe UI Symbol"], s(18), 400);

    let mut canvas = Canvas::new(width, height)?;
    let panel = RECT { left: 0, top: 0, right: width, bottom: height };
    canvas.round_rect(panel, 0, colors.background);

    let head = RECT { left: panel.left + pad, top: panel.top, right: panel.right - pad, bottom: panel.top + header };
    let icon_width = s(26);
    canvas.text(RECT { right: head.left + icon_width, ..head }, "\u{2318}", symbol, colors.secondary, DT_LEFT | DT_VCENTER);
    let query_area = RECT { left: head.left + icon_width, right: head.left + (head.right - head.left) * 2 / 3, ..head };
    if view.typed.is_empty() {
        canvas.text(query_area, "Search by description or keys", query, colors.secondary, DT_LEFT | DT_VCENTER);
    } else {
        canvas.text(query_area, &view.typed, query, colors.text, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS);
    }
    let app_area = RECT { left: query_area.right + pad, ..head };
    canvas.text(app_area, &view.app, small, colors.secondary, DT_RIGHT | DT_VCENTER | DT_END_ELLIPSIS);
    let line = panel.top + header;
    canvas.round_rect(RECT { left: 0, top: line, right: width, bottom: line + 1 }, 0, colors.border);

    let key_pad = s(8);
    let key_width = rows.iter().map(|(chord, _)| canvas.measure(chord, mono)).max().unwrap_or(0) + 2 * key_pad;
    let rows_top = line + 1 + gap;
    let draw_rows = |canvas: &mut Canvas| for (i, (chord, name)) in rows.iter().enumerate() {
        let y = rows_top + i as i32 * row;
        let cell = RECT { left: head.left, top: y, right: head.right, bottom: y + row };
        let chord_width = canvas.measure(chord, mono) + 2 * key_pad;
        let cap = RECT { left: cell.left, top: cell.top + s(4), right: cell.left + chord_width, bottom: cell.bottom - s(4) };
        canvas.round_rect(cap, s(style::KEYCAP_RADIUS), colors.keycap);
        let keys = RECT { left: cap.left + key_pad, ..cap };
        canvas.text(keys, chord, mono, colors.text, DT_LEFT | DT_VCENTER);
        let label = RECT { left: cell.left + key_width + s(12), ..cell };
        canvas.text(label, name, body, colors.text, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS);
    };
    draw_rows(&mut canvas);
    let y = rows_top + rows.len() as i32 * row;
    let selection = match view.selected.and_then(|selected| selected.checked_sub(first)).filter(|&i| i < rows.len()) {
        Some(i) => {
            let mut canvas = Canvas::new(width, y)?;
            canvas.round_rect(RECT { bottom: y, ..panel }, 0, mix(colors.background, colors.accent, 0.25));
            draw_rows(&mut canvas);
            let top = rows_top + i as i32 * row;
            Some(Selection { canvas, band: RECT { left: 1 + s(6), top, right: width - 1 - s(6), bottom: top + row } })
        }
        None => None,
    };
    let cell = RECT { left: head.left, top: y, right: head.right, bottom: y + row };
    let note = if more > 0 {
        Some((format!("{more} more"), small))
    } else if rows.is_empty() {
        Some(("No chord matches".to_string(), body))
    } else {
        None
    };
    let mut groups_left = cell.left;
    if let Some((text, font)) = &note {
        canvas.text(cell, text, *font, colors.secondary, DT_LEFT | DT_VCENTER);
        groups_left += canvas.measure(text, *font) + s(24);
    }
    if !view.groups.is_empty() {
        let text = view.groups.iter().map(|(prefix, name)| format!("{prefix} {name}")).collect::<Vec<_>>().join("   ·   ");
        let area = RECT { left: groups_left, ..cell };
        canvas.text(area, &text, small, colors.secondary, DT_RIGHT | DT_VCENTER | DT_END_ELLIPSIS);
    }

    let at = POINT { x: work.left + (work.right - work.left - width) / 2, y: top };
    Some(Card { canvas, at, radius: s(style::PANEL_RADIUS), selection, monitor, colors })
}

/// The size each label in `labels` is drawn at over `area`, as `render_hints` draws it.
pub fn hint_sizes(area: RECT, labels: &[String]) -> Vec<(i32, i32)> {
    let s = scale(unsafe { MonitorFromRect(&area, MONITOR_DEFAULTTONEAREST) });
    let Some(canvas) = Canvas::new(1, 1) else { return vec![(0, 0); labels.len()] };
    let mut fonts = Fonts(Vec::new());
    let font = fonts.make(style::UI_FONTS, s(11), 700);
    let (height, side) = (s(style::HINT_HEIGHT), s(style::HINT_PADDING));
    labels.iter().map(|l| (canvas.measure(&l.to_uppercase(), font) + 2 * side, height)).collect()
}

/// Small accent-blue tags with white letters (the already-typed letters dimmed) at each target's corner.
fn render_hints() -> Option<(Canvas, POINT)> {
    let (area, labels, typed) = HINTS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let s = scale(unsafe { MonitorFromRect(&area, MONITOR_DEFAULTTONEAREST) });
    let colors = palette();
    let mut canvas = Canvas::new(area.right - area.left, area.bottom - area.top)?;
    let mut fonts = Fonts(Vec::new());
    let font = fonts.make(style::UI_FONTS, s(11), 700);
    let (height, side, radius) = (s(style::HINT_HEIGHT), s(style::HINT_PADDING), s(style::HINT_RADIUS));
    let dim = mix(colors.accent, style::WHITE, 0.55);
    let typed_upper = typed.to_uppercase();
    let done_width = canvas.measure(&typed_upper, font);
    for (point, label) in &labels {
        // Every label shown starts with what was typed (the caller filters them).
        let label = label.to_uppercase();
        let rest = &label[typed_upper.len().min(label.len())..];
        let text_width = canvas.measure(&label, font);
        let width = text_width + 2 * side;
        let (x, y) = ((point.x - area.left).max(0), (point.y - area.top).max(0));
        let pill = RECT { left: x, top: y, right: x + width, bottom: y + height };
        canvas.shadow(pill, radius, s(5), s(2), 0.3);
        canvas.round_rect(pill, radius, colors.accent);
        let text = RECT { left: x + side, right: x + side + text_width, ..pill };
        canvas.letters(text, &typed_upper, font, dim);
        canvas.letters(RECT { left: text.left + done_width, ..text }, rest, font, style::WHITE);
    }
    Some((canvas, POINT { x: area.left, y: area.top }))
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// Makes the tray menu follow Windows' light/dark setting. The only way is uxtheme's unnamed
/// SetPreferredAppMode (ordinal 135, Windows 10 1903+); where it is missing the menu stays light.
fn theme_menus() {
    unsafe {
        let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let Some(set_mode) = GetProcAddress(uxtheme, PCSTR(135 as *const u8)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            const FORCE_DARK: i32 = 2;
            const FORCE_LIGHT: i32 = 3;
            set_mode(if light_theme(w!("AppsUseLightTheme")) { FORCE_LIGHT } else { FORCE_DARK });
        }
        if let Some(flush) = GetProcAddress(uxtheme, PCSTR(136 as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            flush();
        }
    }
}

fn tray_menu(hwnd: HWND) {
    theme_menus();
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let autostart_flags = if autostart::enabled() { MF_STRING | MF_CHECKED } else { MF_STRING };
        let _ = AppendMenuW(menu, MF_STRING, ID_OPEN, w!("Open chords folder"));
        let _ = AppendMenuW(menu, autostart_flags, ID_AUTOSTART, w!("Start with Windows"));
        let _ = AppendMenuW(menu, MF_STRING, ID_UPDATE, w!("Check for updates"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit"));
        let mut point = Default::default();
        let _ = GetCursorPos(&mut point);
        // Without this the menu doesn't close when clicking elsewhere (documented TrackPopupMenu quirk).
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        match choice.0 as usize {
            ID_OPEN => {
                if let Some(dir) = CHORDS_DIR.get() {
                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                }
            }
            ID_AUTOSTART => {
                if let Some(dir) = CHORDS_DIR.get() {
                    if let Err(e) = autostart::set(!autostart::enabled(), dir) {
                        say!("  ! could not change Start with Windows: {e}");
                    }
                }
            }
            ID_UPDATE => crate::update::check_in_background(),
            ID_QUIT => {
                crate::window::put_down();
                remove_tray();
                std::process::exit(0);
            }
            _ => {}
        }
    }
}
