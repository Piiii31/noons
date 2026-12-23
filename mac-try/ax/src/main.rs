//! Looks at the apps of a Mac through its Accessibility service, without Noon's own code, and does
//! single things there. It is for finding out how a Mac answers.
#![cfg_attr(not(target_os = "macos"), allow(unused))]

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::main()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::collections::VecDeque;
    use std::ffi::c_void;
    use std::ptr;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use core_foundation::array::{CFArray, CFArrayRef};
    use core_foundation::base::{Boolean, CFHash, CFRange, CFType, CFTypeRef, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::number::CFNumber;
    use core_foundation::string::{CFString, CFStringRef};
    use core_foundation::url::CFURL;
    use core_graphics::display::{kCGDisplayShowDuplicateLowResolutionModes, CGConfigureOption};
    use core_graphics::display::{CGDisplay, CGDisplayMode};
    use core_graphics::event::{
        CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton,
    };
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use core_graphics::geometry::{CGPoint, CGRect, CGSize};
    use core_graphics::window as cg;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> Boolean;
        fn AXUIElementCreateApplication(process: i32) -> CFTypeRef;
        fn AXUIElementCreateSystemWide() -> CFTypeRef;
        fn AXUIElementSetMessagingTimeout(of: CFTypeRef, seconds: f32) -> i32;
        fn AXUIElementCopyAttributeValue(of: CFTypeRef, name: CFStringRef, to: *mut CFTypeRef) -> i32;
        fn AXUIElementCopyAttributeNames(of: CFTypeRef, to: *mut CFArrayRef) -> i32;
        fn AXUIElementIsAttributeSettable(of: CFTypeRef, name: CFStringRef, can: *mut Boolean) -> i32;
        fn AXUIElementSetAttributeValue(of: CFTypeRef, name: CFStringRef, value: CFTypeRef) -> i32;
        fn AXUIElementCopyActionNames(of: CFTypeRef, names: *mut CFArrayRef) -> i32;
        fn AXUIElementPerformAction(of: CFTypeRef, name: CFStringRef) -> i32;
        fn AXValueCreate(kind: u32, value: *const c_void) -> CFTypeRef;
        fn AXValueGetValue(value: CFTypeRef, kind: u32, to: *mut c_void) -> Boolean;
        fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    }

    fn get(of: &CFType, name: &str) -> Result<CFType, i32> {
        let name = CFString::new(name);
        let mut value: CFTypeRef = ptr::null();
        let code = unsafe {
            AXUIElementCopyAttributeValue(of.as_CFTypeRef(), name.as_concrete_TypeRef(), &mut value)
        };
        match (code, value.is_null()) {
            (0, false) => Ok(unsafe { CFType::wrap_under_create_rule(value) }),
            (0, true) => Err(-1),
            (code, _) => Err(code),
        }
    }

    fn held(list: &CFType) -> Vec<CFType> {
        let all = list.downcast::<CFArray>().map(|all| all.get_all_values());
        let all = all.unwrap_or_default().into_iter();
        all.map(|one| unsafe { CFType::wrap_under_get_rule(one) }).collect()
    }

    fn text_of(value: &CFType) -> String {
        if let Some(text) = value.downcast::<CFString>() {
            return text.to_string();
        }
        if let Some(yes) = value.downcast::<CFBoolean>() {
            return if bool::from(yes) { "1" } else { "0" }.into();
        }
        if let Some(number) = value.downcast::<CFNumber>() {
            return number.to_f64().unwrap_or(f64::NAN).to_string();
        }
        if let Some(url) = value.downcast::<CFURL>() {
            return url.get_string().to_string();
        }
        if value.downcast::<CFArray>().is_some() {
            return format!("list of {}", held(value).len());
        }
        "(other)".into()
    }

    fn text(of: &CFType, name: &str) -> String {
        get(of, name).map(|value| text_of(&value)).unwrap_or_default()
    }

    fn parts(of: &CFType) -> Vec<CFType> {
        get(of, "AXChildren").map(|all| held(&all)).unwrap_or_default()
    }

    fn frame(of: &CFType) -> [f64; 4] {
        let (mut at, mut size) = (CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
        if let Ok(value) = get(of, "AXPosition") {
            unsafe { AXValueGetValue(value.as_CFTypeRef(), 1, (&raw mut at).cast()) };
        }
        if let Ok(value) = get(of, "AXSize") {
            unsafe { AXValueGetValue(value.as_CFTypeRef(), 2, (&raw mut size).cast()) };
        }
        [at.x, at.y, size.width, size.height]
    }

    fn actions(of: &CFType) -> Vec<String> {
        let mut names: CFArrayRef = ptr::null();
        let code = unsafe { AXUIElementCopyActionNames(of.as_CFTypeRef(), &mut names) };
        if code != 0 || names.is_null() {
            return Vec::new();
        }
        let names = unsafe { CFType::wrap_under_create_rule(names.cast()) };
        held(&names).iter().map(text_of).collect()
    }

    fn attributes(of: &CFType) -> Vec<String> {
        let mut names: CFArrayRef = ptr::null();
        let code = unsafe { AXUIElementCopyAttributeNames(of.as_CFTypeRef(), &mut names) };
        if code != 0 || names.is_null() {
            return vec![format!("error {code}")];
        }
        let names = unsafe { CFType::wrap_under_create_rule(names.cast()) };
        held(&names).iter().map(text_of).collect()
    }

    fn settable(of: &CFType, name: &str) -> bool {
        let name = CFString::new(name);
        let mut can = 0;
        unsafe {
            AXUIElementIsAttributeSettable(of.as_CFTypeRef(), name.as_concrete_TypeRef(), &mut can)
        };
        can != 0
    }

    fn set(of: &CFType, name: &str, to: &impl TCFType) -> i32 {
        let name = CFString::new(name);
        unsafe {
            AXUIElementSetAttributeValue(of.as_CFTypeRef(), name.as_concrete_TypeRef(), to.as_CFTypeRef())
        }
    }

    fn act(on: &CFType, what: &str) -> i32 {
        let what = CFString::new(what);
        unsafe { AXUIElementPerformAction(on.as_CFTypeRef(), what.as_concrete_TypeRef()) }
    }

    fn app(process: &str) -> CFType {
        let process = process.parse().expect("a process number");
        unsafe { CFType::wrap_under_create_rule(AXUIElementCreateApplication(process)) }
    }

    fn windows(app: &CFType) -> Vec<CFType> {
        get(app, "AXWindows").map(|all| held(&all)).unwrap_or_default()
    }

    fn called(one: &CFType, name: &str) -> bool {
        ["AXTitle", "AXDescription"].iter().any(|what| text(one, what) == name)
            || (text(one, "AXRole") == "AXButton" && {
                let words = parts(one).iter().map(|part| text(part, "AXValue")).collect::<Vec<_>>();
                words.join(" ").trim() == name
            })
    }

    /// The first thing in the windows of an app that is called so, or that is of this kind.
    fn find(app: &CFType, name: &str, seconds: f64) -> Option<CFType> {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        loop {
            let mut open: VecDeque<CFType> = windows(app).into();
            let mut seen = 0;
            while let Some(one) = open.pop_front().filter(|_| seen < 6_000) {
                seen += 1;
                let role = text(&one, "AXRole");
                if role == name || (role != "AXWindow" && called(&one, name)) {
                    return Some(one);
                }
                open.extend(parts(&one));
            }
            if Instant::now() >= until {
                return None;
            }
            sleep(Duration::from_millis(200));
        }
    }

    fn dump(one: &CFType, deep: usize, shown: &mut usize) {
        if *shown > 700 || deep > 45 {
            return;
        }
        *shown += 1;
        let mut row = format!("{}{}", " ".repeat(deep), text(one, "AXRole"));
        for (short, name) in [
            ("sub", "AXSubrole"),
            ("title", "AXTitle"),
            ("desc", "AXDescription"),
            ("value", "AXValue"),
            ("hint", "AXPlaceholderValue"),
            ("help", "AXHelp"),
            ("id", "AXIdentifier"),
            ("url", "AXURL"),
            ("on", "AXEnabled"),
            ("sel", "AXSelected"),
            ("exp", "AXExpanded"),
            ("foc", "AXFocused"),
            ("modal", "AXModal"),
            ("main", "AXMain"),
        ] {
            let said = text(one, name);
            let dull = match name {
                "AXEnabled" => said == "1",
                "AXValue" => false,
                _ => said == "0",
            };
            if !said.is_empty() && !dull {
                row += &format!(" {short}={:?}", said.chars().take(60).collect::<String>());
            }
        }
        row += &format!(" {:?} {{{}}}", frame(one).map(|n| n.round() as i64), actions(one).join(","));
        let can = ["AXValue", "AXSelectedText", "AXSelected", "AXSelectedRows", "AXFocused", "AXExpanded"];
        let can: Vec<&str> = can.into_iter().filter(|name| settable(one, name)).collect();
        if !can.is_empty() {
            row += &format!(" set:{}", can.join(","));
        }
        println!("{row}");
        for part in parts(one) {
            dump(&part, deep + 1, shown);
        }
    }

    fn menus(of: &CFType, path: &str, deep: usize) {
        for one in parts(of) {
            if text(&one, "AXRole") == "AXMenu" {
                menus(&one, path, deep);
                continue;
            }
            let name = text(&one, "AXTitle");
            if name.is_empty() && deep > 0 {
                continue;
            }
            println!(
                "{} {path}/{name} mark={:?} key={:?} code={} held={} glyph={}",
                if text(&one, "AXEnabled") == "1" { "on " } else { "OFF" },
                text(&one, "AXMenuItemMarkChar"),
                text(&one, "AXMenuItemCmdChar"),
                text(&one, "AXMenuItemCmdVirtualKey"),
                text(&one, "AXMenuItemCmdModifiers"),
                text(&one, "AXMenuItemCmdGlyph"),
            );
            if deep < 3 && !(deep == 0 && name == "Apple") {
                menus(&one, &format!("{path}/{name}"), deep + 1);
            }
        }
    }

    fn all_in(top: &CFType) -> Vec<CFType> {
        let (mut open, mut all) = (vec![top.clone()], Vec::new());
        while let Some(one) = open.pop().filter(|_| all.len() < 3_000) {
            open.extend(parts(&one));
            all.push(one);
        }
        all
    }

    fn count(app: &CFType) -> String {
        let all: Vec<CFType> = windows(app).iter().flat_map(all_in).collect();
        let page = all.iter().find(|one| text(one, "AXRole") == "AXWebArea");
        let inside = page.map(|page| all_in(page).len());
        format!("{} things, in the page {inside:?}", all.len())
    }

    fn top() {
        let which = cg::kCGWindowListOptionOnScreenOnly | cg::kCGWindowListExcludeDesktopElements;
        let list = cg::copy_window_info(which, cg::kCGNullWindowID);
        for one in list.map(|list| held(&list.into_CFType())).unwrap_or_default() {
            let Some(one) = one.downcast::<CFDictionary>() else { continue };
            let said = |name: &str| {
                let name = CFString::new(name);
                let value = one.find(name.as_CFTypeRef());
                value.map(|value| unsafe { CFType::wrap_under_get_rule(*value) })
            };
            let word = |name: &str| said(name).map(|value| text_of(&value)).unwrap_or_default();
            let area = said("kCGWindowBounds").and_then(|area| area.downcast::<CFDictionary>());
            let area = area.and_then(|area| CGRect::from_dict_representation(&area));
            let area = area.map(|a| [a.origin.x, a.origin.y, a.size.width, a.size.height]);
            println!(
                "layer {} pid {} number {} {:?} {:?} alpha {} {:?}",
                word("kCGWindowLayer"),
                word("kCGWindowOwnerPID"),
                word("kCGWindowNumber"),
                word("kCGWindowOwnerName"),
                word("kCGWindowName"),
                word("kCGWindowAlpha"),
                area.unwrap_or_default(),
            );
        }
    }

    fn trusted(target: Option<&str>) -> bool {
        let mut options = Vec::new();
        if let Some(target) = target {
            let name = CFString::new("AXTrustedCheckOptionTargetBundleIdentifier");
            options.push((name, CFString::new(target).into_CFType()));
        }
        let options = CFDictionary::from_CFType_pairs(&options);
        unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 }
    }

    fn popup(app: &CFType, name: &str) {
        let Some(one) = find(app, name, 3.0) else {
            return println!("NOT FOUND {name}");
        };
        let front = || text(app, "AXFrontmost");
        println!("before: {} parts, in front {}, {:?}", parts(&one).len(), front(), actions(&one));
        unsafe { AXUIElementSetMessagingTimeout(one.as_CFTypeRef(), 0.2) };
        let since = Instant::now();
        println!("press {} after {:?}", act(&one, "AXPress"), since.elapsed());
        unsafe { AXUIElementSetMessagingTimeout(one.as_CFTypeRef(), 0.0) };
        for _ in 0..20 {
            let all = parts(&one);
            println!("{:?}: {} parts, in front {}", since.elapsed(), all.len(), front());
            if let Some(menu) = all.iter().find(|part| text(part, "AXRole") == "AXMenu") {
                let names: Vec<String> = parts(menu).iter().map(|one| text(one, "AXTitle")).collect();
                println!("its entries {names:?}, menu {:?}", actions(menu));
                println!("cancel {}, then {} parts", act(menu, "AXCancel"), parts(&one).len());
                break;
            }
            sleep(Duration::from_millis(100));
        }
        println!("after: value {:?}, in front {}", text(&one, "AXValue"), front());
    }

    fn write(app: &CFType, name: &str, way: &str, said: &str) {
        let Some(one) = find(app, name, 3.0) else {
            return println!("NOT FOUND {name}");
        };
        let before = text(&one, "AXValue");
        let new = CFString::new(said);
        if way == "value" {
            println!("AXValue {}", set(&one, "AXValue", &new));
        } else {
            println!("AXFocused {}", set(&one, "AXFocused", &CFBoolean::true_value()));
            let range = CFRange::init(0, before.encode_utf16().count() as isize);
            let range = unsafe { CFType::wrap_under_create_rule(AXValueCreate(4, (&raw const range).cast())) };
            println!("AXSelectedTextRange {}", set(&one, "AXSelectedTextRange", &range));
            println!("AXSelectedText {}", set(&one, "AXSelectedText", &new));
        }
        sleep(Duration::from_millis(300));
        println!("{way}: {before:?} became {:?}", text(&one, "AXValue"));
    }

    /// The sizes the screen can have. With a number it takes that one, until the next start.
    fn modes(pick: Option<usize>) {
        let screen = CGDisplay::main();
        // SAFETY: the name is one of the system's own.
        let name = unsafe { CFString::wrap_under_get_rule(kCGDisplayShowDuplicateLowResolutionModes) };
        let options = CFDictionary::from_CFType_pairs(&[(name, CFBoolean::true_value().into_CFType())]);
        let all = CGDisplayMode::all_display_modes(screen.id, options.as_concrete_TypeRef().cast());
        let all = std::mem::ManuallyDrop::new(all.unwrap_or_default());
        let said = |mode: &CGDisplayMode| {
            let (wide, high) = (mode.width(), mode.height());
            let zoom = mode.pixel_width() as f64 / wide as f64;
            format!("{wide} x {high} points at {zoom}")
        };
        if let Some(now) = screen.display_mode() {
            println!("now {}", said(&now));
        }
        for (n, mode) in all.iter().enumerate() {
            println!("{n}: {}", said(mode));
        }
        if let Some(mode) = pick.and_then(|pick| all.get(pick)) {
            let config = screen.begin_configuration().unwrap();
            println!("set {:?}", screen.configure_display_with_display_mode(&config, mode));
            let option = CGConfigureOption::ConfigureForSession;
            println!("done {:?}", screen.complete_configuration(&config, option));
            sleep(Duration::from_secs(3));
            println!("now {:?}", screen.display_mode().map(|mode| said(&mode)));
        }
    }

    /// Finds an entry by its path, such as Format/Font/Bold, and presses it.
    fn entry(app: &CFType, path: &str, press: bool) {
        let mut at = get(app, "AXMenuBar").ok();
        for name in path.split('/') {
            at = at.and_then(|at| {
                let mut all = parts(&at);
                if let Some(menu) = all.iter().find(|one| text(one, "AXRole") == "AXMenu") {
                    all = parts(menu);
                }
                all.into_iter().find(|one| text(one, "AXTitle") == name)
            });
        }
        let Some(one) = at else {
            return println!("NO ENTRY {path}");
        };
        let says = || {
            let front = text(app, "AXFrontmost");
            let (on, mark) = (text(&one, "AXEnabled"), text(&one, "AXMenuItemMarkChar"));
            println!("{path}: enabled {on}, mark {mark:?}, the app is in front {front}");
        };
        says();
        if press {
            let since = Instant::now();
            let code = act(&one, "AXPress");
            println!("AXPress gives {code} after {:?}", since.elapsed());
            sleep(Duration::from_millis(500));
            says();
        }
    }

    /// Somebody who types the same line again and again, into what is in front.
    fn person(seconds: f64) {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        let mut lines = 0;
        while Instant::now() < until {
            for sign in "abcdefghij\n".chars() {
                for down in [true, false] {
                    event(|source| {
                        let code = if sign == '\n' { 36 } else { 0 };
                        let hit = CGEvent::new_keyboard_event(source, code, down)?;
                        if sign != '\n' {
                            hit.set_string(&sign.to_string());
                        }
                        Ok(hit)
                    });
                }
                sleep(Duration::from_millis(25));
            }
            lines += 1;
        }
        println!("typed {lines} lines");
    }

    fn event(make: impl FnOnce(CGEventSource) -> Result<CGEvent, ()>) {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState).unwrap();
        make(source).unwrap().post(CGEventTapLocation::HID);
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let at = |n: usize| args.get(n).map(String::as_str).unwrap_or_default();
        let number = |n: usize| at(n).parse::<f64>().unwrap_or(0.0);
        unsafe {
            let all = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide());
            AXUIElementSetMessagingTimeout(all.as_CFTypeRef(), 3.0);
        }
        match at(0) {
            "trusted" => println!(
                "allowed {}, for all {}, for an app that is not there {}",
                trusted(None),
                trusted(Some("*")),
                trusted(Some("com.example.none"))
            ),
            "top" => top(),
            "idle" => {
                let since = |state| unsafe { CGEventSourceSecondsSinceLastEventType(state, u32::MAX) };
                println!("since the last key or move: hardware {:.2} s, session {:.2} s", since(1), since(0));
            }
            "dump" => {
                let app = app(at(1));
                println!("app: {:?}", attributes(&app));
                for (n, window) in windows(&app).iter().enumerate() {
                    println!("window {n}: {:?}", attributes(window));
                    dump(window, 0, &mut 0);
                }
            }
            "menus" => match get(&app(at(1)), "AXMenuBar") {
                Ok(bar) => menus(&bar, "", 0),
                Err(code) => println!("no menu bar: {code}"),
            },
            "stable" => {
                let app = app(at(1));
                let read = || windows(&app).iter().flat_map(all_in).collect::<Vec<_>>();
                let (one, two) = (read(), read());
                let hash = |one: &CFType| unsafe { CFHash(one.as_CFTypeRef()) };
                let same = one.iter().zip(&two).filter(|(a, b)| a == b).count();
                let hashed = one.iter().zip(&two).filter(|(a, b)| hash(a) == hash(b)).count();
                let mut different: Vec<usize> = one.iter().map(hash).collect();
                different.sort_unstable();
                different.dedup();
                println!("{} and {} things: {same} the same, {hashed} with the same number, {} different numbers", one.len(), two.len(), different.len());
            }
            "count" => println!("{}", count(&app(at(1)))),
            "flag" => {
                let to = CFBoolean::from(at(3) != "false");
                println!("{} {}", at(2), set(&app(at(1)), at(2), &to));
            }
            "get" => {
                let app = app(at(1));
                let value = get(&app, at(2)).map(|value| text_of(&value));
                println!("{} {value:?}", at(2));
            }
            "popup" => popup(&app(at(1)), at(2)),
            "press" => match find(&app(at(1)), at(2), number(3).max(1.0)) {
                Some(one) => {
                    let what = if at(4).is_empty() { "AXPress" } else { at(4) };
                    let since = Instant::now();
                    let code = act(&one, what);
                    println!("{what} {} gives {code} after {:?}", at(2), since.elapsed());
                }
                None => println!("NOT FOUND {}", at(2)),
            },
            "where" => match find(&app(at(1)), at(2), number(3).max(1.0)) {
                Some(one) => {
                    let [x, y, w, h] = frame(&one);
                    println!("{} {}", (x + w / 2.0).round(), (y + h / 2.0).round());
                }
                None => println!("NOT FOUND {}", at(2)),
            },
            "every" => {
                for window in windows(&app(at(1))) {
                    for one in all_in(&window).iter().filter(|one| called(one, at(2))) {
                        let window = text(&window, "AXTitle");
                        println!("{} {:?} in {window:?}", text(one, "AXRole"), frame(one));
                    }
                }
            }
            "value" => match find(&app(at(1)), at(2), number(3).max(1.0)) {
                Some(one) => println!("{}", text(&one, "AXValue")),
                None => println!("NOT FOUND {}", at(2)),
            },
            "menu" => entry(&app(at(1)), at(2), at(3) == "press"),
            "person" => person(number(1)),
            "modes" => modes(at(1).parse().ok()),
            "focus" => match find(&app(at(1)), at(2), number(3).max(1.0)) {
                Some(one) => println!("AXFocused {}", set(&one, "AXFocused", &CFBoolean::true_value())),
                None => println!("NOT FOUND {}", at(2)),
            },
            "write" => write(&app(at(1)), at(2), at(3), at(4)),
            "window" => {
                let app = app(at(1));
                let Some(window) = windows(&app).into_iter().next() else {
                    return println!("no window");
                };
                println!("{} {}", at(2), set(&window, at(2), &CFBoolean::from(at(3) != "false")));
            }
            "place" => {
                let app = app(at(1));
                let Some(window) = windows(&app).into_iter().next() else {
                    return println!("no window");
                };
                let (to, size) = (CGPoint::new(number(2), number(3)), CGSize::new(number(4), number(5)));
                let value = |kind, from| unsafe { CFType::wrap_under_create_rule(AXValueCreate(kind, from)) };
                let moved = set(&window, "AXPosition", &value(1, (&raw const to).cast()));
                let sized = set(&window, "AXSize", &value(2, (&raw const size).cast()));
                println!("moved {moved}, sized {sized}, now {:?}", frame(&window));
            }
            "type" => {
                for sign in at(1).chars() {
                    for down in [true, false] {
                        event(|source| {
                            let hit = CGEvent::new_keyboard_event(source, 0, down)?;
                            hit.set_string(&sign.to_string());
                            Ok(hit)
                        });
                    }
                    sleep(Duration::from_millis(number(2).max(1.0) as u64));
                }
            }
            "key" => {
                for down in [true, false] {
                    event(|source| {
                        let hit = CGEvent::new_keyboard_event(source, number(1) as u16, down)?;
                        if at(2) == "cmd" {
                            hit.set_flags(CGEventFlags::CGEventFlagCommand);
                        }
                        Ok(hit)
                    });
                }
            }
            "click" => {
                let to = CGPoint::new(number(1), number(2));
                for kind in [CGEventType::MouseMoved, CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
                    event(|source| CGEvent::new_mouse_event(source, kind, to, CGMouseButton::Left));
                    sleep(Duration::from_millis(60));
                }
            }
            other => println!("no such thing: {other}"),
        }
    }
}
