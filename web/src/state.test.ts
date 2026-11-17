import { describe, expect, test } from "vitest";
import { fixtureDoc } from "./fixture";
import { parseSkyState, readSkyState } from "./state";

const payload = () => JSON.parse(fixtureDoc().getElementById("sky-state")!.textContent!);

describe("the #sky-state contract", () => {
  test("a real payload parses, with the mixed casing the server emits", () => {
    const state = readSkyState(fixtureDoc())!;
    expect(state.geoSource).toBe("headers");
    expect(state.sky.observer.timezone).toBe("America/New_York");
    expect(state.sky.solar_altitude).toBeTypeOf("number");
    expect(state.sky.day_ruler).toBe("Sun");
    expect(state.sky.aspects.length).toBeGreaterThan(0);
  });

  test("a renamed top-level key is rejected", () => {
    const p = payload();
    p.geo_source = p.geoSource;
    delete p.geoSource;
    expect(() => parseSkyState(p)).toThrow(/geoSource/);
  });

  test.each(["solar_altitude", "day_ruler", "current_hour", "moon_position", "local_time"])(
    "a dropped sky field %s is rejected",
    (field) => {
      const p = payload();
      delete p.sky[field];
      expect(() => parseSkyState(p)).toThrow(field);
    },
  );

  test("a camelCased sky field (the tidy-up the server does not make) is rejected", () => {
    const p = payload();
    p.sky.dayRuler = p.sky.day_ruler;
    delete p.sky.day_ruler;
    expect(() => parseSkyState(p)).toThrow(/day_ruler/);
  });

  test("a dropped field inside an aspect is rejected", () => {
    const p = payload();
    delete p.sky.aspects[0].orb_now;
    expect(() => parseSkyState(p)).toThrow(/orb_now/);
  });

  test("a dropped nested observer field is rejected", () => {
    const p = payload();
    delete p.sky.observer.timezone;
    expect(() => parseSkyState(p)).toThrow(/timezone/);
  });
});
