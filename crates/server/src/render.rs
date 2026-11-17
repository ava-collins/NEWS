//! The document: the whole page as server-rendered HTML, checked at compile
//! time by askama, plus the hydration state and the bundle entry it points at.

use std::path::Path;

use askama::Template;
use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use skyfield::{Aspect, AspectEvent, Band, Body, DayLength, PhaseName, Sky, ZodiacPosition};

use crate::geo::GeoSource;
use crate::palette::Palette;

const FALLBACK_SCRIPT: &str = "/assets/main.js";

/// What the page is called, for the tab strip and for link previews. The
/// title used to open with a bare glyph, which is all a tab shows of it.
const SITE_NAME: &str = "Sky page";

/// The page's own absolute URL, from `SKY_BASE_URL`, with a trailing slash.
///
/// A link preview wants `og:url` and a canonical link, and both must be
/// absolute. There is no custom domain in v1 and the handler cannot derive
/// one: the Function URL sits behind CloudFront with origin access control,
/// which signs the request and therefore cannot forward the viewer's Host. So
/// it is configuration. An unusable value is dropped rather than emitted,
/// because a wrong canonical is worse than none.
pub fn canonical_url(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if !raw.starts_with("https://") && !raw.starts_with("http://") {
        tracing::warn!("SKY_BASE_URL is not an absolute URL; omitting og:url and the canonical");
        return None;
    }
    Some(format!("{}/", raw.trim_end_matches('/')))
}

/// The hashed frontend bundle, resolved once at startup.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    script: String,
    css: Vec<String>,
}

impl Entry {
    /// The unhashed path, for when no manifest is available.
    pub fn fallback() -> Self {
        Self {
            script: FALLBACK_SCRIPT.into(),
            css: Vec::new(),
        }
    }

    /// Read `<dist>/.vite/manifest.json`; fall back, with a warning, if it
    /// is absent or unusable.
    pub fn load(dist_dir: &Path) -> Self {
        let path = dist_dir.join(".vite").join("manifest.json");
        match std::fs::read_to_string(&path) {
            Ok(raw) => Self::from_manifest(Some(&raw)),
            Err(e) => {
                tracing::warn!(
                    "no frontend manifest at {} ({e}); using {FALLBACK_SCRIPT}",
                    path.display()
                );
                Self::fallback()
            }
        }
    }

    /// Resolve the entry chunk from a Vite manifest's text.
    pub fn from_manifest(raw: Option<&str>) -> Self {
        let Some(raw) = raw else {
            return Self::fallback();
        };
        let parsed: Result<serde_json::Value, _> = serde_json::from_str(raw);
        let entry = parsed.ok().and_then(|v| {
            v.as_object()?
                .values()
                .find(|c| c["isEntry"].as_bool() == Some(true))
                .cloned()
        });
        let Some(entry) = entry else {
            tracing::warn!("frontend manifest has no entry chunk; using {FALLBACK_SCRIPT}");
            return Self::fallback();
        };
        let Some(file) = entry["file"].as_str() else {
            tracing::warn!("frontend manifest entry has no file; using {FALLBACK_SCRIPT}");
            return Self::fallback();
        };
        let css = entry["css"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c.as_str()).map(rooted).collect())
            .unwrap_or_default();
        Self {
            script: rooted(file),
            css,
        }
    }
}

fn rooted(path: &str) -> String {
    format!("/{}", path.trim_start_matches('/'))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct State<'a> {
    sky: &'a Sky,
    geo_source: GeoSource,
}

struct Hour {
    glyph: char,
    name: &'static str,
    start: String,
    end: String,
}

struct Placed {
    glyph: char,
    sign: &'static str,
    degrees: String,
}

struct AspectRow {
    pair: String,
    aspect: String,
    orb: String,
    exact: String,
}

#[derive(Template)]
#[template(path = "sky.html")]
struct Page<'a> {
    title: String,
    headline: String,
    site_name: &'static str,
    canonical: Option<&'a str>,
    description: String,
    custom_properties: Vec<(String, String)>,
    entry: &'a Entry,
    ruler_glyph: char,
    ruler_name: &'static str,
    hour: Option<Hour>,
    sun: Placed,
    moon: Placed,
    local_time: String,
    place: String,
    estimate_note: Option<&'static str>,
    horizon_rows: Vec<(&'static str, String)>,
    moon_phase: String,
    prominent: Vec<AspectRow>,
    lunar: Vec<AspectRow>,
    state_json: String,
}

/// Render the whole page.
pub fn document(
    sky: &Sky,
    geo_source: GeoSource,
    palette: &Palette,
    entry: &Entry,
    canonical: Option<&str>,
) -> Result<String, askama::Error> {
    let tz = sky.observer.timezone;
    let clock = |t: DateTime<Utc>| t.with_timezone(&tz).format("%H:%M").to_string();

    let ruler_name = name(sky.day_ruler);
    let sun = placed(sky.sun_position);
    let moon = placed(sky.moon_position);
    // The headline is the sky; the title prefixes the site's name because a
    // tab strip shows only the first few characters and the glyph alone said
    // nothing. A preview card shows `og:site_name` beside `og:title`, so the
    // headline goes there unprefixed rather than saying "Sky page" twice.
    let headline = format!(
        "{} {} {}, day of {ruler_name}",
        sun.glyph, sun.sign, sun.degrees
    );
    let title = format!("{SITE_NAME} · {headline}");
    let description = format!(
        "Day of {ruler_name}. Sun in {} {}, Moon in {} {}, {}.",
        sun.sign,
        sun.degrees,
        moon.sign,
        moon.degrees,
        phase(sky.moon.phase_name).to_lowercase()
    );

    let horizon_rows = match sky.day {
        DayLength::Normal { sunrise, sunset } => vec![
            ("Sunrise", clock(sunrise)),
            ("Sunset", clock(sunset)),
            ("Sun altitude", format!("{:.1}°", sky.solar_altitude)),
        ],
        DayLength::PolarDay => vec![
            ("Sun", "The Sun does not set today.".into()),
            ("Sun altitude", format!("{:.1}°", sky.solar_altitude)),
        ],
        DayLength::PolarNight => vec![
            ("Sun", "The Sun does not rise today.".into()),
            ("Sun altitude", format!("{:.1}°", sky.solar_altitude)),
        ],
    };
    // Waxing and waning are in the name, except where the name has no direction.
    let direction = match sky.moon.phase_name {
        PhaseName::New | PhaseName::Full if sky.moon.waxing => ", waxing",
        PhaseName::New | PhaseName::Full => ", waning",
        _ => "",
    };
    let moon_phase = format!(
        "{}, {:.0}% illuminated{direction}",
        phase(sky.moon.phase_name),
        sky.moon.illumination * 100.0,
    );

    // The aspect window reaches twelve hours either side of the instant, so up
    // to half of every register's exact times fall on an adjacent local date.
    // They are marked against the date the page is showing.
    let showing = sky.local_time.date_naive();
    let stamp = |t: DateTime<Utc>| exact_stamp(t, tz, showing);
    let rows = |band: Band| -> Vec<AspectRow> {
        sky.aspects
            .iter()
            .filter(|a| a.band == band)
            .map(|a| aspect_row(a, &stamp))
            .collect()
    };
    let (prominent, lunar) = (rows(Band::Prominent), rows(Band::Lunar));

    let place = format!(
        "{}, {} · {}",
        deg_dir(sky.observer.latitude, 'N', 'S'),
        deg_dir(sky.observer.longitude, 'E', 'W'),
        tz.name()
    );
    let estimate_note = match geo_source {
        GeoSource::Headers => None,
        GeoSource::CountryCentroid => {
            Some("Location estimated from your country; the times are for its centre.")
        }
        GeoSource::Default => Some("Location estimated: none was available, so Greenwich is used."),
    };

    let state = State { sky, geo_source };
    let state_json = escape_json(
        &serde_json::to_string(&state).map_err(|e| askama::Error::Custom(Box::new(e)))?,
    );

    Page {
        title,
        headline,
        site_name: SITE_NAME,
        canonical,
        description,
        custom_properties: custom_properties(palette),
        entry,
        ruler_glyph: glyph(sky.day_ruler),
        ruler_name,
        hour: sky.current_hour.as_ref().map(|h| Hour {
            glyph: glyph(h.ruler),
            name: name(h.ruler),
            start: clock(h.start),
            end: clock(h.end),
        }),
        sun,
        moon,
        local_time: sky.local_time.format("%A %-d %B %Y, %H:%M").to_string(),
        place,
        estimate_note,
        horizon_rows,
        moon_phase,
        prominent,
        lunar,
        state_json,
    }
    .render()
}

fn custom_properties(p: &Palette) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = p
        .stops
        .iter()
        .enumerate()
        .map(|(i, s)| (format!("--sky-stop-{i}"), s.to_hex()))
        .collect();
    out.push(("--sky-text".into(), p.text.to_hex()));
    out.push(("--sky-muted".into(), p.muted.to_hex()));
    out.push(("--sky-rule".into(), p.rule.to_hex()));
    out
}

/// JSON safe to put inside a `<script>` element: no `<` can open `</script>`
/// or `<!--`, and the two line separators JavaScript treats as newlines are
/// escaped too.
fn escape_json(json: &str) -> String {
    json.replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn deg_dir(v: f64, pos: char, neg: char) -> String {
    format!("{:.1}°{}", v.abs(), if v < 0.0 { neg } else { pos })
}

fn placed(z: ZodiacPosition) -> Placed {
    Placed {
        glyph: z.sign.glyph(),
        sign: sign_name(z),
        degrees: format!("{}°{:02}′", z.degrees, z.minutes),
    }
}

fn sign_name(z: ZodiacPosition) -> &'static str {
    use skyfield::Sign::*;
    match z.sign {
        Aries => "Aries",
        Taurus => "Taurus",
        Gemini => "Gemini",
        Cancer => "Cancer",
        Leo => "Leo",
        Virgo => "Virgo",
        Libra => "Libra",
        Scorpio => "Scorpio",
        Sagittarius => "Sagittarius",
        Capricorn => "Capricorn",
        Aquarius => "Aquarius",
        Pisces => "Pisces",
    }
}

fn aspect_row(a: &AspectEvent, stamp: &dyn Fn(DateTime<Utc>) -> String) -> AspectRow {
    AspectRow {
        pair: format!("{} {} {}", glyph(a.a), a.aspect.glyph(), glyph(a.b)),
        aspect: format!("{} {} {}", name(a.a), aspect_name(a.aspect), name(a.b)),
        orb: format!(
            "{}°{:02}′ {}",
            a.orb_now.trunc(),
            (a.orb_now.fract() * 60.0) as u8,
            if a.applying { "applying" } else { "separating" }
        ),
        exact: a.exact.map_or_else(|| "–".into(), stamp),
    }
}

/// When an aspect perfects, on the observer's clock, marked whenever that is
/// not the local date the page is showing.
///
/// A bare `00:10` against a page dated the 12th is equally readable as twelve
/// hours ago or eleven and a half hours away, and the window makes both
/// possible. The spec rejected a sunrise day boundary because nothing on the
/// page should contradict anything else on it; an unqualified time in the
/// register is the same defect.
///
/// The window is twelve hours either side, so the day difference is always
/// -1, 0 or 1; the last arm is there so that a widened window degrades to an
/// explicit date rather than to a wrong word.
fn exact_stamp(at: DateTime<Utc>, tz: chrono_tz::Tz, showing: NaiveDate) -> String {
    let local = at.with_timezone(&tz);
    let time = local.format("%H:%M");
    match (local.date_naive() - showing).num_days() {
        0 => time.to_string(),
        1 => format!("{time} tomorrow"),
        -1 => format!("{time} yesterday"),
        _ => local.format("%H:%M on %-d %b %Y").to_string(),
    }
}

/// The aspect in the conventional relational form, so a row reads "Sun
/// conjunct Moon".
///
/// Explicit, and not `{:?}`: the page's centrepiece table must not take its
/// English from Rust variant names. The test that checked this column built
/// its expectation with the same `{:?}`, so no test could tell a wrong
/// display name from a right one.
fn aspect_name(a: Aspect) -> &'static str {
    match a {
        Aspect::Conjunction => "conjunct",
        Aspect::Sextile => "sextile",
        Aspect::Square => "square",
        Aspect::Trine => "trine",
        Aspect::Opposition => "opposite",
    }
}

fn phase(p: PhaseName) -> &'static str {
    match p {
        PhaseName::New => "New",
        PhaseName::WaxingCrescent => "Waxing crescent",
        PhaseName::FirstQuarter => "First quarter",
        PhaseName::WaxingGibbous => "Waxing gibbous",
        PhaseName::Full => "Full",
        PhaseName::WaningGibbous => "Waning gibbous",
        PhaseName::LastQuarter => "Last quarter",
        PhaseName::WaningCrescent => "Waning crescent",
    }
}

fn name(b: Body) -> &'static str {
    match b {
        Body::Sun => "Sun",
        Body::Moon => "Moon",
        Body::Mercury => "Mercury",
        Body::Venus => "Venus",
        Body::Mars => "Mars",
        Body::Jupiter => "Jupiter",
        Body::Saturn => "Saturn",
        Body::Uranus => "Uranus",
        Body::Neptune => "Neptune",
        Body::Pluto => "Pluto",
    }
}

fn glyph(b: Body) -> char {
    match b {
        Body::Sun => '\u{2609}',
        Body::Moon => '\u{263D}',
        Body::Mercury => '\u{263F}',
        Body::Venus => '\u{2640}',
        Body::Mars => '\u{2642}',
        Body::Jupiter => '\u{2643}',
        Body::Saturn => '\u{2644}',
        Body::Uranus => '\u{2645}',
        Body::Neptune => '\u{2646}',
        Body::Pluto => '\u{2647}',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_cannot_close_the_script_element() {
        let json = serde_json::to_string(&"</script><!--\u{2028}").unwrap();
        let escaped = escape_json(&json);
        assert!(!escaped.contains('<'), "{escaped}");
        assert!(!escaped.contains('\u{2028}'));
        let back: String = serde_json::from_str(&escaped).unwrap();
        assert_eq!(back, "</script><!--\u{2028}");
    }

    #[test]
    fn a_base_url_must_be_absolute_to_be_emitted() {
        // A relative or malformed canonical is worse than none: it tells every
        // crawler the wrong address for the page.
        assert_eq!(
            canonical_url(Some("https://sky.example")).as_deref(),
            Some("https://sky.example/")
        );
        assert_eq!(
            canonical_url(Some("  https://sky.example/  ")).as_deref(),
            Some("https://sky.example/"),
            "trimmed, and a trailing slash is not doubled"
        );
        assert_eq!(
            canonical_url(Some("http://localhost:3000")).as_deref(),
            Some("http://localhost:3000/")
        );
        for raw in [None, Some(""), Some("   "), Some("sky.example"), Some("/")] {
            assert_eq!(canonical_url(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn an_unusable_manifest_falls_back() {
        for raw in [
            None,
            Some("not json"),
            Some("{}"),
            Some(r#"{"a":{"file":"x.js"}}"#),
        ] {
            assert_eq!(Entry::from_manifest(raw), Entry::fallback(), "{raw:?}");
        }
        assert_eq!(
            Entry::load(Path::new("/nonexistent-dist")),
            Entry::fallback()
        );
    }

    /// The template source itself. Two of the tests below read it rather than
    /// a rendered page, because what they guard is a property of the
    /// stylesheet: which palette colour lands on text, and whether anything
    /// multiplies it away.
    const TEMPLATE: &str = include_str!("../templates/sky.html");

    /// The template with its CSS comments removed, so that prose about a
    /// declaration is never mistaken for the declaration.
    fn template_without_comments() -> String {
        let mut out = String::new();
        let mut rest = TEMPLATE;
        while let Some(i) = rest.find("/*") {
            out.push_str(&rest[..i]);
            let end = rest[i..].find("*/").expect("a closed CSS comment") + i + 2;
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    /// The value of every `color:` declaration in the stylesheet, in source
    /// order. Deliberately every one, not only the `var()` ones: a literal hex
    /// or a UA default on text evades the palette's guarantee just as surely.
    ///
    /// A declaration starts after `{`, `;` or whitespace, which is what keeps
    /// `background-color` and `border-color` — neither of which is text — out
    /// of the list.
    fn text_colours(source: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut rest = source;
        let mut at_declaration_start = true;
        while let Some(i) = rest.find("color:") {
            let starts_here = at_declaration_start && i == 0
                || i > 0 && matches!(rest.as_bytes()[i - 1], b'{' | b';' | b' ' | b'\n');
            rest = &rest[i + "color:".len()..];
            at_declaration_start = false;
            let end = rest
                .find([';', '}'])
                .expect("a declaration ends at a semicolon or the rule's brace");
            if starts_here {
                out.push(rest[..end].trim());
            }
            rest = &rest[end..];
        }
        out
    }

    /// The hole this closes: the palette guaranteed `muted` at 3.0:1 and named
    /// its test for the large-text floor, while the template put it on the
    /// planetary-hour line, the location line, every column header and every
    /// collapsed row label — none of which is large text. Both halves were
    /// individually reviewed and the gap was between them, so the guard has to
    /// span both: it reads the colour off the stylesheet and sweeps it.
    #[test]
    fn every_colour_the_template_puts_on_text_clears_aa_at_every_altitude() {
        use crate::palette::{contrast_ratio, palette_for, Palette, Rgb};

        let source = template_without_comments();
        let used = text_colours(&source);
        // Eight declarations today: the body, the planetary-hour and
        // moon-phase line, the location line, the privacy link, the two kinds
        // of table header, the estimate note and the collapsed row label. The
        // count is a floor, so adding a quiet rule does not fail here — but a
        // scan that stopped finding them would.
        assert!(
            used.len() >= 8 && used.contains(&"var(--sky-text)") && used.contains(&"inherit"),
            "the scan is not looking: {used:?}"
        );
        // `inherit` resolves to an ancestor's colour, which is itself one of
        // the two below; it is how the privacy link avoids the browser's
        // link blue, which the palette has cleared against nothing.
        let from_palette = |value: &str, p: &Palette| -> Option<Rgb> {
            match value {
                "inherit" => None,
                "var(--sky-text)" => Some(p.text),
                "var(--sky-muted)" => Some(p.muted),
                other => panic!(
                    "the template puts `{other}` on text, but the palette makes no \
                     contrast guarantee for it against the sky"
                ),
            }
        };
        for value in used {
            let mut alt = -90.0;
            while alt <= 90.0 {
                let p = palette_for(alt);
                if let Some(colour) = from_palette(value, &p) {
                    for stop in p.stops {
                        let got = contrast_ratio(colour, stop);
                        assert!(
                            got >= 4.5,
                            "altitude {alt}: {value} on stop {stop:?} is {got:.3}:1"
                        );
                    }
                }
                alt += 0.5;
            }
        }
    }

    /// `.lunar{opacity:.8}` multiplied the computed guarantee away — lunar body
    /// text to 3.487:1 and lunar column headers to 2.417:1 — without touching
    /// the palette or any of its tests. Nothing may do that again. The clock's
    /// fade-in is a keyframe: transient, and off under reduced motion.
    #[test]
    fn nothing_in_the_template_applies_opacity_to_text() {
        let mut seen_keyframe = false;
        for line in template_without_comments().lines() {
            if !line.contains("opacity") {
                continue;
            }
            assert!(
                line.trim_start().starts_with("@keyframes"),
                "opacity outside a keyframe voids the contrast guarantee: {line}"
            );
            seen_keyframe = true;
        }
        assert!(seen_keyframe, "no opacity at all: the check is not looking");
    }

    /// The text between `<caption>{caption}` and the table's end.
    fn table_under<'a>(html: &'a str, caption: &str) -> &'a str {
        let start = html.find(&format!("<caption>{caption}")).expect("caption");
        &html[start..start + html[start..].find("</table>").expect("table end")]
    }

    /// The page rendered for New York at `at`.
    fn nyc_page(at: DateTime<Utc>) -> String {
        use skyfield::{sky_at, Moieties, Observer, Siderust};
        let observer = Observer {
            latitude: 40.7,
            longitude: -74.0,
            timezone: chrono_tz::America::New_York,
        };
        let sky = sky_at(&Siderust, &Moieties::embedded(), observer, at).unwrap();
        let palette = crate::palette::palette_for(sky.solar_altitude);
        document(&sky, GeoSource::Headers, &palette, &Entry::fallback(), None).unwrap()
    }

    /// Literal strings, written out once here, so that a wrong display name is
    /// a failing test rather than a faithful echo of the enum. Asserting these
    /// through `aspect_name` itself would restore exactly the hole `{:?}` left.
    #[test]
    fn aspect_names_are_the_conventional_relational_forms() {
        assert_eq!(aspect_name(Aspect::Conjunction), "conjunct");
        assert_eq!(aspect_name(Aspect::Sextile), "sextile");
        assert_eq!(aspect_name(Aspect::Square), "square");
        assert_eq!(aspect_name(Aspect::Trine), "trine");
        assert_eq!(aspect_name(Aspect::Opposition), "opposite");
    }

    #[test]
    fn the_register_reads_as_english_not_as_rust() {
        use chrono::TimeZone;
        let html = nyc_page(Utc.with_ymd_and_hms(2026, 11, 12, 17, 35, 0).unwrap());
        let registers = format!(
            "{}{}",
            table_under(&html, "Aspects"),
            table_under(&html, "Moon, through the day")
        );
        // Rows read "Sun sextile Moon", never "Sun Sextile Moon". Which pairs
        // are in orb on a given date is the ephemeris's business, so the
        // assertion is on the form, with the five names themselves pinned
        // literally in the test above.
        let forms = ["conjunct", "sextile", "square", "trine", "opposite"];
        assert!(
            forms.iter().any(|f| registers.contains(&format!(" {f} "))),
            "no row reads as an astrologer writes it: {registers}"
        );
        for a in Aspect::ALL {
            assert!(
                !registers.contains(&format!("{a:?}")),
                "the register prints the Rust variant name {a:?}"
            );
        }
        // The hydration payload is a wire format and does keep them.
        let state = &html[html.find("sky-state").expect("hydration payload")..];
        assert!(
            Aspect::ALL
                .iter()
                .any(|a| state.contains(&format!(r#""aspect":"{a:?}""#))),
            "the wire format should still carry the variant names"
        );
    }

    #[test]
    fn an_exact_time_on_another_local_date_says_which() {
        use chrono::TimeZone;
        let tz = chrono_tz::America::New_York;
        let showing = NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
        let utc = |d, h, mi| Utc.with_ymd_and_hms(2026, 11, d, h, mi, 0).unwrap();
        // 00:10 on the 13th, five hours ahead of New York.
        assert_eq!(exact_stamp(utc(13, 5, 10), tz, showing), "00:10 tomorrow");
        // 23:50 on the 11th.
        assert_eq!(exact_stamp(utc(12, 4, 50), tz, showing), "23:50 yesterday");
        assert_eq!(exact_stamp(utc(12, 17, 35), tz, showing), "12:35");
        // The date is the observer's, not UTC's: this instant is already the
        // 13th in London and still the 12th in New York.
        assert_eq!(exact_stamp(utc(13, 2, 0), tz, showing), "21:00");
        // Beyond a day the word gives way to the date itself.
        assert_eq!(
            exact_stamp(utc(14, 5, 10), tz, showing),
            "00:10 on 14 Nov 2026"
        );
    }

    #[test]
    fn the_rendered_register_carries_the_day_marker() {
        use chrono::TimeZone;
        // 23:30 in New York: the window's second half is the following date.
        let html = nyc_page(Utc.with_ymd_and_hms(2026, 11, 13, 4, 30, 0).unwrap());
        let lunar = table_under(&html, "Moon, through the day");
        assert!(
            lunar.contains(" tomorrow<") || lunar.contains(" yesterday<"),
            "an exact time on an adjacent date must say so: {lunar}"
        );
    }

    #[test]
    fn the_register_is_banded_lunar_traffic_under_the_moon_heading() {
        use chrono::TimeZone;
        use skyfield::{sky_at, Moieties, Observer, Siderust};
        let at = Utc.with_ymd_and_hms(2026, 11, 12, 17, 35, 0).unwrap();
        let observer = Observer {
            latitude: 40.7,
            longitude: -74.0,
            timezone: chrono_tz::America::New_York,
        };
        let sky = sky_at(&Siderust, &Moieties::embedded(), observer, at).unwrap();
        let palette = crate::palette::palette_for(sky.solar_altitude);
        let html = document(&sky, GeoSource::Headers, &palette, &Entry::fallback(), None).unwrap();

        let lunar_text =
            |a: &AspectEvent| format!("{} {} {}", name(a.a), aspect_name(a.aspect), name(a.b));
        let moon = table_under(&html, "Moon, through the day");
        let main = table_under(&html, "Aspects");
        let lunar: Vec<_> = sky
            .aspects
            .iter()
            .filter(|a| a.band == Band::Lunar)
            .collect();
        let prominent: Vec<_> = sky
            .aspects
            .iter()
            .filter(|a| a.band == Band::Prominent)
            .collect();
        assert!(
            !lunar.is_empty() && !prominent.is_empty(),
            "fixture has both bands"
        );
        for a in &lunar {
            assert!(
                moon.contains(&lunar_text(a)),
                "{a:?} under the Moon heading"
            );
            assert!(
                !main.contains(&lunar_text(a)),
                "{a:?} not in the main register"
            );
        }
        for a in &prominent {
            assert!(main.contains(&lunar_text(a)), "{a:?} in the main register");
            assert!(
                !moon.contains(&lunar_text(a)),
                "{a:?} not under the Moon heading"
            );
        }
    }
}
