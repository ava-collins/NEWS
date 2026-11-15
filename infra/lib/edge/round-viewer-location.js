// CloudFront Function, viewer-request, runtime cloudfront-js-2.0.
//
// CloudFront builds the cache key from the raw viewer headers, and the real
// coordinates are unique to five decimal places, so a cache keyed on them can
// never hit. This function derives a 0.1 degree cell and puts it in
// `x-sky-cell`, which the document cache policy keys on instead.
//
// It mirrors `round_for_cache` in crates/server/src/geo.rs exactly: round
// half away from zero to 0.1, clamp latitude to +-90, wrap longitude into
// [-180, 180) and fold -180 onto +180 so the antimeridian is one cell, and
// normalise negative zero. If the two drift apart, the edge and the handler
// disagree about which visitors share a cell.
//
// The raw CloudFront-Viewer-* headers are left alone: the handler still
// receives them and rounds for itself.

var CELL_HEADER = "x-sky-cell";

function tenth(v) {
  var r = (Math.sign(v) * Math.round(Math.abs(v) * 10)) / 10;
  return isFinite(r) ? r : 0;
}

function cell(lat, lon) {
  var la = Math.min(90, Math.max(-90, tenth(lat)));
  var wrapped = ((((tenth(lon) + 180) % 360) + 360) % 360) - 180;
  var lo = wrapped === -180 ? 180 : tenth(wrapped);
  // toFixed prints negative zero as "0.0", so -0.04 and 0.04 share a cell.
  return la.toFixed(1) + "," + lo.toFixed(1);
}

function read(headers, name) {
  var h = headers[name];
  return h ? parseFloat(h.value) : NaN;
}

// eslint-disable-next-line @typescript-eslint/no-unused-vars
function handler(event) {
  var request = event.request;
  var headers = request.headers;
  // Never trust a client-supplied cell: it would let a viewer choose which
  // cache entry their own response is stored under.
  delete headers[CELL_HEADER];
  var lat = read(headers, "cloudfront-viewer-latitude");
  var lon = read(headers, "cloudfront-viewer-longitude");
  if (isFinite(lat) && isFinite(lon)) {
    headers[CELL_HEADER] = { value: cell(lat, lon) };
  }
  return request;
}
