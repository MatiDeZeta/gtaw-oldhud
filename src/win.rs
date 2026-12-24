//! The Windows calls the standard library has no equivalent for, and the only unsafe code in the
//! plugin. All of it is `kernel32`.

use core::ffi::c_void;
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr,
};

pub const DLL_PROCESS_ATTACH: u32 = 1;

const GET_MODULE_HANDLE_EX_FLAG_PIN: u32 = 1;
const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 4;

/// The longest path Windows can hand back, in UTF-16 units.
const MAX_LONG_PATH: usize = 32_768;

/// An `HMODULE`. Only ever passed back to Windows, never dereferenced here.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Module(*mut c_void);

// SAFETY: a module handle is an address that means the same thing on every thread, and the module
// it names is pinned before the handle crosses one.
unsafe impl Send for Module {}

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleExW(flags: u32, name: *const c_void, module: *mut Module) -> i32;
    fn GetModuleFileNameW(module: Module, name: *mut u16, size: u32) -> u32;
    fn GetLocalTime(time: *mut SystemTime);
}

/// Keeps the module containing `address` loaded until the process ends.
pub fn pin(address: *const c_void) -> bool {
    let mut module = Module(ptr::null_mut());
    // SAFETY: with FROM_ADDRESS the name is an address inside a module, which is what is passed,
    // and `module` outlives the call.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            address,
            &mut module,
        ) != 0
    }
}

/// The folder the plugin was loaded from, where its settings and log live.
pub fn module_dir(module: Module) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: the pointer and the length describe the same live buffer.
        let written =
            unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) };
        let written = written as usize;
        if written == 0 {
            return None;
        }
        // A full buffer means the path was cut short, so ask again with a bigger one.
        if written < buffer.len() {
            let path = OsString::from_wide(&buffer[..written]);
            return Path::new(&path).parent().map(Path::to_path_buf);
        }
        if buffer.len() >= MAX_LONG_PATH {
            return None;
        }
        buffer.resize(buffer.len() * 2, 0);
    }
}

/// The wall clock, formatted for a log line. The standard library only knows UTC.
pub fn local_time() -> String {
    let mut t = SystemTime::default();
    // SAFETY: `t` is a valid SYSTEMTIME for the call to fill in, and the call cannot fail.
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}
