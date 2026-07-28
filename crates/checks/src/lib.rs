//! Sentinel checks: the check trait, results, and implementations.
//!
//! A check probes one property of a Zcash endpoint (lightwalletd / Zaino /
//! node RPC) or wallet build. Checks never handle key material and never
//! send funds. Endpoint checks are read-only and low-volume.

pub mod endpoint;
pub mod grpc;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Status {
    Pass,
    Warn,
    Fail,
    /// The check could not run (missing prerequisite, unreachable, etc.).
    Skip,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckResult {
    /// Stable machine id, e.g. "endpoint.tls".
    pub id: &'static str,
    /// Human title, e.g. "TLS handshake".
    pub title: &'static str,
    pub status: Status,
    /// One-line detail shown next to the status.
    pub detail: String,
}

impl CheckResult {
    pub fn pass(id: &'static str, title: &'static str, detail: impl Into<String>) -> Self {
        Self { id, title, status: Status::Pass, detail: detail.into() }
    }
    pub fn warn(id: &'static str, title: &'static str, detail: impl Into<String>) -> Self {
        Self { id, title, status: Status::Warn, detail: detail.into() }
    }
    pub fn fail(id: &'static str, title: &'static str, detail: impl Into<String>) -> Self {
        Self { id, title, status: Status::Fail, detail: detail.into() }
    }
    pub fn skip(id: &'static str, title: &'static str, detail: impl Into<String>) -> Self {
        Self { id, title, status: Status::Skip, detail: detail.into() }
    }
}

/// A full run against one target.
#[derive(Debug, Serialize)]
pub struct Report {
    pub target: String,
    /// RFC 3339 timestamp of the run.
    pub ran_at: String,
    pub results: Vec<CheckResult>,
}

impl Report {
    /// Readiness percentage: PASS / (PASS + WARN + FAIL). Skips excluded.
    pub fn readiness_pct(&self) -> u32 {
        let counted: Vec<_> = self
            .results
            .iter()
            .filter(|r| r.status != Status::Skip)
            .collect();
        if counted.is_empty() {
            return 0;
        }
        let pass = counted.iter().filter(|r| r.status == Status::Pass).count();
        (pass * 100 / counted.len()) as u32
    }

    pub fn has_failures(&self) -> bool {
        self.results.iter().any(|r| r.status == Status::Fail)
    }
}
