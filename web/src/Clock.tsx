import { useEffect, useRef, useState } from "react";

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
  /** The server's instant, in epoch milliseconds. */
  anchorMs: number;
  timeZone: string;
}

/** Advances the server-rendered local time from the instant it was rendered. */
export function Clock({ initial, anchorMs, timeZone }: Props) {
  const [text, setText] = useState(initial);
  const [ticks, setTicks] = useState(0);
  const mountedAt = useRef<number | null>(null);

  useEffect(() => {
    mountedAt.current = Date.now();
    const id = setInterval(() => {
      const next = formatLocal(anchorMs + (Date.now() - (mountedAt.current ?? 0)), timeZone);
      setText((prev) => {
        if (prev !== next) setTicks((t) => t + 1);
        return next;
      });
    }, 1000);
    return () => clearInterval(id);
  }, [anchorMs, timeZone]);

  // Remounting the span restarts the CSS fade; reduced motion gets no class.
  const animate = ticks > 0 && !reducedMotion();
  return <span key={ticks} className={animate ? "clock-tick" : undefined}>{text}</span>;
}
