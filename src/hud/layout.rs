//! Disk-backed .uid.xml compilation and throttled modification checks for UI hot-reload.

use std::fs::{metadata, read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use nams_sdk::tracing::warn;
use nams_sdk::ui::uid::UidFile;

use crate::storage::mod_dir;

const POLL_INTERVAL_MS: u64 = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LayoutStamp {
    modified: SystemTime,
    len: u64,
}

pub(crate) fn poll_due(last_check_ms: &AtomicU64) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    if now.saturating_sub(last_check_ms.load(Ordering::Relaxed)) < POLL_INTERVAL_MS {
        return false;
    }
    last_check_ms.store(now, Ordering::Relaxed);
    true
}

pub(crate) fn ui_layout_stamp(filename: &str) -> Option<LayoutStamp> {
    let meta = metadata(mod_dir().join("ui").join(filename)).ok()?;
    Some(LayoutStamp {
        modified: meta.modified().ok()?,
        len: meta.len(),
    })
}

pub(crate) fn load_ui_layout(filename: &str) -> Option<(Vec<u8>, Option<LayoutStamp>)> {
    let path = mod_dir().join("ui").join(filename);
    let stamp = ui_layout_stamp(filename);
    let raw = match read(&path) {
        Ok(bytes) => bytes,
        Err(err) => {
            warn!("score_fight failed to read {}: {err}", path.display());
            return None;
        }
    };
    match UidFile::open_any(&raw).and_then(|file| file.build().map_err(Into::into)) {
        Ok(bytes) => Some((bytes, stamp)),
        Err(err) => {
            warn!("score_fight failed to build {}: {err}", path.display());
            None
        }
    }
}
