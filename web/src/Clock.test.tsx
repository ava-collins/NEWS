import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { Clock, formatLocal } from "./Clock";
import { mount } from "./main";
import { fixtureDoc } from "./fixture";
import { readSkyState } from "./state";

function setMotion(reduce: boolean) {
  vi.stubGlobal("matchMedia", (q: string) => ({
    matches: reduce && q.includes("reduce"),
    media: q, addEventListener() {}, removeEventListener() {},
  }));
}

beforeEach(() => {
  vi.useFakeTimers();
  setMotion(false);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

const NOON = Date.parse("2026-11-15T12:56:45-05:00");
const props = { initial: "Sunday 15 November 2026, 12:56", timeZone: "America/New_York" };

describe("formatLocal", () => {
  test("reproduces the server's own text for the captured instant", () => {
    const doc = fixtureDoc();
    const { sky } = readSkyState(doc)!;
    const server = doc.getElementById("sky-clock")!.textContent;
    expect(formatLocal(Date.parse(sky.local_time), sky.observer.timezone)).toBe(server);
  });

  test("uses the observer's zone, not the machine's", () => {
    expect(formatLocal(NOON, "Asia/Tokyo")).toBe("Monday 16 November 2026, 02:56");
  });
});

describe("Clock", () => {
  test("renders the server's text first, before any tick", () => {
    const { container } = render(<Clock {...props} />);
    expect(container.textContent).toBe(props.initial);
  });

  test("advances in place as time passes", () => {
    vi.setSystemTime(NOON);
    const { container } = render(<Clock {...props} />);
    act(() => { vi.advanceTimersByTime(5 * 60_000); });
    expect(container.textContent).toBe("Sunday 15 November 2026, 13:01");
  });

  test("rolls the date over at midnight", () => {
    vi.setSystemTime(Date.parse("2026-11-15T23:59:30-05:00"));
    const { container } = render(<Clock {...props} initial="x" />);
    act(() => { vi.advanceTimersByTime(60_000); });
    expect(container.textContent).toBe("Monday 16 November 2026, 00:00");
  });

  test("reports the browser's time even when the server's text is stale", () => {
    // A cached page: the server rendered 12:56, but it is now 12:57:50.
    vi.setSystemTime(Date.parse("2026-11-15T12:57:50-05:00"));
    const { container } = render(<Clock {...props} />);
    act(() => { vi.advanceTimersByTime(1000); });
    expect(container.textContent).toBe("Sunday 15 November 2026, 12:57");
  });

  test("a stale page does not leave the clock behind for good", () => {
    vi.setSystemTime(Date.parse("2026-11-15T13:30:00-05:00"));
    const { container } = render(<Clock {...props} />);
    act(() => { vi.advanceTimersByTime(60_000); });
    expect(container.textContent).toBe("Sunday 15 November 2026, 13:31");
  });

  test("an unknown time zone leaves the server's text and stops ticking", () => {
    // `timeZone` comes from a CloudFront header by way of the server. Intl
    // throws RangeError on a zone it does not recognise, and the tick runs
    // every second for as long as the tab is open.
    vi.setSystemTime(NOON);
    const bad = { ...props, timeZone: "Mars/Olympus_Mons" };
    expect(() => formatLocal(NOON, bad.timeZone)).toThrow();
    const { container } = render(<Clock {...bad} />);
    expect(() => {
      act(() => { vi.advanceTimersByTime(5 * 60_000); });
    }).not.toThrow();
    expect(container.textContent).toBe(props.initial);
    expect(vi.getTimerCount()).toBe(0);
  });

  test("fades the change when motion is allowed", () => {
    vi.setSystemTime(NOON);
    const { container } = render(<Clock {...props} />);
    act(() => { vi.advanceTimersByTime(5 * 60_000); });
    expect(container.querySelector(".clock-tick")).not.toBeNull();
  });

  test("does not animate under prefers-reduced-motion, but still advances", () => {
    setMotion(true);
    vi.setSystemTime(NOON);
    const { container } = render(<Clock {...props} />);
    act(() => { vi.advanceTimersByTime(5 * 60_000); });
    expect(container.textContent).toBe("Sunday 15 November 2026, 13:01");
    expect(container.querySelector(".clock-tick")).toBeNull();
  });
});

describe("mount", () => {
  async function mountFixture() {
    document.body.innerHTML = fixtureDoc().body.innerHTML;
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const before = document.getElementById("sky-clock")!.innerHTML;
    vi.setSystemTime(Date.parse(readSkyState(document)!.sky.local_time));
    await act(async () => { mount(document); });
    return { errors, before };
  }

  test("hydrates the server's markup without a mismatch or a repaint", async () => {
    const { errors, before } = await mountFixture();
    expect(errors).not.toHaveBeenCalled();
    expect(document.getElementById("sky-clock")!.innerHTML).toBe(before);
  });

  test("then advances the server-rendered clock", async () => {
    await mountFixture();
    await act(async () => { vi.advanceTimersByTime(10 * 60_000); });
    expect(document.getElementById("sky-clock")!.textContent).toBe("Sunday 15 November 2026, 13:17");
  });

  test("a page cached for minutes still shows the browser's time", async () => {
    document.body.innerHTML = fixtureDoc().body.innerHTML; // rendered 13:07:48
    vi.spyOn(console, "error").mockImplementation(() => {});
    vi.setSystemTime(Date.parse("2026-11-15T13:12:10-05:00"));
    await act(async () => { mount(document); });
    await act(async () => { vi.advanceTimersByTime(1000); });
    expect(document.getElementById("sky-clock")!.textContent).toBe("Sunday 15 November 2026, 13:12");
  });

  test("touches nothing else on the page", async () => {
    document.body.innerHTML = fixtureDoc().body.innerHTML;
    const clock = document.getElementById("sky-clock")!;
    const outside = document.body.innerHTML.replace(clock.outerHTML, "");
    vi.spyOn(console, "error").mockImplementation(() => {});
    await act(async () => { mount(document); vi.advanceTimersByTime(10 * 60_000); });
    expect(document.body.innerHTML.replace(document.getElementById("sky-clock")!.outerHTML, "")).toBe(outside);
  });

  test("with no clock element, does nothing", () => {
    document.body.innerHTML = "<p>no js needed</p>";
    expect(() => mount(document)).not.toThrow();
  });

  test("with a broken payload, leaves the static time alone", async () => {
    document.body.innerHTML = fixtureDoc().body.innerHTML.replace(/"solar_altitude"/, '"solarAltitude"');
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    await act(async () => { mount(document); vi.advanceTimersByTime(10 * 60_000); });
    expect(errors).toHaveBeenCalled();
    expect(document.getElementById("sky-clock")!.textContent).toBe("Sunday 15 November 2026, 13:07");
  });
});
