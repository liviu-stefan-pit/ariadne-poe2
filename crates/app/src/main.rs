//! PoE2 passive tree planner — desktop entry point.
//!
//! ```text
//! poe2-planner [--tree <file.json>] [--rings <n>] [--seed <n>] [--dump <out.json>]
//! ```
//! Without `--tree`, a synthetic tree is generated (`--rings 8` ≈ 5000 nodes,
//! `--rings 12` ≈ 10000 for stress tests). `--dump` writes the synthetic tree
//! in the canonical JSON format and exits.

mod view;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

use eframe::egui;
use egui::{Color32, RichText};
use planner_core::Allocation;
use tree_data::{
    JsonFileSource, NodeIdx, NodeKind, PassiveTree, SyntheticParams, SyntheticSource, TreeSource,
};
use view::{Event, Mark, TreeView};

struct Args {
    tree: Option<PathBuf>,
    dump: Option<PathBuf>,
    synthetic: SyntheticParams,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args { tree: None, dump: None, synthetic: SyntheticParams::default() };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--tree" => args.tree = Some(value()?.into()),
            "--dump" => args.dump = Some(value()?.into()),
            "--rings" => args.synthetic.rings = value()?.parse().map_err(|e| format!("--rings: {e}"))?,
            "--seed" => args.synthetic.seed = value()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "-h" | "--help" => {
                println!("usage: poe2-planner [--tree <file.json>] [--rings <n>] [--seed <n>] [--dump <out.json>]");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(args)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse_args()?;
    if let Some(out) = &args.dump {
        let raw = tree_data::synthetic::generate(&args.synthetic);
        std::fs::write(out, tree_data::loader::to_json(&raw))?;
        println!("wrote {} nodes to {}", raw.nodes.len(), out.display());
        return Ok(());
    }
    let source: Box<dyn TreeSource> = match args.tree {
        Some(path) => Box::new(JsonFileSource { path }),
        None => Box::new(SyntheticSource(args.synthetic)),
    };
    let t0 = Instant::now();
    let tree = tree_data::load(source.as_ref())?;
    let load_ms = t0.elapsed().as_secs_f32() * 1000.0;
    for w in tree.warnings.iter().take(20) {
        eprintln!("warning: {w}");
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PoE2 Planner")
            .with_inner_size([1400.0, 900.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    let describe = source.describe();
    eframe::run_native(
        "PoE2 Planner",
        options,
        Box::new(move |_cc| Ok(Box::new(PlannerApp::new(tree, describe, load_ms)))),
    )?;
    Ok(())
}

struct PlannerApp {
    tree: PassiveTree,
    source: String,
    load_ms: f32,
    class: u32,
    alloc: Allocation,
    view: TreeView,
    marks: Vec<Mark>,
    marked: Vec<NodeIdx>,
    preview_for: Option<NodeIdx>,
    alloc_version: u64,
    preview_version: u64,
    frames: VecDeque<Instant>,
    continuous: bool,
    status: String,
}

impl PlannerApp {
    fn new(tree: PassiveTree, source: String, load_ms: f32) -> Self {
        let start = tree.class_start(0).unwrap_or(0);
        let alloc = Allocation::new(&tree, start);
        let view = TreeView::new(&tree);
        let marks = vec![Mark::None; tree.nodes.len()];
        Self {
            tree,
            source,
            load_ms,
            class: 0,
            alloc,
            view,
            marks,
            marked: Vec::new(),
            preview_for: None,
            alloc_version: 0,
            preview_version: u64::MAX,
            frames: VecDeque::new(),
            continuous: false,
            status: String::new(),
        }
    }

    fn set_class(&mut self, class: u32) {
        if let Some(start) = self.tree.class_start(class) {
            self.class = class;
            self.alloc = Allocation::new(&self.tree, start);
            self.alloc_version += 1;
            self.view.focus(self.tree.node(start).pos);
        }
    }

    /// Recompute the hover preview only when the hovered node or allocation changed.
    fn update_preview(&mut self) {
        let hovered = self.view.hovered;
        if hovered == self.preview_for && self.preview_version == self.alloc_version {
            return;
        }
        for &n in &self.marked {
            self.marks[n as usize] = Mark::None;
        }
        self.marked.clear();
        if let Some(n) = hovered {
            if self.alloc.is_allocated(n) {
                self.marked = self.alloc.refund_set(&self.tree, n);
                for &m in &self.marked {
                    self.marks[m as usize] = Mark::Refund;
                }
            } else if let Some(path) = self.alloc.path_to(&self.tree, n) {
                for &m in &path {
                    self.marks[m as usize] = Mark::Path;
                }
                self.marked = path;
            }
        }
        self.preview_for = hovered;
        self.preview_version = self.alloc_version;
    }

    fn fps(&mut self) -> f32 {
        let now = Instant::now();
        self.frames.push_back(now);
        while self.frames.front().is_some_and(|t| now.duration_since(*t).as_secs_f32() > 1.0) {
            self.frames.pop_front();
        }
        self.frames.len() as f32
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let classes: Vec<(u32, String)> = self
                .tree
                .class_starts()
                .into_iter()
                .map(|(c, _)| {
                    let name = self.tree.classes.get(c as usize).map_or(format!("Class {c}"), |d| d.name.clone());
                    (c, name)
                })
                .collect();
            let current = classes.iter().find(|(c, _)| *c == self.class).map_or("-".into(), |(_, n)| n.clone());
            let mut pick = None;
            egui::ComboBox::from_label("Class").selected_text(current).show_ui(ui, |ui| {
                for (c, name) in &classes {
                    if ui.selectable_label(*c == self.class, name).clicked() {
                        pick = Some(*c);
                    }
                }
            });
            if let Some(c) = pick {
                self.set_class(c);
            }
            if ui.button("Reset").clicked() {
                self.set_class(self.class);
            }
            if ui.button("Fit").clicked() {
                self.view.fit();
            }
            ui.separator();
            ui.label(RichText::new(format!("Points: {}", self.alloc.points_spent())).strong());
            ui.separator();
            ui.checkbox(&mut self.continuous, "Continuous repaint (benchmark)");
            ui.separator();
            ui.label(RichText::new(&self.status).color(Color32::LIGHT_RED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · {} nodes · {} edges · built in {:.0} ms",
                        self.source,
                        self.tree.nodes.len(),
                        self.tree.edges.len(),
                        self.load_ms
                    ))
                    .weak(),
                );
            });
        });
    }

    fn tooltip(&self, ctx: &egui::Context, n: NodeIdx) {
        let Some(pointer) = ctx.pointer_hover_pos() else { return };
        let node = self.tree.node(n);
        egui::Area::new(egui::Id::unique("node_tooltip"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pointer + egui::vec2(18.0, 18.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(320.0);
                    let kind = match node.kind() {
                        NodeKind::Normal => "Passive",
                        NodeKind::Attribute => "Attribute",
                        NodeKind::Notable => "Notable",
                        NodeKind::Keystone => "Keystone",
                        NodeKind::JewelSocket => "Jewel Socket",
                        NodeKind::ClassStart => "Class Start",
                        NodeKind::AscendancyStart => "Ascendancy Start",
                    };
                    ui.label(RichText::new(&node.name).strong().size(16.0).color(Color32::from_rgb(232, 210, 150)));
                    ui.label(RichText::new(kind).weak());
                    for s in &node.stats {
                        ui.label(RichText::new(s).color(Color32::from_rgb(140, 160, 230)));
                    }
                    ui.separator();
                    let hint = if self.alloc.is_allocated(n) {
                        let k = self.marked.len();
                        if k == 0 { "Class start".to_owned() } else { format!("Right-click: refund {k} point(s)") }
                    } else if self.marked.is_empty() {
                        "Unreachable".to_owned()
                    } else {
                        format!("Left-click: allocate {} point(s)", self.marked.len())
                    };
                    ui.label(RichText::new(hint).small().weak());
                    ui.label(RichText::new(format!("id {} · group {} · orbit {}:{}", node.id, node.group, node.orbit, node.orbit_index)).small().weak());
                });
            });
    }
}

impl eframe::App for PlannerApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        let fps = self.fps();
        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            // Preview reflects the hover from the previous frame; it is
            // recomputed below if the hover changed, so it lags at most one frame.
            let (response, event) = self.view.show(ui, &self.tree, &self.alloc, &self.marks);
            match event {
                Some(Event::Allocate(n)) => {
                    match self.alloc.allocate_path(&self.tree, n) {
                        Some(_) => self.status.clear(),
                        None => self.status = "Node is not reachable from this class".into(),
                    }
                    self.alloc_version += 1;
                }
                Some(Event::Refund(n)) => {
                    self.alloc.refund_cascade(&self.tree, n);
                    self.status.clear();
                    self.alloc_version += 1;
                }
                None => {}
            }
            let changed = self.view.hovered != self.preview_for || self.preview_version != self.alloc_version;
            self.update_preview();
            if changed {
                ctx.request_repaint();
            }

            let s = self.view.stats;
            let text = format!(
                "{fps:.0} FPS · frame cpu {:.2} ms (tree {:.2} ms) · {} nodes / {} edges visible · zoom {:.3}",
                frame.info().cpu_usage.unwrap_or(0.0) * 1000.0,
                s.paint_ms,
                s.nodes,
                s.edges,
                self.view.zoom()
            );
            ui.painter().text(
                response.rect.left_top() + egui::vec2(8.0, 6.0),
                egui::Align2::LEFT_TOP,
                text,
                egui::FontId::monospace(12.0),
                Color32::from_gray(170),
            );
        });

        if let Some(n) = self.view.hovered {
            self.tooltip(ctx, n);
        }
        if self.continuous {
            ctx.request_repaint();
        }
    }
}
