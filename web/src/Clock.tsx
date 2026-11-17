import { useEffect, useState } from "react";

/** The server's `%A %-d %B %Y, %H:%M`, in the observer's zone. */
export function formatLocal(ms: number, timeZone: string): string {
  const parts = Object.fromEntries(
    new Intl.DateTimeFormat("en-GB", {
      timeZone, weekday: "long", day: "numeric", month: "long", year: "numeric",
      hour: "2-digit", minute: "2-digit", hourCycle: "h23",
    }).formatToParts(ms).map((p) => [p.type, p.value]),
  );
  return `${parts.weekday} ${parts.day} ${parts.month} ${parts.year}, ${parts.hour}:${parts.minute}`;
}

function reducedMotion(): boolean {
  return typeof window.matchMedia === "function"
    && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

interface Props {
  /** The server's text, so the first render matches the markup being hydrated. */
  initial: string;
  timeZone: string;
}

/**
 * Replaces the server's local time with the browser's current instant, shown in
 * the observer's zone. The page may be CDN-cached, so the server's instant can
 * be a minute old; the clock must not inherit that.
 */
export function Clock({ initial, timeZone }: Props) {
  const [text, setText] = useState(initial);
  const [ticks, setTicks] = useState(0);

  useEffect(() => {
    const id = setInterval(() => {
      let next: string;
      try {
        next = formatLocal(Date.now(), timeZone);
      } catch {
        // Intl throws RangeError on a zone it does not know, and the server's
        // zone comes from a CloudFront header. Untreated this throws once a
        // second, for as long as the tab is open. The server's text is
        // already correct for the instant it rendered, so keep it and stop.
        clearInterval(id);
        return;
      }
      setText((prev) => {
        if (prev !== next) setTicks((t) => t + 1);
        return next;
      });
    }, 1000);
    return () => clearInterval(id);
  }, [timeZone]);

  // Remounting the span restarts the CSS fade; reduced motion gets no class.
  const animate = ticks > 0 && !reducedMotion();
  return <span key={ticks} className={animate ? "clock-tick" : undefined}>{text}</span>;
}
