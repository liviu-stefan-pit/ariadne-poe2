//! GGG tree art: WebP atlases + TexturePacker-style JSON frame maps from the
//! export's `assets/` folder.
//!
//! Atlases are half resolution (`meta.scale = 0.5`): one atlas pixel is two
//! tree units. egui-wgpu does not build mipmaps, so each atlas gets a small
//! chain of box-filtered levels and the painter picks one by zoom; this keeps
//! zoomed-out sprites from shimmering. Decoding runs on worker threads and
//! textures appear as they finish, so the tree is usable immediately.
//!
//! The class atlases (`background-<class>`, 3000 px and up) are halved on load
//! to keep memory down; only the selected class's atlas is decoded again at
//! its full size on request ([`Art::want_full`]), since it is the only one
//! drawn (portrait or ascendancy art in the centre circle).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{ColorImage, Context, Rect, TextureHandle, TextureId, TextureOptions, Vec2, pos2, vec2};

/// Tree units per atlas pixel.
pub const WORLD_PER_PX: f32 = 2.0;
/// Atlases larger than this (in either side) are halved on load, except the
/// ones in [`FULL_SIZE`] and full-size requests.
const MAX_SIDE: usize = 2304;
/// egui-wgpu always requests this texture limit on native.
const GPU_MAX_SIDE: usize = 8192;
/// Always kept at full size: holds the central circle frame drawn around the
/// class art.
const FULL_SIZE: &[&str] = &["group-background"];
const MIP_LEVELS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    pub tex: TextureId,
    pub uv: Rect,
    /// Size in tree units.
    pub size: Vec2,
}

struct Atlas {
    /// Level 0 = highest resolution available.
    levels: Vec<TextureHandle>,
    /// Frame rects in original atlas pixels, normalized to UV.
    frames: HashMap<String, (Rect, Vec2)>,
}

/// Decoded on a worker thread, uploaded on the UI thread.
struct Decoded {
    name: String,
    levels: Vec<ColorImage>,
    frames: HashMap<String, (Rect, Vec2)>,
    repeat: bool,
    /// Full-size copy requested by [`Art::want_full`].
    full: bool,
}

type Spawn = (Sender<Result<Decoded, String>>, Context, PathBuf);

pub struct Art {
    atlases: HashMap<String, Atlas>,
    /// Full-size copy of one atlas, used instead of the halved one.
    full: Option<(String, Atlas)>,
    /// Name of the atlas last asked for at full size.
    want: Option<String>,
    rx: Option<Receiver<Result<Decoded, String>>>,
    /// Where and how to start more decodes (native only).
    spawn: Option<Spawn>,
    pending: usize,
    pub errors: Vec<String>,
}

impl Art {
    pub fn empty() -> Self {
        Self {
            atlases: HashMap::new(),
            full: None,
            want: None,
            rx: None,
            spawn: None,
            pending: 0,
            errors: Vec::new(),
        }
    }

    /// Start decoding every atlas in `dir` in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_dir(ctx: &Context, dir: &Path) -> Self {
        let (tx, rx) = channel();
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                (p.extension()? == "webp").then(|| p.file_stem()?.to_str().map(str::to_owned))?
            })
            .filter(|n| {
                WANTED
                    .iter()
                    .any(|w| n == w || n.starts_with("background-"))
            })
            .collect();
        names.sort();
        let pending = names.len();
        let spawn = (tx, ctx.clone(), dir.to_owned());
        for name in names {
            let full = FULL_SIZE.contains(&name.as_str());
            decode_in_background(&spawn, name, full);
        }
        Self {
            atlases: HashMap::new(),
            full: None,
            want: None,
            rx: Some(rx),
            spawn: Some(spawn),
            pending,
            errors: Vec::new(),
        }
    }

    /// Decode atlas `name` again at full size in the background and use it in
    /// place of the halved copy once ready; the previous full-size atlas is
    /// dropped. Cheap to call every frame with the same name.
    pub fn want_full(&mut self, name: &str) {
        if self.want.as_deref() == Some(name) {
            return;
        }
        self.want = Some(name.to_owned());
        if self.full.as_ref().is_some_and(|(n, _)| n != name) {
            self.full = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(spawn) = &self.spawn {
            self.pending += 1;
            decode_in_background(spawn, name.to_owned(), true);
        }
    }

    /// TODO(web): fetch the atlases over HTTP and decode them in the browser.
    #[cfg(target_arch = "wasm32")]
    pub fn load_dir(_ctx: &Context, _dir: &Path) -> Self {
        Self::empty()
    }

    /// Upload whatever finished decoding. Call once per frame.
    pub fn poll(&mut self, ctx: &Context) {
        let Some(rx) = &self.rx else { return };
        while let Ok(result) = rx.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            match result {
                // A full-size decode that was overtaken by a newer request.
                Ok(d)
                    if d.full
                        && self.want.as_deref() != Some(d.name.as_str())
                        && !FULL_SIZE.contains(&d.name.as_str()) => {}
                Ok(d) => {
                    let opts = TextureOptions {
                        wrap_mode: if d.repeat {
                            egui::TextureWrapMode::Repeat
                        } else {
                            egui::TextureWrapMode::ClampToEdge
                        },
                        ..TextureOptions::LINEAR
                    };
                    let levels = d
                        .levels
                        .into_iter()
                        .enumerate()
                        .map(|(i, img)| ctx.load_texture(format!("{}#{i}", d.name), img, opts))
                        .collect();
                    let atlas = Atlas {
                        levels,
                        frames: d.frames,
                    };
                    if d.full && !FULL_SIZE.contains(&d.name.as_str()) {
                        self.full = Some((d.name, atlas));
                    } else {
                        self.atlases.insert(d.name, atlas);
                    }
                }
                Err(e) => self.errors.push(e),
            }
        }
    }

    pub fn is_loading(&self) -> bool {
        self.pending > 0
    }

    pub fn has(&self, atlas: &str) -> bool {
        self.atlases.contains_key(atlas)
    }

    /// Look up `key` in `atlas`, choosing the mip level for `zoom` (screen
    /// pixels per tree unit).
    pub fn sprite(&self, atlas: &str, key: &str, zoom: f32) -> Option<Sprite> {
        let a = match &self.full {
            Some((n, a)) if n == atlas => a,
            _ => self.atlases.get(atlas)?,
        };
        let &(uv, px) = a.frames.get(key)?;
        Some(Sprite {
            tex: level_for(&a.levels, zoom).id(),
            uv,
            size: px * WORLD_PER_PX,
        })
    }

    /// Zoom-independent part of a sprite: UV rect and size in tree units.
    /// Lets callers cache the lookup and pair it with [`Art::texture`] per frame.
    pub fn frame_data(&self, atlas: &str, key: &str) -> Option<(Rect, Vec2)> {
        let &(uv, px) = self.atlases.get(atlas)?.frames.get(key)?;
        Some((uv, px * WORLD_PER_PX))
    }

    /// Whole-texture handle (for repeating tiles).
    pub fn texture(&self, atlas: &str, zoom: f32) -> Option<TextureId> {
        Some(level_for(&self.atlases.get(atlas)?.levels, zoom).id())
    }
}

fn level_for(levels: &[TextureHandle], zoom: f32) -> &TextureHandle {
    // screen pixels per atlas pixel at level 0 (ignoring any load-time halving)
    let px = zoom * WORLD_PER_PX;
    let level = if px >= 0.75 {
        0
    } else {
        (-(px / 0.75).log2()).ceil() as usize
    };
    &levels[level.min(levels.len() - 1)]
}

/// Atlases the view uses (class backgrounds `background-<class>` are added by prefix).
const WANTED: &[&str] = &[
    "skills",
    "skills-disabled",
    "frame",
    "line",
    "group-background",
    "mastery-effect-active",
    "mastery-effect-disabled",
    "background",
];

#[cfg(not(target_arch = "wasm32"))]
fn decode_in_background((tx, ctx, dir): &Spawn, name: String, full: bool) {
    let (tx, ctx, dir) = (tx.clone(), ctx.clone(), dir.clone());
    std::thread::spawn(move || {
        let result = decode_atlas(&dir, &name, full).map_err(|e| format!("{name}: {e}"));
        let _ = tx.send(result);
        ctx.request_repaint();
    });
}

/// Decode one atlas and build its mip chain. `full` keeps it at full size
/// (up to the GPU limit) instead of halving it to [`MAX_SIDE`].
#[cfg(not(target_arch = "wasm32"))]
fn decode_atlas(dir: &Path, name: &str, full: bool) -> Result<Decoded, String> {
    use serde_json::Value;

    let json: Value = serde_json::from_slice(
        &std::fs::read(dir.join(format!("{name}.json"))).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let bytes = std::fs::read(dir.join(format!("{name}.webp"))).map_err(|e| e.to_string())?;
    let mut dec =
        image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (w, h) = dec.dimensions();
    let (w, h) = (w as usize, h as usize);
    let mut buf = vec![0u8; dec.output_buffer_size().ok_or("image too large")?];
    dec.read_image(&mut buf).map_err(|e| e.to_string())?;
    let rgba = premultiplied_rgba(&buf, dec.has_alpha());

    let frames = json["frames"]
        .as_object()
        .ok_or("no frames")?
        .iter()
        .filter_map(|(k, v)| {
            let f = &v["frame"];
            let (x, y, fw, fh) = (
                f["x"].as_f64()? as f32,
                f["y"].as_f64()? as f32,
                f["w"].as_f64()? as f32,
                f["h"].as_f64()? as f32,
            );
            let uv = Rect::from_min_max(
                pos2(x / w as f32, y / h as f32),
                pos2((x + fw) / w as f32, (y + fh) / h as f32),
            );
            Some((k.clone(), (uv, vec2(fw, fh))))
        })
        .collect();

    let mut img = (rgba, w, h);
    let max_side = if full { GPU_MAX_SIDE } else { MAX_SIDE };
    while img.1.max(img.2) > max_side {
        img = halve(&img.0, img.1, img.2);
    }
    let mut levels = Vec::with_capacity(MIP_LEVELS);
    for i in 0..MIP_LEVELS {
        if i > 0 {
            if img.1.min(img.2) < 64 {
                break;
            }
            img = halve(&img.0, img.1, img.2);
        }
        levels.push(ColorImage::from_rgba_premultiplied([img.1, img.2], &img.0));
    }
    Ok(Decoded {
        name: name.to_owned(),
        levels,
        frames,
        repeat: name == "background",
        full,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn premultiplied_rgba(buf: &[u8], has_alpha: bool) -> Vec<u8> {
    if has_alpha {
        buf.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let a = p[3] as u16;
                let m = |c: u8| ((c as u16 * a + 127) / 255) as u8;
                [m(p[0]), m(p[1]), m(p[2]), p[3]]
            })
            .collect()
    } else {
        buf.as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect()
    }
}

/// 2x2 box filter on premultiplied RGBA.
fn halve(src: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let mut sum = 0u32;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = ((2 * x + dx).min(w - 1), (2 * y + dy).min(h - 1));
                    sum += src[(sy * w + sx) * 4 + c] as u32;
                }
                out[(y * nw + x) * 4 + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    (out, nw, nh)
}
