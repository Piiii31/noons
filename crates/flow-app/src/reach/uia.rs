//! What Windows lets programs such as screen readers see and do in the windows that are open: UI
//! Automation. A desk is made for one call and stays on the thread of that call.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, BOOL, BSTR, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, PROPERTYKEY, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT,
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
};
use windows::Win32::System::Ole::{
    SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::{GetComboBoxInfo, COMBOBOXINFO, EM_REPLACESEL, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, IsWindowEnabled, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, LASTINPUTINFO,
    VIRTUAL_KEY, VK_CONTROL, VK_DELETE, VK_END, VK_PRIOR, VK_RETURN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellItem2, SHCreateItemFromParsingName,
    ShellExecuteW, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW, GetDlgCtrlID, GetForegroundWindow,
    GetParent, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, PostMessageW, SendMessageTimeoutW, SetForegroundWindow, ShowWindow,
    CBN_SELCHANGE, CBN_SELENDOK, CBS_DROPDOWNLIST, CB_FINDSTRINGEXACT, CB_GETDROPPEDSTATE,
    CB_SETCURSEL, CB_SHOWDROPDOWN, GA_ROOT, GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE, GW_OWNER,
    LBN_SELCHANGE, LB_GETCURSEL, SMTO_ABORTIFHUNG, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WM_COMMAND,
    WM_GETTEXTLENGTH, WS_EX_TRANSPARENT,
};

use super::apps::{self, Deed, Desk, Go, Keys, Opened, Thing, STOPPED};
use super::desktop;

/// The most that is read of a window: things in all, things in one other thing, and for how long.
const MOST_THINGS: usize = 1_500;
const MOST_IN_ONE: usize = 100;
const MOST_TIME: Duration = Duration::from_secs(5);
/// The most signs that are read of one text.
const MOST_TEXT: i32 = 20_000;
/// How long an app gets to show what came of something.
const SETTLE: Duration = Duration::from_millis(400);
/// A press that has not come back by then has opened a question that waits for its answer.
const PRESSED: Duration = Duration::from_millis(1_500);
/// How long Noon waits for that before it steps aside. Someone who writes on in Noon stays there.
const TO_LOOK: Duration = Duration::from_secs(3);

/// Everything that is asked of a thing in one go: each question by itself takes a trip to the app.
const ASKED: [UIA_PROPERTY_ID; 25] = [
    UIA_RuntimeIdPropertyId,
    UIA_NamePropertyId,
    UIA_ControlTypePropertyId,
    UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsKeyboardFocusablePropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_IsTextPatternAvailablePropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_ScrollVerticallyScrollablePropertyId,
    UIA_ClassNamePropertyId,
];

/// COM, for as long as a thread needs it.
struct Com;

impl Com {
    fn new(how: COINIT) -> Result<Self, String> {
        // SAFETY: it is ended on the same thread, when this is dropped.
        unsafe { CoInitializeEx(None, how) }
            .ok()
            .map_err(why)
            .map(|()| Com)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: this thread began it.
        unsafe { CoUninitialize() };
    }
}

struct Seer {
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    all: IUIAutomationCondition,
    /// What was read last, by its key.
    found: RefCell<HashMap<String, IUIAutomationElement>>,
    /// The last one, so that it ends after those that need it.
    _com: Com,
}

pub(super) fn desk() -> Result<Box<dyn Desk>, String> {
    let com = Com::new(COINIT_MULTITHREADED)?;
    // SAFETY: calls to Windows' own objects, which live as long as this holds them.
    let seer = unsafe {
        let made = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER);
        let uia: IUIAutomation = made.map_err(why)?;
        // An app that hangs holds a question up for this long, in milliseconds.
        if let Ok(uia) = uia.cast::<IUIAutomation2>() {
            uia.SetConnectionTimeout(3_000).map_err(why)?;
            uia.SetTransactionTimeout(2_000).map_err(why)?;
            // Else whatever is used gets the focus first, and a browser comes to the front with it.
            uia.SetAutoSetFocus(false).map_err(why)?;
        }
        let cache = uia.CreateCacheRequest().map_err(why)?;
        for one in ASKED {
            cache.AddProperty(one).map_err(why)?;
        }
        Seer {
            all: uia.ControlViewCondition().map_err(why)?,
            uia,
            cache,
            found: RefCell::default(),
            _com: com,
        }
    };
    Ok(Box::new(seer))
}

fn why(e: windows::core::Error) -> String {
    format!("Windows says: {}", e.message())
}

/// The windows that can be seen or are minimized, the one on top first.
pub(super) fn windows() -> Vec<Opened> {
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: `add` is called before this returns, with the pointer to `all` given here.
    let _ = unsafe { EnumWindows(Some(add), LPARAM((&raw mut all) as isize)) };
    all.into_iter().filter_map(opened).collect()
}

/// Shows a window that is minimized. Windows puts it behind the one the person works in.
fn grow(window: HWND) {
    // SAFETY: it takes any window, and does not give this one the keyboard.
    let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
    sleep(SETTLE);
}

unsafe extern "system" fn add(window: HWND, to: LPARAM) -> BOOL {
    // SAFETY: `to` is the list that was given with this function, and outlives the call.
    unsafe { (*(to.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn opened(window: HWND) -> Option<Opened> {
    // SAFETY: these only ask, and take any window.
    let (seen, small, waits) = unsafe {
        (
            IsWindowVisible(window).as_bool(),
            IsIconic(window).as_bool(),
            !IsWindowEnabled(window).as_bool(),
        )
    };
    // Clicks go through some, such as Noon's own light along the sides: nothing is under them.
    // SAFETY: it only asks, and takes any window.
    let through = unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT.0 != 0;
    if !seen || through || attribute::<u32>(window, DWMWA_CLOAKED).unwrap_or(0) != 0 {
        return None;
    }
    let at: RECT = attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS)?;
    // Some apps keep a window of nearly no size.
    let speck = at.right - at.left < 8 || at.bottom - at.top < 8;
    if (speck && !small) || class_of(window) == "sysshadow" {
        return None;
    }
    let mut title = [0; 512];
    // SAFETY: it writes no more than `title` holds.
    let length = unsafe { GetWindowTextW(window, &mut title) };
    Some(Opened {
        window: window.0 as isize,
        app: app_of(window)?,
        title: String::from_utf16_lossy(&title[..length as usize]),
        waits,
        small,
        area: [at.left, at.top, at.right, at.bottom],
    })
}

fn attribute<T: Default>(window: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut found = T::default();
    let to = (&raw mut found).cast::<c_void>();
    // SAFETY: it writes at most as many bytes to `found` as that has.
    let asked = unsafe { DwmGetWindowAttribute(window, which, to, size_of::<T>() as u32) };
    asked.ok().map(|()| found)
}

fn class_of(window: HWND) -> String {
    let mut name = [0; 256];
    // SAFETY: it writes no more than `name` holds.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length as usize]).to_lowercase()
}

/// The windows that are parts of this one.
fn parts_of(window: HWND) -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: as in `windows`.
    let _ = unsafe { EnumChildWindows(Some(window), Some(add), LPARAM((&raw mut all) as isize)) };
    all
}

/// Whether a window is in this one or hangs from it. Of an open drop-down list Windows says that all
/// the other windows on the screen come after it in its box, and the person allowed only this app.
fn belongs(part: HWND, window: HWND) -> bool {
    // SAFETY: these only ask, and take any window.
    let (top, owner) = unsafe {
        let top = GetAncestor(part, GA_ROOT);
        (top, GetWindow(top, GW_OWNER).unwrap_or_default())
    };
    part != window && (top == window || owner == window || box_of(part, window).is_some())
}

/// The box in this window that a list drops down from. The list itself does not always tell.
fn box_of(list: HWND, window: HWND) -> Option<HWND> {
    let its = |combo: &HWND| {
        let mut info = COMBOBOXINFO {
            cbSize: size_of::<COMBOBOXINFO>() as u32,
            ..COMBOBOXINFO::default()
        };
        // SAFETY: it writes to `info`, whose size it is told.
        is_combo(*combo)
            && unsafe { GetComboBoxInfo(*combo, &mut info) }.is_ok()
            && info.hwndList == list
    };
    parts_of(window).into_iter().find(its)
}

fn process_of(window: HWND) -> u32 {
    let mut id = 0;
    // SAFETY: it writes one number where it is told to.
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    id
}

/// What the program of a window is called: notepad. The apps of the Store are shown in a frame of
/// another program, and the window inside tells which app it is.
fn app_of(window: HWND) -> Option<String> {
    let frame = process_of(window);
    let name = program(frame)?;
    if name != "applicationframehost" {
        return Some(name);
    }
    let mut others = parts_of(window)
        .into_iter()
        .map(process_of)
        .filter(|id| *id != frame);
    Some(others.find_map(program).unwrap_or(name))
}

fn program(process: u32) -> Option<String> {
    let mut name = [0; 1024];
    let mut length = name.len() as u32;
    // SAFETY: no more than `length` is written to `name`, and the process is closed again.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let to = PWSTR(name.as_mut_ptr());
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, to, &mut length);
        let _ = CloseHandle(process);
        read.ok()?;
    }
    let path = String::from_utf16_lossy(&name[..length as usize]);
    let name = Path::new(&path).file_stem()?.to_string_lossy();
    Some(name.to_lowercase())
}

/// What is read of a window so far.
struct Reading {
    window: HWND,
    /// It is a browser's, so its links are those of a page.
    page: bool,
    things: Vec<Thing>,
    until: Instant,
}

impl Reading {
    fn full(&self) -> bool {
        self.things.len() >= MOST_THINGS || Instant::now() >= self.until
    }
}

fn value(one: &IUIAutomationElement, which: UIA_PROPERTY_ID) -> Option<VARIANT> {
    // SAFETY: a question to an object that is held. What it does not know is an error or no value.
    unsafe { one.GetCachedPropertyValueEx(which, true) }.ok()
}

fn words(one: &IUIAutomationElement, which: UIA_PROPERTY_ID) -> String {
    let text = value(one, which).and_then(|v| BSTR::try_from(&v).ok());
    text.map(|t| t.to_string()).unwrap_or_default()
}

fn is(one: &IUIAutomationElement, which: UIA_PROPERTY_ID) -> bool {
    value(one, which).is_some_and(|v| bool::try_from(&v).unwrap_or(false))
}

fn number(one: &IUIAutomationElement, which: UIA_PROPERTY_ID) -> Option<i32> {
    i32::try_from(&value(one, which)?).ok()
}

/// Windows' own mark for a thing, which stays with it. Entries of some menus and lists have none.
fn mark(one: &IUIAutomationElement) -> Option<String> {
    // SAFETY: the list of numbers is given to the caller, who reads and frees it here.
    unsafe {
        let list = one.GetRuntimeId().ok().filter(|list| !list.is_null())?;
        let first = SafeArrayGetLBound(list, 1).unwrap_or(0);
        let last = SafeArrayGetUBound(list, 1).unwrap_or(-1);
        let numbers = (first..=last).map(|at| {
            let mut number = 0i32;
            let _ = SafeArrayGetElement(list, &at, (&raw mut number).cast());
            number.to_string()
        });
        let mark = numbers.collect::<Vec<_>>().join(".");
        let _ = SafeArrayDestroy(list);
        (!mark.is_empty()).then_some(mark)
    }
}

fn role_of(kind: UIA_CONTROLTYPE_ID) -> &'static str {
    #[allow(non_upper_case_globals)]
    match kind {
        // Where a link of an app leads is not told, so it is judged as a button.
        UIA_ButtonControlTypeId | UIA_HyperlinkControlTypeId | UIA_SplitButtonControlTypeId => {
            "button"
        }
        UIA_CheckBoxControlTypeId => "checkbox",
        UIA_ComboBoxControlTypeId => "combobox",
        UIA_EditControlTypeId => "textbox",
        UIA_DocumentControlTypeId => "document",
        UIA_ImageControlTypeId => "img",
        UIA_ListControlTypeId => "list",
        UIA_ListItemControlTypeId | UIA_DataItemControlTypeId => "option",
        UIA_MenuControlTypeId => "menu",
        UIA_MenuBarControlTypeId => "menubar",
        UIA_MenuItemControlTypeId => "menuitem",
        UIA_ProgressBarControlTypeId => "progressbar",
        UIA_RadioButtonControlTypeId => "radio",
        UIA_SliderControlTypeId => "slider",
        UIA_SpinnerControlTypeId => "spinbutton",
        UIA_StatusBarControlTypeId => "status",
        UIA_TabControlTypeId => "tablist",
        UIA_TabItemControlTypeId => "tab",
        UIA_TextControlTypeId | UIA_ToolTipControlTypeId => "text",
        UIA_ToolBarControlTypeId | UIA_AppBarControlTypeId => "toolbar",
        UIA_TreeControlTypeId => "tree",
        UIA_TreeItemControlTypeId => "treeitem",
        UIA_WindowControlTypeId => "window",
        UIA_TableControlTypeId | UIA_DataGridControlTypeId => "table",
        UIA_HeaderItemControlTypeId => "columnheader",
        _ => "generic",
    }
}

/// The text of something that holds a page of it, when it can be typed in.
fn page(one: &IUIAutomationElement) -> Option<String> {
    // SAFETY: questions to objects that are held here.
    unsafe {
        let text = one.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId);
        let all = text.ok()?.DocumentRange().ok()?;
        let fixed = all.GetAttributeValue(UIA_IsReadOnlyAttributeId).ok()?;
        // Where it differs from place to place, it is no yes or no.
        if bool::try_from(&fixed).unwrap_or(true) {
            return None;
        }
        Some(all.GetText(MOST_TEXT).ok()?.to_string())
    }
}

impl Seer {
    /// Takes in what is in a thing, and what is in that.
    fn inside(&self, of: &IUIAutomationElement, key: &str, deep: usize, to: &mut Reading) {
        // SAFETY: questions to objects that are held here.
        let all = unsafe { of.FindAllBuildCache(TreeScope_Children, &self.all, &self.cache) };
        let Ok(all) = all else { return };
        let count = unsafe { all.Length() }.unwrap_or(0);
        let mut shown = 0;
        for at in 0..count {
            let Ok(one) = (unsafe { all.GetElement(at) }) else {
                continue;
            };
            if to.full() {
                return;
            }
            let key = mark(&one).unwrap_or_else(|| format!("{key}/{at}"));
            if !self.take(&one, &key, deep, to) {
                continue;
            }
            shown += 1;
            if shown == MOST_IN_ONE && at + 1 < count {
                to.things.push(Thing {
                    deep,
                    role: "text".into(),
                    name: "There is more here: scroll, or look for it another way".into(),
                    ..Thing::default()
                });
                return;
            }
        }
    }

    /// Takes in one thing, with what is in it. Says whether it is one that shows.
    fn take(&self, one: &IUIAutomationElement, key: &str, deep: usize, to: &mut Reading) -> bool {
        // SAFETY: questions to an object that is held.
        let (kind, at, own) = unsafe {
            (
                one.CachedControlType().unwrap_or_default(),
                one.CachedBoundingRectangle().unwrap_or_default(),
                one.CachedNativeWindowHandle().unwrap_or_default(),
            )
        };
        if !own.is_invalid() && !belongs(own, to.window) {
            return false;
        }
        let no_size = at.right <= at.left || at.bottom <= at.top;
        if no_size {
            // What it holds may show all the same.
            let before = to.things.len();
            self.inside(one, key, deep, to);
            return to.things.len() > before;
        }
        let skipped = [
            UIA_ScrollBarControlTypeId,
            UIA_ThumbControlTypeId,
            UIA_SeparatorControlTypeId,
        ];
        // The entries of an open menu may say they cannot be seen, as they are outside the bar it
        // hangs from. Those of a closed one have no size.
        let unseen = is(one, UIA_IsOffscreenPropertyId) && kind != UIA_MenuItemControlTypeId;
        if unseen || skipped.contains(&kind) {
            return false;
        }
        let middle = ((at.left + at.right) / 2, (at.top + at.bottom) / 2);
        if kind == UIA_TitleBarControlTypeId {
            return self.cross(one, deep, to);
        }

        let invokes = is(one, UIA_IsInvokePatternAvailablePropertyId);
        let toggles = is(one, UIA_IsTogglePatternAvailablePropertyId);
        let selects = is(one, UIA_IsSelectionItemPatternAvailablePropertyId);
        let opens = is(one, UIA_IsExpandCollapsePatternAvailablePropertyId);
        let holds = is(one, UIA_IsValuePatternAvailablePropertyId);
        let scrolls = is(one, UIA_ScrollVerticallyScrollablePropertyId);
        let focuses = is(one, UIA_IsKeyboardFocusablePropertyId);
        let secret = is(one, UIA_IsPasswordPropertyId);
        let mut text = String::new();
        let mut types = false;
        // Browsers tell the address of a page, and where a link leads, as its value.
        let leads = Some(words(one, UIA_ValueValuePropertyId)).filter(|to| to.starts_with("http"));
        let role = match role_of(kind) {
            "document" if to.page && leads.is_some() => {
                text = leads.unwrap_or_default();
                "document"
            }
            "button" if to.page && kind == UIA_HyperlinkControlTypeId && leads.is_some() => {
                text = leads.unwrap_or_default();
                "link"
            }
            "document" if holds && !is(one, UIA_ValueIsReadOnlyPropertyId) => "textbox",
            "document" if !holds && focuses => match page(one) {
                Some(held) => {
                    (text, types) = (held, true);
                    "textbox"
                }
                None => "document",
            },
            "option" if !selects => "listitem",
            "menuitem" if opens => "submenu",
            "text" | "columnheader" if invokes => "button",
            role => role,
        };
        if matches!(role, "textbox" | "combobox" | "spinbutton") && !secret {
            types |= match holds {
                true => !is(one, UIA_ValueIsReadOnlyPropertyId),
                false => focuses,
            };
            if holds {
                text = words(one, UIA_ValueValuePropertyId);
            }
        }
        if matches!(role, "slider" | "progressbar" | "spinbutton") && text.is_empty() {
            let range = value(one, UIA_RangeValueValuePropertyId);
            let range = range.and_then(|v| f64::try_from(&v).ok());
            text = range.map(|n| n.to_string()).unwrap_or_default();
        }
        let enabled = is(one, UIA_IsEnabledPropertyId);
        let mut marks = Vec::new();
        for (mark, holds) in [
            (
                "checked",
                number(one, UIA_ToggleToggleStatePropertyId) == Some(1),
            ),
            (
                "partly checked",
                number(one, UIA_ToggleToggleStatePropertyId) == Some(2),
            ),
            ("selected", is(one, UIA_SelectionItemIsSelectedPropertyId)),
            (
                "open",
                number(one, UIA_ExpandCollapseExpandCollapseStatePropertyId) == Some(1),
            ),
            ("disabled", !enabled),
            ("scrolls", scrolls),
            ("has the focus", is(one, UIA_HasKeyboardFocusPropertyId)),
        ] {
            if holds {
                marks.push(mark.to_string());
            }
        }
        // A slider is moved with the arrow keys.
        let presses = invokes || toggles || selects || opens || role == "slider";
        let most = MOST_TEXT as usize;
        to.things.push(Thing {
            deep,
            key: key.into(),
            role: role.into(),
            name: words(one, UIA_NamePropertyId),
            id: words(one, UIA_AutomationIdPropertyId),
            value: text
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .chars()
                .take(most)
                .collect(),
            marks,
            usable: enabled && (presses || types || scrolls),
            secret,
            at: middle,
        });
        self.found.borrow_mut().insert(key.into(), one.clone());
        if !matches!(role, "textbox" | "slider" | "progressbar") {
            self.inside(one, key, deep + 1, to);
        }
        true
    }

    /// Of a title bar only the cross that closes the window is of use.
    fn cross(&self, bar: &IUIAutomationElement, deep: usize, to: &mut Reading) -> bool {
        // SAFETY: questions to objects that are held here.
        let cross = unsafe {
            let name = VARIANT::from("Close");
            let called = self
                .uia
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, &name);
            called.and_then(|c| bar.FindFirstBuildCache(TreeScope_Children, &c, &self.cache))
        };
        let Some((cross, key)) = cross.ok().and_then(|c| Some((c.clone(), mark(&c)?))) else {
            return false;
        };
        to.things.push(Thing {
            deep,
            key: key.clone(),
            role: "button".into(),
            name: "Close window".into(),
            usable: is(&cross, UIA_IsEnabledPropertyId),
            ..Thing::default()
        });
        self.found.borrow_mut().insert(key, cross);
        true
    }

    fn press(&self, window: HWND, one: &IUIAutomationElement, role: &str) -> Result<(), String> {
        // SAFETY: calls to objects that are held here.
        unsafe {
            if matches!(role, "submenu" | "combobox") {
                let opens = one.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                );
                if let Ok(opens) = opens {
                    let is_open =
                        opens.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Expanded);
                    let done = match is_open {
                        true => opens.Collapse(),
                        false => opens.Expand(),
                    };
                    return done.map_err(why);
                }
                let own = one.CachedNativeWindowHandle().unwrap_or_default();
                if is_combo(own) {
                    let open = tell(own, CB_GETDROPPEDSTATE, 0, 0)? != 0;
                    return tell(own, CB_SHOWDROPDOWN, usize::from(!open), 0).map(|_| ());
                }
            }
            let entry = one.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                UIA_SelectionItemPatternId,
            );
            if let Ok(entry) = entry {
                entry.Select().map_err(why)?;
                return self.heard(window, one);
            }
            // First the way that comes from the app itself. With the usual one, a button that opens
            // a question holds the app up, and nothing in it can be read until that is closed.
            let own = one.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            );
            if let Ok(own) = own.and_then(|own| Ok((own.GetIAccessible()?, own.CurrentChildId()?)))
            {
                if in_time(own) {
                    return Ok(());
                }
            }
            if let Ok(button) =
                one.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            {
                return button.Invoke().map_err(why);
            }
            if let Ok(switch) =
                one.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            {
                return switch.Toggle().map_err(why);
            }
            let opens = one.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                UIA_ExpandCollapsePatternId,
            );
            opens.and_then(|opens| opens.Expand()).map_err(why)
        }
    }

    /// A list of Windows' own does not tell its app of an entry that was chosen in this way, and
    /// the app would go on with the one before. So it is told here, as after a click.
    fn heard(&self, window: HWND, entry: &IUIAutomationElement) -> Result<(), String> {
        // SAFETY: questions to objects that are held here.
        unsafe {
            let walker = self.uia.ControlViewWalker().map_err(why)?;
            let mut up = walker.GetParentElement(entry);
            while let Ok(holder) = up {
                let own = holder.CurrentNativeWindowHandle().unwrap_or_default();
                if class_of(own).contains("listbox") {
                    return says(own, LBN_SELCHANGE);
                }
                if let Some(combo) = box_of(own, window) {
                    return chosen(combo, tell(own, LB_GETCURSEL, 0, 0)?);
                }
                if !own.is_invalid() {
                    break;
                }
                up = walker.GetParentElement(&holder);
            }
        }
        Ok(())
    }

    fn write(
        &self,
        window: HWND,
        one: &IUIAutomationElement,
        text: &str,
        add: bool,
        go: Go,
    ) -> Result<(), String> {
        // SAFETY: calls to objects that are held here.
        unsafe {
            let own = one.CachedNativeWindowHandle().unwrap_or_default();
            if class_of(own).contains("edit") {
                return paste(own, text, add);
            }
            let fixed = GetWindowLongW(own, GWL_STYLE) & CBS_DROPDOWNLIST == CBS_DROPDOWNLIST;
            if is_combo(own) && fixed {
                return choose(own, text);
            }
            let holds = one.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId);
            if let Ok(holds) = holds {
                let before = match add {
                    true => holds.CurrentValue().map_err(why)?.to_string(),
                    false => String::new(),
                };
                if holds.SetValue(&BSTR::from(before + text)).is_ok() {
                    return Ok(());
                }
            }
        }
        self.focus(window, Some(one), go)?;
        let to = match add {
            true => VIRTUAL_KEY(VK_END.0),
            false => VIRTUAL_KEY(b'A'.into()),
        };
        strike(&[VK_CONTROL.0], to.0)?;
        if text.is_empty() {
            return strike(&[], VK_DELETE.0);
        }
        let signs: Vec<char> = text.chars().collect();
        for some in signs.chunks(20) {
            if !go() {
                return Err(STOPPED.into());
            }
            in_front(window)?;
            for sign in some {
                match sign {
                    // A new line, where Enter alone would send a message.
                    '\n' => strike(&[VK_SHIFT.0], VK_RETURN.0)?,
                    sign => {
                        let units = sign.encode_utf16(&mut [0; 2]).to_vec();
                        let hits = units.iter().flat_map(|unit| {
                            [
                                key(0, *unit, KEYEVENTF_UNICODE),
                                key(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                            ]
                        });
                        send(&hits.collect::<Vec<_>>())?;
                    }
                }
            }
            sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// Brings a window to the front, and the keyboard to something in it, once the person's own
    /// hands are off the keys.
    fn focus(
        &self,
        window: HWND,
        one: Option<&IUIAutomationElement>,
        go: Go,
    ) -> Result<(), String> {
        apps::hands_off(idle, apps::TO_REST, go)?;
        // SAFETY: they take any window, and an object that is held.
        unsafe {
            if in_front(window).is_err() && !SetForegroundWindow(window).as_bool() {
                // Windows keeps programs that are not in front from doing that. This way works.
                let itself = self.uia.ElementFromHandle(window);
                itself.and_then(|it| it.SetFocus()).map_err(why)?;
            }
            if let Some(one) = one {
                one.SetFocus().map_err(why)?;
            }
        }
        sleep(Duration::from_millis(150));
        in_front(window)
    }
}

impl Desk for Seer {
    fn windows(&self) -> Vec<Opened> {
        windows()
    }

    fn read(&self, window: &Opened) -> Result<Vec<Thing>, String> {
        let handle = HWND(window.window as *mut c_void);
        if window.small {
            grow(handle);
        }
        // Apps made of web pages begin to tell what is in them when they are first asked.
        let late = class_of(handle).starts_with("chrome_widgetwin");
        let mut turn = 0;
        loop {
            // SAFETY: it takes any window, and one that is gone is an error.
            let top = unsafe { self.uia.ElementFromHandleBuildCache(handle, &self.cache) };
            let top = top.map_err(why)?;
            let mut reading = Reading {
                window: handle,
                page: desktop::browser(&window.app),
                things: Vec::new(),
                until: Instant::now() + MOST_TIME,
            };
            let key = mark(&top).unwrap_or_default();
            self.inside(&top, &key, 0, &mut reading);
            let page = reading.things.iter().position(|t| t.role == "document");
            let empty = page.is_none_or(|at| at + 1 == reading.things.len());
            if late && empty && turn < 3 {
                turn += 1;
                sleep(Duration::from_millis(700));
                continue;
            }
            if reading.full() {
                reading.things.push(Thing {
                    role: "text".into(),
                    name: "The rest of this window is not shown: it is too much, or the app is too slow".into(),
                    ..Thing::default()
                });
            }
            return Ok(reading.things);
        }
    }

    fn does(
        &self,
        window: &Opened,
        thing: Option<&Thing>,
        deed: &Deed,
        go: Go,
    ) -> Result<(), String> {
        let handle = HWND(window.window as *mut c_void);
        let one = thing.and_then(|thing| self.found.borrow().get(&thing.key).cloned());
        let role = thing.map(|thing| thing.role.as_str()).unwrap_or_default();
        let needed = || one.as_ref().ok_or("it is gone".to_string());
        match deed {
            Deed::Press => self.press(handle, needed()?, role)?,
            Deed::Write(text) => self.write(handle, needed()?, text, false, go)?,
            Deed::Add(text) => self.write(handle, needed()?, text, true, go)?,
            Deed::Focus => self.focus(handle, Some(needed()?), go)?,
            Deed::Keys(Keys { held, key, .. }) => {
                self.focus(handle, one.as_ref(), go)?;
                strike(held, *key)?;
            }
            Deed::Scroll { up } => {
                // SAFETY: calls to objects that are held here.
                let scrolled = unsafe {
                    let far = match up {
                        true => ScrollAmount_LargeDecrement,
                        false => ScrollAmount_LargeIncrement,
                    };
                    needed()?
                        .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
                        .and_then(|bar| bar.Scroll(ScrollAmount_NoAmount, far))
                };
                scrolled.map_err(|_| "it does not scroll that way".to_string())?;
            }
        }
        sleep(SETTLE);
        Ok(())
    }

    fn show(&self, app: &str, aside: bool) {
        let all = windows();
        let mut own = all.iter().filter(|one| one.app == app);
        let Some(first) = own.next() else {
            return;
        };
        let handle = HWND(first.window as *mut c_void);
        if first.small && own.all(|other| other.small) {
            grow(handle);
        }
        // SAFETY: it only asks.
        let front = unsafe { GetForegroundWindow() };
        let ours = process_of(front) == std::process::id();
        let rests = || apps::hands_off(idle, TO_LOOK, &|| true).is_ok();
        if aside && ours && apps::hidden(self, first.window) && rests() {
            // SAFETY: it takes any window. Windows lets the program in front do this.
            let _ = unsafe { SetForegroundWindow(handle) };
            sleep(SETTLE);
        }
    }

    /// The apps of the Start menu.
    fn apps(&self) -> Result<Vec<(String, String)>, String> {
        let name = |item: &IShellItem, which: SIGDN| {
            // SAFETY: the text is given to the caller, who copies and frees it here.
            unsafe {
                let text = item.GetDisplayName(which).ok()?;
                let copy = text.to_string().ok();
                CoTaskMemFree(Some(text.0.cast()));
                copy
            }
        };
        // SAFETY: calls to Windows' own objects, which are held here.
        unsafe {
            let folder = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None);
            let folder: IShellItem = folder.map_err(why)?;
            let items = folder.BindToHandler(None, &BHID_EnumItems);
            let items: IEnumShellItems = items.map_err(why)?;
            let mut all = Vec::new();
            loop {
                let mut one = [None];
                // At the end it gives nothing.
                let given = items.Next(&mut one, None);
                let [Some(item)] = one else { break };
                given.map_err(why)?;
                let names = name(&item, SIGDN_NORMALDISPLAY);
                all.extend(names.zip(name(&item, SIGDN_PARENTRELATIVEPARSING)));
            }
            Ok(all)
        }
    }

    fn start(&self, app: &str, page: Option<&str>) -> Result<(), String> {
        let mut app = HSTRING::from(format!("shell:AppsFolder\\{app}"));
        let page = page.map(HSTRING::from);
        if page.is_some() {
            app = program_of(&app)?;
        }
        let started = std::thread::spawn(move || {
            // The parts of Windows that open things want a thread of this kind.
            let _com = Com::new(COINIT_APARTMENTTHREADED)?;
            let none = PCWSTR::null();
            let page = page.as_ref().map_or(none, |page| PCWSTR(page.as_ptr()));
            // SAFETY: the texts outlive the call.
            let code = unsafe { ShellExecuteW(None, w!("open"), &app, page, none, SW_SHOWNORMAL) };
            match code.0 as isize {
                ..=32 => Err("Windows could not open it".to_string()),
                _ => Ok(()),
            }
        });
        started
            .join()
            .unwrap_or_else(|_| Err("Windows could not open it".into()))
    }
}

/// The program an entry of the Start menu starts. The entry itself takes no page along.
// shortcut: a browser from the Store names no program, so it opens no page, until one is asked for.
fn program_of(entry: &HSTRING) -> Result<HSTRING, String> {
    /// `System.Link.TargetParsingPath`
    const TARGET: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25),
        pid: 2,
    };
    // SAFETY: the text is given to the caller, who copies and frees it here.
    unsafe {
        let entry: IShellItem2 = SHCreateItemFromParsingName(entry, None).map_err(why)?;
        let path = entry.GetString(&TARGET).map_err(why)?;
        let copy = HSTRING::from(path.to_string().unwrap_or_default());
        CoTaskMemFree(Some(path.0.cast()));
        match copy.is_empty() {
            true => Err("Windows does not say which program it is".into()),
            false => Ok(copy),
        }
    }
}

/// Presses in the app's own way, and says whether that worked. It does not wait for the end of a
/// question the button opens.
fn in_time((app, child): (IAccessible, i32)) -> bool {
    struct Sent(IAccessible);
    // SAFETY: both threads are of the kind that may share such an object.
    unsafe impl Send for Sent {}
    impl Sent {
        fn press(self, child: i32) -> bool {
            // SAFETY: a call to an object that is held.
            unsafe { self.0.accDoDefaultAction(&VARIANT::from(child)) }.is_ok()
        }
    }
    let app = Sent(app);
    let (done, pressed) = mpsc::channel();
    std::thread::spawn(move || {
        let _com = Com::new(COINIT_MULTITHREADED);
        let _ = done.send(app.press(child));
    });
    pressed.recv_timeout(PRESSED).unwrap_or(true)
}

/// Asks something of a control of Windows' own, and waits for the answer. Windows carries a text in
/// the second part over to the other program.
fn tell(control: HWND, message: u32, first: usize, second: isize) -> Result<usize, String> {
    let mut answer = 0;
    let (first, second) = (WPARAM(first), LPARAM(second));
    // SAFETY: it takes any window, and a text that is sent outlives the call.
    let sent = unsafe {
        SendMessageTimeoutW(
            control,
            message,
            first,
            second,
            SMTO_ABORTIFHUNG,
            3_000,
            Some(&mut answer),
        )
    };
    match sent.0 {
        0 => Err("the app did not take it".to_string()),
        _ => Ok(answer),
    }
}

/// Puts text into a box of Windows' own as a paste does. So the app hears of it, and it can be
/// undone: Notepad otherwise closes without asking whether to save.
fn paste(edit: HWND, text: &str, add: bool) -> Result<(), String> {
    match add {
        true => {
            let end = tell(edit, WM_GETTEXTLENGTH, 0, 0)?;
            tell(edit, EM_SETSEL, end, end as isize)?;
        }
        false => {
            tell(edit, EM_SETSEL, 0, -1)?;
        }
    }
    let text = HSTRING::from(text.replace('\n', "\r\n"));
    tell(edit, EM_REPLACESEL, 1, text.as_ptr() as isize)?;
    Ok(())
}

fn is_combo(control: HWND) -> bool {
    class_of(control).contains("combobox")
}

/// Chooses the entry of this name in a drop-down list of Windows' own.
fn choose(combo: HWND, name: &str) -> Result<(), String> {
    let text = HSTRING::from(name.trim());
    let entry = tell(
        combo,
        CB_FINDSTRINGEXACT,
        usize::MAX,
        text.as_ptr() as isize,
    )?;
    if (entry as i32) < 0 {
        return Err(format!(
            "it has no entry \"{text}\". `click` it to see those it has"
        ));
    }
    chosen(combo, entry)
}

fn chosen(combo: HWND, entry: usize) -> Result<(), String> {
    // First closed: that takes back what was chosen while it was open.
    tell(combo, CB_SHOWDROPDOWN, 0, 0)?;
    if (tell(combo, CB_SETCURSEL, entry, 0)? as i32) < 0 {
        return Err("the app did not take that entry".into());
    }
    says(combo, CBN_SELCHANGE)?;
    says(combo, CBN_SELENDOK)
}

/// Tells the window that a control is in what happened to the control. It does not wait for the end
/// of a question the app may ask then.
fn says(control: HWND, what: u32) -> Result<(), String> {
    // SAFETY: these take any window, and one that is gone is an error.
    unsafe {
        let number = GetDlgCtrlID(control) as usize & 0xFFFF;
        let parent = GetParent(control).map_err(why)?;
        let first = WPARAM((what as usize) << 16 | number);
        let second = LPARAM(control.0 as isize);
        PostMessageW(Some(parent), WM_COMMAND, first, second).map_err(why)
    }
}

/// For how long nobody has touched the keyboard or the mouse.
fn idle() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: it writes to `last`, whose size it is told.
    unsafe {
        if !GetLastInputInfo(&mut last).as_bool() {
            return Duration::MAX;
        }
        Duration::from_millis(GetTickCount().wrapping_sub(last.dwTime).into())
    }
}

/// Keys go to the window in front, so that has to be this one.
fn in_front(window: HWND) -> Result<(), String> {
    // SAFETY: these only ask.
    let front = unsafe { GetForegroundWindow() };
    let owner = unsafe { GetAncestor(front, GA_ROOTOWNER) };
    match front == window || owner == window {
        true => Ok(()),
        false => Err("Another window is in front, and keys would go there, so no more were sent. Ask the person to click on the app first".into()),
    }
}

fn key(code: u16, sign: u16, how: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                wScan: sign,
                dwFlags: how,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Presses a key while others are held.
fn strike(held: &[u16], code: u16) -> Result<(), String> {
    // The keys between the letters and the numbers are told apart from those on the number block.
    let far = match (VK_PRIOR.0..=VK_DELETE.0).contains(&code) {
        true => KEYEVENTF_EXTENDEDKEY,
        false => KEYBD_EVENT_FLAGS(0),
    };
    let none = KEYBD_EVENT_FLAGS(0);
    let down = held.iter().map(|code| key(*code, 0, none));
    let up = held.iter().rev().map(|code| key(*code, 0, KEYEVENTF_KEYUP));
    let hit = [key(code, 0, far), key(code, 0, far | KEYEVENTF_KEYUP)];
    send(&down.chain(hit).chain(up).collect::<Vec<_>>())
}

fn send(keys: &[INPUT]) -> Result<(), String> {
    // SAFETY: it reads the list it is given.
    let sent = unsafe { SendInput(keys, size_of::<INPUT>() as i32) };
    match sent as usize == keys.len() {
        true => Ok(()),
        false => Err("Windows did not take the keys".into()),
    }
}
