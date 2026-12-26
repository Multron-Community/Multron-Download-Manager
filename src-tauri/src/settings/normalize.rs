use super::*;

pub const SETTINGS_VERSION: u32 = 9;
pub(super) const QUIET_EFFECTS: [&str; 7] = [
    "accents",
    "aurora",
    "fill",
    "live",
    "progress",
    "spotlight",
    "state",
];

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut s = crate::util::read_fields_or_keep::<Settings>(path).unwrap_or_default();
        for l in &mut s.site_logins {
            if l.password.starts_with(crate::secret::PREFIX) {
                l.password = crate::secret::unprotect(&l.password).unwrap_or_default();
            }
        }
        for secret in [&mut s.proxy_password, &mut s.remote_password] {
            if secret.starts_with(crate::secret::PREFIX) {
                *secret = crate::secret::unprotect(secret).unwrap_or_default();
            }
        }
        if s.virustotal_key.is_empty() && !s.virustotal_key_protected.is_empty() {
            s.virustotal_key =
                crate::secret::unprotect(&s.virustotal_key_protected).unwrap_or_default();
        }
        s.virustotal_key_protected.clear();
        if s.cloud_scan_accepted && s.cloud_agreement < crate::cloudscan::AGREEMENT {
            s.cloud_scan_accepted = false;
        }
        s.normalized()
    }

    pub(super) fn for_disk(&self) -> Self {
        let mut s = self.clone();
        for l in &mut s.site_logins {
            if !l.password.is_empty() {
                if let Some(sealed) = crate::secret::protect(&l.password) {
                    l.password = sealed;
                }
            }
        }
        for secret in [&mut s.proxy_password, &mut s.remote_password] {
            if !secret.is_empty() {
                if let Some(sealed) = crate::secret::protect(secret) {
                    *secret = sealed;
                }
            }
        }
        s.virustotal_key_protected.clear();
        if !s.virustotal_key.is_empty() {
            if let Some(sealed) = crate::secret::protect(&s.virustotal_key) {
                s.virustotal_key_protected = sealed;
                s.virustotal_key.clear();
            }
        }
        s
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::util::write_safely(path, &serde_json::to_vec_pretty(&self.for_disk())?)?;
        Ok(())
    }

    pub fn normalized(mut self) -> Self {
        if !matches!(
            self.torrent_encryption.as_str(),
            "allow" | "require" | "off"
        ) {
            self.torrent_encryption = "allow".into();
        }
        if self.torrent_tracker_port == 0 {
            self.torrent_tracker_port = 9000;
        }
        if self.torrent_ssl_port == 0 {
            self.torrent_ssl_port = 22156;
        }
        self.torrent_stun = self.torrent_stun.trim().to_string();
        self.torrent_i2p_host = self.torrent_i2p_host.trim().to_string();
        if self.torrent_i2p_host.is_empty() {
            self.torrent_i2p_host = "127.0.0.1".into();
        }
        if self.torrent_i2p_port == 0 {
            self.torrent_i2p_port = 7656;
        }
        self.torrent_i2p_tunnels_in = self.torrent_i2p_tunnels_in.clamp(1, 16);
        self.torrent_i2p_tunnels_out = self.torrent_i2p_tunnels_out.clamp(1, 16);
        self.torrent_i2p_hops_in = self.torrent_i2p_hops_in.min(7);
        self.torrent_i2p_hops_out = self.torrent_i2p_hops_out.min(7);
        let mut banned: Vec<String> = Vec::new();
        for ip in self.torrent_banned_peers.iter().filter_map(|p| ban_ip(p)) {
            let ip = ip.to_string();
            if !banned.contains(&ip) {
                banned.push(ip);
            }
        }
        self.torrent_banned_peers = banned;
        if !matches!(
            self.draw_quality.as_str(),
            "auto" | "full" | "balanced" | "light" | "custom"
        ) {
            self.draw_quality = "auto".into();
        }
        self.draw_custom_off
            .retain(|p| matches!(p.as_str(), "blur" | "rows" | "controls" | "idle" | "glow"));
        self.draw_custom_off.sort();
        self.draw_custom_off.dedup();
        self.display = self.display.normalized();
        if self.cloud_scan_accepted {
            self.cloud_agreement = crate::cloudscan::AGREEMENT;
        }
        self.shred_passes = self.shred_passes.min(crate::shred::MAX_PASSES);
        if !matches!(
            self.archive_after_extract.as_str(),
            "keep" | "recycle" | "delete" | "shred"
        ) {
            self.archive_after_extract = if self.extract_delete_archives {
                "delete"
            } else {
                "keep"
            }
            .into();
        }
        self.extract_delete_archives = self.archive_after_extract != "keep";
        if !["auto", "exact"].contains(&self.accent_contrast.as_str()) {
            self.accent_contrast = "auto".into();
        }
        let button = self.button_color.trim().to_ascii_lowercase();
        self.button_color = if button.len() == 7
            && button.starts_with('#')
            && button[1..].chars().all(|c| c.is_ascii_hexdigit())
        {
            button
        } else {
            String::new()
        };
        let text = self.accent_text.trim().to_ascii_lowercase();
        self.accent_text = if text.len() == 7
            && text.starts_with('#')
            && text[1..].chars().all(|c| c.is_ascii_hexdigit())
        {
            text
        } else {
            String::new()
        };
        self.effects_off.retain(|e| {
            [
                "aurora",
                "spotlight",
                "cards",
                "progress",
                "live",
                "accents",
                "transitions",
                "state",
                "fill",
            ]
            .contains(&e.as_str())
        });
        self.effects_off.sort();
        self.effects_off.dedup();
        if !["on", "system", "off"].contains(&self.motion.as_str()) {
            self.motion = "on".into();
        }
        self.light_brightness = self.light_brightness.clamp(-30, 30);
        self.dark_brightness = self.dark_brightness.clamp(-30, 30);
        let custom = self.heading_color.len() == 7
            && self.heading_color.starts_with('#')
            && self.heading_color[1..]
                .chars()
                .all(|c| c.is_ascii_hexdigit());
        if !custom && !["accent", "gray", "white"].contains(&self.heading_color.as_str()) {
            self.heading_color = "accent".into();
        }
        self.site_rules.truncate(200);
        for r in &mut self.site_rules {
            r.name = r.name.trim().chars().take(80).collect();
            r.host = clean_host(&r.host);
            r.pattern = r.pattern.chars().take(1000).collect();
        }
        self.auto_backup_count = self.auto_backup_count.clamp(1, 120);
        self.auto_backup_keep = self.auto_backup_keep.clamp(1, 100);
        if !matches!(
            self.auto_backup_unit.as_str(),
            "day" | "week" | "month" | "year"
        ) {
            self.auto_backup_unit = "month".into();
        }
        self.sidebar_layout.truncate(40);
        for g in &mut self.sidebar_layout {
            g.id = g.id.chars().take(64).collect();
            g.title = g.title.trim().chars().take(40).collect();
            g.items.truncate(40);
        }
        if self.settings_version < 1 {
            self.confirm_browser_downloads = false;
        }
        if self.settings_version < 2 {
            if self.torrent_peer_limit == 200 {
                self.torrent_peer_limit = DEFAULT_PEER_LIMIT;
            }
            self.notifications = true;
        }
        if self.settings_version < 3 {
            self.ask_before_starting_programs = true;
        }
        if self.settings_version < 4 {
            self.cloud_scan = true;
        }
        if self.settings_version < 5 && self.media_container == "mp4" {
            self.media_container = "mp4-h264".into();
        }
        if self.settings_version < 6 && self.category_folder_language.is_empty() {
            self.category_folder_language = "en".into();
        }
        if self.settings_version < 7 {
            self.confirm_browser_downloads = true;
            self.progress_window = true;
        }
        if self.settings_version < 8 {
            for effect in QUIET_EFFECTS {
                if !self.effects_off.iter().any(|e| e == effect) {
                    self.effects_off.push(effect.to_string());
                }
            }
            self.effects_off.sort();
        }
        if self.settings_version < 9 {
            let b = f32::from(self.background_blur.min(30));
            self.background_blur = (b * b + 196.0).sqrt().round().min(30.0) as u8;
            self.background_blur_on = true;
        }
        self.category_folders.retain(|_, v| !v.trim().is_empty());
        let mut room = 100usize;
        self.shortcut_keys.retain(|id, keys| {
            let fits = room > 0
                && id.len() <= 40
                && keys.len() <= 40
                && id.chars().all(|c| c.is_ascii_alphanumeric())
                && !keys.chars().any(char::is_control);
            room -= usize::from(fits);
            fits
        });
        for c in &mut self.custom_categories {
            if c.icon.len() > 24 || !c.icon.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                c.icon.clear();
            }
            c.name = c.name.trim().to_string();
            c.folder = c.folder.trim().to_string();
            c.extensions = c
                .extensions
                .iter()
                .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
                .filter(|e| !e.is_empty())
                .collect();
        }
        self.custom_categories.retain(|c| !c.name.is_empty());
        let mut seen_order = std::collections::HashSet::new();
        self.category_order
            .retain(|id| !id.trim().is_empty() && id.len() <= 200 && seen_order.insert(id.clone()));
        let mut seen = std::collections::HashSet::new();
        self.extract_passwords = self
            .extract_passwords
            .iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty() && seen.insert(p.clone()))
            .take(200)
            .collect();
        self.captcha_retry_secs = self.captcha_retry_secs.clamp(10, 600);
        self.cloud_rescan_days = self.cloud_rescan_days.clamp(1, 365);
        if !matches!(self.cloud_schedule.as_str(), "daily" | "weekly" | "monthly") {
            self.cloud_schedule = "off".into();
        }
        let mut seen = std::collections::HashSet::new();
        self.cloud_exclude = std::mem::take(&mut self.cloud_exclude)
            .into_iter()
            .map(|e| e.trim().to_string())
            .filter(|e| !e.is_empty() && seen.insert(e.to_lowercase()))
            .take(500)
            .collect();
        self.auto_retry_minutes = self.auto_retry_minutes.min(1440);
        self.auto_retry_max = self.auto_retry_max.clamp(1, 50);
        self.away_minutes = self.away_minutes.clamp(1, 240);
        self.fast_start_min_mb = self.fast_start_min_mb.clamp(1, 102_400);
        self.auto_clear_days = self.auto_clear_days.min(3650);
        self.min_free_gb = self.min_free_gb.min(10_000);
        self.browser_min_size_kb = self.browser_min_size_kb.min(100 << 20);
        self.torrent_dir = self.torrent_dir.trim().to_string();
        self.torrent_copy_dir = self.torrent_copy_dir.trim().chars().take(1024).collect();
        self.background_opacity = self.background_opacity.clamp(20, 98);
        if self.background_blur == 0 {
            self.background_blur_on = false;
            self.background_blur = 14;
        }
        self.background_blur = self.background_blur.min(30);
        self.virustotal_key = self.virustotal_key.trim().to_string();
        self.scheduler_days.retain(|d| *d < 7);
        self.scheduler_days.sort_unstable();
        self.scheduler_days.dedup();
        for (t, fallback) in [
            (&mut self.scheduler_start, "02:00"),
            (&mut self.scheduler_stop, "08:00"),
        ] {
            if parse_hhmm(t).is_none() {
                *t = fallback.into();
            }
        }
        self.week_plan = crate::manager::schedule::clean_plan(&self.week_plan);
        self.lock_minutes = self.lock_minutes.min(24 * 60);
        if !matches!(self.site_list_mode.as_str(), "block" | "allow") {
            self.site_list_mode = "off".into();
        }
        for l in &mut self.site_list {
            *l = clean_host(l.trim_start_matches("*."));
        }
        for e in &mut self.blocked_extensions {
            *e = e.trim().trim_start_matches(['*', '.']).to_lowercase();
        }
        for list in [&mut self.site_list, &mut self.blocked_extensions] {
            list.retain(|x| !x.is_empty());
            list.sort_unstable();
            list.dedup();
        }
        if self.scheduler_scope != "all" {
            self.scheduler_scope = "later".into();
        }
        let mut hosts = std::collections::HashSet::new();
        for l in &mut self.site_logins {
            l.host = clean_host(&l.host);
            l.user = l.user.trim().to_string();
            if l.kind != "bearer" {
                l.kind = "basic".into();
            }
        }
        self.site_logins
            .retain(|l| !l.host.is_empty() && hosts.insert(l.host.clone()));
        for l in &mut self.site_limits {
            l.host = clean_host(&l.host);
            l.max_connections = l.max_connections.min(MAX_THREADS);
        }
        self.site_limits.retain(|l| !l.host.is_empty());
        let mut servers = std::collections::HashSet::new();
        for e in &mut self.server_exceptions {
            e.host = clean_host(&e.host);
            e.connections = e.connections.clamp(1, MAX_THREADS);
        }
        self.server_exceptions
            .retain(|e| !e.host.is_empty() && servers.insert(e.host.clone()));
        for r in &mut self.file_rules {
            if !matches!(r.field.as_str(), "host" | "ext" | "name") {
                r.field = "ext".into();
            }
            if r.action != "rename" {
                r.action = "move".into();
            }
        }
        self.file_rules.retain(|r| !r.pattern.trim().is_empty());
        if self.remote_port < 1024 {
            self.remote_port = 6810;
        }
        self.remote_password = self.remote_password.trim().to_string();
        if self.dns_mode != "custom" {
            self.dns_mode = "system".into();
        }
        self.bind_address = self
            .bind_address
            .trim()
            .parse::<std::net::IpAddr>()
            .map(|ip| ip.to_string())
            .unwrap_or_default();
        let mut names = std::collections::HashSet::new();
        for d in &mut self.dns_custom {
            d.name = d.name.trim().to_string();
            d.servers = crate::net::parse_servers(&d.servers)
                .iter()
                .map(|ip| ip.to_string())
                .collect::<Vec<_>>()
                .join(", ");
        }
        self.dns_custom.retain(|d| {
            !d.name.is_empty()
                && !d.servers.is_empty()
                && crate::net::preset_servers(&d.name).is_none()
                && names.insert(d.name.to_lowercase())
        });
        if crate::net::preset_servers(&self.dns_provider).is_none()
            && !self.dns_custom.iter().any(|d| d.name == self.dns_provider)
        {
            self.dns_provider = "cloudflare".into();
        }
        if !matches!(self.proxy_mode.as_str(), "system" | "manual") {
            self.proxy_mode = "off".into();
        }
        if !matches!(
            self.proxy_type.as_str(),
            "https" | "socks4" | "socks5" | "socks5h"
        ) {
            self.proxy_type = "http".into();
        }
        self.proxy_host = self.proxy_host.trim().to_string();
        if let Some((_, rest)) = self.proxy_host.clone().split_once("://") {
            self.proxy_host = rest.trim_end_matches('/').to_string();
        }
        if let Some((host, port)) = self.proxy_host.clone().rsplit_once(':') {
            if !host.contains(':') || host.ends_with(']') {
                if let Ok(port) = port.parse::<u16>() {
                    self.proxy_host = host.trim_matches(['[', ']']).to_string();
                    self.proxy_port = port;
                }
            }
        }
        if self.proxy_port == 0 {
            self.proxy_port = 8080;
        }
        self.proxy_user = self.proxy_user.trim().to_string();
        if !crate::tor::valid_proxy(&self.tor_proxy) {
            self.tor_proxy = crate::tor::DEFAULT_PROXY.into();
        }
        self.captcha_timeout_secs = self.captcha_timeout_secs.clamp(30, 3600);
        if self.sidebar_shortcuts != "tiles" {
            self.sidebar_shortcuts = "list".into();
        }
        self.settings_version = SETTINGS_VERSION;
        self.threads = self.threads.clamp(1, MAX_THREADS);
        self.cloud_scan_limit_mb = self
            .cloud_scan_limit_mb
            .clamp(1, crate::cloudscan::MAX_LIMIT_MB);
        self.cloud_readers = self.cloud_readers.min(crate::cloudscan::MAX_READERS as u32);
        if self.cloud_upload_limit_kb > 0 {
            self.cloud_upload_limit_kb = self.cloud_upload_limit_kb.clamp(32, 10_000_000);
        }
        if !["all", "big", "small"].contains(&self.update_kinds.as_str()) {
            self.update_kinds = "all".into();
        }
        self.update_wait_days = self.update_wait_days.min(30);
        self.history_keep_days = self.history_keep_days.min(3650);
        self.skipped_update = self.skipped_update.trim().chars().take(40).collect();
        if !["all", "programs", "nothing"].contains(&self.cloud_uploads.as_str()) {
            self.cloud_uploads = "all".into();
        }
        self.cloud_connections = self
            .cloud_connections
            .clamp(1, crate::cloudscan::MAX_CONNECTIONS as u32);
        self.cloud_scan_manual_limit_mb = self
            .cloud_scan_manual_limit_mb
            .clamp(1, crate::cloudscan::MAX_LIMIT_MB);
        let mut extensions: Vec<String> = Vec::new();
        for ext in &self.cloud_scan_extensions {
            let ext = ext.trim().trim_start_matches('.').to_lowercase();
            let valid = ext == ALL_FILES
                || (!ext.is_empty()
                    && ext.len() <= 16
                    && ext.chars().all(|c| c.is_ascii_alphanumeric()));
            if valid && !extensions.contains(&ext) {
                extensions.push(ext);
            }
        }
        self.cloud_scan_extensions = extensions;
        self.max_concurrent = self.max_concurrent.clamp(1, 32);
        self.retries = self.retries.clamp(0, 50);
        if self.language != "en"
            && self.language != "auto"
            && !crate::i18n::languages().contains(&self.language)
        {
            self.language = "en".into();
        }
        if !["system", "dark", "light"].contains(&self.theme.as_str()) {
            self.theme = "system".into();
        }
        const ACCENTS: [&str; 10] = [
            "blue", "cyan", "green", "orange", "purple", "red", "pink", "teal", "gray", "custom",
        ];
        let hex = self.accent_custom.trim().to_ascii_lowercase();
        self.accent_custom = if hex.len() == 7
            && hex.starts_with('#')
            && hex[1..].chars().all(|c| c.is_ascii_hexdigit())
        {
            hex
        } else {
            "#2f8cf0".into()
        };
        if !ACCENTS.contains(&self.accent_color.as_str()) {
            self.accent_color = "blue".into();
        }
        self.transparency_level = self.transparency_level.min(2);
        let materials = crate::appearance::support().materials;
        if !materials.contains(&self.backdrop_material.as_str()) {
            self.backdrop_material = materials.first().copied().unwrap_or("none").into();
        }
        if self.bridge_port == 0 {
            self.bridge_port = DEFAULT_BRIDGE_PORT;
        }
        if !CONTAINERS.contains(&self.media_container.as_str()) {
            self.media_container = "mp4-h264".into();
        }
        if !["pause", "remove", "delete"].contains(&self.seed_limit_action.as_str()) {
            self.seed_limit_action = "pause".into();
        }
        if !["nothing", "sleep", "shutdown", "quit"].contains(&self.when_done.as_str()) {
            self.when_done = "nothing".into();
        }
        self.rss_interval = self.rss_interval.clamp(5, 1440);
        self.torrent_tcp |= !self.torrent_utp;
        self.torrent_dials_per_second = self.torrent_dials_per_second.clamp(1, 500);
        self.torrent_dscp = self.torrent_dscp.min(63);
        self.torrent_request_window = self.torrent_request_window.min(2000);
        self.torrent_max_checking = self.torrent_max_checking.clamp(1, 50);
        self.torrent_slow_secs = self.torrent_slow_secs.max(10);
        self.torrent_i2p_variance_in = self.torrent_i2p_variance_in.clamp(-7, 7);
        self.torrent_i2p_variance_out = self.torrent_i2p_variance_out.clamp(-7, 7);
        if self
            .torrent_announce_ip
            .trim()
            .parse::<std::net::IpAddr>()
            .is_err()
        {
            self.torrent_announce_ip.clear();
        }
        if !crate::util::web_link(self.torrent_tracker_url.trim()) {
            self.torrent_tracker_url.clear();
        }
        self.watch_memory_mb = self
            .watch_memory_mb
            .clamp(crate::memory_cache::MIN_MB, crate::memory_cache::MAX_MB);
        self.alt_schedule_days.retain(|d| *d < 7);
        self.alt_schedule_days.sort_unstable();
        self.alt_schedule_days.dedup();
        for t in [&mut self.alt_schedule_from, &mut self.alt_schedule_to] {
            if parse_hhmm(t).is_none() {
                *t = "00:00".into();
            }
        }
        self.rss_feeds.retain(|f| !f.url.trim().is_empty());
        let mut seen_sites = std::collections::HashSet::new();
        self.search_sites = std::mem::take(&mut self.search_sites)
            .into_iter()
            .filter_map(|mut s| {
                s.url = s.url.trim().to_string();
                s.name = s.name.trim().to_string();
                if !crate::search::valid_template(&s.url) || !seen_sites.insert(s.url.clone()) {
                    return None;
                }
                if s.name.is_empty() {
                    s.name = url::Url::parse(&s.url.replace("{query}", "x"))
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_string))
                        .unwrap_or_else(|| s.url.clone());
                }
                Some(s)
            })
            .collect();
        let (jacred, rest): (Vec<SearchSite>, Vec<SearchSite>) =
            std::mem::take(&mut self.search_sites)
                .into_iter()
                .partition(|s| crate::search::is_jacred(&s.url));
        self.search_sites = rest;
        if !jacred.is_empty() {
            let id = crate::search::JACRED.to_string();
            self.search_enabled.retain(|d| *d != id);
            self.search_disabled.retain(|d| *d != id);
            if jacred.iter().any(|s| s.enabled) {
                self.search_enabled.push(id);
            } else {
                self.search_disabled.push(id);
            }
        }
        self.search_disabled.sort();
        self.search_disabled.dedup();
        self.search_enabled.sort();
        self.search_enabled.dedup();
        self.sidebar_hidden
            .retain(|h| !h.is_empty() && h.len() <= 200 && h != "status:all");
        self.sidebar_hidden.sort();
        self.sidebar_hidden.dedup();
        self.remembered_dir = self.remembered_dir.trim().chars().take(1024).collect();
        self.remembered_torrent_dir = self
            .remembered_torrent_dir
            .trim()
            .chars()
            .take(1024)
            .collect();
        self.torrent_columns.truncate(40);
        for c in &mut self.torrent_columns {
            *c = c.trim().chars().take(24).collect();
        }
        self.torrent_columns.retain(|c| !c.is_empty());
        self.torrent_sort = self.torrent_sort.trim().chars().take(32).collect();
        if !self.remember_dir {
            self.remembered_dir.clear();
            self.remembered_torrent_dir.clear();
        }
        if !self.ask_remember_finish {
            self.ask_open_file = false;
            self.ask_open_folder = false;
            self.ask_close_window = false;
        }
        if self.seed_ratio < 0.0 || !self.seed_ratio.is_finite() {
            self.seed_ratio = 0.0;
        }
        self.extra_trackers = self
            .extra_trackers
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        self.extra_trackers.dedup();
        self.torrent_tracker_parallel = self
            .torrent_tracker_parallel
            .min(crate::trackers::MAX_PARALLEL);
        self
    }
}
