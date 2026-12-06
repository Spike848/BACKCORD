//! Custom plug-ins' view of Discord: each gateway event as it came, handed
//! to the hook BACKCORD's plug-in host sets while a plug-in listens.

use std::sync::{
    Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};

/// What hears each gateway event: its name, as `MESSAGE_CREATE`, and data.
pub type Hook = Box<dyn Fn(&str, &serde_json::Value) + Send + Sync>;

static HOOK: RwLock<Option<Hook>> = RwLock::new(None);
static ON: AtomicBool = AtomicBool::new(false);
static ME: Mutex<String> = Mutex::new(String::new());

/// Sets what hears the gateway's events, or none.
pub fn set(hook: Option<Hook>) {
    ON.store(hook.is_some(), Ordering::Relaxed);
    *HOOK
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = hook;
}

/// A gateway event, for the hook if there is one.
pub fn push(name: &str, data: &serde_json::Value) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    if let Some(hook) = HOOK
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
    {
        hook(name, data);
    }
}

/// Notes this account's user id, as the session knows it.
pub fn set_me(me: &str) {
    let mut kept = ME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if *kept != me {
        me.clone_into(&mut kept);
    }
}

/// This account's user id; empty before it connected.
pub fn me() -> String {
    ME.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}
