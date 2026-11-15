//! axum web layer for the sky page.

pub mod geo;
pub mod palette;
pub mod privacy;
pub mod render;
pub mod routes;

pub use routes::{app, app_with, AppState};
