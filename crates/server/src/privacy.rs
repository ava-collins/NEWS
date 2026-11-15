//! The privacy note served at `/privacy`.

/// How long access logs are kept, in days.
///
/// Must equal `LOG_RETENTION_DAYS` in `infra/lib/sky-stack.ts`, which sets the
/// bucket's lifecycle rule. `tests/http.rs` reads that file and fails if the
/// two differ, so the note cannot promise a figure the bucket does not keep.
pub const LOG_RETENTION_DAYS: u32 = 30;

/// The note as a complete HTML document.
pub fn page() -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Privacy</title>
<meta name="description" content="What this page records about your visit, and for how long.">
<style>
:root{{color-scheme:light dark;--bg:#fbfaf7;--fg:#1d1d22;--muted:#5c5c66}}
@media (prefers-color-scheme:dark){{:root{{--bg:#14141a;--fg:#ececf1;--muted:#a0a0ab}}}}
body{{margin:0;background:var(--bg);color:var(--fg);font:1rem/1.6 system-ui,sans-serif}}
main{{max-width:38rem;margin:0 auto;padding:3rem 1rem}}
h1{{font-size:1.5rem;margin:0 0 1rem}}
a{{color:inherit}}
.back{{color:var(--muted);font-size:.9rem}}
</style>
</head>
<body>
<main>
<h1>Privacy</h1>
<p>This page reads the sky for wherever you are. It does not know who you are, and it keeps almost nothing about you.</p>
<p>What it keeps: the web server in front of it, CloudFront, writes an access log line for every request. A line includes your IP address, the time, the page asked for, the page you came from if your browser said so, and your browser's user agent string.</p>
<p>Why: so the author can count visits. The logs are not used for anything else, and nothing reads them automatically.</p>
<p>How long: log lines are retained for {days} days, then deleted automatically.</p>
<p>No cookies are set, and nothing is stored in your browser. To work out your sky, CloudFront turns your IP address into an approximate location when the request arrives and passes it to the page. That location is not written to the log or stored anywhere; the log keeps the IP address itself. The page's own server logs hold errors only, never who asked.</p>
<p>No data is shared with third parties. There are no analytics scripts, no advertising and no tracking pixels on this page.</p>
<p class="back"><a href="/">Back to the sky</a></p>
</main>
</body>
</html>
"#,
        days = LOG_RETENTION_DAYS
    )
}
