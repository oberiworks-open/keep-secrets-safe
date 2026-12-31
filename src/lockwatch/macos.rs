//! The macOS watchers.
//!
//! - Sleep: IOKit's power notifications, which arrive before the machine
//!   sleeps, so the key is gone before memory can be written to disk.
//! - Screen lock: asked once a second of the login session's dictionary. An
//!   ssh login has no such session, so there only sleep and the timer lock.
//!
//! Shutting down ends the agent with every other process.

use std::ffi::{c_char, c_void, CStr};
use std::sync::Arc;
use std::time::Duration;

type OnLock = Arc<dyn Fn() + Send + Sync>;

type CFTypeRef = *const c_void;
const UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFTypeRef;
    fn CFRelease(value: CFTypeRef);
    fn CFStringCreateWithCString(alloc: CFTypeRef, text: *const c_char, encoding: u32)
        -> CFTypeRef;
    fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFBooleanGetValue(value: CFTypeRef) -> u8;
    fn CFRunLoopGetCurrent() -> CFTypeRef;
    fn CFRunLoopAddSource(run_loop: CFTypeRef, source: CFTypeRef, mode: CFTypeRef);
    fn CFRunLoopRun();
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGSessionCopyCurrentDictionary() -> CFTypeRef;
}

type PowerCallback = extern "C" fn(*mut c_void, u32, u32, *mut c_void);

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IORegisterForSystemPower(
        refcon: *mut c_void,
        port: *mut *mut c_void,
        callback: PowerCallback,
        notifier: *mut u32,
    ) -> u32;
    fn IONotificationPortGetRunLoopSource(port: *mut c_void) -> CFTypeRef;
    fn IOAllowPowerChange(root_port: u32, notification_id: isize) -> i32;
}

// IOKit/IOMessage.h
const CAN_SYSTEM_SLEEP: u32 = 0xe000_0270;
const SYSTEM_WILL_SLEEP: u32 = 0xe000_0280;

/// What the power callback is handed back.
struct Power {
    root_port: u32,
    on_lock: OnLock,
}

extern "C" fn power_changed(
    refcon: *mut c_void,
    _service: u32,
    message: u32,
    argument: *mut c_void,
) {
    // SAFETY: `refcon` is the `Power` leaked in `watch_sleep`, which fills in
    // `root_port` before the run loop can call this.
    let power = unsafe { &*(refcon as *const Power) };
    if message == SYSTEM_WILL_SLEEP {
        // Ends the process, which also lets the sleep go ahead.
        (power.on_lock)();
    }
    if message == CAN_SYSTEM_SLEEP || message == SYSTEM_WILL_SLEEP {
        // SAFETY: the port and id the system gave us.
        unsafe { IOAllowPowerChange(power.root_port, argument as isize) };
    }
}

/// Runs for as long as the agent does.
fn watch_sleep(on_lock: OnLock) {
    let power = Box::into_raw(Box::new(Power {
        root_port: 0,
        on_lock,
    }));
    let mut port = std::ptr::null_mut();
    let mut notifier = 0;
    // SAFETY: `power` lives for ever, the out pointers are to locals, and the
    // source is added to this thread's own run loop, which then runs it.
    unsafe {
        let root_port =
            IORegisterForSystemPower(power.cast(), &mut port, power_changed, &mut notifier);
        if root_port == 0 {
            return;
        }
        (*power).root_port = root_port;
        CFRunLoopAddSource(
            CFRunLoopGetCurrent(),
            IONotificationPortGetRunLoopSource(port),
            kCFRunLoopCommonModes,
        );
        CFRunLoopRun();
    }
}

/// Whether the login session says the screen is locked. `None` when there is
/// no session to ask, as in an ssh login.
fn screen_locked(key: &CStr) -> Option<bool> {
    // SAFETY: the string and dictionary are released once, after their last
    // use, and the value is only borrowed from the dictionary.
    unsafe {
        let session = CGSessionCopyCurrentDictionary();
        if session.is_null() {
            return None;
        }
        let key = CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), UTF8);
        let value = CFDictionaryGetValue(session, key);
        // The key is only there while the screen is locked.
        let locked = !value.is_null() && CFBooleanGetValue(value) != 0;
        CFRelease(key);
        CFRelease(session);
        Some(locked)
    }
}

/// Starts the watchers; `on_lock` runs when either fires.
pub fn spawn(on_lock: OnLock) {
    let sleep = on_lock.clone();
    std::thread::spawn(move || watch_sleep(sleep));
    std::thread::spawn(move || loop {
        match screen_locked(c"CGSSessionScreenIsLocked") {
            Some(true) => on_lock(),
            Some(false) => {}
            None => return,
        }
        std::thread::sleep(Duration::from_secs(1));
    });
}
