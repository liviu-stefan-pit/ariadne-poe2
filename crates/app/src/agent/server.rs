//! The MCP server: tool definitions (each forwards a [`Request`] to the UI thread through the
//! [`Bridge`]), the `ariadne://help` resource, and the stdio and Streamable HTTP transports.

use std::convert::Infallible;
use std::sync::Arc;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::{Request as HttpRequest, Response, StatusCode, body::Incoming};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, Implementation, ListResourcesResult, PaginatedRequestParams,
        ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
        ResourceContents, ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use tokio_util::sync::CancellationToken;

use super::api::*;
use super::{Bridge, HELP};

const HELP_URI: &str = "ariadne://help";

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone)]
pub struct Server {
    bridge: Bridge,
    tool_router: ToolRouter<Self>,
}

fn reply(r: Result<serde_json::Value, String>) -> CallToolResult {
    match r {
        Ok(v) => CallToolResult::success(vec![ContentBlock::text(v.to_string())]),
        Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
    }
}

#[tool_router]
impl Server {
    pub fn new(bridge: Bridge) -> Self {
        Self {
            bridge,
            tool_router: Self::tool_router(),
        }
    }

    async fn run(&self, req: Request) -> CallToolResult {
        reply(self.bridge.call(req).await)
    }

    // ------------------------------------------------------------ reads

    #[tool(
        description = "The current build: class, ascendancy, points used/max, allocated named nodes (id, name, kind, attribute choice) and what the view shows (search, hidden nodes, tag filter).",
        annotations(read_only_hint = true)
    )]
    async fn get_build(&self) -> CallToolResult {
        self.run(Request::GetBuild).await
    }

    #[tool(
        description = "Summed stats of all allocated nodes, grouped (Attributes, Offence, Defence, Other). Optional text filter.",
        annotations(read_only_hint = true)
    )]
    async fn get_stats(&self, Parameters(a): Parameters<StatsArg>) -> CallToolResult {
        self.run(Request::GetStats(a)).await
    }

    #[tool(
        description = "Details of one node by GGG id or name: kind, stat lines, allocated or not, points to reach it (path_points) or to refund it (refund_points), hidden, group.",
        annotations(read_only_hint = true)
    )]
    async fn get_node(&self, Parameters(a): Parameters<NodeArg>) -> CallToolResult {
        self.run(Request::GetNode(a)).await
    }

    #[tool(
        description = "Find nodes whose name or stats contain all the words (e.g. \"cold crit\"). Results are nearest first, with point cost. Does not change the view (use set_search for that).",
        annotations(read_only_hint = true)
    )]
    async fn search_nodes(&self, Parameters(a): Parameters<SearchArg>) -> CallToolResult {
        self.run(Request::SearchNodes(a)).await
    }

    #[tool(
        description = "Points needed to allocate a node and the path that would be allocated.",
        annotations(read_only_hint = true)
    )]
    async fn path_cost(&self, Parameters(a): Parameters<NodeArg>) -> CallToolResult {
        self.run(Request::PathCost(a)).await
    }

    #[tool(
        description = "All classes with their index and ascendancies (id, name); marks the current class.",
        annotations(read_only_hint = true)
    )]
    async fn list_classes(&self) -> CallToolResult {
        self.run(Request::ListClasses).await
    }

    #[tool(
        description = "Nodes that fit the build's existing themes, best value per point first, with cost and reason. A fit, not a strength rating; keystones are never suggested.",
        annotations(read_only_hint = true)
    )]
    async fn suggest_nodes(&self, Parameters(a): Parameters<CountArg>) -> CallToolResult {
        self.run(Request::SuggestNodes(a)).await
    }

    #[tool(
        description = "Export the build as a Path of Building compatible share code.",
        annotations(read_only_hint = true)
    )]
    async fn export_build_code(&self, Parameters(a): Parameters<ExportArg>) -> CallToolResult {
        self.run(Request::ExportBuildCode(a)).await
    }

    #[tool(
        description = "The items the player wants to sell (Sell tab): id, name, the full item text the game copied (modifiers, tiers, rolls) and the price proposed so far. The player fills this list with Ctrl+C in the game.",
        annotations(read_only_hint = true)
    )]
    async fn get_sell_items(&self, Parameters(a): Parameters<SellListArg>) -> CallToolResult {
        self.run(Request::GetSellItems(a)).await
    }

    #[tool(
        description = "Show a proposed price for one item in the Sell tab. This only fills in the table; it lists nothing for sale."
    )]
    async fn set_item_price(&self, Parameters(a): Parameters<PriceArg>) -> CallToolResult {
        self.run(Request::SetItemPrice(a)).await
    }

    // ------------------------------------------------------------ build actions

    #[tool(
        description = "Pick a class by name or index. Starts a new, empty tree for it.",
        annotations(destructive_hint = true)
    )]
    async fn set_class(&self, Parameters(a): Parameters<ClassArg>) -> CallToolResult {
        self.run(Request::SetClass(a)).await
    }

    #[tool(
        description = "Pick an ascendancy of the current class by name or id, or \"none\". Changing it drops ascendancy nodes of the old one.",
        annotations(destructive_hint = true)
    )]
    async fn set_ascendancy(&self, Parameters(a): Parameters<AscendancyArg>) -> CallToolResult {
        self.run(Request::SetAscendancy(a)).await
    }

    #[tool(
        description = "Allocate nodes (by GGG id or name), each with the shortest path to it, in order. Fails per node if unreachable or over the point budget; returns the new state and the nodes added.",
        annotations(destructive_hint = false, idempotent_hint = true)
    )]
    async fn allocate(&self, Parameters(a): Parameters<NodesArg>) -> CallToolResult {
        self.run(Request::Allocate(a)).await
    }

    #[tool(
        description = "Refund allocated nodes and everything only they connect to the class start. Returns the new state and the nodes removed.",
        annotations(destructive_hint = true, idempotent_hint = true)
    )]
    async fn refund(&self, Parameters(a): Parameters<NodesArg>) -> CallToolResult {
        self.run(Request::Refund(a)).await
    }

    #[tool(
        description = "Choose Strength, Dexterity or Intelligence on an allocated \"+5 to any Attribute\" node.",
        annotations(idempotent_hint = true)
    )]
    async fn set_attribute(&self, Parameters(a): Parameters<AttributeArg>) -> CallToolResult {
        self.run(Request::SetAttribute(a)).await
    }

    #[tool(
        description = "Import a build, replacing the current one: share code, PoB XML, game .build JSON, tree URL, or a pobb.in / pob.codes / poe.ninja / Maxroll / poe2db link (fetched).",
        annotations(destructive_hint = true, open_world_hint = true)
    )]
    async fn import_build(&self, Parameters(mut a): Parameters<ImportArg>) -> CallToolResult {
        let code = a.code.trim();
        if code.starts_with("http")
            && let Some(url) = crate::share::raw_url(code)
        {
            match tokio::task::spawn_blocking(move || crate::share::fetch(&url)).await {
                Ok(Ok(text)) => a.code = text,
                Ok(Err(e)) => return reply(Err(e)),
                Err(e) => return reply(Err(e.to_string())),
            }
        }
        self.run(Request::ImportBuild(a)).await
    }

    #[tool(
        description = "Clear the tree back to the class start (keeps the class).",
        annotations(destructive_hint = true, idempotent_hint = true)
    )]
    async fn reset_tree(&self) -> CallToolResult {
        self.run(Request::ResetTree).await
    }

    // ------------------------------------------------------------ view actions

    #[tool(
        description = "Move the camera to a node (by GGG id or name).",
        annotations(idempotent_hint = true)
    )]
    async fn focus_node(&self, Parameters(a): Parameters<NodeArg>) -> CallToolResult {
        self.run(Request::FocusNode(a)).await
    }

    #[tool(
        description = "Zoom out to show the whole tree.",
        annotations(idempotent_hint = true)
    )]
    async fn fit_view(&self) -> CallToolResult {
        self.run(Request::FitView).await
    }

    #[tool(
        description = "Highlight nodes matching a search in the tree view (same as typing in the search box); empty query clears it.",
        annotations(idempotent_hint = true)
    )]
    async fn set_search(&self, Parameters(a): Parameters<SetSearchArg>) -> CallToolResult {
        self.run(Request::SetSearch(a)).await
    }

    #[tool(
        description = "Fade (or hide) nodes that do not match the given theme tags; an empty list clears the filter.",
        annotations(idempotent_hint = true)
    )]
    async fn set_tag_filter(&self, Parameters(a): Parameters<TagsArg>) -> CallToolResult {
        self.run(Request::SetTagFilter(a)).await
    }

    #[tool(
        description = "Turn fading of nodes that do not match the search on or off.",
        annotations(idempotent_hint = true)
    )]
    async fn set_fade_search(&self, Parameters(a): Parameters<OnArg>) -> CallToolResult {
        self.run(Request::SetFadeSearch(a)).await
    }

    #[tool(
        description = "Hide (or unhide with hidden=false) nodes the user will never take, optionally their whole group. Allocated nodes always stay visible.",
        annotations(idempotent_hint = true)
    )]
    async fn hide_nodes(&self, Parameters(a): Parameters<HideArg>) -> CallToolResult {
        self.run(Request::HideNodes(a)).await
    }

    #[tool(
        description = "Unhide every manually hidden node.",
        annotations(idempotent_hint = true)
    )]
    async fn unhide_all(&self) -> CallToolResult {
        self.run(Request::UnhideAll).await
    }

    #[tool(
        description = "Draw hidden nodes as faint ghosts (on) or not at all (off).",
        annotations(idempotent_hint = true)
    )]
    async fn set_show_hidden(&self, Parameters(a): Parameters<OnArg>) -> CallToolResult {
        self.run(Request::SetShowHidden(a)).await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        )
        .with_server_info(Implementation::new("ariadne", env!("CARGO_PKG_VERSION")))
        .with_instructions(HELP)
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(vec![
            Resource::new(HELP_URI, "help")
                .with_title("How to drive Ariadne")
                .with_description("PoE2 tree basics, what each tool does, how to name nodes."),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        if request.uri != HELP_URI {
            return Err(ErrorData::resource_not_found(
                format!("Unknown resource {}; try {HELP_URI}.", request.uri),
                None,
            ));
        }
        Ok(ReadResourceResponse::Complete(ReadResourceResult::new(
            vec![ResourceContents::text(HELP, HELP_URI)],
        )))
    }
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

/// Serve an in-memory pipe until the client leaves (tests).
#[cfg(test)]
pub async fn serve<T>(bridge: Bridge, io: T) -> Result<(), BoxError>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + 'static,
{
    let running = Server::new(bridge).serve(io).await?;
    running.waiting().await?;
    Ok(())
}

/// `--mcp`: serve over stdin/stdout until the client disconnects.
pub fn run_stdio(bridge: Bridge) -> Result<(), BoxError> {
    runtime()?.block_on(async move {
        let running = Server::new(bridge).serve(rmcp::transport::stdio()).await?;
        running.waiting().await?;
        Ok(())
    })
}

type Body = BoxBody<Bytes, Infallible>;

fn unauthorized() -> Response<Body> {
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header("WWW-Authenticate", "Bearer")
        .body(
            Full::new(Bytes::from_static(
                b"Missing or wrong token. Copy it from Ariadne > Settings > Allow agent control.",
            ))
            .boxed(),
        )
        .expect("static response")
}

/// Constant-time comparison, so the token cannot be guessed byte by byte from timing.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn authorized(header: Option<&[u8]>, token: &str) -> bool {
    let want = format!("Bearer {token}");
    header.is_some_and(|h| same(h, want.as_bytes()))
}

/// Streamable HTTP on an already-bound 127.0.0.1 listener, until `stop` is cancelled.
pub fn run_http(
    bridge: Bridge,
    listener: std::net::TcpListener,
    token: String,
    stop: CancellationToken,
) -> Result<(), BoxError> {
    runtime()?.block_on(async move {
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let config = StreamableHttpServerConfig::default().with_cancellation_token(stop.clone());
        let service: StreamableHttpService<Server, LocalSessionManager> =
            StreamableHttpService::new(
                move || Ok(Server::new(bridge.clone())),
                Arc::default(),
                config,
            );
        let token: Arc<str> = token.into();
        loop {
            let (stream, _) = tokio::select! {
                _ = stop.cancelled() => break,
                r = listener.accept() => match r {
                    Ok(s) => s,
                    Err(e) => { eprintln!("mcp (http): accept: {e}"); continue; }
                },
            };
            let (service, token, stop) = (service.clone(), token.clone(), stop.clone());
            tokio::spawn(async move {
                let svc = hyper::service::service_fn(move |req: HttpRequest<Incoming>| {
                    let mut service = service.clone();
                    let ok = authorized(
                        req.headers()
                            .get(hyper::header::AUTHORIZATION)
                            .map(|h| h.as_bytes()),
                        &token,
                    );
                    async move {
                        if !ok {
                            return Ok::<_, Infallible>(unauthorized());
                        }
                        tower_call(&mut service, req).await
                    }
                });
                let conn = hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(stream), svc);
                tokio::select! {
                    _ = stop.cancelled() => {}
                    r = conn => if let Err(e) = r { eprintln!("mcp (http): {e}"); },
                }
            });
        }
        Ok(())
    })
}

async fn tower_call(
    service: &mut StreamableHttpService<Server, LocalSessionManager>,
    req: HttpRequest<Incoming>,
) -> Result<Response<Body>, Infallible> {
    use tower_service::Service;
    service.call(req).await
}
