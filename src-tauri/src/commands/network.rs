use super::*;

#[tauri::command]
pub async fn tor_detect() -> Option<String> {
    crate::tor::detect().await
}

#[tauri::command]
pub async fn tor_check(proxy: String) -> R<crate::tor::TorCheck> {
    crate::tor::check(&proxy).await.map_err(anyhow_err)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsPresetView {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) servers: String,
    pub(super) note: &'static str,
}

#[tauri::command]
pub fn dns_presets() -> Vec<DnsPresetView> {
    crate::net::DNS_PRESETS
        .iter()
        .map(|p| DnsPresetView {
            id: p.id,
            name: p.name,
            servers: p.servers.join(", "),
            note: p.note,
        })
        .collect()
}

#[tauri::command]
pub async fn dns_test(targets: Vec<crate::net::DnsTestTarget>) -> Vec<crate::net::DnsTestResult> {
    crate::net::test_dns(targets).await
}

#[tauri::command]
pub async fn proxy_test(settings: Settings) -> R<crate::net::ProxyCheck> {
    let client = crate::manager::build_engine_client(&settings.normalized());
    crate::net::test_proxy(client).await.map_err(anyhow_err)
}

#[tauri::command]
pub fn qr_svg(text: String) -> R<String> {
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(180, 180)
        .quiet_zone(true)
        .build())
}

#[tauri::command]
pub fn network_adapters() -> Vec<crate::net::Adapter> {
    crate::net::adapters()
}

#[tauri::command]
pub fn remote_status() -> crate::remote::RemoteStatus {
    crate::remote::status()
}

#[tauri::command]
pub fn remote_new_password() -> String {
    const CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let a = uuid::Uuid::new_v4().as_u128();
    let b = uuid::Uuid::new_v4().as_u128();
    (0..14)
        .map(|i| {
            let n = if i < 7 {
                a >> (i * 16)
            } else {
                b >> ((i - 7) * 16)
            };
            CHARS[(n % CHARS.len() as u128) as usize] as char
        })
        .collect()
}

#[tauri::command]
pub async fn login_test(mgr: Mgr<'_>, login: crate::settings::SiteLogin) -> R<u16> {
    mgr.test_login(login).await.map_err(anyhow_err)
}
