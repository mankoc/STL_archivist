// A clock for the times a running job shows.
import { useEffect, useState } from "react";

/** Seconds since the epoch, renewed every second while `active` (for elapsed and remaining times). */
export function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now() / 1000);
  useEffect(() => {
    if (!active) return;
    const t = setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => clearInterval(t);
  }, [active]);
  return now;
}
