use axum::body::Body;
use axum::http::{Request, Response};
use axum::Router;
use chrono::{DateTime, Duration, TimeZone, Utc};
use http_body_util::BodyExt;
use server::render::Entry;
use server::{app_with, AppState};
use skyfield::{is_supported, Moieties, SKY_SUPPORTED_FROM, SKY_SUPPORTED_UNTIL};
use tower::ServiceExt;

/// Thursday 2026-11-12, 12:35 in New York: the day of Jupiter, the sun well up.
fn thursday_noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 12, 17, 35, 0).unwrap()
}

/// The same night, 22:35 in New York.
fn thursday_night() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 13, 3, 35, 0).unwrap()
}

fn nyc_headers() -> Vec<(&'static str, &'static str)> {
    vec![
        ("cloudfront-viewer-latitude", "40.71"),
        ("cloudfront-viewer-longitude", "-74.00"),
        ("cloudfront-viewer-time-zone", "America/New_York"),
    ]
}

fn router_with(state: AppState) -> Router {
    app_with(state)
}

fn state_at(at: DateTime<Utc>) -> AppState {
    AppState::new(Moieties::embedded(), Entry::fallback(), at)
}

async fn get_with(router: Router, path: &str, headers: &[(&str, &str)]) -> Response<Body> {
    let mut req = Request::builder().uri(path);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    router
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn get_at(at: DateTime<Utc>, path: &str, headers: &[(&str, &str)]) -> Response<Body> {
    get_with(router_with(state_at(at)), path, headers).await
}

async fn get(path: &str, headers: &[(&str, &str)]) -> Response<Body> {
    get_at(thursday_noon(), path, headers).await
}

async fn text(res: Response<Body>) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The document with `<script>` and `<style>` elements removed: what a
/// visitor with JavaScript disabled is left reading.
fn visible(body: &str) -> String {
    let mut out = body.to_string();
    for tag in ["script", "style"] {
        while let Some(start) = out.find(&format!("<{tag}")) {
            let close = format!("</{tag}>");
            let end = out[start..].find(&close).expect("closed element") + start + close.len();
            out.replace_range(start..end, "");
        }
    }
    out
}

fn sky_state(body: &str) -> serde_json::Value {
    let marker = "id=\"sky-state\">";
    let start = body.find(marker).expect("sky-state element") + marker.len();
    let end = body[start..].find("</script>").unwrap() + start;
    serde_json::from_str(&body[start..end]).expect("sky-state is valid JSON")
}

fn stop_zero(body: &str) -> String {
    let start = body.find("--sky-stop-0:").expect("custom property") + "--sky-stop-0:".len();
    let end = body[start..].find(';').unwrap() + start;
    body[start..end].trim().to_string()
}

#[tokio::test]
async fn document_inlines_the_palette_and_the_sky_state() {
    let res = get("/", &nyc_headers()).await;
    assert_eq!(res.status(), 200);
    let body = text(res).await;
    assert!(
        body.contains("--sky-stop-0"),
        "palette must be inlined as custom properties"
    );
    assert!(
        body.contains("id=\"sky-state\""),
        "state must be inlined for hydration"
    );
    assert!(body.contains("Jupiter") || body.contains("♃"));
}

fn with_cell(cell: &'static str) -> Vec<(&'static str, &'static str)> {
    let mut h = nyc_headers();
    h.push(("x-sky-cell", cell));
    h
}

async fn cache_control(headers: &[(&str, &str)]) -> String {
    let res = get("/", headers).await;
    assert_eq!(res.status(), 200);
    res.headers()["cache-control"].to_str().unwrap().to_owned()
}

#[tokio::test]
async fn document_is_cached_for_a_minute_when_the_edge_cell_matches() {
    let cc = cache_control(&with_cell("40.7,-74.0")).await;
    assert!(cc.contains("max-age=60"), "got {cc}");
    assert!(cc.contains("public"), "got {cc}");
}

// If the edge function cannot see the coordinates it sets no cell, and every
// visitor in a country would share one cached page: the wrong sky, silently.
#[tokio::test]
async fn document_is_not_cached_when_the_edge_cell_is_absent() {
    assert_eq!(cache_control(&nyc_headers()).await, "no-store");
}

#[tokio::test]
async fn document_is_not_cached_when_the_edge_cell_disagrees() {
    assert_eq!(cache_control(&with_cell("35.7,139.7")).await, "no-store");
}

#[tokio::test]
async fn document_is_not_cached_when_the_edge_cell_is_unparseable() {
    assert_eq!(cache_control(&with_cell("not,a-cell")).await, "no-store");
    assert_eq!(cache_control(&with_cell("")).await, "no-store");
}

#[tokio::test]
async fn a_request_with_no_location_at_all_is_still_cacheable() {
    // The key (country, time zone) already says everything the page depends on.
    let cc = cache_control(&[]).await;
    assert!(cc.contains("max-age=60"), "got {cc}");
}

#[tokio::test]
async fn a_stray_cell_without_coordinates_is_not_cached() {
    assert_eq!(
        cache_control(&[("x-sky-cell", "40.7,-74.0")]).await,
        "no-store"
    );
}

#[tokio::test]
async fn document_renders_without_any_cloudfront_headers() {
    let res = get("/", &[]).await;
    assert_eq!(res.status(), 200, "a missing-header request must not 500");
    let state = sky_state(&text(res).await);
    assert_eq!(state["geoSource"], "default");
}

#[tokio::test]
async fn healthz_is_ok() {
    assert_eq!(get("/healthz", &[]).await.status(), 200);
}

#[tokio::test]
async fn hydration_state_has_the_wire_shape_the_frontend_asserts() {
    let state = sky_state(&text(get("/", &nyc_headers()).await).await);
    assert_eq!(state["geoSource"], "headers");
    assert!(state["sky"]["solar_altitude"].is_number());
    assert_eq!(state["sky"]["day_ruler"], "Jupiter");

    let centroid = sky_state(&text(get("/", &[("cloudfront-viewer-country", "JP")]).await).await);
    assert_eq!(centroid["geoSource"], "countryCentroid");

    let mut keys: Vec<_> = state.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["geoSource", "sky"]);
}

#[tokio::test]
async fn coordinates_are_rounded_to_the_cache_cell_before_the_sky_is_computed() {
    let headers = [
        ("cloudfront-viewer-latitude", "40.7128"),
        ("cloudfront-viewer-longitude", "-74.0060"),
        ("cloudfront-viewer-time-zone", "America/New_York"),
    ];
    let state = sky_state(&text(get("/", &headers).await).await);
    assert_eq!(state["sky"]["observer"]["latitude"], 40.7);
    assert_eq!(state["sky"]["observer"]["longitude"], -74.0);
}

#[tokio::test]
async fn the_page_is_readable_with_javascript_disabled() {
    let body = text(get("/", &nyc_headers()).await).await;
    let readable = visible(&body);
    assert!(readable.contains("Jupiter"), "the day's ruler");
    assert!(readable.contains("Scorpio"), "the Sun's sign");
    assert!(readable.contains("Sunrise"), "the horizon data");
    assert!(readable.contains("Moon, through the day"), "the register");
    assert!(readable.contains("<table"), "the register's markup");
    assert!(body.contains("og:title") && body.contains("og:description"));
    assert!(body.contains("name=\"description\""));
}

#[tokio::test]
async fn the_page_is_worth_pasting_into_a_link_preview() {
    // The page is meant to be pasted into job applications, and carried
    // og:title, og:description and og:type only — while the <title> opened
    // with a bare glyph, which is all a tab strip shows of it.
    let body = text(get("/", &nyc_headers()).await).await;
    assert!(
        body.contains("<title>Sky page \u{b7}"),
        "the title must open with the site's name"
    );
    for tag in [
        r#"<meta property="og:type" content="website">"#,
        r#"<meta property="og:site_name" content="Sky page">"#,
    ] {
        assert!(body.contains(tag), "missing {tag}");
    }
    // A preview card shows og:site_name beside og:title, so the title there
    // is the sky alone rather than "Sky page" twice over.
    assert!(
        body.contains(r#"og:title" content="#) && body.contains("day of Jupiter"),
        "og:title should carry the sky: {body}"
    );
    assert!(
        !body.contains(r#"og:title" content="Sky page"#),
        "og:title should not repeat the site name shown beside it: {body}"
    );
    // With no address configured there is no canonical, rather than a wrong
    // one; see `render::canonical_url`.
    assert!(!body.contains("og:url"), "{body}");
    assert!(!body.contains("rel=\"canonical\""));

    let state = state_at(thursday_noon()).with_canonical(Some("https://sky.example"));
    let body = text(get_with(router_with(state), "/", &nyc_headers()).await).await;
    assert!(
        body.contains(r#"<meta property="og:url" content="https://sky.example/">"#),
        "{body}"
    );
    assert!(
        body.contains(r#"<link rel="canonical" href="https://sky.example/">"#),
        "{body}"
    );
}

#[tokio::test]
async fn polar_night_says_the_sun_does_not_rise() {
    let at = Utc.with_ymd_and_hms(2026, 12, 21, 12, 0, 0).unwrap();
    let headers = [
        ("cloudfront-viewer-latitude", "78.22"),
        ("cloudfront-viewer-longitude", "15.63"),
        ("cloudfront-viewer-time-zone", "Arctic/Longyearbyen"),
    ];
    let readable = visible(&text(get_at(at, "/", &headers).await).await);
    assert!(readable.contains("does not rise"), "{readable}");
    assert!(!readable.contains("Sunrise"));
}

#[tokio::test]
async fn an_estimated_location_is_said_to_be_estimated() {
    let guessed = visible(&text(get("/", &[("cloudfront-viewer-country", "JP")]).await).await);
    assert!(guessed.contains("estimated"));
    let derived = visible(&text(get("/", &nyc_headers()).await).await);
    assert!(!derived.contains("estimated"));
}

#[tokio::test]
async fn the_palette_follows_the_suns_altitude() {
    let noon = text(get_at(thursday_noon(), "/", &nyc_headers()).await).await;
    let night = text(get_at(thursday_night(), "/", &nyc_headers()).await).await;
    assert_ne!(stop_zero(&noon), stop_zero(&night));

    // And each is the palette of *that* sky's own altitude, not merely different.
    for body in [&noon, &night] {
        let altitude = sky_state(body)["sky"]["solar_altitude"].as_f64().unwrap();
        let expected = server::palette::palette_for(altitude).stops[0].to_hex();
        assert_eq!(stop_zero(body), expected, "altitude {altitude}");
    }
}

#[tokio::test]
async fn the_entry_script_comes_from_the_state_not_a_literal() {
    let body = text(get("/", &[]).await).await;
    assert!(body.contains("<script type=\"module\" src=\"/assets/main.js\""));

    let entry = Entry::from_manifest(Some(
        r#"{"src/main.tsx":{"file":"assets/main-4f2a9c.js","isEntry":true,"css":["assets/main-77aa.css"]}}"#,
    ));
    let state = AppState::new(Moieties::embedded(), entry, thursday_noon());
    let body = text(get_with(router_with(state), "/", &[]).await).await;
    assert!(body.contains("src=\"/assets/main-4f2a9c.js\""));
    assert!(body.contains("href=\"/assets/main-77aa.css\""));
}

#[tokio::test]
async fn the_moiety_table_in_state_is_the_one_used() {
    let wide = Moieties::from_toml_str(
        "Sun=60\nMoon=60\nMercury=60\nVenus=60\nMars=60\nJupiter=60\nSaturn=60\nUranus=60\nNeptune=60\nPluto=60",
    )
    .unwrap();
    let count = |body: &str| sky_state(body)["sky"]["aspects"].as_array().unwrap().len();

    let embedded = text(get("/", &nyc_headers()).await).await;
    let state = AppState::new(wide, Entry::fallback(), thursday_noon());
    let widened = text(get_with(router_with(state), "/", &nyc_headers()).await).await;
    assert!(
        count(&widened) > count(&embedded),
        "{} vs {}",
        count(&widened),
        count(&embedded)
    );
}

#[tokio::test]
async fn the_domain_range_decides_not_the_engines() {
    let second = Duration::seconds(1);
    for at in [SKY_SUPPORTED_FROM - second, SKY_SUPPORTED_UNTIL] {
        assert!(is_supported(at), "the engine would accept {at}");
        let res = get_at(at, "/", &nyc_headers()).await;
        assert_eq!(res.status(), 503, "at {at}");
        assert!(res.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("no-store"));
        let body = text(res).await;
        assert!(
            body.contains(&at.to_rfc3339()),
            "names the caller's instant {at}: {body}"
        );
    }
    for at in [SKY_SUPPORTED_FROM, SKY_SUPPORTED_UNTIL - second] {
        assert_eq!(
            get_at(at, "/", &nyc_headers()).await.status(),
            200,
            "at {at}"
        );
    }
}

#[tokio::test]
async fn the_document_links_to_the_privacy_note() {
    // A note no visitor can find discharges nothing. This one was reachable
    // only by typing the URL: the page carried no link to it at all. It sits
    // on the location line, which is the line that prompts the question.
    let readable = visible(&text(get("/", &nyc_headers()).await).await);
    assert!(
        readable.contains(r#"href="/privacy""#),
        "the document must link to the note, with scripts off too: {readable}"
    );
    assert!(readable.contains("What this page records"), "{readable}");
    // And the link resolves, rather than pointing at a route that moved.
    assert_eq!(get("/privacy", &[]).await.status(), 200);
}

#[tokio::test]
async fn privacy_note_states_what_is_logged_and_for_how_long() {
    let res = get("/privacy", &[]).await;
    assert_eq!(res.status(), 200);
    let body = text(res).await;
    assert!(
        body.to_lowercase().contains("includes your ip address"),
        "the sentence about what a log line holds must name the IP address"
    );
    assert!(body.to_lowercase().contains("retained"));
    assert!(
        body.contains("30 days"),
        "must quote the same retention as the bucket lifecycle rule"
    );
}

#[tokio::test]
async fn privacy_note_quotes_the_retention_the_bucket_actually_enforces() {
    // The literal above pins the figure the note must say; this pins that the
    // figure is the one the infrastructure applies, so changing either alone
    // fails here.
    let stack = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../infra/lib/sky-stack.ts"
    ))
    .expect("infra stack source");
    let days: u32 = stack
        .lines()
        .find_map(|l| l.strip_prefix("export const LOG_RETENTION_DAYS = "))
        .expect("LOG_RETENTION_DAYS declaration")
        .trim_end_matches(';')
        .parse()
        .expect("a number of days");
    let body = text(get("/privacy", &[]).await).await;
    assert!(
        body.contains(&format!("{days} days")),
        "the bucket keeps logs {days} days"
    );
}

#[tokio::test]
async fn no_page_sets_a_cookie_and_the_note_says_so() {
    // Behaviour, not prose: no response from the document or the note may
    // carry a Set-Cookie header.
    for path in ["/", "/privacy"] {
        let res = get(path, &nyc_headers()).await;
        assert!(
            res.headers().get_all("set-cookie").iter().next().is_none(),
            "{path} sets a cookie"
        );
    }
    let body = text(get("/privacy", &[]).await).await;
    assert!(body.contains("No cookies are set"));
    assert!(body.contains("No data is shared with third parties."));
}

#[tokio::test]
async fn privacy_note_matches_what_the_logs_hold() {
    // That nothing processes the logs is asserted structurally, in the infra
    // tests ("nothing processes the access logs"). Here: what the note says is
    // logged rests on standard logging being on without cookie logging.
    let stack = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../infra/lib/sky-stack.ts"
    ))
    .expect("infra stack source");
    assert!(stack.contains("enableLogging: true"));
    assert!(!stack.contains("includeCookies: true"));
    let body = text(get("/privacy", &[]).await).await.to_lowercase();
    assert!(body.contains("user agent"));
    // The viewer's coordinates arrive as headers and are not in CloudFront's
    // documented log fields, so the note must not claim they are logged.
    assert!(
        body.contains("not written to the log"),
        "the note must say the derived location is not logged"
    );
}

#[test]
fn the_server_logs_no_request_data() {
    // The README says the server's own logs hold errors and warnings only.
    // Every tracing call in the server sources is checked for request data.
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut seen = 0;
    for entry in walk(std::path::Path::new(dir)) {
        let src = std::fs::read_to_string(&entry).unwrap();
        let mut rest = src.as_str();
        while let Some(i) = rest.find("tracing::") {
            let call: String = rest[i..].chars().take_while(|c| *c != ';').collect();
            seen += 1;
            for personal in ["headers", "observer", "latitude", "longitude", "addr", "ip"] {
                assert!(
                    !call.to_lowercase().contains(personal) || call.contains("subscriber"),
                    "{} logs request data ({personal}): {call}",
                    entry.display()
                );
            }
            rest = &rest[i + 9..];
        }
    }
    assert!(seen > 0, "found no tracing calls: the check is not looking");
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
    out
}
