// The `#sky-state` wire shape, exactly as the Rust server emits it.
//
// The casing is mixed on purpose: the envelope is camelCase (`geoSource`,
// from `#[serde(rename_all = "camelCase")]` in render.rs) while the `Sky`
// fields beneath it are snake_case, because `skyfield` serialises them
// untouched. Do not tidy either side.

export type Body =
  | "Sun" | "Moon" | "Mercury" | "Venus" | "Mars"
  | "Jupiter" | "Saturn" | "Uranus" | "Neptune" | "Pluto";

export type GeoSource = "headers" | "countryCentroid" | "default";

export interface Observer {
  latitude: number;
  longitude: number;
  /** IANA zone name. */
  timezone: string;
}

/** Externally tagged, as serde does for enums with data. */
export type DayLength =
  | { Normal: { sunrise: string; sunset: string } }
  | "PolarDay"
  | "PolarNight";

export interface MoonPhase {
  illumination: number;
  phase_name: string;
  waxing: boolean;
}

export interface ZodiacPosition {
  sign: string;
  degrees: number;
  minutes: number;
}

export interface PlanetaryHour {
  ruler: Body;
  index: number;
  start: string;
  end: string;
  nocturnal: boolean;
}

export interface AspectEvent {
  a: Body;
  b: Body;
  aspect: "Conjunction" | "Sextile" | "Square" | "Trine" | "Opposition";
  exact: string | null;
  orb_now: number;
  applying: boolean;
  band: "Prominent" | "Lunar";
}

export interface Sky {
  observer: Observer;
  /** RFC 3339 with the observer's UTC offset. */
  local_time: string;
  day: DayLength;
  solar_altitude: number;
  moon: MoonPhase;
  moon_position: ZodiacPosition;
  sun_position: ZodiacPosition;
  day_ruler: Body;
  current_hour: PlanetaryHour | null;
  aspects: AspectEvent[];
}

export interface SkyState {
  sky: Sky;
  geoSource: GeoSource;
}
