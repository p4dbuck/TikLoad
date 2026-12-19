#![allow(dead_code, deprecated)]

mod app;
mod dev;
mod i18n;
mod modals;
mod pages;
mod theme;
mod thumbs;
mod widgets;

use std::sync::Arc;
use tokload_core::{AppPaths, Engine};

impl eframe::App for app::TikLoadApp {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, _frame: &mut eframe::Frame) {
        self.root_ui(ui);
    }
}

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,tokload_core=info,tokload_desktop=info".into()),
        )
        .init();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("tikload-core")
        .build()
        .expect("failed to build Tokio runtime");

    let paths = AppPaths::discover().expect("cannot resolve TikLoad paths");
    let engine: Arc<Engine> = runtime
        .block_on(Engine::open(paths))
        .expect("cannot open TikLoad engine");
    let handle = runtime.handle().clone();

    let size = std::env::var("TIKLOAD_UI_SIZE")
        .ok()
        .and_then(|raw| {
            let mut parts = raw.split(['x', 'X']);
            Some([
                parts.next()?.parse::<f32>().ok()?,
                parts.next()?.parse::<f32>().ok()?,
            ])
        })
        .unwrap_or([1320.0, 840.0]);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("TikLoad")
            .with_inner_size(size)
            .with_min_inner_size([1060.0, 700.0])
            .with_icon(std::sync::Arc::new(app_icon()))
            .with_resizable(true),
        ..Default::default()
    };

    let result = eframe::run_native(
        "TikLoad",
        options,
        Box::new(move |cc| {
            let app = app::TikLoadApp::new(cc, engine.clone(), handle.clone());
            Ok(Box::new(app))
        }),
    );
    runtime.shutdown_timeout(std::time::Duration::from_millis(300));
    result
}

/// Programmatically drawn app icon: coral rounded square, white download glyph.
/// Generating it in code keeps the binary self-contained on every platform.
fn app_icon() -> eframe::egui::IconData {
    const S: usize = 64;
    let mut rgba = vec![0u8; S * S * 4];
    let radius = 15.0f32;
    let inside_round_rect =
        |x: f32, y: f32, min_x: f32, min_y: f32, max_x: f32, max_y: f32, r: f32| -> bool {
            if x < min_x || x > max_x || y < min_y || y > max_y {
                return false;
            }
            let cx = x.clamp(min_x + r, max_x - r);
            let cy = y.clamp(min_y + r, max_y - r);
            (x - cx).powi(2) + (y - cy).powi(2) <= r * r
        };
    for y in 0..S {
        for x in 0..S {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let mut color = [0u8, 0, 0, 0];
            if inside_round_rect(fx, fy, 4.0, 4.0, 60.0, 60.0, radius) {
                // Soft vertical coral gradient.
                let t = (fy - 4.0) / 56.0;
                color = [
                    (0xFE as f32 * (1.0 - t) + 0xEA as f32 * t) as u8,
                    (0x3A as f32 * (1.0 - t) + 0x1F as f32 * t) as u8,
                    (0x60 as f32 * (1.0 - t) + 0x46 as f32 * t) as u8,
                    255,
                ];
                // Download arrow: shaft + chevron + tray.
                let shaft = inside_round_rect(fx, fy, 28.5, 14.0, 35.5, 34.0, 2.5);
                let chevron = (fy >= 29.0 && fy <= 43.0)
                    && ((fy - 29.0) <= (fx - 19.0) && (43.0 - fy) >= (fx - 19.0))
                    && ((fy - 29.0) <= (45.0 - fx) && (43.0 - fy) >= (45.0 - fx))
                    && fx >= 19.0
                    && fx <= 45.0;
                let tray = inside_round_rect(fx, fy, 18.0, 46.0, 46.0, 51.5, 2.75);
                if shaft || chevron || tray {
                    color = [255, 255, 255, 255];
                }
            }
            let idx = (y * S + x) * 4;
            rgba[idx..idx + 4].copy_from_slice(&color);
        }
    }
    eframe::egui::IconData {
        rgba,
        width: S as u32,
        height: S as u32,
    }
}
