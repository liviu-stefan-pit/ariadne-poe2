//! First-run download of GGG's passive tree export (it has no licence, so it
//! is never bundled). Files are fetched from GGG's GitHub at a pinned tag into
//! a per-user cache; later launches find them there and start instantly.
//!
//! The download UI runs in a child process (`--fetch-tree <dir>`), so the main
//! window is created only once the data exists.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use eframe::egui;

/// GGG tree export tag the app is built against.
pub const TREE_TAG: &str = "1.0.0";
const REPO: &str = "grindinggear/poe2-skilltree-export";

/// `<base>/Ariadne/tree/<tag>`.
pub fn cache_dir_in(base: &Path, tag: &str) -> PathBuf {
    base.join("Ariadne").join("tree").join(tag)
}

fn cache_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|b| cache_dir_in(&b, TREE_TAG))
}

/// Where to read the tree from when `--data` is not given: the local clone if
/// present, else the cache (downloading it first if needed). `None` means no
/// data is available (offline, window closed, no cache dir).
pub fn resolve(default_dir: &str) -> Option<PathBuf> {
    let local = PathBuf::from(default_dir);
    if local.join("data.json").exists() {
        return Some(local);
    }
    let dir = cache_dir()?;
    if !dir.join("data.json").exists() {
        let status = std::process::Command::new(std::env::current_exe().ok()?)
            .arg("--fetch-tree")
            .arg(&dir)
            .status()
            .ok()?;
        if !status.success() || !dir.join("data.json").exists() {
            return None;
        }
    }
    Some(dir)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(concat!("Ariadne/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .build()
        .into()
}

#[derive(Default)]
struct Progress {
    done: usize,
    total: usize,
    error: Option<String>,
    finished: bool,
}

fn get(agent: &ureq::Agent, url: &str) -> Result<ureq::Body, String> {
    agent
        .get(url)
        .call()
        .map(|r| r.into_body())
        .map_err(|e| format!("{url}: {e}"))
}

/// Download the export for `TREE_TAG` into `dest` (via `dest.partial`, renamed
/// on success so a half-finished download is never mistaken for a cache).
fn download(dest: &Path, progress: &Mutex<Progress>, ctx: &egui::Context) -> Result<(), String> {
    let agent = agent();
    let list_url = format!("https://api.github.com/repos/{REPO}/contents/assets?ref={TREE_TAG}");
    let listing: serde_json::Value = serde_json::from_str(
        &get(&agent, &list_url)?
            .read_to_string()
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut files = vec!["data.json".to_owned()];
    for e in listing.as_array().ok_or("unexpected asset listing")? {
        if let Some(name) = e["name"].as_str() {
            files.push(format!("assets/{name}"));
        }
    }
    progress.lock().unwrap().total = files.len();
    let part = dest.with_extension("partial");
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(part.join("assets")).map_err(|e| e.to_string())?;
    for f in &files {
        let url = format!("https://raw.githubusercontent.com/{REPO}/{TREE_TAG}/{f}");
        let bytes = get(&agent, &url)?
            .with_config()
            .limit(256 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| format!("{url}: {e}"))?;
        std::fs::write(part.join(f), bytes).map_err(|e| e.to_string())?;
        progress.lock().unwrap().done += 1;
        ctx.request_repaint();
    }
    let _ = std::fs::remove_dir_all(dest);
    std::fs::rename(&part, dest).map_err(|e| e.to_string())
}

struct FetchApp {
    dest: PathBuf,
    progress: Arc<Mutex<Progress>>,
}

impl FetchApp {
    fn start(&self, ctx: &egui::Context) {
        *self.progress.lock().unwrap() = Progress::default();
        let (dest, progress, ctx) = (self.dest.clone(), self.progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = download(&dest, &progress, &ctx);
            let mut p = progress.lock().unwrap();
            match r {
                Ok(()) => p.finished = true,
                Err(e) => p.error = Some(e),
            }
            ctx.request_repaint();
        });
    }
}

impl eframe::App for FetchApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (done, total, error, finished) = {
            let p = self.progress.lock().unwrap();
            (p.done, p.total, p.error.clone(), p.finished)
        };
        if finished {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let mut retry = false;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(16.0);
            ui.heading("Downloading tree data…");
            ui.label(
                "First launch only: fetching Grinding Gear Games' passive tree export \
                 from GitHub (about 8 MB).",
            );
            ui.add_space(8.0);
            match error {
                Some(e) => {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        format!("Download failed (are you offline?): {e}"),
                    );
                    retry = ui.button("Retry").clicked();
                    ui.label("Closing this window starts Ariadne with a placeholder tree.");
                }
                None => {
                    let f = if total == 0 {
                        0.0
                    } else {
                        done as f32 / total as f32
                    };
                    ui.add(egui::ProgressBar::new(f).text(format!("{done}/{total} files")));
                }
            }
        });
        if retry {
            self.start(&ctx);
        }
    }
}

/// Entry for `--fetch-tree <dir>`: show the download window; the process exit
/// code says whether the data landed.
pub fn run_window(dest: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let app = FetchApp {
        dest: dest.clone(),
        progress: Default::default(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Ariadne - PoE2")
            .with_inner_size([520.0, 180.0])
            .with_resizable(false),
        ..Default::default()
    };
    eframe::run_native(
        "Ariadne",
        options,
        Box::new(move |cc| {
            app.start(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )?;
    if dest.join("data.json").exists() {
        Ok(())
    } else {
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_path_is_versioned() {
        let p = cache_dir_in(Path::new("base"), "1.0.0");
        assert_eq!(
            p,
            Path::new("base").join("Ariadne").join("tree").join("1.0.0")
        );
    }
}
