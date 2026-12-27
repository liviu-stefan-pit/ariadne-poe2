# Agent control API (MCP)

Ariadne can be driven by an AI agent such as Claude Code through MCP (Model Context Protocol, the
standard way agents call tools). Example: "start Ariadne, take Heavy Buffer and the nearest
life nodes, then suggest what to take next" — the agent calls Ariadne's tools and every change
shows in the window at once.

Desktop only. The web build has no server.

## Connect Claude Code

The installer does this for you (task "Let Claude Code control Ariadne"). By hand, once:

```powershell
claude mcp add --scope user ariadne -- "C:\path\to\Ariadne.exe" --mcp
```

That is all. Claude Code starts `Ariadne.exe --mcp` for every session; it stays windowless (about
18 MB, no art loaded) and does this on each tool call:

- **An Ariadne window is open:** the call runs in that window, on the build you see. No second
  copy opens. This works for sessions that started before you opened Ariadne too.
- **No window is open:** the first tool call opens one, and the session keeps using it.

If the session ends without using a tool, the process just exits.

### How the open window is reached (the local link)

An open Ariadne window listens on a named pipe (`\\.\pipe\ariadne-agent-<user>`; a Unix socket
on Linux and macOS) that only programs running as you on this computer can open. Nothing listens
on the network and no token or file is needed. With several windows open, the one opened first
answers.

**Settings > Allow agent control** switches the link of a window on or off. It is on by default and
the choice is saved.

For tests: the environment variable `ARIADNE_AGENT_LINK` gives the link another name (the smoke
tests use their own, so they never touch your window); `off` disables it.

### Other tools: HTTP

For a tool that connects to an address and cannot start a program. Claude Code does not need it.

1. In Ariadne open **Settings > Other tools (HTTP)** and tick **Also listen on HTTP** (off by
   default and not saved between runs).
2. Ariadne listens on `http://127.0.0.1:47117/mcp`, this computer only. Requests need the token
   shown there (`Authorization: Bearer <token>`), stored in `%APPDATA%\Ariadne\agent-token.txt`.
   **New token** replaces it.

Do not also register this endpoint in Claude Code: two Ariadne connections in one session only
make it unclear which one to use.

## Naming nodes

Every tool that takes a node accepts its GGG node id (`"4739"`, always unique) or its name
(`"Heavy Buffer"`, case-insensitive: exact name first, then substring). Many small nodes share a
name; an ambiguous name returns a tool error listing candidate ids, nearest first.

## Tools

Every action returns the new short state (class, ascendancy, points used/max) and the nodes
added or removed, so the agent needs no extra read. Errors come back as tool errors with a
sentence saying what to do.

| Tool | What it does |
| --- | --- |
| **Read** | |
| `get_build` | Class, ascendancy, points, allocated named nodes, and what the view shows (search, hidden nodes, tag filter) |
| `get_stats` | Summed stats of the allocation, grouped; optional text filter |
| `get_node` | One node: kind, stats, allocated, points to reach or refund it, hidden |
| `search_nodes` | Nodes whose name or stats contain all the words, nearest first, with point cost (does not change the view) |
| `path_cost` | Points to allocate a node and the path that would be taken |
| `list_classes` | Classes with their ascendancies |
| `suggest_nodes` | Nodes that fit the build's themes per point (the Suggestions scorer) |
| `export_build_code` | Path of Building compatible share code |
| `get_sell_items` | The Sell tab: each item's id, name, full game text and proposed price; optionally only unpriced ones |
| `set_item_price` | Show a proposed price, similar prices, confidence and a note for one item. Lists nothing for sale |
| **Build** | |
| `set_class` | Pick a class by name or index (clears the tree) |
| `set_ascendancy` | Pick an ascendancy of the current class, or `none` |
| `allocate` | Allocate nodes (each with its shortest path), in order |
| `refund` | Refund nodes and whatever only they connect |
| `set_attribute` | Strength / Dexterity / Intelligence on a "+5 to any Attribute" node |
| `import_build` | Share code, PoB XML, game `.build`, tree URL, or a pobb.in / pob.codes / poe.ninja / Maxroll / poe2db link |
| `reset_tree` | Back to the class start |
| **View** | |
| `focus_node` | Move the camera to a node |
| `fit_view` | Show the whole tree |
| `set_search` | Highlight a search in the tree (empty clears) |
| `set_tag_filter` | Fade or hide nodes not matching theme tags (Fire, Cold, Minion, …) |
| `set_fade_search` | Fade non-matching nodes on or off |
| `hide_nodes` | Hide or unhide nodes, optionally their whole group |
| `unhide_all` | Unhide every hidden node |
| `set_show_hidden` | Draw hidden nodes as ghosts |

The server also sends a short guide as its MCP `instructions`, and as the resource
`ariadne://help`.

## How it works

- One command layer (`crates/app/src/command.rs`): every user action is a `Command` run by
  `PlannerApp::apply`. The UI and the API both call it, so they cannot drift apart.
- The MCP server (`crates/app/src/agent/`, the official Rust SDK `rmcp`) runs on its own thread.
  Each tool call is sent to the UI thread over a channel and wakes it with `request_repaint`; the
  UI answers it at the start of the next frame. Rendering never waits on the API, and with no
  agent connected the cost is one empty-channel check per frame.
- If the window is minimised, Windows may pause frames; a call then fails after 20 s with a
  message to restore the window.
- HTTP mode binds 127.0.0.1 only, checks the `Host` header (DNS rebinding) and requires the
  bearer token.

## Quick live check (smoke test)

One command checks the whole agent API end to end, the same way Claude Code drives it:

```
cargo build -p app --release
node tools/mcp-smoke.mjs
```

It starts `poe2-planner.exe --mcp` under its own link name, so it opens its own window (on the first tool call) and
leaves any Ariadne window you have open alone. It lists the tools, then runs `set_class`
Huntress, `set_ascendancy` Amazon, `allocate` "Honed Instincts", `focus_node` and `get_build`, and exits 0 only if
every call succeeded. Set `PAUSE_MS=9000` to slow it down for a screenshot; edit `STEPS` in the script to try other
tools. Expected on screen: Huntress with the Amazon art in the centre, `Points: 5/123`, the path to Honed Instincts
allocated and in view.
