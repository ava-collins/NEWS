//! axum web layer for the sky page.

// Nothing calls into `geo` until the routes land in a later task.
#[allow(dead_code)]
mod geo;

// Nothing calls into `palette` until the page renders in a later task.
#[allow(dead_code)]
mod palette;

fn main() {}
