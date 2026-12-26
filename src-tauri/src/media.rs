use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::engine::{self, Progress};
use crate::util;

mod components;
mod convert;
mod deno;
mod extracted;
mod failures;
mod family;
mod ffmpeg;
mod formats;
mod job;
mod lines;
mod lookup;
mod sizes;
mod ytdlp;

pub use components::*;
pub use convert::*;
pub use deno::*;
pub use extracted::*;
pub use failures::*;
pub use family::end_helpers;
use family::*;
pub use ffmpeg::*;
use formats::*;
pub use formats::{container_for, output_exists, EVERYWHERE};
pub use job::*;
use lines::*;
pub use lookup::*;
pub use sizes::*;
use ytdlp::*;

pub struct Tools {
    pub dir: PathBuf,
    client: parking_lot::RwLock<reqwest::Client>,
    install_lock: tokio::sync::Mutex<()>,
    ytdlp_lock: tokio::sync::Mutex<()>,
    info_cache:
        parking_lot::Mutex<std::collections::HashMap<String, (std::time::Instant, Arc<Value>)>>,
    probing: ProbeGates,
    verify: std::sync::atomic::AtomicBool,
    ffmpeg_ran: parking_lot::Mutex<Option<ffmpeg::Seen>>,
    ffmpeg_blocked: std::sync::atomic::AtomicBool,
}

pub fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

impl Tools {
    pub fn new(dir: PathBuf, client: reqwest::Client) -> Self {
        migrate_tool_folders(&dir);
        Self {
            dir,
            client: parking_lot::RwLock::new(client),
            install_lock: tokio::sync::Mutex::new(()),
            ytdlp_lock: tokio::sync::Mutex::new(()),
            info_cache: parking_lot::Mutex::new(std::collections::HashMap::new()),
            probing: parking_lot::Mutex::new(std::collections::HashMap::new()),
            verify: std::sync::atomic::AtomicBool::new(true),
            ffmpeg_ran: parking_lot::Mutex::new(None),
            ffmpeg_blocked: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub fn set_client(&self, client: reqwest::Client) {
        *self.client.write() = client;
    }

    fn client(&self) -> reqwest::Client {
        self.client.read().clone()
    }

    pub fn set_verify(&self, on: bool) {
        self.verify.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    fn verifying(&self) -> bool {
        self.verify.load(std::sync::atomic::Ordering::Relaxed)
    }
}

static SOURCE_ADDRESS: parking_lot::RwLock<Option<std::net::IpAddr>> =
    parking_lot::RwLock::new(None);

pub fn set_source_address(ip: Option<std::net::IpAddr>) {
    *SOURCE_ADDRESS.write() = ip;
}

#[cfg(test)]
mod tests;
