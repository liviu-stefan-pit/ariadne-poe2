//! What agent requests do, on the UI thread: reads build JSON from the app state, actions run
//! [`Command`]s through [`PlannerApp::apply`], exactly like the UI.

use planner_core::{Attribute, costs_point};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tree_data::{NodeIdx, PassiveTree};

use crate::command::{Command, Outcome};
use crate::focus::TAGS;
use crate::sell::{Confidence, Price};
use crate::{PlannerApp, kind_name};

// ---------------------------------------------------------------- tool arguments

/// How to name a node: its GGG node id ("12345") or its name ("Heavy Buffer"). Names are matched
/// case-insensitively, exact first, then as a substring. An ambiguous name returns candidates.
#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct NodeArg {
    /// GGG node id (e.g. "4739") or node name (e.g. "Heavy Buffer").
    pub node: String,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct NodesArg {
    /// Nodes by GGG id or name, applied in order.
    pub nodes: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct ClassArg {
    /// Class name (e.g. "Witch") or class index from list_classes.
    pub class: String,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct AscendancyArg {
    /// Ascendancy name or id of the current class (see list_classes); "none" or empty clears it.
    pub ascendancy: String,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, schemars::JsonSchema)]
pub enum AttributeName {
    Strength,
    Dexterity,
    Intelligence,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct AttributeArg {
    /// An allocated "+5 to any Attribute" node, by GGG id or name.
    pub node: String,
    pub attribute: AttributeName,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct HideArg {
    /// Nodes by GGG id or name.
    pub nodes: Vec<String>,
    /// Act on each node's whole group (the cluster it sits in). Default false.
    #[serde(default)]
    pub group: bool,
    /// true hides, false unhides. Default true.
    #[serde(default = "yes")]
    pub hidden: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct OnArg {
    pub on: bool,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct SearchArg {
    /// Words matched against node names and stat text, all must match (e.g. "cold crit").
    pub query: String,
    /// Most results to return (default 20, max 100).
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct SetSearchArg {
    /// Highlight query for the tree view; empty clears the search.
    pub query: String,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct TagsArg {
    /// Tag names to filter by (empty clears): Minion, Fire, Cold, Lightning, Chaos, Physical,
    /// Crit, Attack, Spell, Life, Mana, Energy Shield, Evasion, Armour.
    pub tags: Vec<String>,
    /// Hide non-matching nodes instead of fading them. Default false.
    #[serde(default)]
    pub hide: bool,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct ImportArg {
    /// A Path of Building / Ariadne share code, PoB XML, a game .build JSON, a tree URL, or a
    /// pobb.in / pob.codes / poe.ninja / Maxroll / poe2db link.
    pub code: String,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct ExportArg {
    /// Build title stored in the code. Default "Ariadne build".
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct CountArg {
    /// How many suggestions (default 8, max 30).
    #[serde(default)]
    pub count: Option<usize>,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct StatsArg {
    /// Only lines containing this text (case-insensitive). Optional.
    #[serde(default)]
    pub filter: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct SellListArg {
    /// Only items without a price yet. Default false.
    #[serde(default)]
    pub unpriced_only: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, schemars::JsonSchema)]
pub enum ConfidenceArg {
    High,
    Medium,
    Low,
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct PriceArg {
    /// Item id from get_sell_items.
    pub id: u32,
    /// The proposed asking price, e.g. "12 divine".
    pub suggested: String,
    /// Asking prices of similar items you found, e.g. ["10 divine", "15 divine"].
    #[serde(default)]
    pub similar: Vec<String>,
    /// High: several near-identical items. Low: few or no comparable items.
    pub confidence: ConfidenceArg,
    /// One or two sentences: what makes the item valuable, or why the price is uncertain.
    #[serde(default)]
    pub note: String,
}

// ---------------------------------------------------------------- requests

/// One agent request, sent from the MCP thread to the UI thread.
#[derive(Debug, Serialize, Deserialize)]
pub enum Request {
    GetBuild,
    GetStats(StatsArg),
    GetNode(NodeArg),
    SearchNodes(SearchArg),
    PathCost(NodeArg),
    ListClasses,
    SuggestNodes(CountArg),
    ExportBuildCode(ExportArg),
    SetClass(ClassArg),
    SetAscendancy(AscendancyArg),
    Allocate(NodesArg),
    Refund(NodesArg),
    SetAttribute(AttributeArg),
    HideNodes(HideArg),
    UnhideAll,
    SetShowHidden(OnArg),
    SetSearch(SetSearchArg),
    SetTagFilter(TagsArg),
    SetFadeSearch(OnArg),
    FocusNode(NodeArg),
    FitView,
    ImportBuild(ImportArg),
    ResetTree,
    GetSellItems(SellListArg),
    SetItemPrice(PriceArg),
}

/// Run a request on the app. `Err` is a message for the agent (shown as a tool error).
pub fn handle(app: &mut PlannerApp, req: Request) -> Result<Value, String> {
    match req {
        Request::GetBuild => Ok(build_summary(app)),
        Request::GetStats(a) => Ok(stats(app, a.filter.as_deref())),
        Request::GetNode(a) => {
            let n = resolve(app, &a.node)?;
            Ok(node_details(app, n))
        }
        Request::SearchNodes(a) => Ok(search(app, &a.query, a.limit.unwrap_or(20).min(100))),
        Request::PathCost(a) => {
            let n = resolve(app, &a.node)?;
            Ok(path_cost(app, n))
        }
        Request::ListClasses => Ok(classes(app)),
        Request::SuggestNodes(a) => Ok(suggestions(app, a.count.unwrap_or(8).clamp(1, 30))),
        Request::ExportBuildCode(a) => {
            let title = a.title.as_deref().unwrap_or("Ariadne build");
            let code = crate::share::export_code(&app.tree, &app.alloc, title)?;
            Ok(json!({ "code": code }))
        }
        Request::SetClass(a) => {
            let class = find_class(app, &a.class)?;
            act(app, [Command::SetClass(class)])
        }
        Request::SetAscendancy(a) => {
            let id = find_ascendancy(app, &a.ascendancy)?;
            act(app, [Command::SetAscendancy(id)])
        }
        Request::Allocate(a) => per_node(app, &a.nodes, Command::Allocate),
        Request::Refund(a) => per_node(app, &a.nodes, Command::Refund),
        Request::SetAttribute(a) => {
            let n = resolve(app, &a.node)?;
            let attr = match a.attribute {
                AttributeName::Strength => Attribute::Strength,
                AttributeName::Dexterity => Attribute::Dexterity,
                AttributeName::Intelligence => Attribute::Intelligence,
            };
            act(app, [Command::SetAttribute(n, attr)])
        }
        Request::HideNodes(a) => per_node(app, &a.nodes, |node| Command::SetHidden {
            node,
            group: a.group,
            hidden: a.hidden,
        }),
        Request::UnhideAll => act(app, [Command::UnhideAll]),
        Request::SetShowHidden(a) => act(app, [Command::SetShowHidden(a.on)]),
        Request::SetSearch(a) => act(app, [Command::SetSearch(a.query)]),
        Request::SetTagFilter(a) => {
            let mut mask = 0;
            for t in &a.tags {
                let i = TAGS
                    .iter()
                    .position(|(name, _)| name.eq_ignore_ascii_case(t.trim()))
                    .ok_or_else(|| format!("Unknown tag '{t}'. Tags: {}.", tag_names()))?;
                mask |= 1 << i;
            }
            act(app, [Command::SetTags { mask, hide: a.hide }])
        }
        Request::SetFadeSearch(a) => act(app, [Command::SetFadeSearch(a.on)]),
        Request::FocusNode(a) => {
            let n = resolve(app, &a.node)?;
            act(app, [Command::FocusNode(n)])
        }
        Request::FitView => act(app, [Command::FitView]),
        Request::ImportBuild(a) => act(app, [Command::Import(a.code)]),
        Request::ResetTree => act(app, [Command::Reset]),
        Request::GetSellItems(a) => Ok(sell_items(app, a.unpriced_only)),
        Request::SetItemPrice(a) => {
            let price = Price {
                suggested: a.suggested,
                similar: a.similar,
                confidence: match a.confidence {
                    ConfidenceArg::High => Confidence::High,
                    ConfidenceArg::Medium => Confidence::Medium,
                    ConfidenceArg::Low => Confidence::Low,
                },
                note: a.note,
            };
            app.apply(Command::SetSellPrice(a.id, price))?;
            let left = app.sell.items().iter().filter(|i| i.price.is_none());
            Ok(json!({ "ok": true, "unpriced_left": left.count() }))
        }
    }
}

fn sell_items(app: &PlannerApp, unpriced_only: bool) -> Value {
    let items: Vec<Value> = app
        .sell
        .items()
        .iter()
        .filter(|i| !unpriced_only || i.price.is_none())
        .map(|i| json!({ "id": i.id, "name": i.item.name, "text": i.text, "price": i.price }))
        .collect();
    json!({ "items": items, "collecting": app.sell.collecting() })
}

/// Run commands; the reply is the short state after them plus what changed.
fn act(app: &mut PlannerApp, cmds: impl IntoIterator<Item = Command>) -> Result<Value, String> {
    let mut total = Outcome::default();
    for cmd in cmds {
        let out = app.apply(cmd)?;
        merge(&mut total, out);
    }
    Ok(state_reply(app, &total, Vec::new()))
}

/// Apply one command per node. Every node is tried; failures are listed, not fatal, unless all fail.
fn per_node(
    app: &mut PlannerApp,
    nodes: &[String],
    make: impl Fn(NodeIdx) -> Command,
) -> Result<Value, String> {
    if nodes.is_empty() {
        return Err("Give at least one node.".into());
    }
    let mut total = Outcome::default();
    let mut errors = Vec::new();
    for name in nodes {
        match resolve(app, name).and_then(|n| app.apply(make(n))) {
            Ok(out) => merge(&mut total, out),
            Err(e) => errors.push(json!({ "node": name, "error": e })),
        }
    }
    if errors.len() == nodes.len() {
        let msgs: Vec<String> = errors
            .iter()
            .map(|e| {
                format!(
                    "{}: {}",
                    e["node"].as_str().unwrap_or(""),
                    e["error"].as_str().unwrap_or("")
                )
            })
            .collect();
        return Err(msgs.join("\n"));
    }
    Ok(state_reply(app, &total, errors))
}

fn merge(total: &mut Outcome, out: Outcome) {
    total.added.retain(|n| !out.removed.contains(n));
    total.added.extend(out.added);
    total.removed.extend(out.removed);
    if !out.message.is_empty() {
        if !total.message.is_empty() {
            total.message.push(' ');
        }
        total.message += &out.message;
    }
}

fn state_reply(app: &PlannerApp, out: &Outcome, errors: Vec<Value>) -> Value {
    let names =
        |ns: &[NodeIdx]| -> Vec<Value> { ns.iter().map(|&n| node_ref(&app.tree, n)).collect() };
    let mut v = json!({
        "state": short_state(app),
        "added": names(&out.added),
        "removed": names(&out.removed),
    });
    if !out.message.is_empty() {
        v["message"] = json!(out.message);
    }
    if !errors.is_empty() {
        v["errors"] = json!(errors);
    }
    v
}

fn short_state(app: &PlannerApp) -> Value {
    let p = app.alloc.points(&app.tree);
    json!({
        "class": class_name(app),
        "ascendancy": ascendancy_name(app),
        "points": format!("{}/{}", p.passive_spent, p.passive_max),
        "ascendancy_points": format!("{}/{}", p.ascendancy_spent, p.ascendancy_max),
    })
}

// ---------------------------------------------------------------- reads

fn node_ref(tree: &PassiveTree, n: NodeIdx) -> Value {
    let node = tree.node(n);
    json!({ "id": node.id, "name": node.name, "kind": kind_name(node.kind()) })
}

fn class_name(app: &PlannerApp) -> String {
    app.classes
        .iter()
        .find(|(c, _)| *c == app.class)
        .map_or_else(|| format!("Class {}", app.class), |(_, n)| n.clone())
}

fn ascendancy_name(app: &PlannerApp) -> Option<String> {
    let id = app.alloc.ascendancy()?;
    let c = app.tree.classes.get(app.class as usize)?;
    Some(
        c.ascendancies
            .iter()
            .find(|a| a.id == id)
            .map_or_else(|| id.to_owned(), |a| a.name.clone()),
    )
}

fn build_summary(app: &PlannerApp) -> Value {
    let mut nodes: Vec<NodeIdx> = app.alloc.iter().collect();
    nodes.sort_unstable();
    let allocated: Vec<Value> = nodes
        .iter()
        .filter(|&&n| !app.tree.node(n).name.is_empty())
        .map(|&n| {
            let mut v = node_ref(&app.tree, n);
            if let Some(a) = app.alloc.attribute(n) {
                v["attribute"] = json!(format!("{a:?}"));
            }
            v
        })
        .collect();
    let (tags, hide_by_tag) = app.focus.tags();
    let tag_list: Vec<&str> = TAGS
        .iter()
        .enumerate()
        .filter(|(i, _)| tags & (1 << i) != 0)
        .map(|(_, (name, _))| *name)
        .collect();
    json!({
        "state": short_state(app),
        "allocated_count": nodes.len(),
        "allocated": allocated,
        "view": {
            "search": app.search.query,
            "search_hits": app.search.results.len(),
            "hidden_nodes": app.focus.hidden_count(),
            "show_hidden": app.focus.look.show_hidden,
            "tag_filter": tag_list,
            "tag_filter_hides": hide_by_tag,
        },
    })
}

fn stats(app: &mut PlannerApp, filter: Option<&str>) -> Value {
    app.stats.update(&app.alloc, app.alloc_version);
    let f = filter
        .map(str::to_lowercase)
        .filter(|f| !f.trim().is_empty());
    let mut out = serde_json::Map::new();
    for (group, lines) in app.stats.total_lines() {
        let lines: Vec<String> = lines
            .into_iter()
            .filter(|l| {
                f.as_ref()
                    .is_none_or(|f| l.to_lowercase().contains(f.as_str()))
            })
            .collect();
        if !lines.is_empty() {
            out.insert(group.to_owned(), json!(lines));
        }
    }
    json!({ "state": short_state(app), "totals": out })
}

/// Points to allocate `n` and its path (empty if allocated or unreachable).
fn cost_of(app: &PlannerApp, n: NodeIdx) -> Option<(usize, Vec<NodeIdx>)> {
    let path = app.alloc.path_to(&app.tree, n)?;
    let points = path
        .iter()
        .filter(|&&m| costs_point(app.tree.node(m)))
        .count();
    Some((points, path))
}

fn node_details(app: &PlannerApp, n: NodeIdx) -> Value {
    let node = app.tree.node(n);
    let allocated = app.alloc.is_allocated(n);
    let mut v = node_ref(&app.tree, n);
    v["stats"] = json!(node.stats);
    v["allocated"] = json!(allocated);
    v["hidden"] = json!(app.focus.is_manually_hidden(n));
    v["group"] = json!(node.group);
    if let Some(a) = &node.ascendancy {
        v["ascendancy"] = json!(a);
    }
    if allocated {
        if let Some(a) = app.alloc.attribute(n) {
            v["attribute"] = json!(format!("{a:?}"));
        }
        let refund = app.alloc.refund_set(&app.tree, n);
        v["refund_points"] = json!(
            refund
                .iter()
                .filter(|&&m| costs_point(app.tree.node(m)))
                .count()
        );
    } else {
        match cost_of(app, n) {
            Some((points, _)) => v["path_points"] = json!(points),
            None => v["reachable"] = json!(false),
        }
    }
    v
}

fn path_cost(app: &PlannerApp, n: NodeIdx) -> Value {
    if app.alloc.is_allocated(n) {
        return json!({ "node": node_ref(&app.tree, n), "allocated": true, "points": 0 });
    }
    match cost_of(app, n) {
        Some((points, path)) => json!({
            "node": node_ref(&app.tree, n),
            "allocated": false,
            "points": points,
            "path": path.iter().map(|&m| node_ref(&app.tree, m)).collect::<Vec<_>>(),
        }),
        None => json!({
            "node": node_ref(&app.tree, n),
            "allocated": false,
            "reachable": false,
            "why": "No path in the current mode (other ascendancy, locked, or out of reach).",
        }),
    }
}

fn search(app: &PlannerApp, query: &str, limit: usize) -> Value {
    let hits = app.search_index.matches(&app.tree, query);
    let mut rows: Vec<(usize, Value)> = hits
        .iter()
        .map(|&n| {
            let mut v = node_ref(&app.tree, n);
            let allocated = app.alloc.is_allocated(n);
            v["allocated"] = json!(allocated);
            v["stats"] = json!(app.tree.node(n).stats);
            let order = if allocated {
                0
            } else {
                match cost_of(app, n) {
                    Some((p, _)) => {
                        v["path_points"] = json!(p);
                        p
                    }
                    None => usize::MAX,
                }
            };
            (order, v)
        })
        .collect();
    // Nearest first: what an agent most likely wants to allocate.
    rows.sort_by_key(|(o, _)| *o);
    let total = rows.len();
    let results: Vec<Value> = rows.into_iter().take(limit).map(|(_, v)| v).collect();
    json!({ "query": query, "total": total, "results": results })
}

fn classes(app: &PlannerApp) -> Value {
    let list: Vec<Value> = app
        .classes
        .iter()
        .map(|(c, name)| {
            let ascs: Vec<Value> = app
                .tree
                .classes
                .get(*c as usize)
                .map(|d| {
                    d.ascendancies
                        .iter()
                        .filter(|a| {
                            !a.name.is_empty() && app.tree.ascendancy_start(&a.id).is_some()
                        })
                        .map(|a| json!({ "id": a.id, "name": a.name }))
                        .collect()
                })
                .unwrap_or_default();
            json!({ "index": c, "name": name, "current": *c == app.class, "ascendancies": ascs })
        })
        .collect();
    json!({ "classes": list, "state": short_state(app) })
}

fn suggestions(app: &mut PlannerApp, count: usize) -> Value {
    let s = app.suggest.compute(&app.tree, &app.alloc, count);
    let items: Vec<Value> = s
        .items
        .iter()
        .map(|it| {
            let mut v = node_ref(&app.tree, it.node);
            v["cost"] = json!(it.cost);
            v["gain"] = json!(it.gain);
            v["per_point"] = json!(it.per_point);
            v["reason"] = json!(it.reason);
            v
        })
        .collect();
    let mut v = json!({ "suggestions": items, "state": short_state(app) });
    if let Some(note) = s.note {
        v["note"] = json!(note);
    }
    v
}

// ---------------------------------------------------------------- name lookup

fn tag_names() -> String {
    TAGS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
}

fn find_class(app: &PlannerApp, s: &str) -> Result<u32, String> {
    let s = s.trim();
    if let Ok(i) = s.parse::<u32>()
        && app.classes.iter().any(|(c, _)| *c == i)
    {
        return Ok(i);
    }
    app.classes
        .iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(s))
        .map(|(c, _)| *c)
        .ok_or_else(|| {
            let names: Vec<&str> = app.classes.iter().map(|(_, n)| n.as_str()).collect();
            format!("Unknown class '{s}'. Classes: {}.", names.join(", "))
        })
}

fn find_ascendancy(app: &PlannerApp, s: &str) -> Result<Option<String>, String> {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let matches = |a: &tree_data::AscendancyDef| {
        a.id.eq_ignore_ascii_case(s) || a.name.eq_ignore_ascii_case(s)
    };
    if let Some(a) = app
        .tree
        .classes
        .get(app.class as usize)
        .and_then(|c| c.ascendancies.iter().find(|a| matches(a)))
    {
        return Ok(Some(a.id.clone()));
    }
    for (c, name) in &app.classes {
        if let Some(a) = app
            .tree
            .classes
            .get(*c as usize)
            .and_then(|d| d.ascendancies.iter().find(|a| matches(a)))
        {
            return Err(format!(
                "{} is a {name} ascendancy; call set_class \"{name}\" first (that clears the tree).",
                a.name
            ));
        }
    }
    Err(format!("Unknown ascendancy '{s}'. See list_classes."))
}

/// A node by GGG id or name. Ambiguous names list candidates, nearest first.
pub fn resolve(app: &PlannerApp, s: &str) -> Result<NodeIdx, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("Empty node name.".into());
    }
    if let Ok(id) = s.parse::<u32>() {
        return app
            .tree
            .idx_of(id)
            .ok_or_else(|| format!("No node with id {id}."));
    }
    let lower = s.to_lowercase();
    let named =
        || (0..app.tree.nodes.len() as NodeIdx).filter(|&n| !app.tree.node(n).name.is_empty());
    let mut found: Vec<NodeIdx> = named()
        .filter(|&n| app.tree.node(n).name.to_lowercase() == lower)
        .collect();
    if found.is_empty() {
        found = named()
            .filter(|&n| app.tree.node(n).name.to_lowercase().contains(&lower))
            .collect();
    }
    match found.len() {
        0 => Err(format!(
            "No node named '{s}'. Try search_nodes to find it by its stats."
        )),
        1 => Ok(found[0]),
        k => {
            found.truncate(300);
            let mut ranked: Vec<(usize, NodeIdx)> = found
                .iter()
                .map(|&n| {
                    let order = if app.alloc.is_allocated(n) {
                        0
                    } else {
                        cost_of(app, n).map_or(usize::MAX, |(p, _)| p + 1)
                    };
                    (order, n)
                })
                .collect();
            ranked.sort_unstable();
            let list: Vec<String> = ranked
                .iter()
                .take(10)
                .map(|&(o, n)| {
                    let node = app.tree.node(n);
                    let where_ = match o {
                        0 => "allocated".to_owned(),
                        usize::MAX => "unreachable".to_owned(),
                        p => format!("{} points away", p - 1),
                    };
                    format!(
                        "{} = {} ({}, {where_})",
                        node.id,
                        node.name,
                        kind_name(node.kind())
                    )
                })
                .collect();
            Err(format!(
                "'{s}' matches {k} nodes; use an id. Nearest:\n{}",
                list.join("\n")
            ))
        }
    }
}
