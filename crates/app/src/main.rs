//! PoE2 passive tree planner — desktop entry point (and a web entry stub).
//!
//! ```text
//! poe2-planner [--data <export dir>] [--tree <file.json>] [--synthetic [--rings <n>] [--seed <n>]]
//!              [--mcp]
//!              [--dump <out.json>]
//! ```
//! By default the tree and art are read from a local clone of GGG's export
//! at `data/upstream/poe2-skilltree-export`, else from a per-user cache that is
//! downloaded from GGG's GitHub on first run; failing that, a synthetic tree.

// Release builds are a windowed program: no console window opens next to the app. Agent mode
// (`--mcp`) still works, since Claude Code hands the process its own stdin/stdout pipes.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
mod agent;
mod art;
mod bench;
mod character;
mod command;
mod compare;
#[cfg(not(target_arch = "wasm32"))]
mod data_fetch;
mod focus;
mod levelling;
mod presets;
mod rules;
mod search;
mod sell;
mod session;
mod settings;
mod share;
mod shortcuts;
mod stats;
mod suggest;
mod theme;
mod view;

use std::collections::VecDeque;

use eframe::egui;
use egui::{Color32, RichText};
use planner_core::{Allocation, Attribute};
use tree_data::{NodeIdx, NodeKind, PassiveTree};
use view::{Backdrop, Event, Mark, TreeView};
use web_time::Instant;

use art::Art;
use character::{CharacterView, Tab};
use command::Command;
use focus::Focus;
use levelling::Levelling;
use search::{Search, SearchIndex};
use stats::StatsPanel;
use suggest::Suggest;

pub const DEFAULT_DATA_DIR: &str = "data/upstream/poe2-skilltree-export";

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::PathBuf;

    use super::*;
    use tree_data::{
        GggExportSource, JsonFileSource, SyntheticParams, SyntheticSource, TreeSource,
    };

    struct Args {
        data: Option<PathBuf>,
        tree: Option<PathBuf>,
        dump: Option<PathBuf>,
        fetch_tree: Option<PathBuf>,
        synthetic: bool,
        mcp: bool,
        params: SyntheticParams,
    }

    fn parse_args() -> Result<Args, String> {
        let mut args = Args {
            data: None,
            tree: None,
            dump: None,
            fetch_tree: None,
            synthetic: false,
            mcp: false,
            params: SyntheticParams::default(),
        };
        let mut it = std::env::args().skip(1);
        while let Some(a) = it.next() {
            let mut value = || it.next().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--data" => args.data = Some(value()?.into()),
                "--tree" => args.tree = Some(value()?.into()),
                "--dump" => args.dump = Some(value()?.into()),
                "--fetch-tree" => args.fetch_tree = Some(value()?.into()),
                "--synthetic" => args.synthetic = true,
                "--mcp" => args.mcp = true,
                "--rings" => {
                    args.synthetic = true;
                    args.params.rings = value()?.parse().map_err(|e| format!("--rings: {e}"))?;
                }
                "--seed" => {
                    args.params.seed = value()?.parse().map_err(|e| format!("--seed: {e}"))?
                }
                "-h" | "--help" => {
                    println!(
                        "usage: poe2-planner [--data <export dir>] [--tree <file.json>] \
                         [--synthetic [--rings <n>] [--seed <n>]] [--dump <out.json>] [--mcp]\n\
                         --mcp: serve the agent API (MCP) over stdin/stdout; drives the open \
                         Ariadne window, or opens one on the first tool call\n\
                         default data dir: {DEFAULT_DATA_DIR}"
                    );
                    std::process::exit(0);
                }
                other => return Err(format!("unknown argument {other}")),
            }
        }
        Ok(args)
    }

    pub fn main() -> Result<(), Box<dyn std::error::Error>> {
        let args = parse_args()?;
        if let Some(out) = &args.dump {
            let raw = tree_data::synthetic::generate(&args.params);
            std::fs::write(out, tree_data::loader::to_json(&raw))?;
            println!("wrote {} nodes to {}", raw.nodes.len(), out.display());
            return Ok(());
        }
        if let Some(dest) = args.fetch_tree.clone() {
            return data_fetch::run_window(dest);
        }
        let data_dir = match args.data.clone() {
            Some(d) => d,
            None if args.synthetic || args.tree.is_some() => PathBuf::from(DEFAULT_DATA_DIR),
            None => data_fetch::resolve(DEFAULT_DATA_DIR)
                .unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR)),
        };
        let _ = share::DATA_DIR.set(data_dir.clone());
        let (source, assets): (Box<dyn TreeSource>, Option<PathBuf>) = if let Some(path) = args.tree
        {
            (Box::new(JsonFileSource { path }), None)
        } else if !args.synthetic && data_dir.join("data.json").exists() {
            let assets = data_dir.join("assets");
            (Box::new(GggExportSource { dir: data_dir }), Some(assets))
        } else {
            if !args.synthetic {
                eprintln!(
                    "{} not found; using a synthetic tree",
                    data_dir.join("data.json").display()
                );
            }
            (Box::new(SyntheticSource(args.params)), None)
        };
        let t0 = Instant::now();
        let tree = tree_data::load(source.as_ref())?;
        let load_ms = t0.elapsed().as_secs_f32() * 1000.0;
        for w in tree.warnings.iter().take(20) {
            eprintln!("warning: {w}");
        }

        // Window size, position and panel sizes; eframe writes this file itself.
        let layout = session::files::path().map(|p| p.with_extension("window.ron"));
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("Ariadne - PoE2")
                // Fits a 1080p screen at 125% scaling, so `centered` works.
                .with_inner_size([1280.0, 760.0])
                .with_min_inner_size([800.0, 500.0]),
            renderer: eframe::Renderer::Wgpu,
            // First run: the middle of the screen, not where Windows cascades it. Later runs:
            // where the window was (`centered` would override the saved position).
            centered: !layout.as_ref().is_some_and(|p| p.exists()),
            persistence_path: layout,
            ..Default::default()
        };
        let describe = source.describe();
        // `--mcp`: serve the agent API first and open the window (and load the art) only when
        // the agent first calls a tool. Claude Code starts this server for every session in
        // the project, so most launches never need a window at all.
        let mut agent_host = None;
        if args.mcp {
            let mut host = agent::Host::default();
            host.start_stdio();
            if !host.wait_for_first_call() {
                return Ok(());
            }
            agent_host = Some(host);
        }
        eframe::run_native(
            "Ariadne",
            options,
            Box::new(move |cc| {
                theme::apply(&cc.egui_ctx);
                #[cfg(windows)]
                theme::dark_title_bar(cc);
                let art = match &assets {
                    Some(dir) => Art::load_dir(&cc.egui_ctx, dir),
                    None => Art::empty(),
                };
                let mut app = PlannerApp::new(tree, art, describe, load_ms);
                // Benchmarks start from a clean tree and never touch the saved session.
                if app.bench.is_none() {
                    app.load_session();
                }
                if let Some(host) = agent_host.take() {
                    // Already serving stdio; its first request waits in the channel.
                    app.agent = host;
                }
                app.agent.set_ctx(&cc.egui_ctx);
                // Agents reach this window through the local link unless Settings says no.
                if app.bench.is_none() {
                    app.agent.set_link_on(!app.settings.agent_off);
                }
                // A request that arrived before the context existed found nothing to wake.
                cc.egui_ctx.request_repaint();
                Ok(Box::new(app))
            }),
        )?;
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::main()
}

/// Web build: runs the synthetic tree for now.
/// TODO(web): fetch `data.json` and the atlases over HTTP (same files as the
/// desktop build reads from disk) and feed them to `tree_data::ggg::parse`.
#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast;

    let tree = PassiveTree::build(tree_data::synthetic::generate(&Default::default()));
    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("the_canvas_id"))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .expect("a <canvas id=\"the_canvas_id\"> element");
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(move |_cc| {
                    Ok(Box::new(PlannerApp::new(
                        tree,
                        Art::empty(),
                        "synthetic tree".into(),
                        0.0,
                    )))
                }),
            )
            .await;
        if let Err(e) = result {
            web_sys::console::error_1(&e);
        }
    });
}

struct PlannerApp {
    tree: PassiveTree,
    art: Art,
    backdrops: Vec<Backdrop>,
    /// (class, ascendancy) the backdrops were built for.
    backdrops_for: (u32, Option<String>),
    source: String,
    load_ms: f32,
    /// Selectable classes: (class index, name).
    classes: Vec<(u32, String)>,
    class: u32,
    alloc: Allocation,
    view: TreeView,
    search: Search,
    search_index: SearchIndex,
    focus: Focus,
    stats: StatsPanel,
    compare: compare::Compare,
    levelling: Levelling,
    suggest: Suggest,
    settings: settings::Settings,
    shortcuts: shortcuts::Shortcuts,
    marks: Vec<Mark>,
    marked: Vec<NodeIdx>,
    preview_for: Option<NodeIdx>,
    alloc_version: u64,
    preview_version: u64,
    frames: VecDeque<Instant>,
    continuous: bool,
    /// Node the right-click menu is open for.
    menu_node: Option<NodeIdx>,
    bench: Option<bench::Bench>,
    status: String,
    share: share::Share,
    tab: Tab,
    character: CharacterView,
    sell: sell::Sell,
    autosave: session::Autosave,
    /// Class and build from before the last Reset (one-step undo).
    reset_undo: Option<(u32, Allocation)>,
    /// Side panel whose title is being dragged over the other one, this frame.
    drop_hint: Option<Slot>,
    /// Agent control API (MCP); see `agent`.
    #[cfg(not(target_arch = "wasm32"))]
    agent: agent::Host,
}

impl PlannerApp {
    fn new(mut tree: PassiveTree, art: Art, source: String, load_ms: f32) -> Self {
        // Ascendancies are shown in the central class circle, as in the game.
        tree.center_ascendancies();
        // Placeholder classes (no ascendancies) are hidden when real ones exist.
        let has_asc = tree.classes.iter().any(|c| !c.ascendancies.is_empty());
        let mut classes: Vec<(u32, String)> = tree
            .class_starts()
            .into_iter()
            .filter(|&(c, _)| {
                !has_asc
                    || tree
                        .classes
                        .get(c as usize)
                        .is_some_and(|d| !d.ascendancies.is_empty())
            })
            .map(|(c, _)| {
                (
                    c,
                    tree.classes
                        .get(c as usize)
                        .map_or(format!("Class {c}"), |d| d.name.clone()),
                )
            })
            .collect();
        classes.dedup();
        let class = classes.first().map_or(0, |c| c.0);
        let start = tree.class_start(class).unwrap_or(0);
        let alloc = Allocation::new(&tree, start);
        let view = TreeView::new(&tree);
        let search_index = SearchIndex::new(&tree);
        let focus = Focus::new(&tree);
        let stats = StatsPanel::new(&tree);
        let marks = vec![Mark::None; tree.nodes.len()];
        Self {
            tree,
            art,
            // Built on the first frame by `sync_backdrops`.
            backdrops: Vec::new(),
            backdrops_for: (u32::MAX, None),
            source,
            load_ms,
            classes,
            class,
            alloc,
            view,
            search: Search::default(),
            search_index,
            focus,
            stats,
            compare: Default::default(),
            levelling: Levelling::default(),
            suggest: Suggest::default(),
            settings: Default::default(),
            shortcuts: Default::default(),
            marks,
            marked: Vec::new(),
            preview_for: None,
            alloc_version: 0,
            preview_version: u64::MAX,
            frames: VecDeque::new(),
            continuous: false,
            menu_node: None,
            bench: bench::Bench::from_env(),
            status: String::new(),
            share: Default::default(),
            tab: Tab::default(),
            character: CharacterView::default(),
            sell: Default::default(),
            autosave: Default::default(),
            reset_undo: None,
            drop_hint: None,
            #[cfg(not(target_arch = "wasm32"))]
            agent: Default::default(),
        }
    }

    fn set_class(&mut self, class: u32) {
        if let Some(start) = self.tree.class_start(class) {
            // The camera stays put; the centre art follows in `sync_backdrops`.
            self.class = class;
            self.alloc = Allocation::new(&self.tree, start);
            self.alloc_version += 1;
        }
    }

    fn apply_import(&mut self, imp: share::Imported) {
        self.class = imp.class;
        self.alloc = imp.alloc;
        self.alloc_version += 1;
        self.view.fit();
    }

    /// Rebuild the centre art when the class or ascendancy changed, whatever
    /// changed it (toolbar, import, saved build).
    fn sync_backdrops(&mut self) {
        let asc = self.alloc.ascendancy();
        if self.backdrops_for.0 == self.class && self.backdrops_for.1.as_deref() == asc {
            return;
        }
        self.backdrops = backdrops(&self.tree, self.class, asc);
        self.backdrops_for = (self.class, asc.map(str::to_owned));
        if let Some(c) = self.tree.classes.get(self.class as usize) {
            // Only this class's art is drawn, so only it is kept at full size.
            self.art
                .want_full(&format!("background-{}", c.name.to_lowercase()));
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
        self.stats.clear_delta();
        if let Some(n) = hovered {
            if self.alloc.is_allocated(n) {
                self.marked = self.alloc.refund_set(&self.tree, n);
                for &m in &self.marked {
                    self.marks[m as usize] = Mark::Refund;
                }
                self.stats.set_delta(&self.marked, false);
            } else if let Some(path) = self.alloc.path_to(&self.tree, n) {
                for &m in &path {
                    self.marks[m as usize] = Mark::Path;
                }
                self.marked = path;
                self.stats.set_delta(&self.marked, true);
            }
        }
        self.preview_for = hovered;
        self.preview_version = self.alloc_version;
    }

    fn fps(&mut self) -> f32 {
        let now = Instant::now();
        self.frames.push_back(now);
        while self
            .frames
            .front()
            .is_some_and(|t| now.duration_since(*t).as_secs_f32() > 1.0)
        {
            self.frames.pop_front();
        }
        self.frames.len() as f32
    }

    /// The first row: which page is shown, and the imported character.
    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (tab, name) in [
                (Tab::Tree, "Tree".to_owned()),
                (Tab::Gear, "Gear".to_owned()),
                (Tab::Skills, "Skills".to_owned()),
                (Tab::Sell, self.sell.tab_name()),
            ] {
                ui.selectable_value(&mut self.tab, tab, RichText::new(name).size(15.0));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.character.import_button(ui);
                if let Some(title) = self.character.title() {
                    ui.label(title);
                }
                // The Tree tab shows messages in its own toolbar.
                if self.tab != Tab::Tree && !self.status.is_empty() {
                    let text = RichText::new(&self.status).color(Color32::LIGHT_RED);
                    ui.add(egui::Label::new(text).truncate());
                }
            });
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let current = self
                .classes
                .iter()
                .find(|(c, _)| *c == self.class)
                .map_or("-".into(), |(_, n)| n.clone());
            let mut pick = None;
            egui::ComboBox::from_id_salt("class")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (c, name) in &self.classes {
                        if ui.selectable_label(*c == self.class, name).clicked() {
                            pick = Some(*c);
                        }
                    }
                });
            if let Some(c) = pick {
                self.act(Command::SetClass(c));
            }

            let ascendancies: Vec<(String, String)> = self
                .tree
                .classes
                .get(self.class as usize)
                .map(|c| {
                    c.ascendancies
                        .iter()
                        .filter(|a| {
                            !a.name.is_empty() && self.tree.ascendancy_start(&a.id).is_some()
                        })
                        .map(|a| (a.id.clone(), a.name.clone()))
                        .collect()
                })
                .unwrap_or_default();
            if !ascendancies.is_empty() {
                let current = self.alloc.ascendancy().map(str::to_owned);
                let label = ascendancies
                    .iter()
                    .find(|(id, _)| Some(id) == current.as_ref())
                    .map_or("No ascendancy".to_owned(), |(_, n)| n.clone());
                let mut pick: Option<Option<String>> = None;
                egui::ComboBox::from_id_salt("ascendancy")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(current.is_none(), "No ascendancy")
                            .clicked()
                        {
                            pick = Some(None);
                        }
                        for (id, name) in &ascendancies {
                            if ui
                                .selectable_label(current.as_ref() == Some(id), name)
                                .clicked()
                            {
                                pick = Some(Some(id.clone()));
                            }
                        }
                    });
                if let Some(p) = pick {
                    self.act(Command::SetAscendancy(p));
                }
            }

            if ui.button("Reset").clicked() {
                self.act(Command::Reset);
            }
            if self.reset_undo.is_some()
                && ui
                    .button("Undo reset")
                    .on_hover_text("Bring back the build from before Reset (Ctrl+Z)")
                    .clicked()
            {
                self.act(Command::UndoReset);
            }
            if ui.button("Fit").clicked() {
                self.act(Command::FitView);
            }
            if ui.button("Share…").clicked() {
                self.share.open = !self.share.open;
            }
            ui.separator();
            let p = self.alloc.points(&self.tree);
            ui.label(
                RichText::new(format!(
                    "Points: {}/{}  Ascendancy: {}/{}",
                    p.passive_spent, p.passive_max, p.ascendancy_spent, p.ascendancy_max
                ))
                .strong(),
            );
            ui.separator();
            if self.bench_ui() {
                ui.checkbox(&mut self.continuous, "Continuous repaint (benchmark)");
                ui.separator();
            }
            // A message takes the place of the data line; cut to fit, the full text on hover.
            if !self.status.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(&self.status).color(Color32::LIGHT_RED))
                        .truncate(),
                );
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let loading = if self.art.is_loading() {
                    " · loading art…"
                } else {
                    ""
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{} · {} nodes · {} edges · built in {:.0} ms{loading}",
                            self.source,
                            self.tree.nodes.len(),
                            self.tree.edges.len(),
                            self.load_ms
                        ))
                        .weak(),
                    )
                    .truncate(),
                );
            });
        });
    }

    /// Benchmark controls and the FPS line: debug builds, or `ARIADNE_BENCH` set.
    /// Answer waiting agent requests (see `agent`). One empty-channel check when idle.
    #[cfg(not(target_arch = "wasm32"))]
    fn drain_agent(&mut self, ctx: &egui::Context) {
        let mut any = false;
        while let Some(job) = self.agent.next_job() {
            let r = agent::handle(self, job.req);
            let _ = job.reply.send(r);
            any = true;
        }
        if any {
            ctx.request_repaint();
        }
    }

    /// Run the UI actions collected this frame and repaint so their effect shows at once.
    fn act_all(&mut self, ctx: &egui::Context, cmds: &mut Vec<Command>) {
        if cmds.is_empty() {
            return;
        }
        for cmd in cmds.drain(..) {
            self.act(cmd);
        }
        ctx.request_repaint();
    }

    fn bench_ui(&self) -> bool {
        cfg!(debug_assertions) || self.bench.is_some()
    }

    /// Left-click logic: levelling click, else allocate the path to `n`.
    fn allocate_node(&mut self, n: NodeIdx) {
        if !self.levelling.click(&self.tree, &self.alloc, n) {
            self.act(Command::Allocate(n));
        }
    }

    /// Alt+click: hide the node (or its group); unhide it if hidden.
    fn toggle_hidden(&mut self, n: NodeIdx, group: bool) {
        let hidden = !self.focus.is_manually_hidden(n);
        self.act(Command::SetHidden {
            node: n,
            group,
            hidden,
        });
    }

    /// Right-click menu of a node: attribute choice, refund, hide.
    fn node_menu(&mut self, ui: &mut egui::Ui, n: NodeIdx) {
        let allocated = self.alloc.is_allocated(n);
        if allocated && self.tree.node(n).flags.attribute {
            let cur = self.alloc.attribute(n);
            for (a, name) in [
                (Attribute::Strength, "Strength"),
                (Attribute::Dexterity, "Dexterity"),
                (Attribute::Intelligence, "Intelligence"),
            ] {
                let text = format!("+5 to {name}");
                if ui.radio(cur == Some(a), text).clicked() {
                    self.act(Command::SetAttribute(n, a));
                    ui.close();
                }
            }
            ui.separator();
        }
        if !allocated
            && ui
                .add(egui::Button::new("Allocate").shortcut_text("Left-click"))
                .clicked()
        {
            self.allocate_node(n);
            ui.close();
        }
        if allocated && ui.button("Refund").clicked() {
            self.act(Command::Refund(n));
            ui.close();
        }
        let verb = if self.focus.is_manually_hidden(n) {
            "Unhide"
        } else {
            "Hide"
        };
        for (group, what, keys) in [
            (false, "node", "Alt+click"),
            (true, "group", "Alt+Shift+click"),
        ] {
            if ui
                .add(egui::Button::new(format!("{verb} {what}")).shortcut_text(keys))
                .clicked()
            {
                self.toggle_hidden(n, group);
                ui.close();
            }
        }
        let hidden_n = self.focus.hidden_count();
        if hidden_n > 0 && ui.button(format!("Unhide all ({hidden_n})")).clicked() {
            self.act(Command::UnhideAll);
            ui.close();
        }
    }

    /// Stats and Suggestions share one column on the right. When both are open they are
    /// stacked, with a divider that can be dragged; dragging a title onto the other panel (or
    /// its arrow button) swaps them.
    fn side_column(&mut self, ui: &mut egui::Ui, cmds: &mut Vec<Command>) {
        const MIN_HEIGHT: f32 = 120.0;
        let (stats, suggest) = (self.stats.open, self.settings.node_suggestions);
        if !stats && !suggest {
            return;
        }
        let flipped = self.settings.suggestions_on_top;
        egui::Panel::right("side_column")
            .default_size(340.0)
            .show(ui, |ui| {
                let column = ui.max_rect();
                // The Suggestions panel is the upper one if it is flipped or alone.
                let upper_is_stats = stats && !(suggest && flipped);
                let mut divider = column.bottom();
                if stats && suggest {
                    let h = ui.available_height();
                    divider = egui::Panel::bottom("side_lower")
                        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                            top: 8,
                            ..Default::default()
                        }))
                        .resizable(true)
                        .default_size(h * 0.5)
                        .size_range(MIN_HEIGHT..=(h - MIN_HEIGHT).max(MIN_HEIGHT))
                        .show(ui, |ui| {
                            // Keep the height when the content is short.
                            ui.set_min_height(ui.available_height());
                            self.side_panel(ui, !upper_is_stats, Some(Slot::Lower), cmds)
                        })
                        .response
                        .rect
                        .top();
                }
                let slot = (stats && suggest).then_some(Slot::Upper);
                self.side_panel(ui, upper_is_stats, slot, cmds);

                // While a title is held over the other panel: show where it will land.
                if let Some(slot) = self.drop_hint.take() {
                    let target = match slot {
                        Slot::Upper => column.with_min_y(divider),
                        Slot::Lower => column.with_max_y(divider),
                    };
                    let color = ui.visuals().selection.bg_fill;
                    ui.painter()
                        .rect_filled(target, 4.0, color.gamma_multiply(0.25));
                    ui.painter().rect_stroke(
                        target,
                        4.0,
                        egui::Stroke::new(2.0, color),
                        egui::StrokeKind::Inside,
                    );
                }
            });
    }

    /// One panel of the side column: Stats or Suggestions. `slot` is set when both are open.
    fn side_panel(
        &mut self,
        ui: &mut egui::Ui,
        is_stats: bool,
        slot: Option<Slot>,
        cmds: &mut Vec<Command>,
    ) {
        let title = if is_stats { "Stats" } else { "Suggestions" };
        match panel_header(ui, title, slot) {
            Some(Header::Close) if is_stats => self.stats.open = false,
            Some(Header::Close) => self.settings.node_suggestions = false,
            Some(Header::Swap) => {
                self.settings.suggestions_on_top = !self.settings.suggestions_on_top;
            }
            Some(Header::OverOther) => self.drop_hint = slot,
            None => {}
        }
        if is_stats {
            self.stats.contents(ui);
            return;
        }
        match self.suggest.contents(ui, &self.tree) {
            Some(suggest::Action::Jump(n)) => cmds.push(Command::FocusNode(n)),
            Some(suggest::Action::Allocate(n)) => cmds.push(Command::Allocate(n)),
            None => {}
        }
    }

    /// Node to show a tooltip for: none while the node menu is open, as it would cover the menu.
    fn tooltip_node(&self) -> Option<NodeIdx> {
        self.view.hovered.filter(|_| self.menu_node.is_none())
    }

    fn tooltip(&self, ctx: &egui::Context, n: NodeIdx) {
        let Some(pointer) = ctx.pointer_hover_pos() else {
            return;
        };
        let node = self.tree.node(n);
        egui::Area::new(egui::Id::unique("node_tooltip"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pointer + egui::vec2(18.0, 18.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(360.0);
                    let kind = kind_name(node.kind());
                    ui.label(
                        RichText::new(&node.name)
                            .strong()
                            .size(16.0)
                            .color(Color32::from_rgb(232, 210, 150)),
                    );
                    ui.label(RichText::new(kind).weak());
                    let chosen = self
                        .alloc
                        .attribute(n)
                        .filter(|_| self.alloc.is_allocated(n));
                    for s in &node.stats {
                        let s = &attribute_line(s, chosen);
                        ui.label(RichText::new(s).color(Color32::from_rgb(140, 160, 230)));
                    }
                    stats::delta_ui(ui, &self.stats.delta);
                    ui.separator();
                    // Points, not nodes: starts and GGG "free" nodes cost none.
                    let k = self
                        .marked
                        .iter()
                        .filter(|&&m| planner_core::costs_point(self.tree.node(m)))
                        .count();
                    let points = |k: usize| match k {
                        0 => "free".to_owned(),
                        1 => "1 point".to_owned(),
                        k => format!("{k} points"),
                    };
                    let hint = if self.alloc.is_allocated(n) {
                        if self.marked.is_empty() {
                            "Start node".to_owned()
                        } else {
                            format!("Right-click: menu (refund: {})", points(k))
                        }
                    } else if self.marked.is_empty() {
                        "Unreachable".to_owned()
                    } else {
                        format!("Left-click: allocate ({})", points(k))
                    };
                    ui.label(RichText::new(hint).small().weak());
                    ui.label(
                        RichText::new(format!(
                            "id {} · group {} · orbit {}:{}",
                            node.id, node.group, node.orbit, node.orbit_index
                        ))
                        .small()
                        .weak(),
                    );
                });
            });
    }
}

/// Large art under the tree, all in the central ring: the selected
/// ascendancy's background (or the class portrait when none is picked), the
/// ring itself, and its "active" marker rotated toward the selected start.
/// The ascendancy nodes sit on top of their art (see
/// `PassiveTree::center_ascendancies`).
fn backdrops(tree: &PassiveTree, class: u32, ascendancy: Option<&str>) -> Vec<Backdrop> {
    let mut out = Vec::new();
    if !tree.class_starts().is_empty() {
        let center = tree.center();
        let mut add = |atlas: String, key: String, rotation: f32| {
            out.push(Backdrop {
                atlas,
                key,
                center,
                ascendancy: None,
                rotation,
            });
        };
        if let Some(c) = tree.classes.get(class as usize) {
            // Class0 is the base class art; ascendancy i uses Class{i+1}.
            let art = ascendancy
                .and_then(|id| c.ascendancies.iter().position(|a| a.id == id))
                .map_or(0, |i| i + 1);
            add(
                format!("background-{}", c.name.to_lowercase()),
                format!("class{}:Class{art}", c.name),
                0.0,
            );
        }
        add(
            "group-background".into(),
            "startNode:MainCircle".into(),
            0.0,
        );
        if let Some(start) = tree.class_start(class) {
            let angle = tree_data::geometry::angle_of(center, tree.node(start).pos);
            add(
                "group-background".into(),
                "startNode:MainCircleActive".into(),
                angle,
            );
        }
    }
    out
}

/// A "+5 to any Attribute" line rewritten for the chosen attribute.
fn attribute_line(line: &str, chosen: Option<Attribute>) -> String {
    let Some(a) = chosen else {
        return line.to_owned();
    };
    let name = match a {
        Attribute::Strength => "Strength",
        Attribute::Dexterity => "Dexterity",
        Attribute::Intelligence => "Intelligence",
    };
    let lower = line.to_ascii_lowercase();
    match lower.find("any attribute") {
        Some(i) => format!("{}{name}{}", &line[..i], &line[i + "any attribute".len()..]),
        None => line.to_owned(),
    }
}

impl eframe::App for PlannerApp {
    fn on_exit(&mut self) {
        self.flush_session();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        self.art.poll(ctx);
        let fps = self.fps();
        // UI actions collected this frame (no allocation unless one happens).
        let mut cmds: Vec<Command> = Vec::new();
        // Agent requests run before the UI is drawn, so this frame already shows their effect.
        #[cfg(not(target_arch = "wasm32"))]
        self.drain_agent(ctx);
        self.sell.poll(&mut cmds);
        self.act_all(ctx, &mut cmds);
        egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
        let on_tree = self.tab == Tab::Tree;
        if on_tree {
            egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
            egui::Panel::top("search").show(ui, |ui| {
                // Wraps to a second row in a narrow window, so buttons never overlap.
                ui.horizontal_wrapped(|ui| {
                    self.search.ui(ui, &mut cmds);
                    ui.separator();
                    self.focus.ui(ui, &mut cmds);
                    self.stats.toggle(ui);
                    ui.toggle_value(&mut self.settings.node_suggestions, "Suggestions")
                        .on_hover_text("Nodes that fit your build's themes");
                    ui.separator();
                    self.compare.toggle(ui);
                    self.levelling.toggle(ui);
                    self.settings.button(ui);
                    self.shortcuts.button(ui);
                });
            });
        }
        self.act_all(ctx, &mut cmds);
        #[cfg(not(target_arch = "wasm32"))]
        let action = self
            .settings
            .window(ctx, self.autosave.other_label(), |ui| {
                self.agent.settings_ui(ui)
            });
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.settings.agent_off = !self.agent.link_on();
        }
        #[cfg(target_arch = "wasm32")]
        let action = self.settings.window(ctx, None, |_| {});
        match action {
            Some(settings::Action::StartFresh) => cmds.push(Command::StartFresh),
            Some(settings::Action::SwitchToOther) => self.switch_to_other(),
            None => {}
        }
        if on_tree
            && !ctx.egui_wants_keyboard_input()
            && self.reset_undo.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
        {
            cmds.push(Command::UndoReset);
        }
        self.shortcuts.window(ctx);
        if let Some(import) = self.character.import_window(ctx) {
            cmds.push(Command::ImportCharacter {
                text: import.text,
                replace_tree: import.replace_tree,
            });
        }
        if !on_tree {
            egui::CentralPanel::default().show(ui, |ui| match self.tab {
                Tab::Sell => self.sell.page(ui, &mut cmds),
                tab => self.character.page(ui, tab),
            });
            self.act_all(ctx, &mut cmds);
            self.autosave_tick(ctx);
            return;
        }
        if !ctx.egui_wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(egui::Key::H) && !i.modifiers.any())
        {
            cmds.push(Command::SetShowHidden(!self.focus.look.show_hidden));
        }
        self.suggest.set_enabled(self.settings.node_suggestions);
        if let Some(text) = self.share.ui(ctx, &self.tree, &self.alloc) {
            cmds.push(Command::Import(text));
        }
        self.act_all(ctx, &mut cmds);
        self.focus.side_panel(ui, &self.tree, &self.search_index);
        self.stats.update(&self.alloc, self.alloc_version);
        if let Some(n) = self
            .compare
            .ui(ctx, &self.tree, &self.alloc, self.alloc_version)
        {
            cmds.push(Command::FocusNode(n));
        }
        self.levelling
            .sync(&self.tree, &self.alloc, self.alloc_version);
        self.levelling.side_panel(ui, &self.tree, &self.alloc);
        self.suggest
            .update(&self.tree, &self.alloc, self.alloc_version);
        self.side_column(ui, &mut cmds);
        self.act_all(ctx, &mut cmds);
        self.autosave_tick(ctx);
        self.focus
            .update(&self.tree, &self.search, &self.search_index);

        self.sync_backdrops();
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            // The preview reflects the previous frame's hover; it is recomputed
            // below if the hover changed, so it lags at most one frame.
            let (response, event) =
                self.view.show(ui, &self.tree, &self.alloc, &self.marks, &self.focus.look, &self.art, &self.backdrops);
            self.compare.overlay(&ui.painter_at(response.rect), &self.view, &self.tree, response.rect);
            self.suggest.overlay(&ui.painter_at(response.rect), &self.view, &self.tree, response.rect);
            match event {
                Some(Event::Allocate(n)) => self.allocate_node(n),
                Some(Event::Menu(n)) => self.menu_node = Some(n),
                Some(Event::Hide(n, group)) => self.toggle_hidden(n, group),
                None => {
                    if response.secondary_clicked() {
                        self.menu_node = None;
                    }
                }
            }
            // Forget the node once its menu closes, or tooltips stay off for good.
            if let Some(n) = self.menu_node
                && response.context_menu(|ui| self.node_menu(ui, n)).is_none()
            {
                self.menu_node = None;
            }
            let changed = self.view.hovered != self.preview_for || self.preview_version != self.alloc_version;
            self.update_preview();
            if changed {
                ctx.request_repaint();
            }

            self.levelling.paint(&ui.painter_at(response.rect), response.rect, self.view.center(), self.view.zoom(), &self.tree);
            let s = self.view.stats;
            if self.bench_ui() {
            let text = format!(
                "{fps:.0} FPS · frame cpu {:.2} ms (tree {:.2} ms) · {} nodes / {} edges visible · zoom {:.3}",
                frame.info().cpu_usage.unwrap_or(0.0) * 1000.0,
                s.paint_ms,
                s.nodes,
                s.edges,
                self.view.zoom(),
            );
            ui.painter().text(
                response.rect.left_top() + egui::vec2(8.0, 6.0),
                egui::Align2::LEFT_TOP,
                text,
                egui::FontId::monospace(12.0),
                Color32::from_gray(190),
            );
            }
        });

        if let Some(n) = self.tooltip_node() {
            self.tooltip(ctx, n);
        }
        for e in self.art.errors.drain(..) {
            eprintln!("art: {e}");
        }
        if self.bench.is_some() {
            let cpu = frame.info().cpu_usage.unwrap_or(0.0) * 1000.0;
            let step = self
                .bench
                .as_mut()
                .map(|b| b.tick(cpu, self.view.stats.paint_ms));
            match step {
                Some(bench::Step::Begin { fit, query }) => {
                    if fit {
                        self.view.fit();
                    } else if let Some(start) = self.tree.class_start(self.class) {
                        self.view.focus(self.tree.node(start).pos);
                    }
                    self.search.query = query.to_owned();
                }
                Some(bench::Step::Done) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                _ => {}
            }
            ctx.request_repaint();
        }
        if self.continuous {
            ctx.request_repaint();
        }
    }
}

/// Place of a panel in the stacked side column.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Slot {
    Upper,
    Lower,
}

/// What happened in a side panel's title row.
enum Header {
    Close,
    /// Trade places with the other stacked panel.
    Swap,
    /// The title is being dragged and is over the other panel.
    OverOther,
}

/// Small arrow button that moves a stacked panel to the other place. The arrow is painted: the
/// built-in fonts have no arrow glyph (it drew as an empty box).
fn move_button(ui: &mut egui::Ui, slot: Slot) -> egui::Response {
    let (hint, dir) = match slot {
        Slot::Upper => ("Move down", 1.0),
        Slot::Lower => ("Move up", -1.0),
    };
    // Invisible text gives it the same size as the close button.
    let r = ui.small_button(RichText::new("x").color(Color32::TRANSPARENT));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    let c = r.rect.center();
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            c + egui::vec2(-4.0, -2.5 * dir),
            c + egui::vec2(4.0, -2.5 * dir),
            c + egui::vec2(0.0, 3.5 * dir),
        ],
        ui.style().interact(&r).text_color(),
        egui::Stroke::NONE,
    ));
    r.on_hover_text(hint)
}

/// Title row of a side panel. In a stack (`slot`) the title can be dragged onto the other panel.
fn panel_header(ui: &mut egui::Ui, title: &str, slot: Option<Slot>) -> Option<Header> {
    let panel = ui.available_rect_before_wrap();
    ui.horizontal(|ui| {
        let mut action = None;
        let heading = egui::Label::new(RichText::new(title).heading());
        if let Some(slot) = slot {
            let r = ui
                .add(heading.selectable(false).sense(egui::Sense::drag()))
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text("Drag onto the other panel to swap them");
            let over = r.interact_pointer_pos().is_some_and(|p| {
                panel.x_range().contains(p.x)
                    && match slot {
                        Slot::Upper => p.y > panel.bottom(),
                        Slot::Lower => p.y < panel.top(),
                    }
            });
            if r.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if over && r.drag_stopped() {
                action = Some(Header::Swap);
            } else if over && r.dragged() {
                action = Some(Header::OverOther);
            }
        } else {
            ui.add(heading);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("x").on_hover_text("Close").clicked() {
                action = Some(Header::Close);
            }
            if slot.is_some_and(|slot| move_button(ui, slot).clicked()) {
                action = Some(Header::Swap);
            }
        });
        action
    })
    .inner
}

/// Display name of a node kind (tooltip and agent API).
fn kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Normal => "Passive",
        NodeKind::Attribute => "Attribute",
        NodeKind::Notable => "Notable",
        NodeKind::Keystone => "Keystone",
        NodeKind::JewelSocket => "Jewel Socket",
        NodeKind::ClassStart => "Class Start",
        NodeKind::Mastery => "Mastery",
        NodeKind::AscendancyStart => "Ascendancy Start",
        NodeKind::AscendancyNormal => "Ascendancy Passive",
        NodeKind::AscendancyNotable => "Ascendancy Notable",
    }
}

#[cfg(test)]
mod tests {
    use egui::{Event as Ev, PointerButton, Pos2, pos2};

    use super::*;

    fn frame(app: &mut PlannerApp, ctx: &egui::Context, events: Vec<Ev>) {
        frame_at(1600.0, app, ctx, events);
    }

    /// One frame in a window of the given width.
    fn frame_at(width: f32, app: &mut PlannerApp, ctx: &egui::Context, events: Vec<Ev>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(width, 900.0),
            )),
            events,
            ..Default::default()
        };
        let mut f = eframe::Frame::_new_kittest();
        let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut f));
        out.textures_delta.clear();
    }

    fn click(app: &mut PlannerApp, ctx: &egui::Context, pos: Pos2, button: PointerButton) {
        for pressed in [true, false] {
            let modifiers = egui::Modifiers::NONE;
            frame(
                app,
                ctx,
                vec![Ev::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }],
            );
        }
        frame(app, ctx, vec![]);
    }

    /// Regression: after one right-click on a node, no tooltip ever showed again.
    #[test]
    fn tooltip_comes_back_after_the_node_menu_closes() {
        let tree = PassiveTree::build(tree_data::synthetic::generate(&Default::default()));
        let mut app = PlannerApp::new(tree, Art::empty(), String::new(), 0.0);
        let ctx = egui::Context::default();
        frame(&mut app, &ctx, vec![]);

        // Zoom in on a node, then find where it is on screen.
        let n = app.tree.neighbors(app.alloc.start())[0];
        let p = app.tree.node(n).pos;
        app.view.set_camera(p.x, p.y, 0.5);
        let mut at = None;
        for y in (300..600).step_by(5) {
            frame(
                &mut app,
                &ctx,
                vec![Ev::PointerMoved(pos2(800.0, y as f32))],
            );
            if app.view.hovered == Some(n) {
                at = Some(pos2(800.0, y as f32));
                break;
            }
        }
        let at = at.expect("the node is under the pointer somewhere");
        assert_eq!(app.tooltip_node(), Some(n));

        click(&mut app, &ctx, at, PointerButton::Secondary);
        assert_eq!(app.tooltip_node(), None, "the menu is open");

        // Closing it with a click on empty space, then hovering again.
        click(&mut app, &ctx, pos2(5.0, 890.0), PointerButton::Primary);
        frame(&mut app, &ctx, vec![Ev::PointerMoved(at)]);
        frame(&mut app, &ctx, vec![]);
        assert_eq!(app.view.hovered, Some(n));
        assert_eq!(app.tooltip_node(), Some(n));
    }

    /// The toolbar buttons above the side column react to the mouse, also in a narrow window
    /// where the toolbar wraps onto a second row.
    #[test]
    fn toolbar_works_above_the_side_column() {
        let width = 1200.0;
        let tree = PassiveTree::build(tree_data::synthetic::generate(&Default::default()));
        let mut app = PlannerApp::new(tree, Art::empty(), String::new(), 0.0);
        let ctx = egui::Context::default();
        app.stats.open = true;
        app.settings.node_suggestions = true;
        for _ in 0..3 {
            frame_at(width, &mut app, &ctx, vec![]);
        }
        // Click along the toolbar; each button must open its panel. Close it again at once,
        // so the layout stays the same for the rest of the scan.
        let mut seen = [false; 3];
        for y in (40..115).step_by(15) {
            for x in (10..width as i32).step_by(40) {
                let pos = pos2(x as f32, y as f32);
                for pressed in [true, false] {
                    let e = Ev::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    frame_at(width, &mut app, &ctx, vec![Ev::PointerMoved(pos), e]);
                }
                let open = [
                    &mut app.compare.open,
                    &mut app.levelling.open,
                    &mut app.settings.open,
                ];
                for (seen, open) in seen.iter_mut().zip(open) {
                    *seen |= std::mem::take(open);
                }
                (app.stats.open, app.settings.node_suggestions) = (true, true);
                frame_at(width, &mut app, &ctx, vec![]);
            }
        }
        assert_eq!(seen, [true; 3], "Compare, Levelling, Settings");
    }

    /// Stats and Suggestions stack in one column, and each close button closes only its panel.
    #[test]
    fn stacked_panels_close_one_at_a_time() {
        let tree = PassiveTree::build(tree_data::synthetic::generate(&Default::default()));
        let mut app = PlannerApp::new(tree, Art::empty(), String::new(), 0.0);
        let ctx = egui::Context::default();
        app.stats.open = true;
        app.settings.node_suggestions = true;
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        // Click down the column's right edge, where the close buttons are.
        let mut closed = Vec::new();
        for y in (70..890).step_by(8) {
            let before = (app.stats.open, app.settings.node_suggestions);
            click(
                &mut app,
                &ctx,
                pos2(1580.0, y as f32),
                PointerButton::Primary,
            );
            let now = (app.stats.open, app.settings.node_suggestions);
            if now != before {
                closed.push(now);
                // Reopen, so the layout stays the same for the rest of the scan.
                (app.stats.open, app.settings.node_suggestions) = (true, true);
                frame(&mut app, &ctx, vec![]);
            }
        }
        closed.dedup();
        assert_eq!(closed, [(false, true), (true, false)]);
    }

    /// Dragging a title onto the other panel swaps them; dropping it elsewhere does not.
    #[test]
    fn stacked_panels_swap_by_dragging_the_title() {
        let tree = PassiveTree::build(tree_data::synthetic::generate(&Default::default()));
        let mut app = PlannerApp::new(tree, Art::empty(), String::new(), 0.0);
        let ctx = egui::Context::default();
        app.stats.open = true;
        app.settings.node_suggestions = true;
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        let button = |pos, pressed| Ev::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let drag = |app: &mut PlannerApp, from: Pos2, to: Pos2| {
            frame(app, &ctx, vec![Ev::PointerMoved(from)]);
            frame(app, &ctx, vec![button(from, true)]);
            for t in [0.3, 0.7, 1.0] {
                frame(app, &ctx, vec![Ev::PointerMoved(from.lerp(to, t))]);
            }
            frame(app, &ctx, vec![button(to, false)]);
            frame(app, &ctx, vec![]);
        };
        // The upper title is somewhere below the toolbar, at the column's left edge.
        let left = 1600.0 - 330.0;
        let title = (40..200)
            .step_by(4)
            .map(|y| pos2(left, y as f32))
            .find(|&p| {
                drag(&mut app, p, pos2(1500.0, 850.0));
                app.settings.suggestions_on_top
            })
            .expect("dragging the upper title down swaps the panels");
        // Dropped on the tree or inside its own panel: nothing changes.
        drag(&mut app, title, pos2(600.0, 850.0));
        drag(&mut app, title, pos2(1500.0, 250.0));
        assert!(app.settings.suggestions_on_top);
        // The panel now on top can be dragged back down. Just below the middle is enough: the
        // divider stays there even though Stats, now the lower panel, is nearly empty.
        drag(&mut app, title, pos2(1500.0, 600.0));
        assert!(!app.settings.suggestions_on_top);
        // The lower panel's arrow button, next to its close button, swaps them too.
        let swapped = (300..600).step_by(4).any(|y| {
            click(
                &mut app,
                &ctx,
                pos2(1538.0, y as f32),
                PointerButton::Primary,
            );
            app.settings.suggestions_on_top
        });
        assert!(swapped);
    }
}
