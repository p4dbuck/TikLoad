//! Asynchronous thumbnail loader. Cover images are fetched/decoded off the UI
//! thread and uploaded as egui textures; results are cached both on disk and in
//! memory.

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use tokio::runtime::Handle;

enum ThumbState {
    Loading,
    Ready(TextureHandle),
    Failed,
}

struct ThumbMessage {
    key: String,
    image: Result<ColorImage, String>,
}

pub struct Thumbs {
    states: HashMap<String, ThumbState>,
    tx: Sender<ThumbMessage>,
    rx: Receiver<ThumbMessage>,
    rt: Handle,
    http: reqwest::Client,
}

impl Thumbs {
    pub fn new(rt: Handle, http: reqwest::Client) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            states: HashMap::new(),
            tx,
            rx,
            rt,
            http,
        }
    }

    pub fn set_http(&mut self, http: reqwest::Client) {
        self.http = http;
    }

    /// Process finished thumbnail tasks and upload them as GPU textures.
    pub fn poll(&mut self, ctx: &Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg.image {
                Ok(image) => {
                    let handle = ctx.load_texture(
                        format!("thumb-{}", msg.key),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.states.insert(msg.key, ThumbState::Ready(handle));
                }
                Err(_) => {
                    self.states.insert(msg.key, ThumbState::Failed);
                }
            }
        }
    }

    /// Return the texture for `key`, spawning a fetch+decode task on first use.
    /// `local` is checked before `remote`. `dest` is where remote bytes are cached.
    #[allow(clippy::too_many_arguments)]
    pub fn texture(
        &mut self,
        key: &str,
        local: Option<PathBuf>,
        remote: Option<String>,
        dest: PathBuf,
        ctx: &Context,
    ) -> Option<TextureHandle> {
        if let Some(state) = self.states.get(key) {
            return match state {
                ThumbState::Ready(tex) => Some(tex.clone()),
                _ => None,
            };
        }
        let has_local = local.as_ref().map(|p| p.is_file()).unwrap_or(false);
        if !has_local
            && remote
                .as_deref()
                .map(|u| u.trim().is_empty())
                .unwrap_or(true)
        {
            self.states.insert(key.to_string(), ThumbState::Failed);
            return None;
        }
        self.states.insert(key.to_string(), ThumbState::Loading);
        let tx = self.tx.clone();
        let http = self.http.clone();
        let key_owned = key.to_string();
        let ctx = ctx.clone();
        let task_key = key.to_string();
        self.rt.spawn(async move {
            let result = load_thumbnail(http, local, remote, dest).await;
            let _ = tx.send(ThumbMessage {
                key: key_owned,
                image: result,
            });
            ctx.request_repaint();
        });
        let _ = task_key;
        None
    }

    /// Drop a cached texture so the next request reloads it (e.g. cover updated).
    pub fn invalidate(&mut self, key: &str) {
        self.states.remove(key);
    }
}

async fn load_thumbnail(
    http: reqwest::Client,
    local: Option<PathBuf>,
    remote: Option<String>,
    dest: PathBuf,
) -> Result<ColorImage, String> {
    let bytes = if let Some(path) = local.as_ref().filter(|p| p.is_file()) {
        tokio::fs::read(path)
            .await
            .map_err(|e| format!("read failed: {e}"))?
    } else {
        let url = remote.ok_or_else(|| "no remote url".to_string())?;
        let resp = http
            .get(&url)
            .header(reqwest::header::USER_AGENT, "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
            .header(reqwest::header::REFERER, "https://www.tiktok.com/")
            .timeout(std::time::Duration::from_secs(25))
            .send()
            .await
            .map_err(|e| format!("request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("http {}", resp.status().as_u16()));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("body failed: {e}"))?
            .to_vec();
        if bytes.len() > 1024 {
            let _ = write_atomic(&dest, &bytes).await;
        }
        bytes
    };
    if bytes.is_empty() {
        return Err("empty image".into());
    }
    tokio::task::spawn_blocking(move || decode_thumbnail(&bytes))
        .await
        .map_err(|e| format!("decode task failed: {e}"))?
}

async fn write_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let temp = dest.with_extension("part");
    tokio::fs::write(&temp, bytes).await?;
    tokio::fs::rename(&temp, dest).await
}

fn decode_thumbnail(bytes: &[u8]) -> Result<ColorImage, String> {
    // Covers can be JPEG/PNG/WebP; `load_from_memory` sniffs the format.
    let img = image::load_from_memory(bytes).map_err(|e| format!("decode failed: {e}"))?;
    let thumb = img.thumbnail(480, 860);
    let rgba = thumb.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        rgba.as_raw(),
    ))
}
