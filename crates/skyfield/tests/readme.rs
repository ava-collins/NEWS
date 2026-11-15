//! The README states the supported range and the accuracy it claims; these
//! tests keep it from drifting away from the code.

use skyfield::{SUPPORTED_FROM, SUPPORTED_UNTIL};

fn readme() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
        .expect("README.md at the workspace root")
}

#[test]
fn readme_states_the_supported_range() {
    let from = SUPPORTED_FROM.format("%Y-%m-%d").to_string();
    let until = SUPPORTED_UNTIL.format("%Y-%m-%d").to_string();
    let readme = readme();
    assert!(
        readme.contains(&format!("{from} to {until}")),
        "README.md must state the supported range as \"{from} to {until}\""
    );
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
