//! Threads with a name, as a crash report, a debugger and the system's tools
//! show them.

/// Has `work` done on a thread of its own called `name`. Where the system
/// has no thread to give, that's said in the log and `work` isn't done:
/// whether it's to be.
pub fn on_its_own(name: &str, work: impl FnOnce() + Send + 'static) -> bool {
    let started = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(work);
    if let Err(error) = &started {
        tracing::warn!(%error, "could not start the thread {name}");
    }
    started.is_ok()
}

#[cfg(test)]
mod tests {
    use super::on_its_own;

    #[test]
    fn a_thread_goes_by_its_name() {
        let (said, name) = std::sync::mpsc::channel();
        assert!(on_its_own("backcord-test", move || {
            let name = std::thread::current().name().map(str::to_owned);
            said.send(name).unwrap();
        }));
        assert_eq!(name.recv().unwrap().as_deref(), Some("backcord-test"));
    }
}
