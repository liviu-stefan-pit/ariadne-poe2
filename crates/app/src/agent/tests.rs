//! In-process MCP client tests: a real server on an in-memory pipe (and on HTTP), speaking raw
//! JSON-RPC, while the test thread plays the UI thread and drains requests like a frame does.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::*;
use crate::PlannerApp;
use crate::command::tests::app;

/// Run `client` on a background thread while this thread serves agent jobs, like frames would.
fn with_ui<T: Send + 'static>(
    app: &mut PlannerApp,
    client: impl FnOnce(Bridge) -> T + Send + 'static,
) -> T {
    let bridge = app.agent.bridge();
    let worker = std::thread::spawn(move || client(bridge));
    while !worker.is_finished() {
        while let Some(job) = app.agent.next_job() {
            let r = handle(app, job.req);
            let _ = job.reply.send(r);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    worker.join().expect("client thread")
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// A line-based JSON-RPC client over one end of an in-memory pipe.
struct Client {
    reader: BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    writer: tokio::io::WriteHalf<tokio::io::DuplexStream>,
    next_id: u64,
}

impl Client {
    async fn send(&mut self, msg: Value) {
        let mut line = msg.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes()).await.unwrap();
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await;
        loop {
            let mut line = String::new();
            let n = tokio::time::timeout(Duration::from_secs(10), self.reader.read_line(&mut line))
                .await
                .expect("server answered in time")
                .unwrap();
            assert!(n > 0, "server closed the pipe");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == json!(id) {
                assert!(v.get("error").is_none(), "{method}: {v}");
                return v["result"].clone();
            }
        }
    }

    /// Call a tool; returns (is_error, parsed JSON or raw text).
    async fn tool(&mut self, name: &str, args: Value) -> (bool, Value) {
        let r = self
            .request("tools/call", json!({ "name": name, "arguments": args }))
            .await;
        let text = r["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let is_error = r["isError"].as_bool().unwrap_or(false);
        (
            is_error,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }
}

#[test]
fn mcp_session_reads_and_acts_through_the_ui_thread() {
    let mut app = app();
    // A node one step from the start, by GGG id, and a named node for name lookup.
    let start = app.alloc.start();
    let target = app.tree.neighbors(start)[0];
    let target_id = app.tree.node(target).id;

    let (tools, build, allocated, bad, help, after) = with_ui(&mut app, move |bridge| {
        rt().block_on(async move {
            let (server_io, client_io) = tokio::io::duplex(1 << 20);
            tokio::spawn(server::serve(bridge, server_io));
            let (r, w) = tokio::io::split(client_io);
            let mut c = Client {
                reader: BufReader::new(r),
                writer: w,
                next_id: 0,
            };
            let init = c
                .request(
                    "initialize",
                    json!({
                        "protocolVersion": "2025-06-18",
                        "capabilities": {},
                        "clientInfo": { "name": "test", "version": "0" }
                    }),
                )
                .await;
            assert!(
                init["instructions"].as_str().unwrap().contains("Ariadne"),
                "{init}"
            );
            c.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
                .await;
            let tools = c.request("tools/list", json!({})).await;
            let build = c.tool("get_build", json!({})).await;
            let allocated = c
                .tool("allocate", json!({ "nodes": [target_id.to_string()] }))
                .await;
            let bad = c
                .tool("allocate", json!({ "nodes": ["no such node zzz"] }))
                .await;
            let help = c
                .request("resources/read", json!({ "uri": "ariadne://help" }))
                .await;
            let after = c
                .tool("get_node", json!({ "node": target_id.to_string() }))
                .await;
            (tools, build, allocated, bad, help, after)
        })
    });

    let names: Vec<&str> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for want in [
        "get_build",
        "get_stats",
        "get_node",
        "search_nodes",
        "path_cost",
        "list_classes",
        "suggest_nodes",
        "export_build_code",
        "set_class",
        "set_ascendancy",
        "allocate",
        "refund",
        "set_attribute",
        "hide_nodes",
        "unhide_all",
        "set_show_hidden",
        "set_search",
        "set_tag_filter",
        "set_fade_search",
        "focus_node",
        "fit_view",
        "import_build",
        "reset_tree",
    ] {
        assert!(names.contains(&want), "missing tool {want}: {names:?}");
    }

    assert!(!build.0, "{build:?}");
    assert!(build.1["state"]["points"].is_string(), "{build:?}");

    assert!(!allocated.0, "{allocated:?}");
    let added = allocated.1["added"].as_array().unwrap();
    assert!(
        added.iter().any(|n| n["id"] == json!(target_id)),
        "{allocated:?}"
    );
    assert!(app.alloc.is_allocated(target), "the action reached the app");

    assert!(bad.0, "an unknown node is a tool error: {bad:?}");
    assert!(
        help["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Tools:")
    );
    assert_eq!(after.1["allocated"], json!(true), "{after:?}");
}

#[test]
fn ambiguous_names_list_candidates() {
    let app = app();
    // Find a name used by more than one node.
    let mut seen = std::collections::HashMap::new();
    let dup = app.tree.nodes.iter().find_map(|n| {
        (!n.name.is_empty() && seen.insert(n.name.to_lowercase(), ()).is_some())
            .then(|| n.name.clone())
    });
    let Some(dup) = dup else { return };
    let err = api::resolve(&app, &dup).unwrap_err();
    assert!(err.contains("use an id"), "{err}");
    let id = app.tree.node(5).id;
    assert_eq!(api::resolve(&app, &id.to_string()), Ok(5));
    assert!(api::resolve(&app, "999999999").is_err());
}

#[test]
fn http_needs_the_token() {
    assert!(server::authorized(Some(b"Bearer abc"), "abc"));
    assert!(!server::authorized(Some(b"Bearer abd"), "abc"));
    assert!(!server::authorized(None, "abc"));

    let app = app();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let (bridge, s) = (app.agent.bridge(), stop.clone());
    let server = std::thread::spawn(move || server::run_http(bridge, listener, "secret".into(), s));
    let (denied, accepted) = rt().block_on(async move {
        let denied = post_status(addr, None).await;
        let accepted = post_status(addr, Some("secret")).await;
        (denied, accepted)
    });
    assert!(denied.starts_with("HTTP/1.1 401"), "{denied}");
    assert!(accepted.starts_with("HTTP/1.1 200"), "{accepted}");
    stop.cancel();
    server.join().unwrap().map_err(|e| e.to_string()).unwrap();
}

/// POST an MCP `initialize` and return the HTTP status line.
async fn post_status(addr: std::net::SocketAddr, token: Option<&str>) -> String {
    use tokio::io::AsyncReadExt;
    let mut tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#;
    let auth = token.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    let req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\n{auth}Content-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    tcp.write_all(req.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 512];
    let n = tokio::time::timeout(Duration::from_secs(10), tcp.read(&mut buf))
        .await
        .expect("server answered in time")
        .unwrap();
    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
    text.lines().next().unwrap_or_default().to_owned()
}

/// `--mcp` reaches a window that is already open: the request runs in that window's app, a
/// second window cannot take the link, and with no window nothing answers (the caller then
/// opens its own).
#[test]
fn the_link_forwards_requests_to_the_open_window() {
    let name = link::address(&format!("test-{}", std::process::id()));
    let mut app = app();
    let class = app.class;
    let n = {
        let name = name.clone();
        with_ui(&mut app, move |bridge| {
            let stop = tokio_util::sync::CancellationToken::new();
            let (tx, rx) = std::sync::mpsc::channel();
            let serving = {
                let (name, stop) = (name.clone(), stop.clone());
                std::thread::spawn(move || link::serve(bridge.clone(), name, stop, tx))
            };
            rx.recv().unwrap().expect("the first window gets the link");

            let (tx2, rx2) = std::sync::mpsc::channel();
            let second = Bridge {
                tx: channel().0,
                ctx: Arc::default(),
                gate: Arc::default(),
                forward: false,
            };
            link::serve(second, name.clone(), stop.clone(), tx2);
            assert!(rx2.recv().unwrap().is_err(), "a second window is refused");

            let build = rt()
                .block_on(link::forward_to(&name, &Request::GetBuild))
                .expect("a window is listening")
                .expect("get_build works");
            stop.cancel();
            serving.join().unwrap();
            assert!(
                rt().block_on(link::forward_to(&name, &Request::GetBuild))
                    .is_none(),
                "nothing listens after the window stops"
            );
            build["allocated_count"].as_u64().unwrap()
        })
    };
    assert_eq!(app.class, class);
    assert!(n >= 1, "the class start is allocated");
}
