// Checks that a crash loses nothing: drives the release app over MCP, kills the process
// hard (no clean exit) and looks at what a new start brings back. Also runs two windows on
// one session file. Uses a temp session file, never your real one. Exit code 0 = all good.
//
//   cargo build -p app --release
//   node tools/crash-save-test.mjs [path-to-exe]
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const exe = process.argv[2] ?? "target/release/poe2-planner.exe";
const dir = mkdtempSync(join(tmpdir(), "ariadne-crash-"));
const file = join(dir, "session.json");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const saved = (f = file) => JSON.parse(readFileSync(f, "utf8"));

let starts = 0;
async function start() {
  // Its own link name for every start: never drive an Ariadne window the user has open, and
  // let part 5 open two real windows (with a shared name the second would drive the first).
  const env = { ...process.env, ARIADNE_SESSION_FILE: file, ARIADNE_AGENT_LINK: `crash-${process.pid}-${starts++}` };
  const app = spawn(exe, ["--mcp"], { stdio: ["pipe", "pipe", "ignore"], env });
  const waiting = new Map();
  let id = 1;
  createInterface({ input: app.stdout }).on("line", (l) => {
    const m = JSON.parse(l);
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  });
  const send = (method, params) =>
    new Promise((resolve, reject) => {
      waiting.set(id, resolve);
      app.stdin.write(JSON.stringify({ jsonrpc: "2.0", id: id++, method, params }) + "\n");
      setTimeout(() => reject(new Error(`timeout: ${method}`)), 30000).unref();
    });
  await send("initialize", {
    protocolVersion: "2025-06-18",
    capabilities: {},
    clientInfo: { name: "crash-save-test", version: "1" },
  });
  app.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");
  return {
    async call(name, args = {}) {
      const r = await send("tools/call", { name, arguments: args });
      const text = (r.result?.content ?? []).map((c) => c.text).join("\n");
      if (r.error || r.result?.isError) throw new Error(`${name}: ${text || JSON.stringify(r.error)}`);
      return JSON.parse(text);
    },
    // On Windows this is TerminateProcess: no exit handlers run, like a real crash.
    async crash() {
      const gone = new Promise((r) => app.once("exit", r));
      app.kill("SIGKILL");
      await gone;
    },
  };
}

let failed = 0;
const check = (ok, what) => {
  console.log(`${ok ? "ok  " : "FAIL"} ${what}`);
  failed += !ok;
};

try {
  // 1. A crash shortly after the last change.
  let app = await start();
  await app.call("set_class", { class: "Huntress" });
  await app.call("set_ascendancy", { ascendancy: "Amazon" });
  await app.call("allocate", { nodes: ["Honed Instincts"] });
  await sleep(2000);
  await app.crash();
  check(saved().nodes.length === 5 && saved().ascendancy, "build is on disk after a crash");

  // 2. What only the panels can change: put it in the file, crash again, and it stays.
  const s = saved();
  const order = [...s.levelling.order];
  check(order.length === 5, "levelling order is saved");
  s.levelling = { open: true, order, ascendancy_order: [], markers: [[12, 2], [20, 4]], follow: true, taken: 3, ahead: 4 };
  s.compare = { open: false, target_name: "snapshot", target: { class: s.class, ascendancy: s.ascendancy, nodes: s.nodes.slice() } };
  s.stats_open = true;
  writeFileSync(file, JSON.stringify(s));
  app = await start();
  const back = await app.call("get_build");
  check(back.state.points.startsWith("5/") && back.state.ascendancy === "Amazon", "build comes back");

  // 3. Changes that never pause for a second are saved too.
  for (let i = 0; i < 18; i++) {
    await app.call("focus_node", { node: i % 2 ? "Honed Instincts" : "Clean Shot" });
    if (i === 0) await app.call("allocate", { nodes: ["Clean Shot"] });
    await sleep(250);
  }
  await app.crash();
  const after = saved();
  check(after.nodes.length === 7, `non-stop changes are saved (${after.nodes.length} of 7 nodes)`);
  check(JSON.stringify(after.levelling.markers) === "[[12,2],[20,4]]", "level markers survive");
  check(after.levelling.taken === 3 && after.levelling.follow, "follow-along progress survives");
  check(JSON.stringify(after.levelling.order.slice(0, 5)) === JSON.stringify(order), "order survives, new nodes go last");
  check(after.compare.target?.nodes.length === 5, "Compare target survives");
  check(after.stats_open, "open panels survive");

  // 4. Reset, then crash: Undo reset still works after the restart.
  app = await start();
  await app.call("reset_tree");
  await sleep(2000);
  await app.crash();
  check(saved().nodes.length === 0 && saved().reset_undo?.nodes.length === 7, "Undo reset survives");

  // 5. Two windows with different builds: both are kept.
  const a = await start();
  await a.call("get_build");
  const b = await start();
  await b.call("get_build");
  await a.call("allocate", { nodes: ["Honed Instincts"] });
  await sleep(2000);
  await b.call("set_class", { class: "Sorceress" });
  await b.call("allocate", { nodes: ["34006"] });
  await sleep(2000);
  await a.crash();
  await b.crash();
  const other = join(dir, "session.other.json");
  check(saved().class === "Sorceress", "the last window to save has the main file");
  check(existsSync(other) && saved(other).class === "Huntress" && saved(other).nodes.length === 5, "the other window's build is kept");

  // 6. A damaged file: the backup is used.
  app = await start(); // a good start writes the backup
  await app.call("get_build");
  await app.crash();
  writeFileSync(file, readFileSync(file, "utf8").slice(0, 100));
  app = await start();
  const fixed = await app.call("get_build");
  await app.crash();
  check(fixed.state.class === "Sorceress" && !fixed.state.points.startsWith("0/"), "a damaged file falls back to the backup");
} catch (e) {
  failed++;
  console.error(e);
}
rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
console.log(failed ? `\n${failed} check(s) failed` : "\nnothing was lost");
process.exit(failed ? 1 : 0);
