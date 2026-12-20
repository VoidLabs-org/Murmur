//! Captures what the services log.
//!
//! It covers the whole process, so a test that uses it must be alone in its file.

use std::{
    io::{self, Write},
    mem,
    sync::Mutex,
};

use murmur_common::telemetry;

static LOGS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Capture;

impl Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        LOGS.lock().expect("no writer panics").write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Starts capturing, as JSON. `directives` is a value for `RUST_LOG`.
pub fn capture(directives: &str) {
    telemetry::init_with(directives, true, || Capture);
}

/// Returns everything logged since the last call.
pub fn take() -> String {
    let logs = mem::take(&mut *LOGS.lock().expect("no writer panics"));
    String::from_utf8(logs).expect("logs are text")
}
