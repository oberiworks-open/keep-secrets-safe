//! Locks the store when the desktop says to: the screen locks, the machine
//! goes to sleep, or it is shutting down. The agent runs these watchers
//! beside its timer, so whichever comes first wins.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::spawn;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::spawn;
