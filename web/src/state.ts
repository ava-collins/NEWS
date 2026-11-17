import type {
  AspectEvent, MoonPhase, Observer, PlanetaryHour, Sky, SkyState, ZodiacPosition,
} from "./types";

// `Record<keyof T, true>` makes each list exhaustive: adding a field to a type
// without listing it here is a compile error.
const SKY_STATE: Record<keyof SkyState, true> = { sky: true, geoSource: true };
const SKY: Record<keyof Sky, true> = {
  observer: true, local_time: true, day: true, solar_altitude: true, moon: true,
  moon_position: true, sun_position: true, day_ruler: true, current_hour: true,
  aspects: true,
};
const OBSERVER: Record<keyof Observer, true> = { latitude: true, longitude: true, timezone: true };
const MOON: Record<keyof MoonPhase, true> = { illumination: true, phase_name: true, waxing: true };
const ZODIAC: Record<keyof ZodiacPosition, true> = { sign: true, degrees: true, minutes: true };
const HOUR: Record<keyof PlanetaryHour, true> = {
  ruler: true, index: true, start: true, end: true, nocturnal: true,
};
const ASPECT: Record<keyof AspectEvent, true> = {
  a: true, b: true, aspect: true, exact: true, orb_now: true, applying: true, band: true,
};

function requireKeys(where: string, value: unknown, keys: Record<string, true>): Record<string, unknown> {
  if (typeof value !== "object" || value === null) {
    throw new Error(`sky-state: ${where} is not an object`);
  }
  const obj = value as Record<string, unknown>;
  for (const key of Object.keys(keys)) {
    if (!(key in obj)) throw new Error(`sky-state: ${where} is missing "${key}"`);
  }
  return obj;
}

/** Check a parsed payload has every field the types promise; throw if not. */
export function parseSkyState(raw: unknown): SkyState {
  const state = requireKeys("payload", raw, SKY_STATE);
  const sky = requireKeys("sky", state.sky, SKY);
  requireKeys("sky.observer", sky.observer, OBSERVER);
  requireKeys("sky.moon", sky.moon, MOON);
  requireKeys("sky.moon_position", sky.moon_position, ZODIAC);
  requireKeys("sky.sun_position", sky.sun_position, ZODIAC);
  if (sky.current_hour !== null) requireKeys("sky.current_hour", sky.current_hour, HOUR);
  if (!Array.isArray(sky.aspects)) throw new Error("sky-state: sky.aspects is not an array");
  sky.aspects.forEach((a, i) => requireKeys(`sky.aspects[${i}]`, a, ASPECT));
  return raw as SkyState;
}

/** Read and validate `#sky-state`; null if the element is absent. */
export function readSkyState(doc: Document): SkyState | null {
  const el = doc.getElementById("sky-state");
  if (!el) return null;
  return parseSkyState(JSON.parse(el.textContent ?? ""));
}
