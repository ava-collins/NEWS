//! Where the visitor is, from CloudFront's own viewer headers.
//!
//! No third-party geolocation API, no key, no rate limit, and the visitor's IP
//! never leaves the stack: CloudFront has already resolved it and hands us the
//! result in `CloudFront-Viewer-*` headers. This module turns those into an
//! [`Observer`], and it never fails doing so.

mod centroids;

use chrono_tz::Tz;
use http::HeaderMap;
use serde::Serialize;
use skyfield::Observer;

/// Where an [`Observer`]'s location came from, so the page can say how much to
/// trust it. Serialises as `"headers"`, `"countryCentroid"`, `"default"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GeoSource {
    /// Latitude and longitude came straight from the viewer headers.
    Headers,
    /// Coordinates were unusable; the centre of the viewer's country stands in.
    CountryCentroid,
    /// Nothing usable at all; [`DEFAULT_LATITUDE`], [`DEFAULT_LONGITUDE`].
    Default,
}

/// The Royal Observatory, Greenwich: a recognisable point on the prime meridian,
/// used only when the request carries no usable location whatsoever.
pub const DEFAULT_LATITUDE: f64 = 51.4769;
pub const DEFAULT_LONGITUDE: f64 = 0.0;

const LATITUDE: &str = "cloudfront-viewer-latitude";
const LONGITUDE: &str = "cloudfront-viewer-longitude";
const TIME_ZONE: &str = "cloudfront-viewer-time-zone";
const COUNTRY: &str = "cloudfront-viewer-country";

/// Build the observer for a request. Total: every degenerate input (headers
/// absent, empty, unparseable, non-finite, out of range, not UTF-8) yields a
/// usable location and a `GeoSource` that says honestly where it came from.
///
/// Fallback order: header coordinates, then the country centroid, then
/// Greenwich. The time zone is read from its own header independently; when
/// that header is missing or not a known zone it is estimated from the
/// longitude (see [`zone_for_longitude`]), and the location source is not
/// demoted for it.
pub fn observer_from_headers(headers: &HeaderMap) -> (Observer, GeoSource) {
    let header_zone = header_str(headers, TIME_ZONE).and_then(|s| s.parse::<Tz>().ok());

    // The local date drives everything on the page, so a missing zone is
    // estimated from the longitude rather than defaulted to UTC.
    let located = |latitude, longitude, source| {
        (
            Observer {
                latitude,
                longitude,
                timezone: header_zone.unwrap_or_else(|| zone_for_longitude(longitude)),
            },
            source,
        )
    };

    if let (Some(lat), Some(lon)) = (
        header_coordinate(headers, LATITUDE, 90.0),
        header_coordinate(headers, LONGITUDE, 180.0),
    ) {
        return located(lat, lon, GeoSource::Headers);
    }
    if let Some((lat, lon)) = header_str(headers, COUNTRY).and_then(centroid_for) {
        return located(lat, lon, GeoSource::CountryCentroid);
    }
    located(DEFAULT_LATITUDE, DEFAULT_LONGITUDE, GeoSource::Default)
}

/// A fixed-offset zone nearest to the longitude: 15 degrees per hour, rounded.
/// Only used when the real zone is unknown. It loses DST and political
/// boundaries but keeps the local date within about an hour of correct, where
/// UTC would be wrong for up to twelve. `Etc/GMT` offsets use the POSIX inverted
/// sign: UTC+9 is `Etc/GMT-9`.
fn zone_for_longitude(longitude: f64) -> Tz {
    let hours = (longitude / 15.0).round().clamp(-12.0, 12.0) as i32;
    let name = match hours {
        0 => return Tz::Etc__UTC,
        h if h > 0 => format!("Etc/GMT-{h}"),
        h => format!("Etc/GMT+{}", -h),
    };
    name.parse().unwrap_or(Tz::Etc__UTC)
}

/// The header's value as trimmed, non-empty text; `None` if absent, empty, or
/// not visible ASCII.
fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let s = headers.get(name)?.to_str().ok()?.trim();
    (!s.is_empty()).then_some(s)
}

/// A finite number within `[-limit, limit]`. `f64::from_str` accepts `NaN`,
/// `inf` and `1e999`. The range test alone already rejects all of them (NaN
/// compares false, infinities are out of range), so the `is_finite` check is
/// belt and braces: it states the intent and survives a future range change.
fn header_coordinate(headers: &HeaderMap, name: &str, limit: f64) -> Option<f64> {
    let v: f64 = header_str(headers, name)?.parse().ok()?;
    (v.is_finite() && (-limit..=limit).contains(&v)).then_some(v)
}

fn centroid_for(country: &str) -> Option<(f64, f64)> {
    centroids::CENTROIDS
        .iter()
        .find(|(code, _, _)| code.eq_ignore_ascii_case(country))
        .map(|&(_, lat, lon)| (lat, lon))
}

/// Round to one decimal place; non-finite results become `0.0`.
fn tenth(v: f64) -> f64 {
    let r = (v * 10.0).round() / 10.0;
    if r.is_finite() {
        r
    } else {
        0.0
    }
}

/// Quantise a location to a 0.1 degree cache cell (roughly 11 km of latitude).
///
/// Order matters: round first, then clamp latitude into `[-90, 90]` and wrap
/// longitude into `[-180, 180]`. The result is then always in range in its
/// final form. The antimeridian is a single cell: `-180.0` is reported as
/// `180.0`, so visitors either side of it share a key. Negative zero is
/// normalised to zero so `-0.04` and `0.04` share a key too. Total: non-finite
/// input maps to `0.0`.
pub fn round_for_cache(lat: f64, lon: f64) -> (f64, f64) {
    let lat = tenth(lat).clamp(-90.0, 90.0);
    let wrapped = (tenth(lon) + 180.0).rem_euclid(360.0) - 180.0;
    // `wrapped` is in [-180, 180); fold the open end onto 180, and re-round to
    // clear the float noise the shift introduces.
    let lon = if wrapped == -180.0 {
        180.0
    } else {
        tenth(wrapped)
    };
    (lat + 0.0, lon + 0.0)
}

/// The header the edge function derives from the viewer's coordinates: the
/// 0.1 degree cell the document cache is keyed on, as `"lat,lon"`.
pub const CELL_HEADER: &str = "x-sky-cell";

/// Whether the cache key the edge computed can be trusted for this response.
///
/// CloudFront keys the document cache on [`CELL_HEADER`], which a separate
/// edge function produces. If that function cannot see the coordinates, no
/// cell is set and every visitor in a country shares one cache entry: the
/// second visitor is served the first one's sky, silently. A cache keyed too
/// coarsely is wrong, where one that never hits is merely wasteful, so the
/// handler checks the edge's work against its own and the caller refuses to be
/// cached when they differ.
///
/// `cell` is the handler's own [`round_for_cache`] result. A cell is expected
/// exactly when the coordinates came from the headers; otherwise the response
/// depends only on the country and time zone, which are in the key anyway, and
/// the edge supplies none. Absent when expected, present when not, unparseable
/// and different are all disagreements.
pub fn edge_cell_agrees(headers: &HeaderMap, source: GeoSource, cell: (f64, f64)) -> bool {
    let supplied = headers.get(CELL_HEADER).map(|v| {
        v.to_str().ok().and_then(|s| {
            let (lat, lon) = s.split_once(',')?;
            Some((
                lat.trim().parse::<f64>().ok()?,
                lon.trim().parse::<f64>().ok()?,
            ))
        })
    });
    match (source, supplied) {
        (GeoSource::Headers, Some(Some(got))) => got == cell,
        (GeoSource::Headers, _) => false,
        (_, None) => true,
        (_, Some(_)) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::{HeaderName, HeaderValue};

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    }

    #[test]
    fn reads_coordinates_and_timezone_from_cloudfront_headers() {
        let h = headers(&[
            ("cloudfront-viewer-latitude", "40.71"),
            ("cloudfront-viewer-longitude", "-74.00"),
            ("cloudfront-viewer-time-zone", "America/New_York"),
        ]);
        let (obs, src) = observer_from_headers(&h);
        assert_eq!(src, GeoSource::Headers);
        assert_eq!(obs.timezone, chrono_tz::America::New_York);
    }

    // A swapped (-74, 40.71) is itself a valid coordinate pair, so only an
    // exact-value assertion can tell the two apart.
    #[test]
    fn latitude_and_longitude_are_not_swapped() {
        let h = headers(&[
            ("cloudfront-viewer-latitude", "40.71"),
            ("cloudfront-viewer-longitude", "-74.00"),
        ]);
        let (obs, _) = observer_from_headers(&h);
        assert_eq!(obs.latitude, 40.71);
        assert_eq!(obs.longitude, -74.0);
    }

    #[test]
    fn falls_back_to_country_centroid_when_coordinates_are_absent() {
        let h = headers(&[("cloudfront-viewer-country", "JP")]);
        let (obs, src) = observer_from_headers(&h);
        assert_eq!(src, GeoSource::CountryCentroid);
        assert!((obs.latitude - 36.2).abs() < 2.0, "got {}", obs.latitude);
        // Japan is east of Greenwich; a swap would put longitude near 36.
        assert!((obs.longitude - 138.0).abs() < 5.0, "got {}", obs.longitude);
    }

    #[test]
    fn falls_back_when_headers_are_present_but_unparseable() {
        let h = headers(&[
            ("cloudfront-viewer-latitude", "not-a-number"),
            ("cloudfront-viewer-longitude", "-74.00"),
            ("cloudfront-viewer-country", "US"),
        ]);
        let (_, src) = observer_from_headers(&h);
        assert_eq!(src, GeoSource::CountryCentroid);
    }

    #[test]
    fn falls_back_to_default_when_nothing_is_present() {
        let (obs, src) = observer_from_headers(&HeaderMap::new());
        assert_eq!(src, GeoSource::Default);
        assert_eq!(
            (obs.latitude, obs.longitude, obs.timezone),
            (DEFAULT_LATITUDE, DEFAULT_LONGITUDE, Tz::Etc__UTC)
        );
    }

    #[test]
    fn rejects_out_of_range_coordinates() {
        let h = headers(&[
            ("cloudfront-viewer-latitude", "91.0"),
            ("cloudfront-viewer-longitude", "-74.0"),
            ("cloudfront-viewer-country", "US"),
        ]);
        let (_, src) = observer_from_headers(&h);
        assert_eq!(src, GeoSource::CountryCentroid);
    }

    #[test]
    fn rejects_out_of_range_longitude_and_accepts_the_limits() {
        let bad = headers(&[
            ("cloudfront-viewer-latitude", "10"),
            ("cloudfront-viewer-longitude", "180.01"),
        ]);
        assert_eq!(observer_from_headers(&bad).1, GeoSource::Default);
        for (lat, lon) in [("90", "180"), ("-90", "-180"), ("0", "0")] {
            let ok = headers(&[
                ("cloudfront-viewer-latitude", lat),
                ("cloudfront-viewer-longitude", lon),
            ]);
            assert_eq!(
                observer_from_headers(&ok).1,
                GeoSource::Headers,
                "{lat},{lon}"
            );
        }
    }

    #[test]
    fn rejects_non_finite_and_hostile_numbers() {
        for bad in [
            "NaN", "nan", "inf", "-inf", "infinity", "1e999", "", "  ", "--5", "1,5", "0x10",
        ] {
            let lat_bad = headers(&[
                ("cloudfront-viewer-latitude", bad),
                ("cloudfront-viewer-longitude", "10"),
            ]);
            assert_eq!(
                observer_from_headers(&lat_bad).1,
                GeoSource::Default,
                "lat {bad:?}"
            );
            let lon_bad = headers(&[
                ("cloudfront-viewer-latitude", "10"),
                ("cloudfront-viewer-longitude", bad),
            ]);
            assert_eq!(
                observer_from_headers(&lon_bad).1,
                GeoSource::Default,
                "lon {bad:?}"
            );
        }
    }

    #[test]
    fn one_coordinate_alone_is_not_enough() {
        let h = headers(&[("cloudfront-viewer-latitude", "40.71")]);
        assert_eq!(observer_from_headers(&h).1, GeoSource::Default);
    }

    #[test]
    fn non_utf8_header_bytes_do_not_panic_and_fall_through() {
        let mut h = HeaderMap::new();
        h.insert(
            "cloudfront-viewer-latitude",
            HeaderValue::from_bytes(&[0xff, 0xfe]).unwrap(),
        );
        h.insert(
            "cloudfront-viewer-longitude",
            HeaderValue::from_static("10"),
        );
        h.insert(
            "cloudfront-viewer-country",
            HeaderValue::from_bytes(&[0xe9]).unwrap(),
        );
        h.insert(
            "cloudfront-viewer-time-zone",
            HeaderValue::from_bytes(&[0xe9]).unwrap(),
        );
        let (obs, src) = observer_from_headers(&h);
        assert_eq!((src, obs.timezone), (GeoSource::Default, Tz::Etc__UTC));
    }

    #[test]
    fn coordinates_tolerate_surrounding_whitespace() {
        let h = headers(&[
            ("cloudfront-viewer-latitude", " 40.71 "),
            ("cloudfront-viewer-longitude", "\t-74.00"),
        ]);
        let (obs, src) = observer_from_headers(&h);
        assert_eq!(
            (src, obs.latitude, obs.longitude),
            (GeoSource::Headers, 40.71, -74.0)
        );
    }

    #[test]
    fn header_names_are_case_insensitive() {
        let h = headers(&[
            ("CloudFront-Viewer-Latitude", "40.71"),
            ("CLOUDFRONT-VIEWER-LONGITUDE", "-74.00"),
        ]);
        assert_eq!(observer_from_headers(&h).1, GeoSource::Headers);
    }

    #[test]
    fn country_code_is_case_insensitive_and_unknown_codes_fall_to_default() {
        let lower = headers(&[("cloudfront-viewer-country", "jp")]);
        assert_eq!(observer_from_headers(&lower).1, GeoSource::CountryCentroid);
        for bad in ["ZZ", "USA", "U", "", "1"] {
            let h = headers(&[("cloudfront-viewer-country", bad)]);
            assert_eq!(observer_from_headers(&h).1, GeoSource::Default, "{bad:?}");
        }
    }

    #[test]
    fn bad_or_missing_timezone_is_estimated_from_longitude_without_demoting_the_location() {
        for tz in [None, Some("Not/AZone"), Some(""), Some("america/new_york_")] {
            let mut pairs = vec![
                ("cloudfront-viewer-latitude", "40.71"),
                ("cloudfront-viewer-longitude", "-74.00"),
            ];
            if let Some(tz) = tz {
                pairs.push(("cloudfront-viewer-time-zone", tz));
            }
            let (obs, src) = observer_from_headers(&headers(&pairs));
            assert_eq!(
                (src, obs.timezone),
                (GeoSource::Headers, Tz::Etc__GMTPlus5),
                "{tz:?}"
            );
        }
    }

    #[test]
    fn zone_for_longitude_uses_the_inverted_posix_sign() {
        for (lon, zone) in [
            (139.7, Tz::Etc__GMTMinus9),
            (-74.0, Tz::Etc__GMTPlus5),
            (0.0, Tz::Etc__UTC),
            (7.4, Tz::Etc__UTC),
            (7.6, Tz::Etc__GMTMinus1),
            (180.0, Tz::Etc__GMTMinus12),
            (-180.0, Tz::Etc__GMTPlus12),
        ] {
            assert_eq!(zone_for_longitude(lon), zone, "{lon}");
        }
    }

    // At 20:00 UTC it is already tomorrow in Tokyo. A UTC fallback would hand a
    // far-eastern visitor yesterday's date.
    #[test]
    fn missing_zone_keeps_the_local_date_right_for_a_far_eastern_visitor() {
        use chrono::{TimeZone, Utc};
        let h = headers(&[
            ("cloudfront-viewer-latitude", "35.68"),
            ("cloudfront-viewer-longitude", "139.7"),
        ]);
        let (obs, src) = observer_from_headers(&h);
        assert_eq!(src, GeoSource::Headers);
        let instant = Utc.with_ymd_and_hms(2026, 11, 13, 20, 0, 0).unwrap();
        let local = instant.with_timezone(&obs.timezone).date_naive();
        assert_eq!(local.to_string(), "2026-11-14");
    }

    #[test]
    fn a_valid_timezone_survives_the_centroid_fallback() {
        let h = headers(&[
            ("cloudfront-viewer-country", "JP"),
            ("cloudfront-viewer-time-zone", "Asia/Tokyo"),
        ]);
        let (obs, src) = observer_from_headers(&h);
        assert_eq!(
            (src, obs.timezone),
            (GeoSource::CountryCentroid, chrono_tz::Asia::Tokyo)
        );
    }

    #[test]
    fn geo_source_wire_form_is_camel_case() {
        let wire = |s| serde_json::to_string(&s).unwrap();
        assert_eq!(wire(GeoSource::Headers), r#""headers""#);
        assert_eq!(wire(GeoSource::CountryCentroid), r#""countryCentroid""#);
        assert_eq!(wire(GeoSource::Default), r#""default""#);
    }

    #[test]
    fn centroid_table_is_well_formed() {
        let t = centroids::CENTROIDS;
        assert!(t.len() > 200, "only {} entries", t.len());
        for w in t.windows(2) {
            assert!(
                w[0].0 < w[1].0,
                "not sorted/unique at {} {}",
                w[0].0,
                w[1].0
            );
        }
        for &(code, lat, lon) in t {
            assert!(
                code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()),
                "{code}"
            );
            assert!(
                (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon),
                "{code}"
            );
        }
    }

    // One country per hemisphere quadrant, so a swapped or sign-flipped column
    // in the table shows up.
    #[test]
    fn centroid_spot_checks_cover_every_hemisphere() {
        for (code, lat, lon) in [
            ("US", 38.0, -97.0),
            ("BR", -10.0, -55.0),
            ("ZA", -29.0, 24.0),
            ("AU", -27.0, 133.0),
            ("RU", 60.0, 100.0),
            ("NZ", -41.0, 174.0),
        ] {
            assert_eq!(centroid_for(code), Some((lat, lon)), "{code}");
        }
    }

    #[test]
    fn cache_rounding_keeps_longitude_in_range_at_the_antimeridian() {
        let (_, lon) = round_for_cache(0.0, 179.97);
        assert!((-180.0..=180.0).contains(&lon), "got {lon}");
    }

    // The brief also asserted 179.97 and 179.93 share a cell. They straddle the
    // 179.95 rounding boundary (180.0 vs 179.9), so they cannot. These pairs
    // are the real property: neighbours inside a cell, and either side of the
    // antimeridian, share a key.
    #[test]
    fn cache_rounding_merges_neighbours_across_the_antimeridian() {
        let key = |lon| round_for_cache(0.0, lon);
        assert_eq!(key(179.97), key(179.99));
        assert_eq!(key(179.97), key(-179.97));
        assert_eq!(key(180.0), key(-180.0));
        assert_eq!(key(179.97), (0.0, 180.0));
        assert_eq!(key(179.93), (0.0, 179.9));
    }

    #[test]
    fn cache_rounding_clamps_latitude_at_the_poles() {
        assert_eq!(round_for_cache(89.98, 0.0).0, 90.0);
        assert_eq!(round_for_cache(-89.98, 0.0).0, -90.0);
        assert_eq!(round_for_cache(95.0, 0.0).0, 90.0);
        assert_eq!(round_for_cache(-95.0, 0.0).0, -90.0);
    }

    #[test]
    fn cache_rounding_wraps_longitude_and_does_not_swap() {
        assert_eq!(round_for_cache(40.71, -74.0), (40.7, -74.0));
        assert_eq!(round_for_cache(10.0, 190.0), (10.0, -170.0));
        assert_eq!(round_for_cache(10.0, -190.04), (10.0, 170.0));
        assert_eq!(round_for_cache(10.0, 540.0), (10.0, 180.0));
    }

    #[test]
    fn cache_rounding_is_total_idempotent_and_has_no_negative_zero() {
        for (la, lo) in [
            (f64::NAN, f64::INFINITY),
            (f64::NEG_INFINITY, f64::NAN),
            (1e300, -1e300),
            (f64::MAX, f64::MAX),
        ] {
            let (a, b) = round_for_cache(la, lo);
            assert!(
                (-90.0..=90.0).contains(&a) && (-180.0..=180.0).contains(&b),
                "{la} {lo}"
            );
        }
        let (a, b) = round_for_cache(-0.04, -0.04);
        assert_eq!(
            (a.to_bits(), b.to_bits()),
            (0.0f64.to_bits(), 0.0f64.to_bits())
        );
        for (la, lo) in [
            (40.71, -74.0),
            (89.98, 179.97),
            (-33.86, 151.21),
            (0.05, -179.95),
        ] {
            let once = round_for_cache(la, lo);
            assert_eq!(round_for_cache(once.0, once.1), once);
        }
    }

    fn with_cell(v: &str) -> HeaderMap {
        headers(&[("x-sky-cell", v)])
    }

    #[test]
    fn a_matching_edge_cell_is_trusted() {
        let cell = round_for_cache(40.7128, -74.0060);
        assert!(edge_cell_agrees(
            &with_cell("40.7,-74.0"),
            GeoSource::Headers,
            cell
        ));
        // The same cell written with padding, which parses to the same numbers.
        assert!(edge_cell_agrees(
            &with_cell(" 40.7 , -74.00 "),
            GeoSource::Headers,
            cell
        ));
    }

    #[test]
    fn an_absent_edge_cell_is_not_trusted_when_coordinates_were_used() {
        let cell = round_for_cache(40.7128, -74.0060);
        assert!(!edge_cell_agrees(
            &HeaderMap::new(),
            GeoSource::Headers,
            cell
        ));
    }

    #[test]
    fn a_mismatched_edge_cell_is_not_trusted() {
        let cell = round_for_cache(40.7128, -74.0060);
        for bad in ["35.7,139.7", "40.7,-74.1", "40.8,-74.0", "-74.0,40.7"] {
            assert!(
                !edge_cell_agrees(&with_cell(bad), GeoSource::Headers, cell),
                "{bad}"
            );
        }
    }

    #[test]
    fn an_unparseable_edge_cell_is_not_trusted() {
        let cell = round_for_cache(40.7128, -74.0060);
        for bad in [
            "",
            "40.7",
            "a,b",
            "40.7,",
            ",-74.0",
            "40.7,-74.0,1",
            "NaN,NaN",
        ] {
            assert!(
                !edge_cell_agrees(&with_cell(bad), GeoSource::Headers, cell),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn the_antimeridian_cell_is_the_one_cell_on_both_sides() {
        for lon in [179.97, -179.97, 180.0, -180.0] {
            let cell = round_for_cache(0.0, lon);
            assert!(
                edge_cell_agrees(&with_cell("0.0,180.0"), GeoSource::Headers, cell),
                "{lon}"
            );
        }
    }

    #[test]
    fn without_coordinates_no_cell_is_expected_and_one_is_a_disagreement() {
        let cell = round_for_cache(51.4769, 0.0);
        for source in [GeoSource::CountryCentroid, GeoSource::Default] {
            assert!(edge_cell_agrees(&HeaderMap::new(), source, cell));
            assert!(!edge_cell_agrees(&with_cell("51.5,0.0"), source, cell));
        }
    }
}
