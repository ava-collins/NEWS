//! The axum router: the document, the privacy note, and a health check.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Utc};
use skyfield::{
    sky_at, EphemerisError, Moieties, Siderust, SKY_SUPPORTED_FROM, SKY_SUPPORTED_UNTIL,
};

use crate::geo::{edge_cell_agrees, observer_from_headers, round_for_cache};
use crate::palette::palette_for;
use crate::render::{self, Entry};

/// Shared by every request; built once at startup.
pub struct AppState {
    moieties: Moieties,
    entry: Entry,
    /// The page's own absolute URL, when one is configured; see
    /// [`render::canonical_url`].
    canonical: Option<String>,
    now: fn() -> DateTime<Utc>,
    fixed: Option<DateTime<Utc>>,
}

impl AppState {
    /// State that answers for the fixed instant `at`, for tests.
    pub fn new(moieties: Moieties, entry: Entry, at: DateTime<Utc>) -> Self {
        Self {
            moieties,
            entry,
            canonical: None,
            now: Utc::now,
            fixed: Some(at),
        }
    }

    /// State for the real clock, reading the environment once.
    pub fn from_env() -> Self {
        let dist = dist_dir();
        Self {
            moieties: moieties_from_env(std::env::var("SKY_MOIETIES_TOML").ok().as_deref()),
            entry: Entry::load(std::path::Path::new(&dist)),
            canonical: render::canonical_url(std::env::var("SKY_BASE_URL").ok().as_deref()),
            now: Utc::now,
            fixed: None,
        }
    }

    fn instant(&self) -> DateTime<Utc> {
        self.fixed.unwrap_or_else(self.now)
    }

    /// The same state, answering with `url` as the page's canonical address.
    pub fn with_canonical(mut self, url: Option<&str>) -> Self {
        self.canonical = render::canonical_url(url);
        self
    }
}

/// The override table when `raw` is set and parses; the embedded one otherwise.
pub fn moieties_from_env(raw: Option<&str>) -> Moieties {
    match raw.map(Moieties::from_toml_str) {
        Some(Ok(m)) => m,
        Some(Err(e)) => {
            tracing::warn!("SKY_MOIETIES_TOML is unusable ({e:?}); using the embedded table");
            Moieties::embedded()
        }
        None => {
            // The normal path: unset is the default, not a problem. As a
            // warning it was noise in CloudWatch on every cold start.
            tracing::info!("SKY_MOIETIES_TOML is unset; using the embedded table");
            Moieties::embedded()
        }
    }
}

/// The router for the real environment.
///
/// In production CloudFront serves `/assets/*` from S3 and never reaches this
/// router; locally nothing does, so the built bundle is served from disk here.
pub fn app() -> Router {
    let assets = std::path::Path::new(&dist_dir()).join("assets");
    app_with(AppState::from_env())
        .nest_service("/assets", tower_http::services::ServeDir::new(assets))
}

fn dist_dir() -> String {
    std::env::var("WEB_DIST").unwrap_or_else(|_| "web/dist".into())
}

/// The router over explicit state.
pub fn app_with(state: AppState) -> Router {
    Router::new()
        .route("/", get(document))
        .route("/privacy", get(privacy))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(Arc::new(state))
}

async fn privacy() -> Response {
    (
        [
            (header::CACHE_CONTROL, "public, max-age=3600"),
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        ],
        crate::privacy::page(),
    )
        .into_response()
}

async fn document(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let (mut observer, geo_source) = observer_from_headers(&headers);
    (observer.latitude, observer.longitude) =
        round_for_cache(observer.latitude, observer.longitude);
    // Cached only when the edge's cache key is the one we would have computed.
    let cacheable = edge_cell_agrees(
        &headers,
        geo_source,
        (observer.latitude, observer.longitude),
    );
    let at = state.instant();

    // `sky_at` validates against the domain's range and reports the caller's
    // instant, so its error is the one to branch on.
    let sky = match sky_at(&Siderust, &state.moieties, observer, at) {
        Ok(sky) => sky,
        Err(EphemerisError::OutOfRange(when)) => {
            let body = format!(
                "The sky is only computed from {} to {}; {} is outside that range.\n",
                SKY_SUPPORTED_FROM.to_rfc3339(),
                SKY_SUPPORTED_UNTIL.to_rfc3339(),
                when.to_rfc3339()
            );
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CACHE_CONTROL, "no-store")],
                body,
            )
                .into_response();
        }
        Err(e) => {
            tracing::error!("sky computation failed: {e:?}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                [(header::CACHE_CONTROL, "no-store")],
                "The sky could not be computed.\n",
            )
                .into_response();
        }
    };

    let palette = palette_for(sky.solar_altitude);
    match render::document(
        &sky,
        geo_source,
        &palette,
        &state.entry,
        state.canonical.as_deref(),
    ) {
        Ok(html) => (
            [
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(if cacheable {
                        "public, max-age=60"
                    } else {
                        "no-store"
                    }),
                ),
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                ),
            ],
            html,
        )
            .into_response(),
        Err(e) => {
            tracing::error!("render failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}
