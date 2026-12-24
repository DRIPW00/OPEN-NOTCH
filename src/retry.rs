//! Waiting for a part of Windows that isn't there yet, as right after signing in.

use std::time::Duration;

/// The pause after the `n`th failed try, from 0: 2 s, doubling to a minute.
fn pause(n: u32) -> Duration {
    Duration::from_secs((2u64 << n.min(5)).min(60))
}

/// Try until it works. For a thread that has nothing else to do.
pub(crate) fn until_ready<T>(mut get: impl FnMut() -> Option<T>) -> T {
    let mut n = 0;
    loop {
        if let Some(got) = get() {
            return got;
        }
        std::thread::sleep(pause(n));
        n += 1;
    }
}

#[cfg(test)]
#[path = "tests/retry.rs"]
mod tests;
