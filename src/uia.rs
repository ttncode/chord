//! Finds clickable elements in a window with UI Automation (patterns from mousemaster / hunt-and-peck):
//! one cached FindAll over the window, then drop elements another window covers.

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::{
    AutomationElementMode_None, CUIAutomation, IUIAutomation, IUIAutomationElement3, IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, IUIAutomationCacheRequest, IUIAutomationCondition, IUIAutomationElement, IUIAutomationElementArray, TreeScope_Children,
    TreeScope_Descendants, TreeScope_Subtree, UIA_BoundingRectanglePropertyId, UIA_IsEnabledPropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId, UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsKeyboardFocusablePropertyId, UIA_IsOffscreenPropertyId, UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_SelectionItemPatternId, UIA_ValueValuePropertyId, UIA_LegacyIAccessibleValuePropertyId, UIA_SelectionItemIsSelectedPropertyId, UIA_IsDialogPropertyId, UIA_WindowIsModalPropertyId, UIA_IsTogglePatternAvailablePropertyId, UIA_IsScrollPatternAvailablePropertyId,
    UIA_ScrollVerticallyScrollablePropertyId, UIA_ScrollHorizontallyScrollablePropertyId, UIA_ScrollVerticalViewSizePropertyId, UIA_ScrollHorizontalViewSizePropertyId,
    UIA_LandmarkTypePropertyId, UIA_AriaRolePropertyId, UIA_CustomLandmarkTypeId, UIA_MainLandmarkTypeId, UIA_NavigationLandmarkTypeId, UIA_PROPERTY_ID, UIA_CONTROLTYPE_ID,
    UIA_ButtonControlTypeId, UIA_SplitButtonControlTypeId, UIA_HyperlinkControlTypeId, UIA_MenuItemControlTypeId,
    UIA_TabItemControlTypeId, UIA_ListItemControlTypeId, UIA_TreeItemControlTypeId, UIA_DataItemControlTypeId,
    UIA_CheckBoxControlTypeId, UIA_RadioButtonControlTypeId, UIA_ComboBoxControlTypeId, UIA_EditControlTypeId,
    UIA_SliderControlTypeId, UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_DataGridControlTypeId,
    UIA_DocumentControlTypeId, UIA_HeaderControlTypeId, UIA_ListControlTypeId,
    UIA_MenuBarControlTypeId, UIA_PaneControlTypeId, UIA_ScrollBarControlTypeId, UIA_StatusBarControlTypeId,
    UIA_TabControlTypeId, UIA_TableControlTypeId, UIA_TitleBarControlTypeId, UIA_ToolBarControlTypeId,
    UIA_TreeControlTypeId, UIA_WindowControlTypeId, UIA_TextControlTypeId, UIA_ClassNamePropertyId, UIA_AutomationIdPropertyId,
};
use windows::Win32::Foundation::{BOOL, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, FindWindowExW, GA_ROOT, GetWindowTextLengthW, IsWindowVisible, IsZoomed, GetAncestor, GetClassNameW, GetClientRect, GetWindowRect, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_GETOBJECT,
    WindowFromPoint, GWL_STYLE, GetWindowLongW, IsChild,
};
use windows::Win32::UI::Controls::{LVM_APPROXIMATEVIEWRECT, LVM_GETITEMCOUNT, LVM_GETTOPINDEX, LVS_REPORT, LVS_TYPEMASK};
use windows::core::{BSTR, Interface, PCWSTR, Result, VARIANT, w};

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::hints::{Kind, Rect};

/// Set by `--debug-hints`: every scan writes what UI Automation reported to `hints-debug.txt`.
pub static DEBUG: AtomicBool = AtomicBool::new(false);

/// Real controls; anything else clickable (custom, text, image) is a generic box. See `hints::targets`.
const CONTROLS: [UIA_CONTROLTYPE_ID; 12] = [
    UIA_ButtonControlTypeId,
    UIA_SplitButtonControlTypeId,
    UIA_HyperlinkControlTypeId,
    UIA_TabItemControlTypeId,
    UIA_ListItemControlTypeId,
    UIA_TreeItemControlTypeId,
    UIA_DataItemControlTypeId,
    UIA_CheckBoxControlTypeId,
    UIA_RadioButtonControlTypeId,
    UIA_ComboBoxControlTypeId,
    UIA_EditControlTypeId,
    UIA_SliderControlTypeId,
];

const TERMINAL_CLASS: &str = "CASCADIA_HOSTING_WINDOW_CLASS";

/// Ways to be clickable.
const CLICKS: [UIA_PROPERTY_ID; 5] = [
    UIA_IsKeyboardFocusablePropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
];

/// Often keyboard-focusable too, but nobody means to click a whole list or pane.
/// Groups are not on the list: web apps (Postman) report their buttons as groups, and a group
/// around other clickable things gives way to them anyway (see `hints::targets`).
const CONTAINERS: [UIA_CONTROLTYPE_ID; 12] = [
    UIA_ListControlTypeId,
    UIA_TreeControlTypeId,
    UIA_PaneControlTypeId,
    UIA_ToolBarControlTypeId,
    UIA_DataGridControlTypeId,
    UIA_TableControlTypeId,
    UIA_HeaderControlTypeId,
    UIA_WindowControlTypeId,
    UIA_DocumentControlTypeId,
    UIA_StatusBarControlTypeId,
    UIA_TitleBarControlTypeId,
    UIA_MenuBarControlTypeId,
];

/// Rectangles (physical screen pixels) of clickable elements in `hwnd` that no other window covers,
/// each with what kind of control it is, plus plain text (`Kind::Text`, never labelled).
pub fn clickable_rects(hwnd: HWND) -> Result<Vec<(Rect, Kind)>> {
    unsafe {
        // Safe to repeat: later calls on this thread just return S_FALSE.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let child_windows = wake_chromium(hwnd);
        let root = uia.ElementFromHandle(hwnd)?;
        // Chromium/Electron build their accessibility tree lazily on the first query; this wakes it.
        let _ = root.FindAll(TreeScope_Children, &uia.CreateTrueCondition()?);
        let in_view = in_view(&uia, &root)?;
        let long_lists = long_lists(&child_windows);
        let scopes = outside_lists(&uia, &in_view, &long_lists)?;

        let cache = uia.CreateCacheRequest()?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
        cache.AddProperty(UIA_ControlTypePropertyId)?;
        let debug = DEBUG.load(Ordering::Relaxed);
        if debug {
            cache.AddProperty(UIA_NamePropertyId)?;
        }
        for id in CLICKS {
            cache.AddProperty(id)?;
        }
        cache.AddProperty(UIA_IsEnabledPropertyId)?;
        cache.AddProperty(UIA_IsDialogPropertyId)?;
        cache.AddProperty(UIA_WindowIsModalPropertyId)?;
        cache.SetAutomationElementMode(AutomationElementMode_None)?;

        let is = |id: UIA_PROPERTY_ID, value: bool| -> Result<IUIAutomationCondition> {
            uia.CreatePropertyCondition(id, &VARIANT::from(value))
        };
        // Apps check every condition on every element, thousands on a long page: ask for what is on screen
        // and sort it out here (`is_wanted`).
        let condition = is(UIA_IsOffscreenPropertyId, false)?;
        let open_dialog = uia.CreateAndCondition(&is(UIA_IsDialogPropertyId, true)?, &is(UIA_IsOffscreenPropertyId, false)?)?;
        let modal_dialog = uia.CreateAndCondition(&open_dialog, &is(UIA_WindowIsModalPropertyId, true)?)?;

        let app = crate::window::pid_of(hwnd);
        let mut log = String::new();
        let visible = visible_area(hwnd);
        // Explorer's split buttons are mostly text, with a thin arrow at the end.
        let in_terminal = class_of(hwnd) == TERMINAL_CLASS;
        let mut popups: HashMap<isize, HashSet<Rect>> = HashMap::new();
        let mut under_popup = |element: Rect, at: POINT| {
            let Some(popup) = popup_at(hwnd, app, at) else { return false };
            let inside = popups.entry(popup.0 as isize).or_insert_with(|| rects_of(&uia, popup, &condition, &cache).unwrap_or_default());
            // Electron stacks windows that report nothing of their own: those hide nothing.
            !inside.is_empty() && !inside.contains(&element)
        };
        let find = |scope: &IUIAutomationElement, condition: &IUIAutomationCondition| scope.FindAllBuildCache(TreeScope_Subtree, condition, &cache);
        let rows = || long_lists.iter().flat_map(LongList::rows).filter(|&(l, t, r, b)| shows(hwnd, app, POINT { x: (l + r) / 2, y: (t + b) / 2 }));
        let mut rects_from = |found: IUIAutomationElementArray| -> Result<Vec<(Rect, Kind)>> {
            let mut rects = Vec::new();
            for i in 0..found.Length()? {
                let Ok(element) = found.GetElement(i) else { continue };
                if !is_wanted(&element) {
                    continue;
                }
                let Ok(rect) = element.CachedBoundingRectangle() else { continue };
                let kind = element.CachedControlType().unwrap_or_default();
                let element_box = (rect.left, rect.top, rect.right, rect.bottom);
                let part = crate::hints::shown_part(element_box, visible).unwrap_or_default();
                // Covered by another window (menus, overlays, other apps): not clickable here.
                let shown = center(RECT { left: part.0, top: part.1, right: part.2, bottom: part.3 }).is_some_and(|c| shows(hwnd, app, c) && !under_popup(element_box, c));
                if debug {
                    let name = element.CachedName().map(|n| n.to_string()).unwrap_or_default();
                    let fate = if shown { "" } else { "  [covered or empty]" };
                    let r = element_box;
                    log += &format!("type {:5}  {r:?}  {name:?}{fate}\n", kind.0);
                }
                if shown {
                    let kind = if kind == UIA_TreeItemControlTypeId || kind == UIA_ListItemControlTypeId {
                        Kind::Item
                    } else if kind == UIA_SplitButtonControlTypeId && in_terminal {
                        Kind::SplitButton
                    } else if kind == UIA_ButtonControlTypeId || kind == UIA_SplitButtonControlTypeId {
                        Kind::Button
                    } else if kind == UIA_DataItemControlTypeId {
                        Kind::Cell
                    } else if kind == UIA_MenuItemControlTypeId {
                        Kind::MenuItem
                    } else if kind == UIA_ScrollBarControlTypeId {
                        Kind::ScrollBar
                    } else if kind == UIA_HyperlinkControlTypeId {
                        Kind::Link
                    } else if kind == UIA_TextControlTypeId && !CLICKS.iter().any(|&id| cached_true(&element, id)) {
                        Kind::Text
                    } else if CONTROLS.contains(&kind) {
                        Kind::Control
                    } else {
                        Kind::Generic
                    };
                    rects.push((part, kind));
                }
            }
            Ok(rects)
        };

        // A right-click menu (Explorer's) is a window of its own, outside `hwnd`'s tree. While it is open
        // a click anywhere else only closes it, so only its entries count. Menus opened from a menu bar
        // (Notepad++) are in the tree, next to the bar; so are a right-click menu's submenus.
        let mut right_click_menu = false;
        let mut menu_entries = Vec::new();
        for menu in untitled_windows().into_iter().filter(|&w| crate::window::pid_of(w) == app && class_of(w) == "#32768") {
            let Ok(menu) = uia.ElementFromHandle(menu) else { continue };
            right_click_menu |= !is_inside(&uia, &menu, &root);
            menu_entries.extend(rects_from(find(&menu, &condition)?)?);
        }
        if right_click_menu && !menu_entries.is_empty() {
            return Ok(menu_entries);
        }

        // An open modal (a web dialog, or one an app draws inside its window): only its contents count.
        // The one on top holds the keyboard focus (modals trap it); after it, later in the tree is
        // usually higher. Closed ones can linger in the tree empty, so a dialog wins only when
        // something in it is clickable. Non-modal dialogs (cookie banners: aria-modal="false") sit
        // beside the page, so unless they hold the focus they must not hide it (Smartsheet sign-up).
        let focused = focused_dialog(&uia);
        // Walking the tree is what costs time (a third of a second on a long page), so ask once for the
        // elements and any modal; only a modal needs the walks below.
        if focused.is_none() && !debug {
            let found = scopes.iter().map(|scope| find(scope, &condition)).collect::<Result<Vec<_>>>()?;
            let is_modal = |e: IUIAutomationElement| cached_true(&e, UIA_IsDialogPropertyId) && cached_true(&e, UIA_WindowIsModalPropertyId);
            let holds_modal = |found: &IUIAutomationElementArray| (0..found.Length().unwrap_or(0)).any(|i| found.GetElement(i).is_ok_and(is_modal));
            if !found.iter().any(holds_modal) {
                let mut rects = Vec::new();
                for found in found {
                    rects.extend(rects_from(found)?);
                }
                rects.extend(rows().map(|row| (row, Kind::Item)));
                if !rects.is_empty() {
                    return Ok(rects);
                }
            }
        }
        let mut dialogs: Vec<IUIAutomationElement> = Vec::new();
        for scope in &scopes {
            let found = scope.FindAll(TreeScope_Subtree, &modal_dialog)?;
            dialogs.extend((0..found.Length()?).filter_map(|i| found.GetElement(i).ok()));
        }
        dialogs.reverse();
        if let Some(focused) = &focused {
            dialogs.insert(0, focused.clone());
        }
        // A modal underneath is covered at its centre by the one on top: those that are not go first.
        let on_top: Vec<bool> = dialogs.iter().map(|d| hit_at_center(&uia, d)).collect();
        let mut dialog_log = String::new();
        if debug {
            for (d, top) in dialogs.iter().zip(&on_top) {
                let r = d.CurrentBoundingRectangle().unwrap_or_default();
                let is_focused = focused.as_ref().is_some_and(|f| uia.CompareElements(f, d).is_ok_and(|b| b.as_bool()));
                dialog_log += &format!(
                    "dialog {:?} {:?} focused={is_focused} on_top={top}\n",
                    (r.left, r.top, r.right, r.bottom),
                    d.CurrentName().map(|n| n.to_string()).unwrap_or_default()
                );
            }
            let every_open = root.FindAll(TreeScope_Descendants, &open_dialog)?;
            for i in 0..every_open.Length()? {
                let Ok(d) = every_open.GetElement(i) else { continue };
                let r = d.CurrentBoundingRectangle().unwrap_or_default();
                let modal = d.GetCurrentPropertyValue(UIA_WindowIsModalPropertyId).map(|v| v.to_string()).unwrap_or_default();
                dialog_log += &format!(
                    "  any open dialog {:?} {:?} modal={modal}\n",
                    (r.left, r.top, r.right, r.bottom),
                    d.CurrentName().map(|n| n.to_string()).unwrap_or_default()
                );
            }
        }
        let mut order: Vec<usize> = (0..dialogs.len()).collect();
        order.sort_by_key(|&i| !on_top[i]);
        let dialogs: Vec<IUIAutomationElement> = order.into_iter().map(|i| dialogs[i].clone()).collect();
        let mut result = None;
        for dialog in &dialogs {
            let rects = rects_from(find(dialog, &condition)?)?;
            if !rects.is_empty() {
                result = Some(rects);
                break;
            }
        }
        let mut result = match result {
            Some(rects) => rects,
            None => {
                let mut rects = Vec::new();
                for scope in &scopes {
                    rects.extend(rects_from(find(scope, &condition)?)?);
                }
                rects.extend(rows().map(|row| (row, Kind::Item)));
                rects
            }
        };
        // After a minimize, Chromium can lose the page from the outer window's tree while the page's
        // own window still has it: read from there too.
        let pages = child_windows.iter().filter(|(_, class)| class == "Chrome_RenderWidgetHostHWND");
        for (page, _) in pages {
            if !result.is_empty() {
                break;
            }
            if let Ok(page_root) = uia.ElementFromHandle(*page) {
                result = rects_from(find(&page_root, &condition)?)?;
            }
        }
        if debug {
            let mut window_rect = RECT::default();
            let _ = GetWindowRect(hwnd, &mut window_rect);
            let r = (window_rect.left, window_rect.top, window_rect.right, window_rect.bottom);
            let header = format!("===== window {:?} {r:?} {:?}\n", hwnd.0, root.CurrentName().map(|n| n.to_string()).unwrap_or_default());
            log = header + &log;
            let classes: Vec<&String> = child_windows.iter().map(|(_, class)| class).collect();
            log += &format!("\nchild windows: {classes:?}\n");
            log += &format!("\n{} dialog(s) open:\n{dialog_log}\nEVERY ELEMENT (offscreen, enabled, focusable, invokable):\n", dialogs.len());
            log += &every_element(&uia, &root).unwrap_or_else(|e| format!("could not list: {e}\n"));
            for (page, class) in &child_windows {
                if class == "Chrome_RenderWidgetHostHWND" {
                    log += "\nEVERY ELEMENT UNDER THE PAGE WINDOW:\n";
                    match uia.ElementFromHandle(*page) {
                        Ok(page_root) => log += &every_element(&uia, &page_root).unwrap_or_else(|e| format!("could not list: {e}\n")),
                        Err(e) => log += &format!("could not open: {e}\n"),
                    }
                }
            }
            use std::io::Write as _;
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open("hints-debug.txt") {
                let _ = file.write_all(log.as_bytes());
            }
            say!("  (debug: wrote hints-debug.txt)");
        }
        Ok(result)
    }
}

/// A classic Windows list too long to read through UI Automation, which lists every row, on screen or not:
/// that froze Everything (700,000 files) for minutes.
struct LongList {
    window: HWND,
    area: Rect,
}

const LONG_LIST: isize = 500;

/// Asks a list for a number; None when its app doesn't answer.
fn ask_list(list: HWND, message: u32, wparam: usize, lparam: isize) -> Option<isize> {
    let mut answer = 0usize;
    let sent = unsafe { SendMessageTimeoutW(list, message, WPARAM(wparam), LPARAM(lparam), SMTO_ABORTIFHUNG, 200, Some(&mut answer)) };
    (sent.0 != 0).then_some(answer as isize)
}

fn long_lists(windows: &[(HWND, String)]) -> Vec<LongList> {
    let is_long = |list: HWND| ask_list(list, LVM_GETITEMCOUNT, 0, 0).is_some_and(|count| count > LONG_LIST);
    windows
        .iter()
        // .NET apps put it in a longer name (WindowsForms10.SysListView32.app…).
        .filter(|(window, class)| class.contains("SysListView32") && unsafe { IsWindowVisible(*window) }.as_bool() && is_long(*window))
        .filter_map(|&(window, _)| Some(LongList { window, area: client_area(window).ok()? }))
        .collect()
}

impl LongList {
    /// The rows on screen; none in icon views, which have no rows.
    fn rows(&self) -> Vec<Rect> {
        let rows = || {
            let style = unsafe { GetWindowLongW(self.window, GWL_STYLE) } as u32;
            if style & LVS_TYPEMASK != LVS_REPORT {
                return None;
            }
            let count = ask_list(self.window, LVM_GETITEMCOUNT, 0, 0)?;
            let first = ask_list(self.window, LVM_GETTOPINDEX, 0, 0)?;
            // The other row messages need memory in the app's own process.
            let height_of = |rows: usize| ask_list(self.window, LVM_APPROXIMATEVIEWRECT, rows, -1).map(|size| (size >> 16) & 0xFFFF);
            let row_height = height_of(2)? - height_of(1)?;
            Some(crate::hints::list_rows(self.area, self.header_bottom(), row_height as i32, (count - first) as i32))
        };
        rows().unwrap_or_default()
    }

    fn header(&self) -> Option<HWND> {
        unsafe { FindWindowExW(self.window, None, w!("SysHeader32"), None) }.ok().filter(|&h| unsafe { IsWindowVisible(h) }.as_bool())
    }

    fn header_bottom(&self) -> i32 {
        self.header().and_then(|header| client_area(header).ok()).map_or(self.area.1, |header| header.3)
    }
}

/// The parts of `scope` around `lists`, and the lists' column headers. `scope` itself when there are none.
fn outside_lists(uia: &IUIAutomation, scope: &IUIAutomationElement, lists: &[LongList]) -> Result<Vec<IUIAutomationElement>> {
    if lists.is_empty() {
        return Ok(vec![scope.clone()]);
    }
    unsafe {
        let everything = uia.CreateTrueCondition()?;
        let mut parts: Vec<_> = lists.iter().filter_map(|list| uia.ElementFromHandle(list.header()?).ok()).collect();
        let mut holders = vec![scope.clone()];
        while let Some(holder) = holders.pop() {
            let children = holder.FindAll(TreeScope_Children, &everything)?;
            for i in 0..children.Length()? {
                let Ok(child) = children.GetElement(i) else { continue };
                let window = child.CurrentNativeWindowHandle().unwrap_or_default();
                if lists.iter().any(|list| list.window == window) {
                    continue;
                }
                let holds_list = !window.is_invalid() && lists.iter().any(|list| IsChild(window, list.window).as_bool());
                if holds_list { holders.push(child) } else { parts.push(child) }
            }
        }
        Ok(parts)
    }
}

/// Whether an on-screen `element` matters to labels: it can be clicked, or it helps to place them (plain
/// text, and scroll bars, so their arrows and track, which are buttons, can be left out).
fn is_wanted(element: &IUIAutomationElement) -> bool {
    let kind = unsafe { element.CachedControlType() }.unwrap_or_default();
    if !cached_true(element, UIA_IsEnabledPropertyId) || CONTAINERS.contains(&kind) {
        return false;
    }
    // Chrome reports a tab group's name as a tab list too, but one that opens and closes.
    if kind == UIA_TabControlTypeId {
        return cached_true(element, UIA_IsExpandCollapsePatternAvailablePropertyId);
    }
    // Apps seen only through the old accessibility layer (MSAA) offer none of the patterns: Excel's
    // sheet tabs and their arrows. Tabs and buttons are there to be clicked anyway.
    [UIA_TabItemControlTypeId, UIA_ButtonControlTypeId, UIA_ScrollBarControlTypeId, UIA_TextControlTypeId].contains(&kind)
        || CLICKS.iter().any(|&id| cached_true(element, id))
}

/// The window showing a notification toast, if one is up, and the toast itself: the window has a
/// transparent margin around it. Windows keeps that window around, cloaked,
/// between toasts, and `EnumWindows` leaves it out.
pub fn toast_window() -> Option<(HWND, Rect)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        // Its title is translated and other shell popups share its class: only this id tells it apart.
        let toasts = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from("ToastCenterScrollViewer"))).ok()?;

        let mut window = HWND::default();
        loop {
            window = FindWindowExW(None, window, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()).ok()?;
            let holds_toasts = || uia.ElementFromHandle(window)?.FindFirst(TreeScope_Children, &toasts);
            if crate::window::is_cloaked(window) {
                continue;
            }
            if let Ok(toasts) = holds_toasts() {
                let toast = toasts.FindFirst(TreeScope_Children, &uia.ControlViewCondition().ok()?).ok()?;
                let r = toast.CurrentBoundingRectangle().ok()?;
                return Some((window, (r.left, r.top, r.right, r.bottom)));
            }
        }
    }
}

/// Where `hwnd` shows web pages (Chrome, Electron), in screen pixels.
pub fn web_pages(hwnd: HWND) -> Vec<Rect> {
    wake_chromium(hwnd).into_iter().filter(|(_, class)| class == "Chrome_RenderWidgetHostHWND").filter_map(|(page, _)| client_area(page).ok()).collect()
}

/// True when a click in the middle of `target` lands on the web page element with the box `element`, or on
/// a part of it. Chromium reports elements as on screen that the page draws a popup or a fixed header over.
pub fn takes_click(target: Rect, element: Rect) -> bool {
    let Some(at) = center(RECT { left: target.0, top: target.1, right: target.2, bottom: target.3 }) else { return false };
    let check = || -> Result<bool> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let cache = uia.CreateCacheRequest()?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
            let walker = uia.RawViewWalker()?;
            // `element` came cut to the window.
            let visible = visible_area(GetAncestor(WindowFromPoint(at), GA_ROOT));
            let lands_on_it = || -> Result<bool> {
                let mut hit = uia.ElementFromPointBuildCache(at, &cache)?;
                for _ in 0..64 {
                    let r = hit.CachedBoundingRectangle()?;
                    let hit_rect = crate::hints::cut((r.left, r.top, r.right, r.bottom), visible);
                    // A box around the element was hit beside it, and so were that box's parents.
                    if crate::hints::cut(element, hit_rect) == element {
                        return Ok(hit_rect == element);
                    }
                    let Ok(parent) = walker.GetParentElementBuildCache(&hit, &cache) else { return Ok(false) };
                    hit = parent;
                }
                Ok(false)
            };
            // Chromium answers the first question with a guess and asks the page meanwhile; the page's own
            // answer is there for a later one (5 ms is too soon, 15 ms mostly enough, a busy page can need
            // 100 ms). A lost label is worse than a stray one, so "covered" has to come three times.
            let _ = uia.ElementFromPointBuildCache(at, &cache);
            for wait in [20, 40, 100] {
                std::thread::sleep(Duration::from_millis(wait));
                if lands_on_it()? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    };
    check().unwrap_or(true)
}

/// Rectangles (physical screen pixels) of areas in `hwnd` that can scroll and that no other window
/// covers at their centre, plus navigation landmarks (web sidebars, whose scroll box Chromium can leave
/// out of the tree; the wheel at their centre scrolls it anyway). Apps that scroll on their own
/// (Electron editors, chat lists) report none. Each comes with the smaller of its visible percentages
/// (vertical, horizontal): 100 = nothing to scroll; navigation landmarks count as `hints::NAVIGATION`, main and custom ones
/// (Mattermost's thread panel, an ARIA complementary) and Mattermost's ARIA application and tabpanel
/// panes as `hints::MAIN`.
pub fn scrollable_rects(hwnd: HWND) -> Result<Vec<(Rect, f64)>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let child_windows = wake_chromium(hwnd);
        let root = uia.ElementFromHandle(hwnd)?;
        let _ = root.FindAll(TreeScope_Children, &uia.CreateTrueCondition()?);
        let in_view = in_view(&uia, &root)?;
        let long_lists = long_lists(&child_windows);

        let cache = uia.CreateCacheRequest()?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
        cache.AddProperty(UIA_ScrollVerticalViewSizePropertyId)?;
        cache.AddProperty(UIA_ScrollHorizontalViewSizePropertyId)?;
        cache.AddProperty(UIA_LandmarkTypePropertyId)?;
        cache.AddProperty(UIA_AriaRolePropertyId)?;
        cache.SetAutomationElementMode(AutomationElementMode_None)?;
        // The default Control view leaves out Chromium's unnamed scroll <div>s (ChatGPT's chat, claude.ai's sidebar).
        cache.SetTreeFilter(&uia.RawViewCondition()?)?;
        let is = |id: UIA_PROPERTY_ID| uia.CreatePropertyCondition(id, &VARIANT::from(true));
        let not_offscreen = uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        let scrolls = uia.CreateOrCondition(
            &is(UIA_ScrollVerticallyScrollablePropertyId)?,
            &is(UIA_ScrollHorizontallyScrollablePropertyId)?,
        )?;
        let landmark = |id: i32| uia.CreatePropertyCondition(UIA_LandmarkTypePropertyId, &VARIANT::from(id));
        let navigation = uia.CreateOrCondition(
            &uia.CreateOrCondition(&landmark(UIA_NavigationLandmarkTypeId.0)?, &landmark(UIA_MainLandmarkTypeId.0)?)?,
            &landmark(UIA_CustomLandmarkTypeId.0)?,
        )?;
        // Mattermost marks its panes only with ARIA roles: the sidebar and thread panel as application,
        // the thread list as tabpanel; none reports a scroll pattern or a landmark. Nor does the file list
        // of VS Code apps, a tree.
        let role = |name: &str| uia.CreatePropertyCondition(UIA_AriaRolePropertyId, &VARIANT::from(name));
        let pane = uia.CreateOrCondition(&uia.CreateOrCondition(&role("application")?, &role("tabpanel")?)?, &role("tree")?)?;
        let candidate = uia.CreateOrCondition(
            &uia.CreateAndCondition(&is(UIA_IsScrollPatternAvailablePropertyId)?, &scrolls)?,
            &uia.CreateOrCondition(&navigation, &pane)?,
        )?;
        let condition = uia.CreateAndCondition(&candidate, &not_offscreen)?;
        let app = crate::window::pid_of(hwnd);
        let window = client_area(hwnd)?;
        let rects_in = |scope: &IUIAutomationElement| -> Result<Vec<(Rect, f64)>> {
            let found = scope.FindAllBuildCache(TreeScope_Subtree, &condition, &cache)?;
            let mut rects = Vec::new();
            for i in 0..found.Length()? {
                let Ok(element) = found.GetElement(i) else { continue };
                let Ok(rect) = element.CachedBoundingRectangle() else { continue };
                let landmark = element.GetCachedPropertyValue(UIA_LandmarkTypePropertyId).ok().and_then(|v| i32::try_from(&v).ok());
                let role = element.GetCachedPropertyValue(UIA_AriaRolePropertyId).map(|v| v.to_string()).unwrap_or_default();
                let shown = match landmark {
                    Some(id) if id == UIA_NavigationLandmarkTypeId.0 => crate::hints::NAVIGATION,
                    Some(id) if id == UIA_MainLandmarkTypeId.0 || id == UIA_CustomLandmarkTypeId.0 => crate::hints::MAIN,
                    _ if ["application", "tabpanel", "tree"].contains(&role.as_str()) => crate::hints::MAIN,
                    _ => view_size(&element),
                };
                let (left, top, right, bottom) = crate::hints::cut((rect.left, rect.top, rect.right, rect.bottom), window);
                if center(RECT { left, top, right, bottom }).is_some_and(|c| shows(hwnd, app, c)) {
                    rects.push(((left, top, right, bottom), shown));
                }
            }
            Ok(rects)
        };
        let mut result = Vec::new();
        for scope in outside_lists(&uia, &in_view, &long_lists)? {
            result.extend(rects_in(&scope)?);
        }
        let shown_lists = long_lists.iter().map(|list| list.area).filter(|a| shows(hwnd, app, POINT { x: (a.0 + a.2) / 2, y: (a.1 + a.3) / 2 }));
        // It hides nearly all of its rows.
        result.extend(shown_lists.map(|area| (area, 1.0)));
        for (page, class) in &child_windows {
            if result.is_empty() && class == "Chrome_RenderWidgetHostHWND" {
                if let Ok(page_root) = uia.ElementFromHandle(*page) {
                    result = rects_in(&page_root)?;
                }
            }
        }
        if DEBUG.load(Ordering::Relaxed) {
            let mut log = format!("===== scroll areas kept: {result:?}\nEVERY ELEMENT WITH A SCROLL PATTERN, A LANDMARK OR AT LEAST 200x150 (raw view):\n");
            let raw = uia.CreateCacheRequest()?;
            raw.SetTreeFilter(&uia.RawViewCondition()?)?;
            let any = root.FindAllBuildCache(TreeScope_Subtree, &uia.RawViewCondition()?, &raw)?;
            for i in 0..any.Length()? {
                let Ok(e) = any.GetElement(i) else { continue };
                let r = e.CurrentBoundingRectangle().unwrap_or_default();
                let flag = |id| e.GetCurrentPropertyValue(id).map(|v| v.to_string()).unwrap_or_default();
                let big = r.right - r.left >= 200 && r.bottom - r.top >= 150;
                if !big && flag(UIA_LandmarkTypePropertyId) == "0" && flag(UIA_IsScrollPatternAvailablePropertyId) != "true" {
                    continue;
                }
                log += &format!(
                    "type {:5}  role {:14}  landmark {:5}  {:?}  v={} h={} vview={} offscreen={}  {:?}\n",
                    e.CurrentControlType().unwrap_or_default().0,
                    e.CurrentAriaRole().map(|v| v.to_string()).unwrap_or_default(),
                    flag(UIA_LandmarkTypePropertyId),
                    (r.left, r.top, r.right, r.bottom),
                    flag(UIA_ScrollVerticallyScrollablePropertyId),
                    flag(UIA_ScrollHorizontallyScrollablePropertyId),
                    flag(UIA_ScrollVerticalViewSizePropertyId),
                    flag(UIA_IsOffscreenPropertyId),
                    e.CurrentName().map(|n| n.to_string()).unwrap_or_default(),
                );
            }
            use std::io::Write as _;
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open("hints-debug.txt") {
                let _ = file.write_all(log.as_bytes());
            }
        }
        Ok(result)
    }
}

/// True when the element at screen point `at` sits in an area of `hwnd` that can scroll. Asks only the
/// element there and its parents, so it takes milliseconds where `scrollable_rects` walks the whole window.
pub fn scrolls_at(hwnd: HWND, at: POINT) -> bool {
    let scrolling_parent = || -> Result<bool> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let cache = uia.CreateCacheRequest()?;
            for id in [
                UIA_BoundingRectanglePropertyId,
                UIA_ScrollVerticallyScrollablePropertyId,
                UIA_ScrollHorizontallyScrollablePropertyId,
                UIA_ScrollVerticalViewSizePropertyId,
                UIA_ScrollHorizontalViewSizePropertyId,
            ] {
                cache.AddProperty(id)?;
            }
            let walker = uia.RawViewWalker()?;
            let mut element = uia.ElementFromPointBuildCache(at, &cache)?;
            for _ in 0..64 {
                if cached_true(&element, UIA_ScrollVerticallyScrollablePropertyId) || cached_true(&element, UIA_ScrollHorizontallyScrollablePropertyId) {
                    let r = element.CachedBoundingRectangle()?;
                    let area = ((r.left, r.top, r.right, r.bottom), view_size(&element));
                    if !crate::hints::areas(vec![area]).is_empty() {
                        return Ok(true);
                    }
                }
                element = walker.GetParentElementBuildCache(&element, &cache)?;
            }
            Ok(false)
        }
    };
    shows(hwnd, crate::window::pid_of(hwnd), at) && scrolling_parent().unwrap_or(false)
}

/// The Windows Terminal pane (split) with the keyboard focus. None in other apps, while the focus is
/// elsewhere (command palette, search box), or when another window covers the pane's centre.
pub fn focused_terminal_pane(hwnd: HWND) -> Option<Rect> {
    if class_of(hwnd) != TERMINAL_CLASS {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let focused = uia.GetFocusedElement().ok()?;
        if focused.CurrentClassName().ok()?.to_string() != "TermControl" {
            return None;
        }

        let r = focused.CurrentBoundingRectangle().ok()?;
        shows(hwnd, crate::window::pid_of(hwnd), center(r)?).then_some((r.left, r.top, r.right, r.bottom))
    }
}

/// Where the path or address of something to copy comes from.
pub enum Source {
    Address(String),
    /// A file in Explorer: only its folder's window knows the path, once it is selected.
    ShellItem(IUIAutomationElement),
    /// A file in a VS Code app's list: its right-click menu copies the path.
    EditorItem,
}

/// Based on VS Code, with its "Copy Path" and "Copy Relative Path" menu entries.
const EDITORS: [&str; 2] = ["antigravity ide.exe", "code.exe"];

/// Files and links on view in `hwnd`, a window of `exe`.
pub fn copy_sources(hwnd: HWND, exe: &str) -> Result<Vec<(Rect, Source)>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let child_windows = wake_chromium(hwnd);
        let root = uia.ElementFromHandle(hwnd)?;
        let _ = root.FindAll(TreeScope_Children, &uia.CreateTrueCondition()?);
        let in_view = in_view(&uia, &root)?;

        let cache = uia.CreateCacheRequest()?;
        for id in [UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId, UIA_ValueValuePropertyId, UIA_LegacyIAccessibleValuePropertyId] {
            cache.AddProperty(id)?;
        }
        let of_kind = |kind: UIA_CONTROLTYPE_ID| uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0));
        let mut wanted = of_kind(UIA_HyperlinkControlTypeId)?;
        if exe == "explorer.exe" {
            wanted = uia.CreateOrCondition(&wanted, &of_kind(UIA_ListItemControlTypeId)?)?;
        } else if EDITORS.contains(&exe) {
            wanted = uia.CreateOrCondition(&wanted, &of_kind(UIA_TreeItemControlTypeId)?)?;
        }
        let not_offscreen = uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        let condition = uia.CreateAndCondition(&wanted, &not_offscreen)?;

        let app = crate::window::pid_of(hwnd);
        let window = client_area(hwnd)?;
        let sources_in = |scope: &IUIAutomationElement| -> Result<Vec<(Rect, Source)>> {
            let found = scope.FindAllBuildCache(TreeScope_Subtree, &condition, &cache)?;
            let mut sources = Vec::new();
            for i in 0..found.Length()? {
                let Ok(element) = found.GetElement(i) else { continue };
                let Ok(rect) = element.CachedBoundingRectangle() else { continue };
                let (left, top, right, bottom) = crate::hints::cut((rect.left, rect.top, rect.right, rect.bottom), window);
                if !center(RECT { left, top, right, bottom }).is_some_and(|c| shows(hwnd, app, c)) {
                    continue;
                }
                let kind = element.CachedControlType().unwrap_or_default();
                let source = if kind == UIA_ListItemControlTypeId {
                    Source::ShellItem(element)
                } else if kind == UIA_TreeItemControlTypeId {
                    Source::EditorItem
                } else {
                    // Firefox gives a link's address only through the older of the two.
                    let value = |id| element.GetCachedPropertyValue(id).map(|v| v.to_string()).unwrap_or_default();
                    let addresses = [value(UIA_ValueValuePropertyId), value(UIA_LegacyIAccessibleValuePropertyId)];
                    let Some(address) = addresses.into_iter().find(|v| crate::link::is_address(v)) else { continue };
                    Source::Address(address)
                };
                sources.push(((left, top, right, bottom), source));
            }
            Ok(sources)
        };
        let mut sources = Vec::new();
        for scope in outside_lists(&uia, &in_view, &long_lists(&child_windows))? {
            sources.extend(sources_in(&scope)?);
        }
        for (page, class) in &child_windows {
            if sources.is_empty() && class == "Chrome_RenderWidgetHostHWND" {
                sources = sources_in(&uia.ElementFromHandle(*page)?)?;
            }
        }
        Ok(sources)
    }
}

/// Selects a file without clicking it: a second click on a selected name starts renaming it.
pub fn select(file: &IUIAutomationElement) -> Result<()> {
    unsafe { file.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)?.Select() }
}

/// The middle of the entry called `name` in the menu open in `hwnd`'s app, drawn in the page or not.
/// VS Code apps add the shortcut: "Copy Path Shift+Alt+C".
pub fn menu_entry_at(hwnd: HWND, name: &str) -> Option<(i32, i32)> {
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let (_, entry) = menu_item(&uia, hwnd, true, |entry| entry == name || entry.starts_with(&format!("{name} ")))?;
        center(entry.CurrentBoundingRectangle().ok()?).map(|c| (c.x, c.y))
    }
}

/// Picks "Move tab to new window" in the menu of the current Chrome tab. False when there is no such
/// item or it is greyed out (the window's only tab): the menu is then still open.
/// Not with key presses: with the item greyed out, its letter picks "Mute site".
pub fn move_tab_to_new_window(hwnd: HWND) -> Result<bool> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let is_tab = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0))?;
        let is_selected = uia.CreatePropertyCondition(UIA_SelectionItemIsSelectedPropertyId, &VARIANT::from(true))?;
        // Chrome's own tab, not a tab drawn by the page.
        let is_chromes = uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("Tab"))?;
        let current = uia.CreateAndCondition(&uia.CreateAndCondition(&is_tab, &is_selected)?, &is_chromes)?;
        let tab = uia.ElementFromHandle(hwnd)?.FindFirst(TreeScope_Descendants, &current)?;
        tab.cast::<IUIAutomationElement3>()?.ShowContextMenu()?;

        // shortcut: English menu names only; in another language nothing moves, add its names if asked.
        let Some((name, item)) = menu_item(&uia, hwnd, false, |name| name.starts_with("Move tab")) else { return Ok(false) };
        if !item.CurrentIsEnabled()?.as_bool() {
            return Ok(false);
        }
        let pick = |item: &IUIAutomationElement| item.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke();
        if name.ends_with("new window") {
            pick(&item)?;
            return Ok(true);
        }
        // With other windows open, a submenu lists them after "New window".
        item.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)?.Expand()?;
        let Some((_, new_window)) = menu_item(&uia, hwnd, false, |name| name == "New window") else { return Ok(false) };
        pick(&new_window)?;
        Ok(true)
    }
}

/// Waits for a menu of `hwnd`'s app to show an item whose name `wanted` accepts. `in_page`: the app may
/// draw its menus inside `hwnd` itself.
fn menu_item(uia: &IUIAutomation, hwnd: HWND, in_page: bool, wanted: impl Fn(&str) -> bool) -> Option<(String, IUIAutomationElement)> {
    let app = crate::window::pid_of(hwnd);
    let is_item = unsafe { uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_MenuItemControlTypeId.0)) }.ok()?;
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        for menu in untitled_windows().into_iter().filter(|&w| crate::window::pid_of(w) == app).chain(in_page.then_some(hwnd)) {
            let found = unsafe { uia.ElementFromHandle(menu).and_then(|m| m.FindAll(TreeScope_Descendants, &is_item)) };
            let Ok(items) = found else { continue };
            for i in 0..unsafe { items.Length() }.unwrap_or(0) {
                let Ok(item) = (unsafe { items.GetElement(i) }) else { continue };
                let name = unsafe { item.CurrentName() }.unwrap_or_default().to_string();
                if wanted(&name) {
                    return Some((name, item));
                }
            }
        }
    }
    None
}

/// Visible top-level windows without a title: menus, not browser windows, whose pages are slow to read.
fn untitled_windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, found: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd).as_bool() && GetWindowTextLengthW(hwnd) == 0 {
                (*(found.0 as *mut Vec<HWND>)).push(hwnd);
            }
        }
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut found as *mut _ as isize)) };
    found
}

/// The smaller of a scroll area's visible percentages (vertical, horizontal): 100 = nothing to scroll.
fn view_size(element: &IUIAutomationElement) -> f64 {
    let view = |id| unsafe { element.GetCachedPropertyValue(id) }.ok().and_then(|v| f64::try_from(&v).ok()).unwrap_or(100.0);
    view(UIA_ScrollVerticalViewSizePropertyId).min(view(UIA_ScrollHorizontalViewSizePropertyId))
}

/// Chromium (Chrome, Electron) drops its page accessibility tree while unused or minimized and
/// rebuilds it only when asked through the page's own window, not the outer one.
/// Returns `hwnd`'s child windows with their class names.
fn wake_chromium(hwnd: HWND) -> Vec<(HWND, String)> {
    unsafe extern "system" fn ask(child: HWND, classes: LPARAM) -> BOOL {
        let classes = unsafe { &mut *(classes.0 as *mut Vec<(HWND, String)>) };
        let class = class_of(child);
        if class == "Chrome_RenderWidgetHostHWND" {
            const OBJID_CLIENT: isize = -4;
            const UIA_ROOT_OBJECT_ID: isize = -25;
            for object in [OBJID_CLIENT, UIA_ROOT_OBJECT_ID] {
                let _ = unsafe {
                    SendMessageTimeoutW(child, WM_GETOBJECT, WPARAM(0), LPARAM(object), SMTO_ABORTIFHUNG, 200, None)
                };
            }
        }
        classes.push((child, class));
        true.into()
    }
    let mut classes: Vec<(HWND, String)> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(hwnd, Some(ask), LPARAM(&mut classes as *mut _ as isize));
    }
    classes
}

fn class_of(hwnd: HWND) -> String {
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    String::from_utf16_lossy(&class[..len])
}

/// The part of `window` to search. Chrome can leave a background tab's page in the tree, marked as on
/// screen, next to the view that holds everything it shows: search only that view. The whole window when
/// there is no such view (other apps) or it holds no page.
fn in_view(uia: &IUIAutomation, window: &IUIAutomationElement) -> Result<IUIAutomationElement> {
    unsafe {
        let browser_view = uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from("BrowserRootView"))?;
        let page = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0))?;

        // windows-rs reports "nothing found" (a null element) as an error.
        let view = window.FindFirst(TreeScope_Children, &browser_view);
        Ok(view.ok().filter(|v| v.FindFirst(TreeScope_Descendants, &page).is_ok()).unwrap_or_else(|| window.clone()))
    }
}

/// Debug: the element under screen point (`x`, `y`), as "type name".
pub fn describe_at(x: i32, y: i32) -> String {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else { return "?".into() };
        match uia.ElementFromPoint(POINT { x, y }) {
            Ok(e) => format!(
                "type {} {:?}",
                e.CurrentControlType().unwrap_or_default().0,
                e.CurrentName().map(|n| n.to_string()).unwrap_or_default()
            ),
            Err(e) => format!("? {e}"),
        }
    }
}

/// True when the element found at `element`'s centre is `element` or inside it: nothing covers it.
fn hit_at_center(uia: &IUIAutomation, element: &IUIAutomationElement) -> bool {
    unsafe {
        let Ok(r) = element.CurrentBoundingRectangle() else { return false };
        let Some(c) = center(r) else { return false };
        uia.ElementFromPoint(c).is_ok_and(|hit| is_inside(uia, &hit, element))
    }
}

/// True when `element` is `ancestor` or somewhere below it.
fn is_inside(uia: &IUIAutomation, element: &IUIAutomationElement, ancestor: &IUIAutomationElement) -> bool {
    unsafe {
        let Ok(walker) = uia.RawViewWalker() else { return false };
        let mut element = element.clone();
        for _ in 0..64 {
            if uia.CompareElements(&element, ancestor).is_ok_and(|same| same.as_bool()) {
                return true;
            }
            let Ok(parent) = walker.GetParentElement(&element) else { return false };
            element = parent;
        }
        false
    }
}

/// The dialog holding the keyboard focus, if any: walks up from the focused element.
fn focused_dialog(uia: &IUIAutomation) -> Option<IUIAutomationElement> {
    unsafe {
        let walker = uia.RawViewWalker().ok()?;
        let mut element = uia.GetFocusedElement().ok()?;
        for _ in 0..64 {
            let is_dialog = element.GetCurrentPropertyValue(UIA_IsDialogPropertyId).ok();
            if is_dialog.is_some_and(|v| bool::try_from(&v).unwrap_or(false)) {
                return Some(element);
            }
            element = walker.GetParentElement(&element).ok()?;
        }
        None
    }
}

/// Debug dump of every element under `root`, clickable or not, to see why a button got no label.
fn every_element(uia: &IUIAutomation, root: &IUIAutomationElement) -> Result<String> {
    unsafe {
        let cache = uia.CreateCacheRequest()?;
        for id in [
            UIA_BoundingRectanglePropertyId,
            UIA_ControlTypePropertyId,
            UIA_NamePropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsKeyboardFocusablePropertyId,
            UIA_IsInvokePatternAvailablePropertyId,
        ] {
            cache.AddProperty(id)?;
        }
        cache.SetAutomationElementMode(AutomationElementMode_None)?;
        let all = root.FindAllBuildCache(TreeScope_Descendants, &uia.CreateTrueCondition()?, &cache)?;
        let flag = |e: &IUIAutomationElement, id| {
            e.GetCachedPropertyValue(id).ok().and_then(|v| bool::try_from(&v).ok()).map_or('?', |b| if b { 'y' } else { '-' })
        };
        let mut out = String::new();
        for i in 0..all.Length()? {
            let Ok(e) = all.GetElement(i) else { continue };
            let r = e.CachedBoundingRectangle().unwrap_or_default();
            out += &format!(
                "type {:5}  {}{}{}{}  {:?}  {:?}\n",
                e.CachedControlType().unwrap_or_default().0,
                flag(&e, UIA_IsOffscreenPropertyId),
                flag(&e, UIA_IsEnabledPropertyId),
                flag(&e, UIA_IsKeyboardFocusablePropertyId),
                flag(&e, UIA_IsInvokePatternAvailablePropertyId),
                (r.left, r.top, r.right, r.bottom),
                e.CachedName().map(|n| n.to_string()).unwrap_or_default(),
            );
        }
        Ok(out)
    }
}

/// `hwnd` (process `app`) is what's at screen point `c`. Any window of the same app counts (Electron
/// stacks several), and so does a child window of another process: UWP apps (Settings) draw their
/// content in a CoreWindow of their own process inside ApplicationFrameHost's frame.
fn shows(hwnd: HWND, app: u32, c: POINT) -> bool {
    let at = unsafe { WindowFromPoint(c) };
    crate::window::pid_of(at) == app || unsafe { GetAncestor(at, GA_ROOT) } == hwnd
}

/// Another top-level window of the same app on top of `hwnd` at `c`: an open menu or dropdown (Chrome's
/// bookmark folders). `hwnd`'s tree holds its entries next to the page they cover.
fn popup_at(hwnd: HWND, app: u32, c: POINT) -> Option<HWND> {
    let top = unsafe { GetAncestor(WindowFromPoint(c), GA_ROOT) };
    (top != hwnd && crate::window::pid_of(top) == app).then_some(top)
}

/// Rectangles of the elements in `window` that match `condition` and matter to labels.
fn rects_of(uia: &IUIAutomation, window: HWND, condition: &IUIAutomationCondition, cache: &IUIAutomationCacheRequest) -> Result<HashSet<Rect>> {
    unsafe {
        let found = uia.ElementFromHandle(window)?.FindAllBuildCache(TreeScope_Subtree, condition, cache)?;
        let wanted = (0..found.Length()?).filter_map(|i| found.GetElement(i).ok()).filter(is_wanted);
        let rects = wanted.filter_map(|e| e.CachedBoundingRectangle().ok());
        Ok(rects.map(|r| (r.left, r.top, r.right, r.bottom)).collect())
    }
}

/// The part of `hwnd` on its screen: maximized, it reaches a few pixels past the edges.
fn visible_area(hwnd: HWND) -> Rect {
    let mut window = RECT::default();
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetWindowRect(hwnd, &mut window);
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor);
    }
    let window = (window.left, window.top, window.right, window.bottom);
    if !unsafe { IsZoomed(hwnd) }.as_bool() {
        return window;
    }
    let screen = monitor.rcWork;
    crate::hints::cut(window, (screen.left, screen.top, screen.right, screen.bottom))
}

/// Where `hwnd` draws its content, in screen pixels. Its window rectangle is no good here: maximized, it
/// reaches past the screen edges.
fn client_area(hwnd: HWND) -> Result<Rect> {
    let (mut client, mut origin) = (RECT::default(), POINT::default());
    unsafe {
        GetClientRect(hwnd, &mut client)?;
        let _ = ClientToScreen(hwnd, &mut origin);
    }
    Ok((origin.x, origin.y, origin.x + client.right, origin.y + client.bottom))
}

fn cached_true(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> bool {
    unsafe { element.GetCachedPropertyValue(id) }.ok().and_then(|v| bool::try_from(&v).ok()).unwrap_or(false)
}

fn center(r: RECT) -> Option<POINT> {
    (r.right > r.left && r.bottom > r.top).then(|| POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 })
}
