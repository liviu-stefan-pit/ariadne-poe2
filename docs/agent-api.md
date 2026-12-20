# Agent control API (MCP)

Ariadne can be driven by an AI agent such as Claude Code through MCP (Model Context Protocol, the
standard way agents call tools). Example: "start Ariadne, take Heavy Buffer and the nearest
life nodes, then suggest what to take next" — the agent calls Ariadne's tools and every change
shows in the window at once.

Desktop only. The web build has no server.

## Connect Claude Code

### Mode 1: Claude starts Ariadne (stdio)

Register once (use the full path to your `poe2-planner.exe`):

```powershell
claude mcp add ariadne -- C:\path\to\poe2-planner.exe --mcp
```

Claude Code starts `poe2-planner.exe --mcp` for every session in that project, but Ariadne stays
windowless (about 18 MB, no art loaded) until the agent first calls a tool; only then does the
window open. If the session ends without using a tool, the process just exits. The API runs over the
process's stdin/stdout; closing the window ends the connection.

### Mode 2: Ariadne is already running (HTTP)

1. In Ariadne open **Settings** and tick **Allow agent control** (off by default; it is deliberately not
   saved between runs, so tick it each time).
2. Ariadne listens on `http://127.0.0.1:47117/mcp`, this computer only. Requests need the token
   shown in Settings.
3. Press **Copy Claude Code command** and run it once in a terminal. It looks like:

```powershell
claude mcp add --scope user --transport http ariadne-live http://127.0.0.1:47117/mcp --header "Authorization: Bearer <token>"
```

The token is stored in `%APPDATA%\Ariadne\agent-token.txt`, so the registration keeps working
across restarts. **New token** in Settings (under "Connection token") replaces it: run
`claude mcp remove --scope user ariadne-live`, then copy and run the command again.
The name is `ariadne-live` because the installer registers Mode 1 as `ariadne`.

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

It starts `poe2-planner.exe --mcp` (the window opens on the first tool call, so you can watch), lists the tools, then runs `set_class`
Huntress, `set_ascendancy` Amazon, `allocate` "Honed Instincts", `focus_node` and `get_build`, and exits 0 only if
every call succeeded. Set `PAUSE_MS=9000` to slow it down for a screenshot; edit `STEPS` in the script to try other
tools. Expected on screen: Huntress with the Amazon art in the centre, `Points: 5/123`, the path to Honed Instincts
allocated and in view.
