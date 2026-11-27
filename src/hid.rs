//! Optional direct hardware keyboard capture via macOS IOHIDManager.
//!
//! When enabled with `--hid` on macOS (and Input Monitoring permission is
//! granted to the terminal), this reads true USB/Bluetooth HID keyboard usage
//! events directly from the OS: exact press/release, standalone Left/Right
//! modifiers, Caps Lock, hardware NKRO, and sub-millisecond bounce timestamps.
//!
//! If permission is unavailable or on non-macOS systems, it reports a friendly
//! status and leaves terminal input untouched.

use std::sync::mpsc::Sender;

use crate::input::InputEvent;

#[cfg(target_os = "macos")]
pub fn spawn(tx: Sender<InputEvent>) {
    macos::spawn(tx);
}

#[cfg(not(target_os = "macos"))]
pub fn spawn(tx: Sender<InputEvent>) {
    let _ = tx.send(InputEvent::HidStatus(Err(
        "Direct HID mode is only supported on macOS".to_string(),
    )));
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::mpsc::Sender;
    use std::time::Instant;

    use crate::input::{InputEvent, KeyAction, Mods, SignalSource};

    type CFAllocatorRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFMutableDictionaryRef = *mut c_void;
    type CFNumberRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFRunLoopRef = *mut c_void;
    type IOHIDManagerRef = *mut c_void;
    type IOHIDValueRef = *mut c_void;
    type IOHIDElementRef = *mut c_void;
    type IOReturn = i32;

    const K_CF_NUMBER_SINT32_TYPE: i64 = 3;
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        static kCFRunLoopDefaultMode: CFStringRef;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;

        fn CFDictionaryCreateMutable(
            allocator: CFAllocatorRef,
            capacity: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> CFMutableDictionaryRef;
        fn CFDictionarySetValue(
            dict: CFMutableDictionaryRef,
            key: *const c_void,
            value: *const c_void,
        );
        fn CFNumberCreate(
            allocator: CFAllocatorRef,
            the_type: i64,
            value_ptr: *const c_void,
        ) -> CFNumberRef;
        fn CFStringCreateWithCString(
            alloc: CFAllocatorRef,
            c_str: *const i8,
            encoding: u32,
        ) -> CFStringRef;
        fn CFRelease(cf: *const c_void);
        fn CFRunLoopGetCurrent() -> CFRunLoopRef;
        fn CFRunLoopRun();
    }

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDManagerCreate(allocator: CFAllocatorRef, options: u32) -> IOHIDManagerRef;
        fn IOHIDManagerSetDeviceMatching(manager: IOHIDManagerRef, matching: CFDictionaryRef);
        fn IOHIDManagerRegisterInputValueCallback(
            manager: IOHIDManagerRef,
            callback: extern "C" fn(*mut c_void, IOReturn, *mut c_void, IOHIDValueRef),
            context: *mut c_void,
        );
        fn IOHIDManagerScheduleWithRunLoop(
            manager: IOHIDManagerRef,
            run_loop: CFRunLoopRef,
            mode: CFStringRef,
        );
        fn IOHIDManagerOpen(manager: IOHIDManagerRef, options: u32) -> IOReturn;
        fn IOHIDValueGetElement(value: IOHIDValueRef) -> IOHIDElementRef;
        fn IOHIDValueGetIntegerValue(value: IOHIDValueRef) -> isize;
        fn IOHIDElementGetUsagePage(element: IOHIDElementRef) -> u32;
        fn IOHIDElementGetUsage(element: IOHIDElementRef) -> u32;
    }

    extern "C" fn hid_callback(
        context: *mut c_void,
        _result: IOReturn,
        _sender: *mut c_void,
        value: IOHIDValueRef,
    ) {
        if context.is_null() || value.is_null() {
            return;
        }
        let tx = unsafe { &*(context as *const Sender<InputEvent>) };
        let elem = unsafe { IOHIDValueGetElement(value) };
        if elem.is_null() {
            return;
        }
        let page = unsafe { IOHIDElementGetUsagePage(elem) };
        let usage = unsafe { IOHIDElementGetUsage(elem) };
        let pressed = unsafe { IOHIDValueGetIntegerValue(value) } != 0;

        if page != 0x07 {
            return;
        }
        if let Some(id) = hid_usage_to_key(usage) {
            let _ = tx.send(InputEvent::Key {
                id,
                action: if pressed {
                    KeyAction::Press
                } else {
                    KeyAction::Release
                },
                mods: Mods::default(),
                bytes: vec![0x07, usage as u8, if pressed { 0x01 } else { 0x00 }],
                source: SignalSource::Hid,
                at: Instant::now(),
            });
        }
    }

    pub fn spawn(tx: Sender<InputEvent>) {
        std::thread::spawn(move || unsafe {
            let manager = IOHIDManagerCreate(kCFAllocatorDefault, 0);
            if manager.is_null() {
                let _ = tx.send(InputEvent::HidStatus(Err(
                    "Failed to create IOHIDManager".to_string()
                )));
                return;
            }

            let dict = CFDictionaryCreateMutable(
                kCFAllocatorDefault,
                2,
                &kCFTypeDictionaryKeyCallBacks as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const c_void,
            );
            let k_page = CFStringCreateWithCString(
                kCFAllocatorDefault,
                c"DeviceUsagePage".as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            );
            let k_usage = CFStringCreateWithCString(
                kCFAllocatorDefault,
                c"DeviceUsage".as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            );
            let page_val: i32 = 0x01; // Generic Desktop
            let usage_val: i32 = 0x06; // Keyboard
            let v_page = CFNumberCreate(
                kCFAllocatorDefault,
                K_CF_NUMBER_SINT32_TYPE,
                &page_val as *const i32 as *const c_void,
            );
            let v_usage = CFNumberCreate(
                kCFAllocatorDefault,
                K_CF_NUMBER_SINT32_TYPE,
                &usage_val as *const i32 as *const c_void,
            );
            CFDictionarySetValue(dict, k_page, v_page);
            CFDictionarySetValue(dict, k_usage, v_usage);

            IOHIDManagerSetDeviceMatching(manager, dict);
            CFRelease(v_usage);
            CFRelease(v_page);
            CFRelease(k_usage);
            CFRelease(k_page);
            CFRelease(dict as *const c_void);

            let ret = IOHIDManagerOpen(manager, 0);
            if ret != 0 {
                CFRelease(manager as *const c_void);
                let _ = tx.send(InputEvent::HidStatus(Err(
                    "Grant Input Monitoring permission to terminal for --hid".to_string(),
                )));
                return;
            }

            let _ = tx.send(InputEvent::HidStatus(Ok("HID")));
            let ctx = Box::into_raw(Box::new(tx)) as *mut c_void;
            IOHIDManagerRegisterInputValueCallback(manager, hid_callback, ctx);
            IOHIDManagerScheduleWithRunLoop(manager, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode);
            CFRunLoopRun();

            // Clean up if run loop ever terminates.
            IOHIDManagerRegisterInputValueCallback(manager, hid_callback, ptr::null_mut());
            let _ = Box::from_raw(ctx as *mut Sender<InputEvent>);
            CFRelease(manager as *const c_void);
        });
    }

    /// USB HID Usage Tables — Keyboard/Keypad Page (0x07).
    fn hid_usage_to_key(usage: u32) -> Option<&'static str> {
        match usage {
            0x04 => Some("a"),
            0x05 => Some("b"),
            0x06 => Some("c"),
            0x07 => Some("d"),
            0x08 => Some("e"),
            0x09 => Some("f"),
            0x0A => Some("g"),
            0x0B => Some("h"),
            0x0C => Some("i"),
            0x0D => Some("j"),
            0x0E => Some("k"),
            0x0F => Some("l"),
            0x10 => Some("m"),
            0x11 => Some("n"),
            0x12 => Some("o"),
            0x13 => Some("p"),
            0x14 => Some("q"),
            0x15 => Some("r"),
            0x16 => Some("s"),
            0x17 => Some("t"),
            0x18 => Some("u"),
            0x19 => Some("v"),
            0x1A => Some("w"),
            0x1B => Some("x"),
            0x1C => Some("y"),
            0x1D => Some("z"),
            0x1E => Some("1"),
            0x1F => Some("2"),
            0x20 => Some("3"),
            0x21 => Some("4"),
            0x22 => Some("5"),
            0x23 => Some("6"),
            0x24 => Some("7"),
            0x25 => Some("8"),
            0x26 => Some("9"),
            0x27 => Some("0"),
            0x28 => Some("enter"),
            0x29 => Some("esc"),
            0x2A => Some("backspace"),
            0x2B => Some("tab"),
            0x2C => Some("space"),
            0x2D => Some("minus"),
            0x2E => Some("equal"),
            0x2F => Some("lbracket"),
            0x30 => Some("rbracket"),
            0x31 => Some("backslash"),
            0x33 => Some("semicolon"),
            0x34 => Some("quote"),
            0x35 => Some("grave"),
            0x36 => Some("comma"),
            0x37 => Some("period"),
            0x38 => Some("slash"),
            0x39 => Some("capslock"),
            0x3A => Some("f1"),
            0x3B => Some("f2"),
            0x3C => Some("f3"),
            0x3D => Some("f4"),
            0x3E => Some("f5"),
            0x3F => Some("f6"),
            0x40 => Some("f7"),
            0x41 => Some("f8"),
            0x42 => Some("f9"),
            0x43 => Some("f10"),
            0x44 => Some("f11"),
            0x45 => Some("f12"),
            0x46 => Some("prtsc"),
            0x47 => Some("scrllock"),
            0x48 => Some("pause"),
            0x49 => Some("ins"),
            0x4A => Some("home"),
            0x4B => Some("pgup"),
            0x4C => Some("del"),
            0x4D => Some("end"),
            0x4E => Some("pgdn"),
            0x4F => Some("right"),
            0x50 => Some("left"),
            0x51 => Some("down"),
            0x52 => Some("up"),
            0x65 => Some("menu"),
            0xE0 => Some("lctrl"),
            0xE1 => Some("lshift"),
            0xE2 => Some("lalt"),
            0xE3 => Some("lsuper"),
            0xE4 => Some("rctrl"),
            0xE5 => Some("rshift"),
            0xE6 => Some("ralt"),
            0xE7 => Some("rsuper"),
            _ => None,
        }
    }
}
