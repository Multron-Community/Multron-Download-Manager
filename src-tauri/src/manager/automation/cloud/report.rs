use super::*;

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudFinding {
    pub download: String,
    pub path: String,
    pub name: String,
    pub verdict: String,
    pub detail: String,
    pub route: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudReport {
    pub id: String,
    pub name: String,
    pub running: bool,
    pub stopped: bool,
    pub total: usize,
    pub done: usize,
    pub current: Option<String>,
    pub clean: usize,
    pub threats: usize,
    pub suspicious: usize,
    pub unknown: usize,
    pub not_checked: usize,
    pub findings: Vec<CloudFinding>,
    pub summary: Option<String>,
    pub state: String,
    pub ids: Vec<String>,
    pub stage: String,
    pub stage_sent: u64,
    pub stage_total: u64,
    pub started_ms: i64,
    pub finished_ms: i64,
    pub known: usize,
    pub uploaded: usize,
    pub uploaded_bytes: u64,
    pub recent: Vec<CloudFinding>,
}

pub(in crate::manager::automation) const RECENT_FILES: usize = 20_000;
pub(in crate::manager::automation) const LIVE_FILES: usize = 300;
pub(in crate::manager::automation) const OTHER_FINDINGS: usize = 200;
pub(in crate::manager::automation) const EMIT_EVERY: Duration = Duration::from_millis(120);
pub const ALL_REPORT: &str = "all";

impl CloudReport {
    pub fn add(
        &mut self,
        download: &str,
        shown: String,
        path: &Path,
        v: &crate::cloudscan::FileVerdict,
    ) {
        let alarming = v.is_threat();
        self.done += 1;
        self.stage.clear();
        self.stage_sent = 0;
        self.stage_total = 0;
        match v.route {
            "hash" => self.known += 1,
            "upload" => {
                self.uploaded += 1;
                self.uploaded_bytes += v.uploaded;
            }
            _ => {}
        }
        let row = CloudFinding {
            download: download.to_string(),
            path: path.to_string_lossy().into_owned(),
            name: shown.clone(),
            verdict: v.verdict.clone(),
            detail: v.detail.clone(),
            route: v.route.to_string(),
            size: v.size,
            sha256: v.sha256.clone(),
        };
        self.recent.push(row.clone());
        if self.recent.len() > RECENT_FILES + 1000 {
            self.recent.drain(..1000);
        }
        match v.verdict.as_str() {
            "clean" | "possible_clean" => self.clean += 1,
            "unknown" => self.unknown += 1,
            "malicious" => self.threats += 1,
            "suspicious" => self.suspicious += 1,
            _ => self.not_checked += 1,
        }
        if alarming
            || (self.findings.len() < OTHER_FINDINGS
                && !matches!(v.verdict.as_str(), "clean" | "possible_clean" | "unknown"))
        {
            self.findings.push(row);
        }
    }

    pub(in crate::manager::automation) fn live(&self) -> Self {
        let skip = self.recent.len().saturating_sub(LIVE_FILES);
        Self {
            recent: self.recent[skip..].to_vec(),
            findings: self.findings.clone(),
            name: self.name.clone(),
            id: self.id.clone(),
            current: self.current.clone(),
            summary: self.summary.clone(),
            state: self.state.clone(),
            ids: self.ids.clone(),
            stage: self.stage.clone(),
            ..*self
        }
    }

    pub fn stage(&mut self, stage: crate::cloudscan::Stage) {
        use crate::cloudscan::Stage;
        let (name, sent, total) = match stage {
            Stage::Unpacking { done, total } => ("unpacking", done as u64, total as u64),
            Stage::Hashing { done, total } => ("hashing", done as u64, total as u64),
            Stage::Checking { count } => ("checking", 0, count as u64),
            Stage::Waiting { count } => ("waiting", 0, count as u64),
            Stage::Uploading { sent, total } => ("uploading", sent, total),
            Stage::Analyzing => ("analyzing", 0, 0),
            Stage::Reconnecting => ("reconnecting", 0, 0),
        };
        self.stage = name.into();
        self.stage_sent = sent;
        self.stage_total = total;
    }
}

pub(in crate::manager::automation) const KEPT_RESULTS: &[&str] = &[
    "clean",
    "unknown",
    "partial",
    "threat",
    "suspicious",
    "locked",
];

pub(in crate::manager::automation) fn unfinished_word(state: &str) -> &'static str {
    match state {
        "partial" => "partly_scanned",
        "error" => "scan_not_finished",
        _ => "not_scanned",
    }
}

pub(crate) fn begin_cloud(rec: &mut DownloadRecord) {
    if rec.cloud_state != "scanning" {
        rec.cloud_before = Some((rec.cloud_state.clone(), rec.cloud_detail.clone()));
    }
    rec.cloud_state = "scanning".into();
    rec.cloud_detail = None;
}

pub(crate) fn end_cloud(rec: &mut DownloadRecord, result: Option<(&str, String)>) {
    let before = rec.cloud_before.take();
    let failed = result.as_ref().is_none_or(|(state, _)| *state == "error");
    if failed {
        if let Some((state, detail)) = before.filter(|(s, _)| KEPT_RESULTS.contains(&s.as_str())) {
            rec.cloud_state = state;
            rec.cloud_detail = detail;
            return;
        }
    }
    match result {
        Some((state, detail)) => {
            rec.cloud_state = state.into();
            rec.cloud_detail = Some(detail);
            rec.cloud_scanned_at = Some(now_ms());
        }
        None => {
            rec.cloud_state.clear();
            rec.cloud_detail = None;
        }
    }
}

impl Manager {
    pub(in crate::manager::automation) fn emit_cloud(&self, id: &str) {
        use tauri::Emitter;
        let report =
            self.cloud_reports
                .lock()
                .get(id)
                .map(|r| if r.running { r.live() } else { r.clone() });
        if let Some(r) = report {
            let _ = self.app.emit(super::EVT_CLOUD, r);
        }
    }

    pub(in crate::manager::automation) fn emit_cloud_while(
        self: &Arc<Self>,
        id: &str,
    ) -> Arc<AtomicBool> {
        let changed = Arc::new(AtomicBool::new(false));
        let (this, id, dirty) = (self.clone(), id.to_string(), Arc::downgrade(&changed));
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(EMIT_EVERY).await;
                let Some(dirty) = dirty.upgrade() else {
                    return;
                };
                if dirty.swap(false, Ordering::Relaxed) {
                    this.emit_cloud(&id);
                }
            }
        });
        changed
    }

    pub fn cloud_report(&self, id: &str) -> Option<CloudReport> {
        self.cloud_reports.lock().get(id).cloned()
    }
}
