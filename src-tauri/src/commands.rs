use std::sync::Arc;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;

use crate::ipfilter::FilterStatus;
use crate::manager::{BridgeStatus, GlobalStats, Manager, Pending, ProbeInfo, EVT_TOOLS};
use crate::media::{MediaInfo, ToolStatus};
use crate::model::{AddRequest, BrowserCookie, DownloadView};
use crate::settings::Settings;
use crate::torrent::{TorrentDetails, TorrentPreview, TorrentSource};
use crate::updates::{self, AppUpdate};

mod app_updates;
mod browsers;
mod cloud;
mod dialogs;
mod downloads;
mod feeds;
mod files;
mod network;
mod preferences;
mod privacy;
mod torrents;
mod windows;

pub use app_updates::*;
pub use browsers::*;
pub use cloud::*;
pub use dialogs::*;
pub use downloads::*;
pub use feeds::*;
pub use files::*;
pub use network::*;
pub use preferences::*;
pub use privacy::*;
pub use torrents::*;
pub use windows::*;

type Mgr<'a> = State<'a, Arc<Manager>>;
type R<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

fn anyhow_err(e: anyhow::Error) -> String {
    format!("{e:#}")
}
