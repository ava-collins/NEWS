// A page captured from `cargo run -p server` with
//   cloudfront-viewer-latitude: 40.71, cloudfront-viewer-longitude: -74.00,
//   cloudfront-viewer-time-zone: America/New_York
// It is the server's real output, not a guess at it.
import page from "./__fixtures__/page.html?raw";

export function fixtureDoc(): Document {
  return new DOMParser().parseFromString(page, "text/html");
}
