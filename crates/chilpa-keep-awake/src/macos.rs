//! A power assertion that stops idle sleep. Closing the lid still sleeps the Mac: no assertion
//! prevents that.
use std::ffi::{c_char, c_void, CString};

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(kind: *const c_void, level: u32, name: *const c_void, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(allocator: *const c_void, text: *const c_char, encoding: u32) -> *const c_void;
    fn CFRelease(object: *const c_void);
}
const UTF8: u32 = 0x0800_0100;
const LEVEL_ON: u32 = 255;

struct Text(*const c_void);
impl Text {
    fn new(text: &str) -> Result<Self, String> {
        let text = CString::new(text).map_err(|error| error.to_string())?;
        // SAFETY: a null allocator is the default one and `text` ends in NUL.
        let made = unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) };
        if made.is_null() { Err("CoreFoundation made no string".into()) } else { Ok(Self(made)) }
    }
}
// SAFETY: the string was created here and is released once.
impl Drop for Text { fn drop(&mut self) { unsafe { CFRelease(self.0) } } }

pub(crate) struct Held(u32);
// SAFETY: the id came from a successful create and is released once.
impl Drop for Held { fn drop(&mut self) { unsafe { IOPMAssertionRelease(self.0); } } }

pub(crate) fn hold(reason: &str) -> Result<Held, String> {
    let (kind, name, mut id) = (Text::new("PreventUserIdleSystemSleep")?, Text::new(reason)?, 0);
    // SAFETY: both strings live through the call and `id` has room for the answer.
    let code = unsafe { IOPMAssertionCreateWithName(kind.0, LEVEL_ON, name.0, &mut id) };
    if code == 0 { Ok(Held(id)) } else { Err(format!("IOPMAssertionCreateWithName answered {code}")) }
}
