use crate::{
    explorer,
    networking::Peers,
    storage::{Ledger, Service},
    wire::MAX_BODY,
};
use anyhow::Result;
use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path, Request, State as AppState},
    http::{header, uri::Authority, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use orvethium_core::{Block, Transaction};
use serde_json::{json, Value};
use std::{
    net::IpAddr,
    sync::{Arc, RwLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
pub struct State {
    service: Service,
    peer_id: Arc<str>,
    pub peers: Peers,
}
impl State {
    pub fn new(service: Service, id: String) -> Self {
        Self {
            service,
            peer_id: id.into(),
            peers: Arc::new(RwLock::new(Vec::new())),
        }
    }
    async fn json(
        &self,
        f: impl FnOnce(&mut Ledger) -> Result<Value> + Send + 'static,
    ) -> HttpResult {
        self.service.call(f).await.map(Json).map_err(|e| {
            let msg = e.to_string();
            let status = if msg == "ledger busy or unavailable" {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::BAD_REQUEST
            };
            ApiError(status, msg)
        })
    }
}

struct ApiError(StatusCode, String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
type HttpResult = Result<Json<Value>, ApiError>;
fn parse_error(e: JsonRejection) -> ApiError {
    ApiError(e.status(), e.body_text())
}

fn local_authority(value: &HeaderValue) -> bool {
    let Some(a) = value
        .to_str()
        .ok()
        .and_then(|s| s.parse::<Authority>().ok())
    else {
        return false;
    };
    let host = a.host().trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}
async fn local_request(req: Request, next: Next) -> Response {
    let host = req.headers().get(header::HOST);
    if !host.is_some_and(local_authority) {
        return ApiError(StatusCode::FORBIDDEN, "loopback host required".into()).into_response();
    }
    if req.method() == Method::POST && req.headers().contains_key(header::ORIGIN) {
        return ApiError(
            StatusCode::FORBIDDEN,
            "use a native wallet or miner to submit data".into(),
        )
        .into_response();
    }
    next.run(req).await
}

pub fn routes(state: State) -> Router {
    Router::new()
        .route("/api/status", get(status))
        .route("/api/blocks", get(blocks))
        .route("/api/transactions", get(transactions))
        .route("/api/address/{address}", get(address))
        .route("/api/search/{id}", get(search))
        .route("/api/peers", get(peers))
        .route("/api/template/{address}", get(template))
        .route("/api/block", post(submit_block))
        .route("/api/transaction", post(submit_transaction))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods([Method::GET]),
        )
        .layer(middleware::from_fn(local_request))
        .with_state(state)
}

async fn status(AppState(s): AppState<State>) -> HttpResult {
    let count = s.peers.read().unwrap().len();
    let id = s.peer_id.clone();
    s.json(move |l| Ok(explorer::status(&l.chain, count, &id)))
        .await
}
async fn blocks(AppState(s): AppState<State>) -> HttpResult {
    s.json(|l| Ok(explorer::blocks(&l.chain))).await
}
async fn transactions(AppState(s): AppState<State>) -> HttpResult {
    s.json(|l| Ok(explorer::transactions(&l.chain))).await
}
async fn address(AppState(s): AppState<State>, Path(addr): Path<String>) -> HttpResult {
    s.json(move |l| explorer::address(&l.chain, &addr)).await
}
async fn search(AppState(s): AppState<State>, Path(key): Path<String>) -> HttpResult {
    let found = s
        .service
        .call(move |l| Ok(explorer::search(&l.chain, &key)))
        .await
        .map_err(|e| ApiError(StatusCode::SERVICE_UNAVAILABLE, e.to_string()))?;
    found.map(Json).ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "no matching block, transaction or testnet address".into(),
        )
    })
}
async fn peers(AppState(s): AppState<State>) -> HttpResult {
    Ok(Json(json!(&*s.peers.read().unwrap())))
}
async fn template(AppState(s): AppState<State>, Path(addr): Path<String>) -> HttpResult {
    s.json(move |l| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        Ok(json!(l.chain.template(&addr, now)?))
    })
    .await
}
async fn submit_block(
    AppState(s): AppState<State>,
    body: Result<Json<Block>, JsonRejection>,
) -> HttpResult {
    let Json(block) = body.map_err(parse_error)?;
    s.json(move |l| {
        let height = block.header.height;
        let hash = l.accept_block(block)?;
        let on_active_chain = usize::try_from(height)
            .ok()
            .and_then(|i| l.chain.active_blocks().get(i).map(|b| b.id()))
            .as_ref()
            == Some(&hash);
        Ok(json!({"hash": hash, "on_active_chain": on_active_chain}))
    })
    .await
}
async fn submit_transaction(
    AppState(s): AppState<State>,
    body: Result<Json<Transaction>, JsonRejection>,
) -> HttpResult {
    let Json(tx) = body.map_err(parse_error)?;
    s.json(move |l| Ok(json!({"txid":l.submit(tx)?}))).await
}
