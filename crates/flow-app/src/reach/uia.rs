//! What Windows lets programs such as screen readers see and do in the windows that are open: UI
//! Automation. A desk is made for one call and stays on the thread of that call.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::path::Path;
use std::sync::{mpsc, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, BOOL, BSTR, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrResult};
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, PROPERTYKEY, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, ScreenToClient,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT,
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
};
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::System::Ole::{
    SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::{GetComboBoxInfo, COMBOBOXINFO, EM_REPLACESEL, EM_SETSEL};
use windows::Win32::UI::HiDpi::{
    GetWindowDpiAwarenessContext, LogicalToPhysicalPointForPerMonitorDPI,
    PhysicalToLogicalPointForPerMonitorDPI, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, IsWindowEnabled, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    LASTINPUTINFO, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_CONTROL, VK_DELETE, VK_END,
    VK_PRIOR, VK_RETURN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellItem2, SHCreateItemFromParsingName,
    ShellExecuteW, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChildWindowFromPointEx, EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW,
    GetCursorPos, GetDlgCtrlID, GetForegroundWindow, GetParent, GetSystemMetrics, GetWindow,
    GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, PostMessageW, SendMessageTimeoutW, SetForegroundWindow, ShowWindow,
    SystemParametersInfoW, WindowFromPoint, CBN_SELCHANGE, CBN_SELENDOK, CBS_DROPDOWNLIST,
    CB_FINDSTRINGEXACT, CB_GETDROPPEDSTATE, CB_SETCURSEL, CB_SHOWDROPDOWN, CWP_SKIPDISABLED,
    CWP_SKIPINVISIBLE, CWP_SKIPTRANSPARENT, GA_ROOT, GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE,
    GW_OWNER, HTCLIENT, HTTRANSPARENT, LBN_SELCHANGE, LB_GETCURSEL, PW_RENDERFULLCONTENT,
    SMTO_ABORTIFHUNG, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SPI_GETWHEELSCROLLLINES, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WHEEL_DELTA,
    WM_COMMAND, WM_GETOBJECT, WM_GETTEXTLENGTH, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WS_EX_TRANSPARENT,
};

use super::act::{secret, NOT_TYPED};
use super::apps::mouse::{self, Mouse, Stir};
use super::apps::{
    self, inside, Deed, Desk, Go, Hand, Keys, Opened, Shot, Thing, Word, AT_END, CHANGED, CROSS,
    NO_PLACES, STOPPED,
};
use super::desktop;

/// The most that is read of a window: things in all, things in one other thing, and for how long.
const MOST_THINGS: usize = 1_500;
/// The same with what is out of sight.
const MOST_AWAY: usize = 10_000;
const MOST_IN_ONE: usize = 100;
const MOST_TIME: Duration = Duration::from_secs(5);
/// A window that is read in one go within this time is never read another way.
const FAST: Duration = Duration::from_millis(120);
/// How long a web page gets to tell what is in it, when it is first asked.
const TO_WAKE: Duration = Duration::from_millis(2_100);
/// The most signs that are read of one text.
const MOST_TEXT: i32 = 20_000;
/// How long an app gets to show what came of something.
const SETTLE: Duration = Duration::from_millis(400);
/// A press that has not come back by then has opened a question that waits for its answer.
const PRESSED: Duration = Duration::from_millis(1_500);
/// How long Noon waits for the person's hands before it steps aside. Someone who writes on in Noon
/// stays there.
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
    /// The same for a thing with all that is in it.
    whole: IUIAutomationCacheRequest,
    all: IUIAutomationCondition,
    /// What was read last, by its key.
    found: RefCell<HashMap<String, IUIAutomationElement>>,
    /// The last one, so that it ends after those that need it.
    _com: Com,
}

pub(super) fn desk() -> Result<Box<dyn Desk>, String> {
    Ok(Box::new(seer()?))
}

fn seer() -> Result<Seer, String> {
    let com = Com::new(COINIT_MULTITHREADED)?;
    // SAFETY: calls to Windows' own objects, which live as long as this holds them.
    unsafe {
        let made = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER);
        let uia: IUIAutomation = made.map_err(why)?;
        // An app that hangs holds a question up for this long, in milliseconds.
        if let Ok(uia) = uia.cast::<IUIAutomation2>() {
            uia.SetConnectionTimeout(3_000).map_err(why)?;
            uia.SetTransactionTimeout(2_000).map_err(why)?;
            // Else whatever is used gets the focus first, and a browser comes to the front with it.
            uia.SetAutoSetFocus(false).map_err(why)?;
        }
        let asks = |far: TreeScope| {
            let cache = uia.CreateCacheRequest()?;
            for one in ASKED {
                cache.AddProperty(one)?;
            }
            cache.SetTreeScope(far)?;
            Ok(cache)
        };
        let cache = asks(TreeScope_Element).map_err(why)?;
        let whole = asks(TreeScope_Subtree).map_err(why)?;
        Ok(Seer {
            all: uia.ControlViewCondition().map_err(why)?,
            uia,
            cache,
            whole,
            found: RefCell::default(),
            _com: com,
        })
    }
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

/// Whether a window of an app, or a menu of it, is what one would click at a place.
pub fn on_top(app: &str, window: isize, (x, y): (i32, i32)) -> bool {
    // SAFETY: both only ask, and take any place and any window.
    let there = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    let menu = |one: Opened| one.app == app && one.title.is_empty();
    there.0 as isize == window || opened(there).is_some_and(menu)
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
    called(Path::new(&path), Path::is_file)
}

/// What a program is called: notepad. A helper that shows the windows of an app is called as that:
/// those of Steam belong to steamwebhelper.
fn called(path: &Path, is_there: impl Fn(&Path) -> bool) -> Option<String> {
    let name = path.file_stem()?.to_string_lossy().to_lowercase();
    let its_app = |folder: &Path| {
        let app = folder.file_name()?.to_string_lossy().to_lowercase();
        let helps = name.strip_prefix(&app)?.contains("helper");
        (helps && is_there(&folder.join(format!("{app}.exe")))).then_some(app)
    };
    let app = path.ancestors().skip(1).find_map(its_app);
    let app = app.filter(|_| desktop::kept_out(&name).is_none());
    Some(app.unwrap_or(name))
}

/// What is read of a window so far.
struct Reading {
    window: HWND,
    /// It is a browser's, so its links are those of a page.
    page: bool,
    /// It came in one go, so what is in each thing is there already.
    whole: bool,
    /// What is out of sight counts too.
    away: bool,
    things: Vec<Thing>,
    until: Instant,
}

impl Reading {
    fn full(&self) -> bool {
        let most = if self.away { MOST_AWAY } else { MOST_THINGS };
        self.things.len() >= most || Instant::now() >= self.until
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

/// How long it took last to read a window, by what it is called: in one go, and piece by piece. It is
/// nothing as long as nobody knows.
type Took = BTreeMap<(isize, String), [Duration; 2]>;
static TOOK: Mutex<Took> = Mutex::new(BTreeMap::new());

fn took() -> MutexGuard<'static, Took> {
    TOOK.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Seer {
    /// What is in a window. In one go each thing does not take a trip to the app, but what is out of
    /// sight comes along. So of a long page the faster way is taken.
    fn all_of(&self, window: &Opened, away: bool) -> Result<Reading, String> {
        let handle = HWND(window.window as *mut c_void);
        let called = (window.window, window.title.clone());
        let [whole, pieces] = took().get(&called).copied().unwrap_or_default();
        let fast = whole < FAST || (!pieces.is_zero() && whole < pieces);
        // Beside an open drop-down list Windows gives all the other windows on the screen.
        let mut whole = fast && !parts_of(handle).into_iter().any(is_combo);
        let mut since = Instant::now();
        // SAFETY: it takes any window, and one that is gone is an error.
        let read = |cache| unsafe { self.uia.ElementFromHandleBuildCache(handle, cache) };
        let mut top = read(if whole { &self.whole } else { &self.cache });
        if whole && top.is_err() {
            took().insert(called.clone(), [Duration::MAX, Duration::ZERO]);
            (whole, since) = (false, Instant::now());
            top = read(&self.cache);
        }
        let top = top.map_err(why)?;
        let mut reading = Reading {
            window: handle,
            page: desktop::browser(&window.app),
            whole,
            away,
            things: Vec::new(),
            until: Instant::now() + MOST_TIME,
        };
        let key = mark(&top).unwrap_or_default();
        self.inside(&top, &key, 0, &mut reading);
        took().entry(called).or_default()[usize::from(!whole)] = since.elapsed();
        Ok(reading)
    }

    /// Takes in what is in a thing, and what is in that.
    fn inside(&self, of: &IUIAutomationElement, key: &str, deep: usize, to: &mut Reading) {
        // SAFETY: questions to objects that are held here.
        let all = unsafe {
            match to.whole {
                true => of.GetCachedChildren(),
                false => of.FindAllBuildCache(TreeScope_Children, &self.all, &self.cache),
            }
        };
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
            if shown == MOST_IN_ONE && at + 1 < count && !to.away {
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
        let unseen =
            !to.away && is(one, UIA_IsOffscreenPropertyId) && kind != UIA_MenuItemControlTypeId;
        if unseen || skipped.contains(&kind) {
            return false;
        }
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
        // A browser says it of each text that is cut off at its end.
        let scrolls = scrolls && !matches!(role, "text" | "link" | "button");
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
            area: [at.left, at.top, at.right, at.bottom],
        });
        self.found.borrow_mut().insert(key.into(), one.clone());
        // A date on a web page has no text of its own, but a box for each of its parts.
        let whole = role == "textbox" && is(one, UIA_IsTextPatternAvailablePropertyId);
        if !whole && !matches!(role, "slider" | "progressbar") {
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
        // SAFETY: as above.
        let at = unsafe { cross.CachedBoundingRectangle() }.unwrap_or_default();
        to.things.push(Thing {
            deep,
            key: key.clone(),
            role: "button".into(),
            name: CROSS.into(),
            usable: is(&cross, UIA_IsEnabledPropertyId),
            area: [at.left, at.top, at.right, at.bottom],
            ..Thing::default()
        });
        self.found.borrow_mut().insert(key, cross);
        true
    }

    fn press(
        &self,
        window: HWND,
        one: &IUIAutomationElement,
        role: &str,
        go: Go,
    ) -> Result<(), String> {
        // SAFETY: calls to objects that are held here.
        unsafe {
            if matches!(role, "submenu" | "combobox") {
                let opens = one.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                );
                if let Ok(opens) = opens {
                    return match is_open(&opens) {
                        true => opens.Collapse().map_err(why),
                        false => self.open(window, one, &opens, go),
                    };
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

    /// Opens a list. That of a web page's own box closes again at once while the keyboard is not in
    /// the page, as in a browser that is not in front.
    fn open(
        &self,
        window: HWND,
        one: &IUIAutomationElement,
        opens: &IUIAutomationExpandCollapsePattern,
        go: Go,
    ) -> Result<(), String> {
        // SAFETY: calls to objects that are held here.
        let open = || unsafe { opens.Expand() }.map_err(why);
        // A box that the page made itself tells of a choice too, and a second press would close it.
        let own = unsafe {
            one.CachedControlType() == Ok(UIA_ComboBoxControlTypeId)
                && one.GetCurrentPattern(UIA_SelectionPatternId).is_err()
                && on_a_page(one)
        };
        open()?;
        if own {
            sleep(SETTLE);
            if !is_open(opens) {
                self.focus(window, Some(one), go)?;
                open()?;
            }
        }
        Ok(())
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
            let text_in = one.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId);
            let boxed = one.CachedControlType() == Ok(UIA_ComboBoxControlTypeId);
            // Of a box that only offers entries Chromium says it took the text, and nothing happens.
            if boxed && text_in.is_err() && on_a_page(one) {
                return self.pick(window, one, text, go);
            }
            let holds = one.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId);
            if let Ok(holds) = holds {
                // Only what is added needs to know what is there.
                let before = match holds.CurrentValue() {
                    Err(no) if add => return Err(why(no)),
                    before => before.unwrap_or_default().to_string(),
                };
                let after = match add {
                    true => before.clone() + text,
                    false => text.to_string(),
                };
                let set = holds.SetValue(&BSTR::from(&after)).is_ok();
                // Of a date, too, Chromium only says so.
                let took = || {
                    (0..10).any(|_| {
                        sleep(Duration::from_millis(50));
                        holds.CurrentValue().is_ok_and(|now| now != *before)
                    })
                };
                if set && (after == before || !on_a_page(one) || took()) {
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
        match text.is_empty() {
            true => strike(&[], VK_DELETE.0),
            false => types(window, text, go),
        }
    }

    /// Chooses the entry of this name in a box on a web page. It has its entries only while it is
    /// open.
    fn pick(
        &self,
        window: HWND,
        one: &IUIAutomationElement,
        name: &str,
        go: Go,
    ) -> Result<(), String> {
        // SAFETY: calls to objects that are held here.
        unsafe {
            let opens = one.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                UIA_ExpandCollapsePatternId,
            );
            let opens = opens.map_err(why)?;
            let (name, any_case) = (name.trim(), PropertyConditionFlags_IgnoreCase);
            let its = self.uia.CreatePropertyConditionEx(
                UIA_NamePropertyId,
                &VARIANT::from(name),
                any_case,
            );
            let its = its.map_err(why)?;
            if !is_open(&opens) {
                self.open(window, one, &opens, go)?;
            }
            let entry = (0..10).find_map(|_| {
                sleep(Duration::from_millis(100));
                one.FindFirst(TreeScope_Descendants, &its).ok()
            });
            let done = match entry {
                Some(entry) => self.press(window, &entry, "option", go),
                None => Err(no_entry(name)),
            };
            let _ = opens.Collapse();
            done
        }
    }

    /// Types where the app takes keys now, which is where it was clicked last.
    fn write_there(&self, window: HWND, text: &str, go: Go) -> Result<(), String> {
        self.focus(window, None, go)?;
        // SAFETY: questions to an object that is held here.
        let personal = unsafe {
            self.uia.GetFocusedElement().is_ok_and(|one| {
                let called = [one.CurrentName(), one.CurrentAutomationId()];
                one.CurrentIsPassword().is_ok_and(|yes| yes.as_bool())
                    || called
                        .into_iter()
                        .flatten()
                        .any(|name| secret(&name.to_string()))
            })
        };
        match personal {
            true => Err(NOT_TYPED.into()),
            false => types(window, text, go),
        }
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

    /// Does something at a place on the screen, or in the middle of a thing: by telling only the app
    /// of it, or with the person's mouse.
    fn there(
        &self,
        window: &Opened,
        thing: Option<&Thing>,
        deed: &Deed,
        hand: Hand,
        go: Go,
    ) -> Result<(), String> {
        let handle = HWND(window.window as *mut c_void);
        let [left, top, right, bottom] = thing.map_or(window.area, |thing| thing.area);
        let (at, twice) = match deed {
            Deed::Click { at, twice } => (*at, *twice),
            _ => (((left + right) / 2, (top + bottom) / 2), false),
        };
        let notches = notches(bottom - top);
        if hand == Hand::Sent {
            return match deed {
                Deed::Scroll { up } => turn(handle, at, *up, notches),
                _ => click(handle, at, twice),
            };
        }

        self.focus(handle, None, go)?;
        let one = thing.and_then(|thing| self.found.borrow().get(&thing.key).cloned());
        let clear = |spot| {
            // Where something is let go only the window counts.
            let its = || spot != at || one.as_ref().is_none_or(|one| self.lies(one, spot));
            on_top(&window.app, window.window, spot) && its()
        };
        mouse::lent(&Own, at, deed, notches, &clear, go)
    }

    /// Whether a click at a place goes to this thing or to something in it. An app that does not
    /// tell so exactly names something around it.
    fn lies(&self, one: &IUIAutomationElement, (x, y): (i32, i32)) -> bool {
        // SAFETY: questions to objects that are held here.
        unsafe {
            let Ok(there) = self.uia.ElementFromPoint(POINT { x, y }) else {
                return true;
            };
            let Ok(walker) = self.uia.RawViewWalker() else {
                return true;
            };
            let holds = |outer: &IUIAutomationElement, inner: &IUIAutomationElement| {
                let mut up = Ok(inner.clone());
                while let Ok(now) = up {
                    if self
                        .uia
                        .CompareElements(outer, &now)
                        .is_ok_and(|same| same.as_bool())
                    {
                        return true;
                    }
                    up = walker.GetParentElement(&now);
                }
                false
            };
            holds(one, &there) || holds(&there, one)
        }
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
        // Web pages begin to tell what is in them once somebody asks. Not every window of a browser
        // has one.
        let page = |part: &HWND| class_of(*part) == "chrome_renderwidgethosthwnd";
        let pages: Vec<HWND> = parts_of(handle).into_iter().filter(page).collect();
        let until = Instant::now() + TO_WAKE;
        loop {
            let mut reading = self.all_of(window, false)?;
            let page = reading.things.iter().position(|t| t.role == "document");
            let empty = page.is_none_or(|at| at + 1 == reading.things.len());
            if !pages.is_empty() && empty && Instant::now() < until {
                for page in &pages {
                    // The sign of a screen reader that Chromium waits for. Steam wants it too.
                    let _ = tell(*page, WM_GETOBJECT, 0, 1);
                }
                sleep(Duration::from_millis(100));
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

    fn all_in(&self, window: &Opened, on: &Thing) -> Result<Vec<Thing>, String> {
        let one = self.found.borrow().get(&on.key).cloned().ok_or(CHANGED)?;
        // SAFETY: a question to an object that is held here.
        let Ok(one) = (unsafe { one.BuildUpdatedCache(&self.whole) }) else {
            // It is too much for one go.
            return Ok(inside(&self.read(window)?, &on.key).to_vec());
        };
        let mut reading = Reading {
            window: HWND(window.window as *mut c_void),
            page: desktop::browser(&window.app),
            whole: true,
            away: true,
            things: Vec::new(),
            until: Instant::now() + MOST_TIME,
        };
        self.inside(&one, &on.key, 0, &mut reading);
        Ok(reading.things)
    }

    fn brings(&self, window: &Opened, key: &str) -> Result<(), String> {
        let known = || self.found.borrow().get(key).cloned();
        let one = match known() {
            Some(one) => one,
            None => {
                self.all_of(window, true)?;
                known().ok_or(CHANGED)?
            }
        };
        // SAFETY: calls to objects that are held here.
        unsafe {
            let item =
                one.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId);
            item.and_then(|item| item.ScrollIntoView()).map_err(why)
        }
    }

    fn picture(&self, window: isize) -> Option<Shot> {
        photo(HWND(window as *mut c_void))
    }

    fn words(&self, shot: &Shot) -> Vec<Vec<Word>> {
        // What was read last is still right for as long as the window looks the same.
        static LAST: Mutex<(Vec<u8>, Vec<Vec<Word>>)> = Mutex::new((Vec::new(), Vec::new()));
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if last.0 != shot.pixels {
            *last = (shot.pixels.clone(), words_in(shot).unwrap_or_default());
        }
        last.1.clone()
    }

    fn copies(&self) -> u32 {
        // SAFETY: it only asks.
        unsafe { GetClipboardSequenceNumber() }
    }

    fn lets_go(&self) {
        mouse::back(&Own);
    }

    fn hands(&self, deed: &Deed) -> &'static [Hand] {
        match deed {
            Deed::Press | Deed::Scroll { .. } => &[Hand::Quiet, Hand::Sent, Hand::Mouse],
            Deed::Click { .. } => &[Hand::Sent, Hand::Mouse],
            Deed::Hover | Deed::Drag { .. } => &[Hand::Mouse],
            _ => &[Hand::Quiet],
        }
    }

    fn does(
        &self,
        window: &Opened,
        thing: Option<&Thing>,
        deed: &Deed,
        hand: Hand,
        go: Go,
    ) -> Result<(), String> {
        if hand != Hand::Quiet {
            return self.there(window, thing, deed, hand, go);
        }
        let handle = HWND(window.window as *mut c_void);
        let one = thing.and_then(|thing| self.found.borrow().get(&thing.key).cloned());
        let role = thing.map(|thing| thing.role.as_str()).unwrap_or_default();
        let needed = || one.as_ref().ok_or("it is gone".to_string());
        match deed {
            Deed::Press => self.press(handle, needed()?, role, go)?,
            Deed::Write(text) => self.write(handle, needed()?, text, false, go)?,
            Deed::Add(text) if thing.is_none() => self.write_there(handle, text, go)?,
            Deed::Add(text) => self.write(handle, needed()?, text, true, go)?,
            Deed::Focus if thing.is_none() => self.focus(handle, None, go)?,
            Deed::Focus => self.focus(handle, Some(needed()?), go)?,
            Deed::Click { .. } | Deed::Hover | Deed::Drag { .. } => return Err(NO_PLACES.into()),
            Deed::Keys(Keys { held, key, .. }) => {
                self.focus(handle, one.as_ref(), go)?;
                strike(held, *key)?;
            }
            Deed::Scroll { up } => {
                let no = |_| "it does not scroll that way".to_string();
                let far = match up {
                    true => ScrollAmount_LargeDecrement,
                    false => ScrollAmount_LargeIncrement,
                };
                let bar = needed()?;
                // SAFETY: calls to objects that are held here.
                let (at, scrolled) = unsafe {
                    let bar = bar
                        .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
                        .map_err(no)?;
                    let at = bar.CurrentVerticalScrollPercent().unwrap_or(-1.0);
                    (at, bar.Scroll(ScrollAmount_NoAmount, far))
                };
                // Out of a hundred, and less than nothing where the app has no idea.
                if (*up && (0.0..0.5).contains(&at)) || (!up && at > 99.5) {
                    return Err(AT_END.into());
                }
                scrolled.map_err(no)?;
            }
        }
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
        return Err(no_entry(name));
    }
    chosen(combo, entry)
}

fn no_entry(name: &str) -> String {
    format!("it has no entry \"{name}\". `click` it to see those it has")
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

/// Types text where the keyboard is, as long as this window is in front.
fn types(window: HWND, text: &str, go: Go) -> Result<(), String> {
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

/// When Noon last sent keys or used the mouse, and when the person had done that before.
static SENT: Mutex<(u32, u32)> = Mutex::new((0, 0));

/// When the person last touched the keyboard or the mouse. To Windows, what Noon sends is the same.
fn persons(last: u32, (sent, before): (u32, u32)) -> u32 {
    if last == sent {
        before
    } else {
        last
    }
}

fn touched() -> Option<u32> {
    let sent = *SENT.lock().unwrap_or_else(PoisonError::into_inner);
    last().map(|last| persons(last, sent))
}

/// When Windows last heard of the keyboard or the mouse, whoever it was.
fn last() -> Option<u32> {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: it writes to `last`, whose size it is told.
    let told = unsafe { GetLastInputInfo(&mut last) }.as_bool();
    told.then_some(last.dwTime)
}

/// For how long the person has not touched the keyboard or the mouse.
fn idle() -> Duration {
    // SAFETY: it only asks.
    let now = unsafe { GetTickCount() };
    touched().map_or(Duration::MAX, |last| {
        Duration::from_millis(now.wrapping_sub(last).into())
    })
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

fn is_open(list: &IUIAutomationExpandCollapsePattern) -> bool {
    // SAFETY: a question to an object that is held by the caller.
    unsafe { list.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Expanded) }
}

/// Whether Chromium shows it, which it does for Chrome, Edge and apps made of web pages.
fn on_a_page(one: &IUIAutomationElement) -> bool {
    // SAFETY: a question to an object that is held by the caller.
    unsafe { one.CurrentFrameworkId() }.is_ok_and(|by| by == "Chrome")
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

/// Sends keys, or moves and clicks of the mouse, all in one go: nothing of the person's comes between.
fn send(all: &[INPUT]) -> Result<(), String> {
    let before = touched();
    // SAFETY: it reads the list it is given.
    let sent = unsafe { SendInput(all, size_of::<INPUT>() as i32) };
    if let Some(both) = last().zip(before) {
        *SENT.lock().unwrap_or_else(PoisonError::into_inner) = both;
    }
    match sent as usize == all.len() {
        true => Ok(()),
        false => Err("Windows did not take it".into()),
    }
}

/// Does something with the points of a window as its app counts them. Where a screen shows all things
/// larger, an old app has fewer of them than the screen.
fn in_its_points<T>(window: HWND, work: impl FnOnce() -> T) -> T {
    // SAFETY: it changes only how this thread counts, and that is taken back.
    unsafe {
        let before = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(window));
        let done = work();
        SetThreadDpiAwarenessContext(before);
        done
    }
}

/// A window as it looks, also where others lie on it.
fn photo(window: HWND) -> Option<Shot> {
    in_its_points(window, || {
        let mut area = RECT::default();
        // SAFETY: it takes any window, and writes to `area`.
        unsafe { GetWindowRect(window, &mut area) }.ok()?;
        let (wide, high) = (area.right - area.left, area.bottom - area.top);
        if wide <= 0 || high <= 0 {
            return None;
        }
        let kind = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wide,
                // So that the first line is the one on top.
                biHeight: -high,
                biPlanes: 1,
                biBitCount: 32,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: what is made here is freed here, and `bits` is as large as `kind` says and is
        // copied before that.
        let pixels = unsafe {
            let canvas = CreateCompatibleDC(None);
            let sheet = CreateDIBSection(Some(canvas), &kind, DIB_RGB_COLORS, &mut bits, None, 0);
            let pixels = sheet.ok().and_then(|sheet| {
                let before = SelectObject(canvas, sheet.into());
                let whole = PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT);
                let drawn = PrintWindow(window, canvas, whole).as_bool();
                let _ = GdiFlush();
                let all = 4 * wide as usize * high as usize;
                let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), all).to_vec();
                SelectObject(canvas, before);
                let _ = DeleteObject(sheet.into());
                drawn.then_some(pixels)
            });
            let _ = DeleteDC(canvas);
            pixels
        };
        let mut pixels = pixels?;
        for one in pixels.as_chunks_mut::<4>().0 {
            // Windows has blue first.
            one.swap(0, 2);
        }
        let on_screen = |x, y| {
            let mut at = POINT { x, y };
            // SAFETY: it takes any window, and writes to `at`.
            let _ = unsafe { LogicalToPhysicalPointForPerMonitorDPI(Some(window), &mut at) };
            (at.x, at.y)
        };
        let (left, top) = on_screen(area.left, area.top);
        let (right, bottom) = on_screen(area.right - 1, area.bottom - 1);
        Some(Shot {
            pixels,
            size: (wide as usize, high as usize),
            area: [left, top, right + 1, bottom + 1],
            clicks: true,
        })
    })
}

/// The words in a picture, read by Windows itself on this computer. It can do that in the languages
/// of the person that it has brought its reader for, which most of them come with.
fn words_in(shot: &Shot) -> windows::core::Result<Vec<Vec<Word>>> {
    let (wide, high) = shot.size;
    // Small letters are read far better when they are larger, but a large picture takes long.
    let larger = match wide * high {
        0..=1_300_000 => 3,
        1_300_001..=3_000_000 => 2,
        _ => 1,
    };
    let most = OcrEngine::MaxImageDimension()? as usize / wide.max(high);
    let by = larger.min(most).max(1);
    let [wide, high] = [wide, high].map(|side| (by * side) as i32);
    let read = |dots: Vec<u8>| {
        let bytes = DataWriter::new()?;
        bytes.WriteBytes(&dots)?;
        let (bytes, grey) = (bytes.DetachBuffer()?, BitmapPixelFormat::Gray8);
        // One reader reads one picture at a time, and three of them take hardly longer.
        let reader = OcrEngine::TryCreateFromUserProfileLanguages()?;
        reader.RecognizeAsync(&SoftwareBitmap::CreateCopyFromBuffer(
            &bytes, grey, wide, high,
        )?)
    };
    let lines = |read: OcrResult| {
        let mut lines = Vec::new();
        for line in read.Lines()? {
            let mut words = Vec::new();
            for word in line.Words()? {
                let at = word.BoundingRect()?;
                let at = [at.X, at.Y, at.X + at.Width, at.Y + at.Height];
                words.push((word.Text()?.to_string(), at.map(|side| side as usize / by)));
            }
            lines.push(words);
        }
        windows::core::Result::Ok(lines)
    };
    let mut words = Vec::new();
    for read in apps::to_read(shot, by).map(read) {
        words = apps::together(words, lines(read?.join()?)?);
    }
    Ok(words)
}

/// The smallest window at a place on the screen that takes the mouse there, out of this one and those
/// in it. The place is given as its app counts.
fn smallest(window: HWND, at: POINT) -> Result<HWND, String> {
    // What the app says is at the place, as Windows asks it for a real click.
    let hit = |to| tell(to, WM_NCHITTEST, 0, both(at).0).map(|hit| hit as i32);
    let mut to = window;
    loop {
        let skip = CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT;
        // SAFETY: it takes any window.
        let inner = unsafe { ChildWindowFromPointEx(to, inside_of(to, at), skip) };
        if inner.is_invalid() || inner == to || hit(inner)? == HTTRANSPARENT {
            break;
        }
        to = inner;
    }
    match hit(to)? == HTCLIENT as i32 {
        true => Ok(to),
        false => Err("nothing there takes a click".into()),
    }
}

/// A place on the screen, as it is counted in a window.
fn inside_of(window: HWND, mut at: POINT) -> POINT {
    // SAFETY: it takes any window, and writes to `at`.
    let _ = unsafe { ScreenToClient(window, &mut at) };
    at
}

fn both(at: POINT) -> LPARAM {
    LPARAM((at.y as isize & 0xFFFF) << 16 | (at.x as isize & 0xFFFF))
}

/// Does something with the smallest window at a place on the screen, where the app counts it.
fn at_place(
    window: HWND,
    (x, y): (i32, i32),
    work: impl FnOnce(HWND, POINT) -> windows::core::Result<()>,
) -> Result<(), String> {
    in_its_points(window, || {
        let mut at = POINT { x, y };
        // SAFETY: it takes any window, and writes to `at`.
        let _ = unsafe { PhysicalToLogicalPointForPerMonitorDPI(Some(window), &mut at) };
        work(smallest(window, at)?, at).map_err(why)
    })
}

/// Clicks at a place on the screen in a window, by the messages a real click sends. The person's
/// mouse stays where it is.
fn click(window: HWND, at: (i32, i32), twice: bool) -> Result<(), String> {
    at_place(window, at, |to, at| {
        let (held, none) = (WPARAM(MK_LBUTTON.0 as usize), WPARAM(0));
        let all = [
            (WM_MOUSEMOVE, none),
            (WM_LBUTTONDOWN, held),
            (WM_LBUTTONUP, none),
            (WM_LBUTTONDBLCLK, held),
            (WM_LBUTTONUP, none),
        ];
        let mut all = all[..if twice { 5 } else { 3 }].iter();
        // SAFETY: it takes any window, and one that is gone is an error.
        all.try_for_each(|(what, keys)| unsafe {
            PostMessageW(Some(to), *what, *keys, both(inside_of(to, at)))
        })
    })
}

/// Turns the wheel at a place on the screen in a window, in the same way.
fn turn(window: HWND, at: (i32, i32), up: bool, notches: usize) -> Result<(), String> {
    at_place(window, at, |to, at| {
        let one = WPARAM((notch(up) as usize & 0xFFFF) << 16);
        // Some apps go one step for each message, however far it says.
        // SAFETY: as in `click`.
        (0..notches)
            .try_for_each(|_| unsafe { PostMessageW(Some(to), WM_MOUSEWHEEL, one, both(at)) })
    })
}

fn notch(up: bool) -> i32 {
    let one = WHEEL_DELTA as i32;
    if up {
        one
    } else {
        -one
    }
}

/// How far the wheel is turned to go on by most of a page that is so high.
fn notches(high: i32) -> usize {
    let mut lines = 3u32;
    let to = Some((&raw mut lines).cast::<c_void>());
    // SAFETY: it writes one number where it is told to.
    let _ = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, to, Default::default()) };
    // The most a line has is what a browser takes for one. Some have a page for each turn.
    let one = lines.max(1).saturating_mul(40);
    (high.max(0) as u32 / one).clamp(1, 10) as usize
}

/// A place on the screen as Windows wants it told for a move of the mouse: out of 65,536 over all
/// screens together, which are at `all`: left, top, width and height.
fn spread((x, y): (i32, i32), [left, top, wide, high]: [i32; 4]) -> (i32, i32) {
    // It cuts off what is left over, so this goes up.
    let one = |at: i32, all: i32| ((i64::from(at) << 16) + i64::from(all) - 1) / i64::from(all);
    (one(x - left, wide) as i32, one(y - top, high) as i32)
}

fn stirs(how: MOUSE_EVENT_FLAGS, (dx, dy): (i32, i32), data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: how,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn moves(at: (i32, i32)) -> INPUT {
    let all = [
        SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
        SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN,
    ];
    // SAFETY: it only asks.
    let all = all.map(|which| unsafe { GetSystemMetrics(which) });
    let how = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    stirs(how, spread(at, all), 0)
}

/// The person's own mouse.
struct Own;

impl Mouse for Own {
    fn idle(&self) -> Duration {
        idle()
    }

    fn at(&self) -> Result<(i32, i32), String> {
        let mut at = POINT::default();
        // SAFETY: it writes to `at`.
        unsafe { GetCursorPos(&mut at) }.map_err(why)?;
        Ok((at.x, at.y))
    }

    fn stir(&self, to: (i32, i32), all: &[Stir]) -> Result<(), String> {
        // SAFETY: it only asks.
        let (down, up) = match unsafe { GetSystemMetrics(SM_SWAPBUTTON) } {
            0 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            _ => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        };
        let all = all.iter().map(|one| match one {
            Stir::Down => stirs(down, (0, 0), 0),
            Stir::Up => stirs(up, (0, 0), 0),
            Stir::Turn { up } => stirs(MOUSEEVENTF_WHEEL, (0, 0), notch(*up)),
        });
        send(&std::iter::once(moves(to)).chain(all).collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::*;

    use super::*;

    /// A window beside the screen, with a list in it and a text beside that.
    struct Made {
        window: HWND,
        list: HWND,
    }

    impl Made {
        fn new() -> Self {
            // SAFETY: Windows' own kinds of windows, made and closed on this thread.
            unsafe {
                let part = |class, style: u32, area: [i32; 4], of| {
                    let style = WINDOW_STYLE(style) | WS_VISIBLE;
                    let [x, y, wide, high] = area;
                    let how = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
                    CreateWindowExW(
                        how,
                        class,
                        w!("part"),
                        style,
                        x,
                        y,
                        wide,
                        high,
                        of,
                        None,
                        None,
                        None,
                    )
                    .unwrap()
                };
                let window = part(w!("STATIC"), WS_POPUP.0, [-900, 100, 400, 300], None);
                let kind = WS_CHILD.0 | WS_VSCROLL.0 | LBS_NOTIFY as u32;
                let list = part(w!("LISTBOX"), kind, [100, 50, 200, 100], Some(window));
                part(w!("STATIC"), WS_CHILD.0, [310, 50, 60, 100], Some(window));
                for name in [w!("One"), w!("Two"), w!("Three")] {
                    tell(list, LB_ADDSTRING, 0, name.as_ptr() as isize).unwrap();
                }
                Made { window, list }
            }
        }

        /// The entry that was clicked last, once the window has heard of it.
        fn chosen(&self) -> i32 {
            // SAFETY: it hands on what was sent to the windows of this thread.
            unsafe {
                let mut one = MSG::default();
                while PeekMessageW(&mut one, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&one);
                }
            }
            tell(self.list, LB_GETCURSEL, 0, 0).unwrap() as i32
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            // SAFETY: this thread made it.
            let _ = unsafe { DestroyWindow(self.window) };
        }
    }

    #[test]
    fn a_click_goes_to_what_lies_at_the_place() {
        let made = Made::new();
        let high = tell(made.list, LB_GETITEMHEIGHT, 0, 0).unwrap() as i32;
        assert_eq!(made.chosen(), -1);
        // The middle of the second entry.
        let at = (-900 + 100 + 40, 100 + 50 + high * 3 / 2);
        click(made.window, at, false).unwrap();
        assert_eq!(made.chosen(), 1);
        click(made.window, (at.0, at.1 + high), true).unwrap();
        assert_eq!(made.chosen(), 2);
        // A text lets clicks through to what holds it, and so does this window.
        assert!(click(made.window, (-900 + 320, 100 + 60), false).is_err());
        assert!(click(made.window, (0, 0), false).is_err());
        assert_eq!(made.chosen(), 2);
    }

    #[test]
    fn a_turn_of_the_wheel_goes_to_what_lies_at_the_place() {
        let made = Made::new();
        for _ in 0..60 {
            tell(made.list, LB_ADDSTRING, 0, w!("More").as_ptr() as isize).unwrap();
        }
        let first = || {
            made.chosen();
            tell(made.list, LB_GETTOPINDEX, 0, 0).unwrap()
        };
        let at = (-900 + 100 + 40, 100 + 50 + 20);
        turn(made.window, at, false, 2).unwrap();
        assert!(first() >= 2, "{}", first());
        turn(made.window, at, true, 2).unwrap();
        assert_eq!(first(), 0);
        assert!(turn(made.window, (0, 0), false, 2).is_err());
    }

    #[test]
    fn the_mouse_finds_every_dot_of_all_screens() {
        // Two screens. The other one is on the left and stands higher.
        let all = [-1366, -200, 3286, 1280];
        // What Windows makes of a number again.
        let back = |far: i32, from: i32, wide: i32| {
            ((i64::from(far) * i64::from(wide)) >> 16) as i32 + from
        };
        for x in -1366..1920 {
            let (far, down) = spread((x, 1079), all);
            assert_eq!((back(far, -1366, 3286), back(down, -200, 1280)), (x, 1079));
        }
    }

    #[test]
    fn a_helper_that_shows_windows_is_called_as_its_app() {
        let there = |path: &Path| path == Path::new("C:\\Apps\\Steam\\steam.exe");
        let name = |path: &str| called(Path::new(path), there).unwrap();
        for (path, name_of_it) in [
            ("C:\\Windows\\Notepad.EXE", "notepad"),
            ("C:\\Apps\\Steam\\steam.exe", "steam"),
            ("C:\\Apps\\Steam\\bin\\cef\\steamwebhelper.exe", "steam"),
            // A game is an app of its own.
            (
                "C:\\Apps\\Steam\\apps\\SteamWorld\\SteamWorld.exe",
                "steamworld",
            ),
            ("C:\\Other\\Steam\\steamwebhelper.exe", "steamwebhelper"),
            // What Noon keeps out of does not come in under another name.
            (
                "C:\\Apps\\Steam\\steamwallethelper.exe",
                "steamwallethelper",
            ),
        ] {
            assert_eq!(name(path), name_of_it, "{path}");
        }
    }

    #[test]
    fn what_noon_sends_is_not_the_persons() {
        // Noon sent something at 500, and the person had last moved the mouse at 100.
        assert_eq!(persons(500, (500, 100)), 100);
        assert_eq!(persons(700, (500, 100)), 700);
    }

    #[test]
    fn a_window_is_read_in_one_go_as_it_is_piece_by_piece() {
        let (tells, told) = mpsc::channel();
        let (ends, end) = mpsc::channel::<()>();
        // It answers on a thread of its own, as a window of an app does.
        let its = std::thread::spawn(move || {
            let made = Made::new();
            tells.send(made.window.0 as isize).unwrap();
            while end.try_recv() == Err(mpsc::TryRecvError::Empty) {
                made.chosen();
                sleep(Duration::from_millis(1));
            }
        });
        let window = Opened {
            window: told.recv().unwrap(),
            title: "part".into(),
            ..Opened::default()
        };
        let seer = seer().unwrap();
        // It lies beside the screen, so all of it is out of sight.
        let read = || {
            let all = seer.all_of(&window, true).unwrap();
            let line = |one: &Thing| (one.deep, one.role.clone(), one.name.clone(), one.usable);
            (all.whole, all.things.iter().map(line).collect::<Vec<_>>())
        };
        let (at_once, all) = read();
        let key = (window.window, window.title.clone());
        took().insert(key, [Duration::MAX, Duration::ZERO]);
        let (big, same) = read();
        ends.send(()).unwrap();
        its.join().unwrap();
        assert!(at_once && !big);
        let two = (1, "option".to_string(), "Two".to_string(), true);
        assert!(all.contains(&two), "{all:?}");
        assert_eq!(all, same);
    }

    #[test]
    fn a_window_is_seen_as_it_looks() {
        let made = Made::new();
        // It draws itself once it is told to, and Windows shows that a moment later.
        let until = Instant::now() + Duration::from_secs(5);
        let at = |shot: &Shot, x: usize, y: usize| shot.pixels[4 * (y * 400 + x)..][..3].to_vec();
        let white = [255, 255, 255];
        let shot = loop {
            made.chosen();
            let shot = photo(made.window).unwrap();
            if at(&shot, 250, 140) == white || Instant::now() > until {
                break shot;
            }
            sleep(Duration::from_millis(20));
        };
        assert_eq!((shot.size, shot.area), ((400, 300), [-900, 100, -500, 400]));
        assert_eq!(shot.pixels.len(), 400 * 300 * 4);
        // The list is white, and what is around it is not.
        assert_eq!(at(&shot, 250, 140), white);
        assert_ne!(at(&shot, 20, 20), white);
        assert!(shot.clicks);
    }
}
