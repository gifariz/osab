//! The handler only sets the shared request. Saving and stopping belong to the run.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, OnceLock,
};

static REQUEST: OnceLock<Arc<AtomicBool>> = OnceLock::new();

fn request() {
    if let Some(stop) = REQUEST.get() {
        stop.store(true, Ordering::Release);
    }
}

#[cfg(windows)]
fn install() -> bool {
    unsafe extern "system" fn handler(event: u32) -> i32 {
        if event != 0 {
            return 0;
        }
        request();
        1
    }
    #[link(name = "Kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(callback: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
    }
    // The callback and its request live until this command exits.
    unsafe { SetConsoleCtrlHandler(handler, 1) != 0 }
}

#[cfg(unix)]
fn install() -> bool {
    extern "C" fn handler(_: i32) {
        request();
    }
    unsafe extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }
    // SIGINT, with a process-lifetime function and no allocation in the handler.
    unsafe { signal(2, handler) != usize::MAX }
}

#[cfg(not(any(windows, unix)))]
fn install() -> bool {
    false
}

pub(super) fn listen(options: &mut osab_solver::RunOptions) -> Result<(), String> {
    options.stop = REQUEST.get_or_init(|| options.stop.clone()).clone();
    options.stop.store(false, Ordering::Release);
    if install() {
        Ok(())
    } else {
        Err(format!(
            "Ctrl-C handler: {}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn interrupt_reaches_the_worker_options() {
        let options = osab_solver::RunOptions::default();
        super::REQUEST.set(options.stop.clone()).unwrap();
        let worker = options.clone();
        assert!(!worker.stop_requested());
        super::request();
        assert!(worker.stop_requested());
        assert!(!osab_solver::RunOptions::default().stop_requested());
    }
}
