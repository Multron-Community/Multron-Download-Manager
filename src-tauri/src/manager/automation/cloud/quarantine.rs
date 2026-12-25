use super::*;

pub(in crate::manager::automation) fn to_quarantine(
    findings: &[CloudFinding],
    download: &str,
    suspicious: bool,
) -> Vec<(PathBuf, String, String)> {
    let mut out: Vec<(PathBuf, String, String)> = Vec::new();
    for f in findings.iter().filter(|f| {
        f.download == download
            && (f.verdict == "malicious" || (suspicious && f.verdict == "suspicious"))
    }) {
        let path = PathBuf::from(&f.path);
        if out.iter().any(|(p, ..)| *p == path) {
            continue;
        }
        let detail = match f.name.split_once(crate::scan_inside::BETWEEN) {
            Some((_, inner)) => format!("{inner}: {}", f.detail),
            None => f.detail.clone(),
        };
        out.push((path, detail, f.sha256.clone()));
    }
    out.retain(|(p, ..)| p.is_file());
    out
}

pub(in crate::manager::automation) fn threat_source(
    path: &std::path::Path,
    verdict: &crate::cloudscan::FileVerdict,
    (url, page): &(String, Option<String>),
) -> crate::cloudscan::SourceReport {
    crate::cloudscan::SourceReport {
        sha256: verdict.sha256.clone(),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        verdict: verdict.verdict.clone(),
        url: url.clone(),
        page: page.clone(),
    }
}

pub(in crate::manager::automation) fn send_threat_sources(
    threats: Vec<crate::cloudscan::SourceReport>,
) {
    if threats.is_empty() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let sent = crate::cloudscan::report_sources(threats).await;
        if sent > 0 {
            tracing::info!("sent the download address of {sent} threat(s) to Multron Cloud");
        }
    });
}

impl Manager {
    pub fn quarantine_restore(self: &Arc<Self>, item: u64) -> Result<()> {
        let restored = self.protection.restore(item)?;
        if !self.protection.in_quarantine(&restored.download) {
            self.with_entry(&restored.download, |e| e.rec.quarantined = false);
            self.save_soon();
        }
        Ok(())
    }

    pub fn quarantine_delete(self: &Arc<Self>, item: u64) -> Result<()> {
        let deleted = self.protection.delete(item)?;
        if !self.protection.in_quarantine(&deleted.download) {
            self.with_entry(&deleted.download, |e| e.rec.quarantined = false);
            self.save_soon();
        }
        Ok(())
    }

    pub(in crate::manager::automation) fn quarantine_found(
        &self,
        report: &str,
        download: &str,
        suspicious: bool,
    ) -> usize {
        let findings = self
            .cloud_reports
            .lock()
            .get(report)
            .map(|r| r.findings.clone())
            .unwrap_or_default();
        let targets = to_quarantine(&findings, download, suspicious);
        let moved = self.protection.quarantine_files(download, &targets);
        if moved > 0 {
            self.with_entry(download, |e| e.rec.quarantined = true);
        }
        moved
    }
}
