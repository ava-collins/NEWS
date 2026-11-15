//! The README states the supported range and the accuracy it claims; these
//! tests keep it from drifting away from the code.

use skyfield::{SKY_SUPPORTED_FROM, SKY_SUPPORTED_UNTIL, SUPPORTED_FROM, SUPPORTED_UNTIL};

fn readme() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
        .expect("README.md at the workspace root")
}

#[test]
fn readme_states_the_supported_range() {
    let day = |t: chrono::DateTime<chrono::Utc>| t.format("%Y-%m-%d").to_string();
    let readme = readme();
    // The page's range, which is what a visitor can test, and the engine's,
    // which the README names as the wider one.
    for (label, from, until) in [
        ("page", SKY_SUPPORTED_FROM, SKY_SUPPORTED_UNTIL),
        ("engine", SUPPORTED_FROM, SUPPORTED_UNTIL),
    ] {
        let range = format!("{} to {}", day(from), day(until));
        assert!(
            readme.contains(&range),
            "README.md must state the {label} range as \"{range}\""
        );
    }
}

#[test]
fn readme_states_the_conventions_and_the_reference() {
    let readme = readme();
    for needle in [
        "Tropical",
        "Geocentric",
        "Apparent",
        "True obliquity",
        "JPL",
    ] {
        assert!(readme.contains(needle), "README.md must mention {needle}");
    }
}
