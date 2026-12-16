//! HL-DL-API HTTP server: authentication, rate limiting, validation,
//! caching and routing over the shared [`hldl_core::Store`].

pub mod annotate;
pub mod app;
pub mod auth;
pub mod cache;
pub mod config;
pub mod error;
pub mod labels;
pub mod limits;
pub mod metrics;
pub mod net;
pub mod persist;
pub mod routes;
pub mod server;
pub mod validate;

pub use app::{AppState, Services, router};
pub use config::{Cli, Command, ServeArgs, ServerConfig};
