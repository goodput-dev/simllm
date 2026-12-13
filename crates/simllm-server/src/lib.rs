// Handlers return a ready `Response` as their error type; boxing it buys nothing.
#![allow(clippy::result_large_err)]

pub mod dialects;
pub mod engine;
pub mod middleware;
pub mod router;
pub mod routes;
pub mod state;

pub use router::app;
