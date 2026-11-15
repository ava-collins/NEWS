import { hydrateRoot } from "react-dom/client";
import { Clock } from "./Clock";
import { readSkyState } from "./state";

// React is an island: the server owns every byte of the page, and this mounts
// only on the element it marks. Without this script the page is complete.
export function mount(doc: Document): void {
  const el = doc.getElementById("sky-clock");
  if (!el) return;
  let state;
  try {
    state = readSkyState(doc);
  } catch (e) {
    console.error(e); // leave the static time in place
    return;
  }
  if (!state) return;
  const { local_time, observer } = state.sky;
  hydrateRoot(
    el,
    <Clock
      initial={el.textContent ?? ""}
      anchorMs={Date.parse(local_time)}
      timeZone={observer.timezone}
    />,
  );
}

mount(document);
