//! Single-instance guard (a locked file in the temp folder). Keep the returned value alive for
//! the app's lifetime: the lock goes away with the file handle, also when the app crashes.

use std::fs::{File, OpenOptions, TryLockError};

pub struct SingleInstance(#[allow(dead_code)] Option<File>);

/// `None` when another instance already holds the lock.
pub fn acquire(name: &str) -> Option<SingleInstance> {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let uid = unsafe { libc::getuid() };
    let path = std::env::temp_dir().join(format!("{safe}-{uid}.lock"));
    // A lock file that can't be created must not keep the app from starting.
    let Ok(file) = OpenOptions::new().create(true).truncate(false).write(true).open(path) else {
        return Some(SingleInstance(None));
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => None,
        _ => Some(SingleInstance(Some(file))),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn second_instance_is_refused() {
        let name = format!("sols-instance-test-{}", std::process::id());
        let first = super::acquire(&name);
        assert!(first.is_some());
        assert!(super::acquire(&name).is_none());
        drop(first);
        assert!(super::acquire(&name).is_some());
    }
}
