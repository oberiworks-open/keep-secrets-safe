//! Locks the store when the desktop says to: the screen locks, the machine
//! goes to sleep, or it is shutting down. The agent runs these watchers
//! beside its timer, so whichever comes first wins.
//!
//! Signals listened for, each on its own thread and bus connection:
//!
//! - system bus, logind: `Manager.PrepareForSleep(true)`,
//!   `Manager.PrepareForShutdown(true)` and `Session.Lock` (what
//!   `loginctl lock-session` and most lock screens send);
//! - session bus: `org.gnome.ScreenSaver.ActiveChanged(true)` (GNOME's
//!   lock screen) and `org.freedesktop.ScreenSaver.ActiveChanged(true)`
//!   (KDE, Cinnamon, and others).
//!
//! A bus that is not there (an ssh session has no session bus) is skipped:
//! the timer still locks the store.

use std::sync::Arc;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::MatchRule;

#[derive(Clone, Copy)]
enum Bus {
    System,
    Session,
}

/// One signal to watch for: `bus`, the `interface` and `member`, and
/// whether it only counts when its boolean argument is true.
struct Watch {
    bus: Bus,
    interface: &'static str,
    member: &'static str,
    bool_arg: bool,
}

const WATCHES: &[Watch] = &[
    Watch {
        bus: Bus::System,
        interface: "org.freedesktop.login1.Manager",
        member: "PrepareForSleep",
        bool_arg: true,
    },
    Watch {
        bus: Bus::System,
        interface: "org.freedesktop.login1.Manager",
        member: "PrepareForShutdown",
        bool_arg: true,
    },
    Watch {
        bus: Bus::System,
        interface: "org.freedesktop.login1.Session",
        member: "Lock",
        bool_arg: false,
    },
    Watch {
        bus: Bus::Session,
        interface: "org.gnome.ScreenSaver",
        member: "ActiveChanged",
        bool_arg: true,
    },
    Watch {
        bus: Bus::Session,
        interface: "org.freedesktop.ScreenSaver",
        member: "ActiveChanged",
        bool_arg: true,
    },
];

/// Starts a thread per watch; `on_lock` runs when any of them fires.
pub fn spawn(on_lock: Arc<dyn Fn() + Send + Sync>) {
    for watch in WATCHES {
        let on_lock = on_lock.clone();
        std::thread::spawn(move || {
            let _ = run(watch, &*on_lock);
        });
    }
}

fn run(watch: &Watch, on_lock: &dyn Fn()) -> zbus::Result<()> {
    let connection = match watch.bus {
        Bus::System => Connection::system()?,
        Bus::Session => Connection::session()?,
    };
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(watch.interface)?
        .member(watch.member)?
        .build();
    for message in MessageIterator::for_match_rule(rule, &connection, None)? {
        let message = message?;
        if !watch.bool_arg || message.body().deserialize::<bool>().unwrap_or(false) {
            on_lock();
        }
    }
    Ok(())
}
