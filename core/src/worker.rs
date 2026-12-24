//! The one thread everything runs on.

use std::{
    panic::{self, AssertUnwindSafe},
    path::Path,
    thread,
    time::Duration,
};

use crate::{
    VERSION,
    cdp::{Client, GTA_WORLD, Site},
    layout,
    log::{self, info, warning},
    payload::{self, Payload},
    settings::Settings,
};

/// Runs until the process ends, or until there is nothing to do.
///
/// `dir` is the folder the plugin is in and `clock` formats the current local time.
pub fn run(dir: &Path, clock: fn() -> String) {
    log::open(dir, clock);
    // A panic here is a bug in this plugin, and the game should not pay for it. It ends up in the
    // log, the thread stops, and whatever is on screen stays until the page is reloaded.
    panic::set_hook(Box::new(|what| {
        log::write(
            "ERROR",
            &format!("Stopping after a bug in the plugin: {what}"),
        );
    }));
    let _ = panic::catch_unwind(AssertUnwindSafe(|| supervise(dir, &GTA_WORLD)));
}

/// What the plugin is doing. Each state hands over to the next.
enum State {
    Detached,
    Attached(Client),
    Installed(Client),
}

/// [`run`] without the log, for any page. The tests drive it against one of their own.
pub fn supervise(dir: &Path, site: &Site) {
    let settings = Settings::load(dir);
    if settings.off {
        info!("off = yes in the settings file, so nothing will be drawn");
        return;
    }
    let payload = Payload::new(&settings, dir);
    let reconnect = Duration::from_millis(settings.reconnect_ms.into());
    let heartbeat = Duration::from_millis(settings.heartbeat_ms.into());
    info!(
        "gtaw-oldhud {VERSION} waiting for the interface on 127.0.0.1:{}",
        settings.port
    );

    // The interface is not up for the first stretch of every launch, so the same "not yet" would
    // otherwise be written every two seconds for minutes. Only a change is.
    let mut last_wait = String::new();
    let mut waiting = |why: String| {
        if why != last_wait {
            info!("Waiting: {why}");
            last_wait = why;
        }
    };

    let mut state = State::Detached;
    loop {
        let mut pause = reconnect;
        state = match state {
            State::Detached => match Client::connect(settings.port, site) {
                Ok(client) => {
                    info!("Attached to {}", client.frame_url());
                    pause = Duration::ZERO;
                    State::Attached(client)
                }
                Err(why) => {
                    waiting(why);
                    State::Detached
                }
            },
            State::Attached(mut client) => {
                match client.evaluate(&payload.install(&layout::load(dir))) {
                    Ok(answer) if answer.starts_with("installed") => {
                        info!("Old HUD {answer}");
                        pause = heartbeat;
                        State::Installed(client)
                    }
                    // The frame is there but its document is not built yet. That is a wait, not
                    // a failure.
                    Ok(answer) => {
                        waiting(format!("the interface document is not ready ({answer})"));
                        State::Attached(client)
                    }
                    Err(why) => {
                        warning!("Could not install the old HUD: {why}");
                        State::Detached
                    }
                }
            }
            State::Installed(mut client) => match client.evaluate(payload::PROBE) {
                Ok(answer) if answer.starts_with("ok") => {
                    // The layout editor moved something. Empty is a Reset, and is kept too.
                    if let Some(text) = answer.strip_prefix("ok\n") {
                        layout::save(dir, text);
                    }
                    pause = heartbeat;
                    State::Installed(client)
                }
                Ok(_) => {
                    info!("The old HUD is no longer on the page; reinstalling");
                    pause = Duration::ZERO;
                    State::Attached(client)
                }
                // Usually the document was replaced: a reconnect, a resource restart. The private
                // world went with it.
                Err(why) => {
                    info!("Lost the interface ({why}); reattaching");
                    pause = Duration::ZERO;
                    State::Detached
                }
            },
        };
        thread::sleep(pause);
    }
}
