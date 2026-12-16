//! Shared state, router and the global middleware stack.

use std::{
    any::Any,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    ops::Deref,
    sync::Arc,
    time::Duration,
};

use axum::{
    Router,
    extract::{ConnectInfo, MatchedPath, Request},
    http::{Extensions, HeaderMap, HeaderValue, Method, StatusCode, Version, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use hldl_alerts::Alerts;
use hldl_core::Store;
use hldl_sources::InfoClient;
use tokio::sync::watch;
use tower_http::{
    catch_panic::CatchPanicLayer,
    compression::{CompressionLayer, DefaultPredicate, Predicate as _},
    cors::{AllowOrigin, CorsLayer},
    limit::RequestBodyLimitLayer,
    sensitive_headers::SetSensitiveRequestHeadersLayer,
    set_header::SetResponseHeaderLayer,
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;

use crate::{
    auth::{self, KeySet, X_API_KEY},
    cache::Caches,
    config::{CorsOrigins, ServerConfig},
    error::ApiError,
    limits::{self, Limits},
    metrics::{self, Metrics},
    persist::PersistStatus,
    routes,
};

/// Largest accepted request body.
pub const BODY_LIMIT: usize = 16 * 1024;
/// Time allowed to produce response headers.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub struct AppState(Arc<AppInner>);

/// Optional background services started by `main` before the state.
#[derive(Clone, Debug, Default)]
pub struct Services {
    pub persist: Option<PersistStatus>,
    pub alerts: Option<Alerts>,
}

#[derive(Debug)]
pub struct AppInner {
    pub cfg: ServerConfig,
    pub store: Arc<Store>,
    pub info: Arc<InfoClient>,
    pub keys: KeySet,
    pub limits: Limits,
    pub caches: Caches,
    pub metrics: Metrics,
    /// Shared ticker of the SSE `mids` topic.
    pub mids: routes::stream::MidsHub,
    /// Snapshot counters; `None` without `HLDL_DATA_DIR`.
    pub persist: Option<PersistStatus>,
    /// The running alerts engine; `None` without `HLDL_ALERTS_FILE`.
    pub alerts: Option<Alerts>,
    shutdown: watch::Receiver<bool>,
}

impl Deref for AppState {
    type Target = AppInner;
    fn deref(&self) -> &AppInner {
        &self.0
    }
}

impl AppState {
    #[must_use]
    pub fn new(
        cfg: ServerConfig,
        store: Arc<Store>,
        info: Arc<InfoClient>,
        shutdown: watch::Receiver<bool>,
    ) -> Self {
        Self::with_services(cfg, store, info, shutdown, Services::default())
    }

    /// [`AppState::new`] with the optional background services the
    /// endpoints report on.
    #[must_use]
    pub fn with_services(
        cfg: ServerConfig,
        store: Arc<Store>,
        info: Arc<InfoClient>,
        shutdown: watch::Receiver<bool>,
        services: Services,
    ) -> Self {
        let keys = KeySet::new(cfg.key_hashes.clone());
        let limits = Limits::new(&cfg, info.budget_per_min());
        Self(Arc::new(AppInner {
            cfg,
            store,
            info,
            keys,
            limits,
            caches: Caches::new(),
            metrics: Metrics::new(),
            mids: routes::stream::MidsHub::new(),
            persist: services.persist,
            alerts: services.alerts,
            shutdown,
        }))
    }

    /// The client IP: the socket peer, or (with `HLDL_TRUST_PROXY` and a
    /// peer in `HLDL_TRUSTED_PROXIES`) the rightmost untrusted
    /// `X-Forwarded-For` entry.
    #[must_use]
    pub fn client_ip(&self, req: &Request) -> IpAddr {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |c| c.0.ip());
        crate::net::client_ip(
            peer,
            req.headers().get_all("x-forwarded-for").iter(),
            self.cfg.trust_proxy,
            &self.cfg.trusted_proxies,
        )
    }

    /// Resolves once shutdown starts. Never resolves if the sender is gone
    /// without having signalled.
    pub async fn shutdown_signal(&self) {
        let mut rx = self.shutdown.clone();
        loop {
            if *rx.borrow_and_update() {
                return;
            }
            if rx.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}

/// Response extension: the body is already compressed (or must be sent as
/// is), so the global compression layer leaves the response alone.
#[derive(Clone, Copy, Debug)]
pub struct SkipCompression;

/// Builds the complete application with every middleware layer.
pub fn router(state: AppState) -> Router {
    let public = Router::new()
        .route("/health", get(routes::health::health))
        .route("/api/poly/health", get(routes::poly::health))
        .route("/api/openapi.json", get(routes::health::openapi))
        .fallback(not_found)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            limits::public_limit,
        ));

    let mut api = routes::api_routes();
    if state.cfg.metrics {
        api = api.route("/metrics", get(metrics::handler));
    }
    let api = api
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            limits::identity_limit,
        ))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_auth,
        ))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            limits::api_ip_limit,
        ));

    // Layers listed first run innermost.
    let mut app = public
        .merge(api)
        .with_state(state.clone())
        .layer(
            CompressionLayer::new().compress_when(DefaultPredicate::new().and(
                |_: StatusCode, _: Version, _: &HeaderMap, ext: &Extensions| {
                    ext.get::<SkipCompression>().is_none()
                },
            )),
        )
        .layer(middleware::from_fn(request_timeout))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            limits::load_shed,
        ))
        .layer(RequestBodyLimitLayer::new(BODY_LIMIT))
        .layer(middleware::from_fn(method_guard));

    if let Some(cors) = cors_layer(&state.cfg.cors) {
        app = app.layer(cors);
    }

    app = app.layer(CatchPanicLayer::custom(panic_response));
    if state.cfg.metrics {
        // Outside the panic guard, so panics are counted as 500.
        app = app.layer(middleware::from_fn_with_state(
            state.clone(),
            metrics::track,
        ));
    }
    app.layer(SetResponseHeaderLayer::overriding(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    ))
    .layer(SetResponseHeaderLayer::overriding(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("DENY"),
    ))
    .layer(SetResponseHeaderLayer::overriding(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    ))
    .layer(SetResponseHeaderLayer::overriding(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
    ))
    // `no-store` unless a route chose its own (`/api/openapi.json`).
    .layer(SetResponseHeaderLayer::if_not_present(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    ))
    .layer(
        // Spans carry the matched route, never the URI: query strings
        // (which may hold an API key) are not logged.
        TraceLayer::new_for_http()
            .make_span_with(|req: &Request| {
                let route = req
                    .extensions()
                    .get::<MatchedPath>()
                    .map_or("<unmatched>", MatchedPath::as_str);
                tracing::info_span!("http", method = %req.method(), route)
            })
            .on_response(DefaultOnResponse::new().level(Level::INFO)),
    )
    .layer(SetSensitiveRequestHeadersLayer::new([
        header::AUTHORIZATION,
        X_API_KEY,
    ]))
}

fn cors_layer(origins: &CorsOrigins) -> Option<CorsLayer> {
    let allow = match origins {
        CorsOrigins::None => return None,
        CorsOrigins::Any => AllowOrigin::any(),
        CorsOrigins::List(list) => AllowOrigin::list(list.iter().cloned()),
    };
    Some(
        CorsLayer::new()
            .allow_origin(allow)
            .allow_methods([Method::GET, Method::HEAD])
            .allow_headers([header::AUTHORIZATION, X_API_KEY, header::ACCEPT])
            .expose_headers([header::RETRY_AFTER])
            .max_age(Duration::from_secs(600)),
    )
}

async fn method_guard(req: Request, next: Next) -> Response {
    if req.method() == Method::GET || req.method() == Method::HEAD {
        return next.run(req).await;
    }
    let mut resp = ApiError::new(
        StatusCode::METHOD_NOT_ALLOWED,
        "method_not_allowed",
        "only GET and HEAD are supported",
    )
    .into_response();
    resp.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
    resp
}

/// Bounds the time to response headers. Streams are unaffected once their
/// headers are sent.
async fn request_timeout(req: Request, next: Next) -> Response {
    match tokio::time::timeout(REQUEST_TIMEOUT, next.run(req)).await {
        Ok(resp) => resp,
        Err(_) => ApiError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "timeout",
            "request took too long",
        )
        .into_response(),
    }
}

#[allow(clippy::needless_pass_by_value)]
fn panic_response(_payload: Box<dyn Any + Send + 'static>) -> Response {
    // The payload may hold request data; it is not logged.
    tracing::error!("handler panicked");
    ApiError::internal().into_response()
}

async fn not_found() -> ApiError {
    ApiError::not_found("not_found", "no such endpoint")
}
