//! Local Linux host collectors. Phase 1 provides uptime and boot identity;
//! Phase 3 adds CPU, memory, storage, network and pressure collectors.

pub mod gateway;
pub mod host;
pub mod uptime;

use std::path::Path;

/// Read a small proc/sys file with a hard size limit.
pub(crate) fn read_small(path: &Path, limit: u64) -> std::io::Result<String> {
    use std::io::Read;
    let f = std::fs::File::open(path)?;
    let mut s = String::new();
    f.take(limit).read_to_string(&mut s)?;
    Ok(s)
}

/// Kernel hostname, used as a non-secret host identity label.
pub fn hostname(proc_root: &Path) -> Option<String> {
    read_small(&proc_root.join("sys/kernel/hostname"), 256)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
