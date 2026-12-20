// Live smoke test of Ariadne's agent API (MCP over stdio), the way Claude Code
// drives it. Starts the release app with --mcp (the window opens; watch it),
// lists the tools, then sets a class/ascendancy, allocates, focuses and reads
// the build back. Exit code 0 = every call succeeded.
//
//   cargo build -p app --release
//   node tools/mcp-smoke.mjs [path-to-exe]
//
// Edit STEPS to try other calls. Needs only Node.js (no packages).
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { tmpdir } from "node:os";
import { join } from "node:path";

const exe = process.argv[2] ?? "target/release/poe2-planner.exe";
const STEPS = [
  ["set_class", { class: "Huntress" }],
  ["set_ascendancy", { ascendancy: "Amazon" }],
  ["allocate", { nodes: ["Honed Instincts"] }],
  ["focus_node", { node: "Honed Instincts" }],
  ["get_build", {}],
];
const PAUSE_MS = Number(process.env.PAUSE_MS ?? 1500); // time to see each change on screen

// Keep the test out of your real autosaved session (%APPDATA%\Ariadne\session.json).
// ARIADNE_AGENT_LINK gives the test its own link name, so it opens its own window and never
// drives (or resets) an Ariadne window you have open. Set it to your user name to test that.
const env = {
  ...process.env,
  ARIADNE_SESSION_FILE: process.env.ARIADNE_SESSION_FILE ?? join(tmpdir(), `ariadne-smoke-${process.pid}.json`),
  ARIADNE_AGENT_LINK: process.env.ARIADNE_AGENT_LINK ?? `smoke-${process.pid}`,
};
const app = spawn(exe, ["--mcp"], { stdio: ["pipe", "pipe", "inherit"], env });
const lines = createInterface({ input: app.stdout });
const waiting = new Map();
let nextId = 1;
lines.on("line", (l) => {
  let msg;
  try { msg = JSON.parse(l); } catch { return console.log("[app stdout]", l); }
  const done = waiting.get(msg.id);
  if (done) { waiting.delete(msg.id); done(msg); }
});
const send = (method, params) => {
  const id = nextId++;
  app.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
  return new Promise((resolve, reject) => {
    waiting.set(id, resolve);
    setTimeout(() => reject(new Error(`timeout: ${method}`)), 30000);
  });
};
const notify = (method, params) =>
  app.stdin.write(JSON.stringify({ jsonrpc: "2.0", method, params }) + "\n");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const text = (r) => (r.result?.content ?? []).map((c) => c.text).join("\n");

let failed = 0;
try {
  const init = await send("initialize", {
    protocolVersion: "2025-06-18",
    capabilities: {},
    clientInfo: { name: "mcp-smoke", version: "1" },
  });
  console.log("server:", init.result?.serverInfo?.name, init.result?.serverInfo?.version);
  notify("notifications/initialized", {});
  const tools = await send("tools/list", {});
  console.log(`tools (${tools.result.tools.length}):`, tools.result.tools.map((t) => t.name).join(", "));
  for (const [name, args] of STEPS) {
    const r = await send("tools/call", { name, arguments: args });
    const bad = r.error || r.result?.isError;
    if (bad) failed++;
    console.log(`\n${bad ? "FAIL" : "ok  "} ${name} ${JSON.stringify(args)}\n${r.error ? JSON.stringify(r.error) : text(r)}`);
    await sleep(PAUSE_MS);
  }
} catch (e) {
  failed++;
  console.error(e.message);
}
app.kill();
console.log(failed ? `\n${failed} call(s) failed` : "\nall calls ok");
process.exit(failed ? 1 : 0);
