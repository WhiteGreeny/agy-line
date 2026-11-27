//! Incremental O(1) cost ledger (`cost/summary.json`) recording strictly positive
//! official billing deltas while never polluting daily/weekly ledgers with local estimates.

use crate::platform::AgyPaths;
use crate::runtime::io::{atomic_write_bytes, read_bounded_file};
use agy_line_core::state::{CostSummaryContext, RawPayload};
use chrono::{Datelike, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SessionCostRecord {
    billed_total_usd: f64,
    updated_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CostSummaryLedger {
    pub day_key: String,
    pub today_usd: f64,
    pub week_key: String,
    pub week_usd: f64,
    #[serde(default)]
    pub by_day: BTreeMap<String, f64>,
}

fn date_keys(now_ms: i64) -> (String, String) {
    let dt = Utc
        .timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(Utc::now);
    let day = dt.format("%Y-%m-%d").to_string();
    let iso = dt.iso_week();
    let week = format!("{:04}-W{:02}", iso.year(), iso.week());
    (day, week)
}

/// Updates the session ledger & O(1) rolling `summary.json` when official cost increases,
/// then returns today/week totals.
pub fn sync_and_read_summary(
    raw: &RawPayload,
    paths: &AgyPaths,
    now_ms: i64,
    allow_write: bool,
) -> Option<CostSummaryContext> {
    let cost_dir = paths.data_dir.join("cost");
    let summary_path = cost_dir.join("summary.json");
    let (day_key, week_key) = date_keys(now_ms);

    let mut summary = read_bounded_file(&summary_path, 256 * 1024)
        .ok()
        .and_then(|(b, _)| serde_json::from_slice::<CostSummaryLedger>(&b).ok())
        .unwrap_or_default();

    let mut summary_dirty = false;
    if summary.day_key != day_key {
        summary.day_key = day_key.clone();
        summary.today_usd = 0.0;
        summary_dirty = true;
    }
    if summary.week_key != week_key {
        summary.week_key = week_key.clone();
        summary.week_usd = 0.0;
        summary_dirty = true;
    }

    if allow_write
        && let Some(cost_obj) = raw.cost.as_ref()
        && cost_obj.estimated != Some(true)
        && let Some(official_usd) = cost_obj.total_usd.filter(|v| v.is_finite() && *v > 0.0)
        && let Some(conv_id) = raw
            .primary_id()
            .and_then(|s| uuid::Uuid::parse_str(s.trim()).ok())
            .map(|u| u.to_string())
    {
        let sess_path = cost_dir.join("sessions").join(format!("{conv_id}.json"));
        let mut sess = read_bounded_file(&sess_path, 32 * 1024)
            .ok()
            .and_then(|(b, _)| serde_json::from_slice::<SessionCostRecord>(&b).ok())
            .unwrap_or_default();

        let delta = official_usd - sess.billed_total_usd;
        if delta > 1e-9 {
            sess.billed_total_usd = official_usd;
            sess.updated_ms = now_ms;
            if let Ok(bytes) = serde_json::to_vec(&sess) {
                let _ = atomic_write_bytes(&sess_path, &bytes);
            }
            summary.today_usd += delta;
            summary.week_usd += delta;
            *summary.by_day.entry(day_key).or_insert(0.0) += delta;
            // Keep rolling 60 days max so summary.json stays O(1) bounded forever.
            while summary.by_day.len() > 60 {
                if let Some(oldest) = summary.by_day.keys().next().cloned() {
                    summary.by_day.remove(&oldest);
                } else {
                    break;
                }
            }
            summary_dirty = true;
        }
    }

    if allow_write
        && summary_dirty
        && let Ok(bytes) = serde_json::to_vec_pretty(&summary)
    {
        let _ = atomic_write_bytes(&summary_path, &bytes);
    }

    Some(CostSummaryContext {
        today_usd: summary.today_usd,
        week_usd: summary.week_usd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use agy_line_core::state::RawCost;

    #[test]
    fn estimated_cost_never_pollutes_ledger_and_positive_deltas_book_once() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AgyPaths::from_home(dir.path().to_path_buf());
        let now = 1_795_700_000_000i64;
        let cid = "7c029633-5853-4de8-9796-87f8332bbd85".to_string();

        // Estimated cost must NOT enter summary.json.
        let est_raw = RawPayload {
            conversation_id: Some(cid.clone()),
            cost: Some(RawCost {
                total_usd: Some(9.99),
                estimated: Some(true),
            }),
            ..Default::default()
        };
        let s1 = sync_and_read_summary(&est_raw, &paths, now, true).unwrap();
        assert!((s1.today_usd - 0.0).abs() < 1e-9);

        // Official cost books positive delta.
        let off1 = RawPayload {
            conversation_id: Some(cid.clone()),
            cost: Some(RawCost {
                total_usd: Some(1.50),
                estimated: Some(false),
            }),
            ..Default::default()
        };
        let s2 = sync_and_read_summary(&off1, &paths, now, true).unwrap();
        assert!((s2.today_usd - 1.50).abs() < 1e-9);

        // Lower or identical value never subtracts or double-counts; higher books delta only.
        let off2 = RawPayload {
            conversation_id: Some(cid),
            cost: Some(RawCost {
                total_usd: Some(2.25),
                estimated: None,
            }),
            ..Default::default()
        };
        let s3 = sync_and_read_summary(&off2, &paths, now, true).unwrap();
        assert!((s3.today_usd - 2.25).abs() < 1e-9);
    }
}
