//! Cross-process quota snapshot sync with manualOnly external path safeguards.

use crate::platform::{AgyPaths, has_parent_traversal};
use crate::runtime::io::{atomic_write_bytes, read_bounded_file};
use agy_line_core::AgyLineConfig;
use agy_line_core::state::{RawPayload, RawQuotaBucket};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const QUOTA_SNAPSHOT_TTL_MS: i64 = 15 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct QuotaSnapshotFile {
    updated_ms: i64,
    quota: BTreeMap<String, RawQuotaBucket>,
}

pub fn sync_quota(
    raw: &RawPayload,
    cfg: &AgyLineConfig,
    paths: &AgyPaths,
    now_ms: i64,
) -> Option<BTreeMap<String, RawQuotaBucket>> {
    let snapshot_path = paths.data_dir.join("quota-snapshot.json");

    if let Some(ref q) = raw.quota
        && !q.is_empty()
    {
        let snap = QuotaSnapshotFile {
            updated_ms: now_ms,
            quota: q.clone(),
        };
        if let Ok(bytes) = serde_json::to_vec(&snap) {
            let _ = atomic_write_bytes(&snapshot_path, &bytes);
            if let Some(ext_write) = cfg.widgets.external_usage_write_path.as_deref() {
                let p = Path::new(ext_write);
                if p.is_absolute() && !has_parent_traversal(p) {
                    let _ = atomic_write_bytes(p, &bytes);
                }
            }
        }
        return Some(q.clone());
    }

    if let Some(ext_read) = cfg.widgets.external_usage_path.as_deref() {
        let p = Path::new(ext_read);
        if p.is_absolute()
            && !has_parent_traversal(p)
            && let Ok((bytes, _)) = read_bounded_file(p, 128 * 1024)
            && let Ok(snap) = serde_json::from_slice::<QuotaSnapshotFile>(&bytes)
            && now_ms.saturating_sub(snap.updated_ms) <= QUOTA_SNAPSHOT_TTL_MS
        {
            return Some(snap.quota);
        }
    }

    if let Ok((bytes, _)) = read_bounded_file(&snapshot_path, 128 * 1024)
        && let Ok(snap) = serde_json::from_slice::<QuotaSnapshotFile>(&bytes)
        && now_ms.saturating_sub(snap.updated_ms) <= QUOTA_SNAPSHOT_TTL_MS
    {
        return Some(snap.quota);
    }

    None
}
