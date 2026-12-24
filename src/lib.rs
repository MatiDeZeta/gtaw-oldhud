//! gtaw-oldhud - a FiveM client ASI plugin that draws GTA World's old HUD.
//!
//! It does this entirely in the interface the game already runs: it attaches to FiveM's own local
//! browser debugging endpoint, creates a private execution context in the GTA World frame and
//! installs a stylesheet and a listener there. The listener reads the HUD messages the interface
//! is already being sent and draws its own nodes from them. No game memory is read or written,
//! nothing is hooked, no native is called and no message is ever sent back.
//!
//! This crate is only the DLL around that. The work is in `core/`, which forbids unsafe code.

#![cfg(windows)]

mod win;

use core::ffi::c_void;

/// FiveM's ASI loader calls `LoadLibrary` on the plugin and nothing more, so this is the whole of
/// the interface between the two.
///
/// It runs under the loader lock, where waiting on anything can deadlock the game. It does no
/// file, socket or log work: it pins the module, starts one thread and returns.
#[unsafe(no_mangle)]
extern "system" fn DllMain(module: win::Module, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == win::DLL_PROCESS_ATTACH {
        // The worker runs for the life of the process, so the code it is running must stay
        // mapped. Pinned, the DLL cannot be unloaded from under it, which leaves nothing to do
        // on detach: that only happens once the process is ending.
        if win::pin(DllMain as *const c_void) {
            let _ = std::thread::Builder::new()
                .name("gtaw-oldhud".into())
                .spawn(move || {
                    if let Some(dir) = win::module_dir(module) {
                        oldhud_core::run(&dir, win::local_time);
                    }
                });
        }
    }
    1
}
