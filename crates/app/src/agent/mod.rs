//! Agent control API: an MCP (Model Context Protocol) server inside the app, desktop only.
//!
//! Two ways in:
//! - `poe2-planner --mcp`: MCP over stdio, started by the agent (Claude Code). It drives the
//!   Ariadne window that is already open, through the local link (see `link`); only when no
//!   window is open does it open its own.
//! - Streamable HTTP on 127.0.0.1 with a bearer token, for tools that cannot start a program.
//!   Off by default (Settings).
//!
//! "Allow agent control" in Settings (on by default) is the local link of this window.
//!
//! The server runs on its own thread. Each request becomes a [`Job`] sent over a channel to the
//! UI thread, which drains it once per frame ([`Host::next_job`]) and runs it with
//! [`handle`]: actions go through `PlannerApp::apply`, exactly like the UI. Sending a job wakes
//! the UI with `request_repaint`, so nothing polls and rendering never waits. With no client
//! connected the only cost is one empty-channel check per frame.

mod api;
mod link;
mod server;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use serde_json::Value;
use tokio_util::sync::CancellationToken;

pub use api::{Request, handle};

/// Default port of the HTTP endpoint (`http://127.0.0.1:47117/mcp`).
pub const DEFAULT_PORT: u16 = 47117;

/// How long a request waits for the UI thread before giving up.
const UI_TIMEOUT: Duration = Duration::from_secs(20);

/// Short guide for agents: the MCP `instructions` and the `ariadne://help` resource.
pub const HELP: &str = "\
Ariadne is a Path of Exile 2 passive skill tree planner. This server drives the Ariadne window \
the user already has open: every action shows there at once, and get_build reads the build they \
see. Only when no Ariadne window is open does the first tool call open one.

Tree basics: each class starts at its own node in the big shared tree. Allocating a node also \
allocates the shortest path to it from what is already allocated; each passive costs one point \
(starts and a few free nodes cost none). Notables and keystones are the strong named nodes; \
small nodes and \"+5 to any Attribute\" nodes connect them (attribute nodes take a Strength/\
Dexterity/Intelligence choice). Ascendancy nodes use a separate, small point pool and need an \
ascendancy picked first. Refunding a node also refunds whatever only it connected.

Refer to nodes by GGG node id (\"4739\", always unique) or by name (\"Heavy Buffer\", case-\
insensitive; exact name first, then substring). Many small nodes share a name; an ambiguous \
name returns candidate ids, nearest first.

Tools:
- Read: get_build (class, ascendancy, points, allocated nodes, what the view shows), get_stats \
(summed stats of the allocation), get_node (stats, cost, state), search_nodes (find nodes by \
name or stat words, nearest first, with point cost), path_cost (points and path to a node), \
list_classes (classes and their ascendancies), suggest_nodes (nodes that fit the build's \
themes per point), export_build_code (Path of Building compatible code).
- Build: set_class (clears the tree), set_ascendancy, allocate, refund, set_attribute, \
import_build (code, XML, .build, tree URL or share link), reset_tree.
- View: focus_node (move the camera), fit_view, set_search (highlight), set_tag_filter, \
set_fade_search, hide_nodes, unhide_all, set_show_hidden.
- Sell: get_sell_items (items the player copied from the game to sell), set_item_price \
(show a proposed price for one).
Every tree action returns the new short state (class, ascendancy, points) and the nodes added or \
removed, so no extra read is needed.

Typical flow: get_build, then search_nodes or get_node to find targets, allocate them, \
get_stats to check the result, suggest_nodes for ideas.

Pricing (\"price my items\"): get_sell_items with unpriced_only, then for each item look up \
similar ones on the official trade site in the player's own browser, one search at a time and \
at a human pace; never call the site's internal API. Search by the few modifiers that carry the \
value, with minimums a little below the item's rolls, and ignore the cheapest outliers. Then \
set_item_price. If you cannot browse, say so instead of guessing. The player lists the items \
themselves.";

/// A request waiting for the UI thread, and where its answer goes.
pub struct Job {
    pub req: Request,
    pub reply: tokio::sync::oneshot::Sender<Result<Value, String>>,
}

/// The server side's handle to the UI thread. Cheap to clone.
#[derive(Clone)]
pub struct Bridge {
    tx: Sender<Job>,
    ctx: Arc<OnceLock<egui::Context>>,
    gate: Arc<Gate>,
    /// `--mcp`: until this process opens its own window, requests go to an Ariadne window
    /// that is already open, if there is one.
    forward: bool,
}

impl Bridge {
    /// Run a request on the UI thread and wait for its answer.
    pub async fn call(&self, req: Request) -> Result<Value, String> {
        if self.forward
            && self.gate.is_waiting()
            && let Some(answer) = link::forward(&req).await
        {
            return answer;
        }
        self.gate.set(Gate::OPEN);
        let (reply, rx) = tokio::sync::oneshot::channel();
        self.tx
            .send(Job { req, reply })
            .map_err(|_| "Ariadne is closing.".to_owned())?;
        if let Some(ctx) = self.ctx.get() {
            ctx.request_repaint();
        }
        match tokio::time::timeout(UI_TIMEOUT, rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err("Ariadne is closing.".into()),
            Err(_) => Err(
                "The Ariadne window did not answer in 20 s. If it is minimised, restore it and try again."
                    .into(),
            ),
        }
    }
}

/// `--mcp` start-up gate: the window opens only once the agent first calls a tool, so a
/// Claude session that merely has the server registered never puts a window on screen
/// (or loads the art).
#[derive(Default)]
struct Gate {
    state: Mutex<u8>,
    cv: Condvar,
}

impl Gate {
    const WAITING: u8 = 0;
    const OPEN: u8 = 1;
    const CLOSED: u8 = 2;

    fn is_waiting(&self) -> bool {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) == Self::WAITING
    }

    /// Leave `WAITING` (later calls change nothing).
    fn set(&self, to: u8) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if *s == Self::WAITING {
            *s = to;
            self.cv.notify_all();
        }
    }
}

/// Runs the HTTP endpoint or the local link until dropped.
struct HttpServer {
    cancel: CancellationToken,
}

type LinkServer = HttpServer;

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// App-side state of the agent API: the request channel and the optional HTTP endpoint.
pub struct Host {
    rx: Receiver<Job>,
    bridge: Bridge,
    stdio: bool,
    http: Option<HttpServer>,
    /// The local link of this window, while it runs.
    link: Option<LinkServer>,
    /// The "Allow agent control" checkbox: on by default, saved with the session.
    link_on: bool,
    link_error: String,
    /// The HTTP checkbox.
    allow: bool,
    port: u16,
    token: Option<String>,
    error: String,
    /// Feedback for the last button pressed in Settings.
    notice: &'static str,
}

impl Default for Host {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            rx,
            bridge: Bridge {
                tx,
                ctx: Arc::default(),
                gate: Arc::default(),
                forward: false,
            },
            stdio: false,
            http: None,
            link: None,
            link_on: true,
            link_error: String::new(),
            allow: false,
            port: DEFAULT_PORT,
            token: None,
            error: String::new(),
            notice: "",
        }
    }
}

impl Host {
    /// Lets the server wake the UI when a request arrives.
    pub fn set_ctx(&self, ctx: &egui::Context) {
        let _ = self.bridge.ctx.set(ctx.clone());
    }

    pub fn bridge(&self) -> Bridge {
        self.bridge.clone()
    }

    /// Next waiting request, if any (called once per frame until `None`).
    pub fn next_job(&self) -> Option<Job> {
        self.rx.try_recv().ok()
    }

    /// Serve MCP over this process's stdin/stdout (`--mcp`).
    pub fn start_stdio(&mut self) {
        self.stdio = true;
        self.bridge.forward = true;
        let bridge = self.bridge();
        let gate = Arc::clone(&self.bridge.gate);
        std::thread::Builder::new()
            .name("mcp-stdio".into())
            .spawn(move || {
                if let Err(e) = server::run_stdio(bridge) {
                    eprintln!("mcp (stdio): {e}");
                }
                // The client went away before using a tool: let `main` exit without a window.
                gate.set(Gate::CLOSED);
            })
            .expect("spawn the MCP thread");
    }

    /// Block until the agent first calls a tool (`true`) or the stdio client disconnects
    /// without calling one (`false`). Used by `--mcp` before the window is created.
    pub fn wait_for_first_call(&self) -> bool {
        let gate = &self.bridge.gate;
        let mut s = gate.state.lock().unwrap_or_else(|e| e.into_inner());
        while *s == Gate::WAITING {
            s = gate.cv.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        *s == Gate::OPEN
    }

    /// Whether agents may reach this window through the local link (saved with the session).
    pub fn link_on(&self) -> bool {
        self.link_on
    }

    /// Apply the saved choice and start or stop the local link to match. Called once the
    /// window exists; until then nothing listens.
    pub fn set_link_on(&mut self, on: bool) {
        self.link_on = on;
        self.link_error.clear();
        if !on {
            self.link = None;
            return;
        }
        if self.link.is_some() {
            return;
        }
        let Some(name) = link::name() else {
            return;
        };
        let cancel = CancellationToken::new();
        let (ready_tx, ready_rx) = channel();
        // Requests from the link always run in this window, never forwarded again.
        let (mut bridge, stop) = (self.bridge(), cancel.clone());
        bridge.forward = false;
        let spawned = std::thread::Builder::new()
            .name("agent-link".into())
            .spawn(move || link::serve(bridge, name, stop, ready_tx));
        let started = match spawned {
            Ok(_) => ready_rx
                .recv_timeout(Duration::from_secs(3))
                .unwrap_or_else(|_| Err("The agent link did not start.".into())),
            Err(e) => Err(e.to_string()),
        };
        match started {
            Ok(()) => self.link = Some(LinkServer { cancel }),
            Err(e) => self.link_error = e,
        }
    }

    fn start_http(&mut self) -> Result<(), String> {
        let token = self.token()?;
        let listener = std::net::TcpListener::bind(("127.0.0.1", self.port))
            .map_err(|e| format!("Port {} is not free: {e}", self.port))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let cancel = CancellationToken::new();
        let (bridge, stop) = (self.bridge(), cancel.clone());
        std::thread::Builder::new()
            .name("mcp-http".into())
            .spawn(move || {
                if let Err(e) = server::run_http(bridge, listener, token, stop) {
                    eprintln!("mcp (http): {e}");
                }
            })
            .map_err(|e| e.to_string())?;
        self.http = Some(HttpServer { cancel });
        Ok(())
    }

    /// The HTTP bearer token, kept in the user's config folder so Claude Code's registration
    /// survives restarts. Created on first use.
    fn token(&mut self) -> Result<String, String> {
        if let Some(t) = &self.token {
            return Ok(t.clone());
        }
        let path = token_path();
        let t = match path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(t) if t.trim().len() >= 32 => t.trim().to_owned(),
            _ => {
                let t = new_token()?;
                if let Some(p) = &path {
                    let _ = p.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(p, &t);
                }
                t
            }
        };
        self.token = Some(t.clone());
        Ok(t)
    }

    fn regenerate_token(&mut self) -> Result<(), String> {
        let t = new_token()?;
        if let Some(p) = token_path() {
            let _ = p.parent().map(std::fs::create_dir_all);
            std::fs::write(&p, &t).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        self.token = Some(t);
        if self.http.take().is_some() {
            self.start_http()?;
        }
        Ok(())
    }

    /// The agent section of the Settings window.
    pub fn settings_ui(&mut self, ui: &mut egui::Ui) {
        let small = |t: &str| egui::RichText::new(t).small();
        ui.strong("AI agent access");
        ui.label(small(
            "Lets an AI assistant such as Claude Code read and change the build in this window. \
             Only programs you run on this computer can connect.",
        ));
        let mut on = self.link_on;
        let resp = ui
            .checkbox(&mut on, "Allow agent control")
            .on_hover_text("On by default. Untick to keep agents out of this window.");
        if resp.changed() {
            self.set_link_on(on);
        }
        if self.link.is_some() {
            ui.label(small(
                "Claude Code reaches this window through its \"ariadne\" connection. The installer \
                 can add it; the Microsoft Store version cannot, so paste this in a terminal once:",
            ));
            if ui.button("Copy Claude Code command").clicked() {
                ui.ctx().copy_text(stdio_command());
                self.notice = "Command copied. Now paste it into a terminal.";
            }
            if !self.notice.is_empty() && self.http.is_none() {
                ui.colored_label(egui::Color32::LIGHT_GREEN, self.notice);
            }
        } else if self.link_on && self.link_error.is_empty() {
            ui.label(small("The agent link is switched off for this run."));
        }
        if !self.link_error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &self.link_error);
        }
        if self.stdio {
            ui.label(small("An agent started this window (--mcp)."));
        }
        egui::CollapsingHeader::new("Other tools (HTTP)").show(ui, |ui| self.http_ui(ui));
    }

    /// The HTTP endpoint: only for tools that cannot start `Ariadne.exe --mcp` themselves.
    fn http_ui(&mut self, ui: &mut egui::Ui) {
        let small = |t: &str| egui::RichText::new(t).small();
        ui.label(small(
            "Claude Code does not need this. It is for tools that connect to an address \
             instead of starting a program.",
        ));
        let resp = ui
            .checkbox(&mut self.allow, "Also listen on HTTP")
            .on_hover_text("This computer only. Switches off again when Ariadne closes.");
        if resp.changed() {
            self.error.clear();
            self.notice = "";
            if self.allow {
                if let Err(e) = self.start_http() {
                    self.error = e;
                    self.allow = false;
                }
            } else {
                self.http = None;
            }
        }
        if self.http.is_some() {
            let token = self.token.clone().unwrap_or_default();
            ui.label(small(&format!("Address: {}", http_url(self.port))));
            ui.label(small(
                "The token is a password a tool must send. Make a new one to lock out \
                 everything connected so far.",
            ));
            ui.horizontal(|ui| {
                let shown = format!("{}…", &token[..8.min(token.len())]);
                ui.label(egui::RichText::new(shown).monospace());
                if ui.button("Copy token").clicked() {
                    ui.ctx().copy_text(token.clone());
                    self.notice = "Token copied.";
                }
                if ui.button("New token").clicked() {
                    match self.regenerate_token() {
                        Ok(()) => {
                            self.notice = "New token made; the old one no longer works.";
                        }
                        Err(e) => self.error = e,
                    }
                }
            });
            if ui.button("Copy Claude Code command").clicked() {
                ui.ctx().copy_text(register_command(self.port, &token));
                self.notice = "Command copied. Now paste it into a terminal.";
            }
            if !self.notice.is_empty() {
                ui.colored_label(egui::Color32::LIGHT_GREEN, self.notice);
            }
        }
        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
        }
    }
}

fn http_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

/// Registers `--mcp` with Claude Code for every folder, as the installer does.
fn stdio_command() -> String {
    // A Store install lives in a folder that changes with every update; its alias does not.
    let exe = std::env::current_exe()
        .ok()
        .filter(|p| !p.components().any(|c| c.as_os_str() == "WindowsApps"))
        .map_or("ariadne.exe".into(), |p| p.display().to_string());
    format!("claude mcp add --scope user ariadne -- \"{exe}\" --mcp")
}

/// Registers the HTTP endpoint with Claude Code for every folder. Not named "ariadne": the
/// installer uses that name for `--mcp`, which Claude Code needs nothing else for.
fn register_command(port: u16, token: &str) -> String {
    format!(
        "claude mcp add --scope user --transport http ariadne-live {} --header \"Authorization: Bearer {token}\"",
        http_url(port)
    )
}

fn token_path() -> Option<std::path::PathBuf> {
    Some(dirs::config_dir()?.join("Ariadne").join("agent-token.txt"))
}

/// 32 random bytes as hex.
fn new_token() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| format!("No randomness for a token: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

#[cfg(test)]
mod tests;
