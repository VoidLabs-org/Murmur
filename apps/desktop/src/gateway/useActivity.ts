import type { ActivePresence } from "@murmur/protocol";
import { useEffect, useState } from "react";

/** The plan's idle time: 10 minutes without input in the app. */
const IDLE_AFTER_MS = 10 * 60_000;

const INPUTS = ["keydown", "pointerdown", "pointermove", "wheel", "touchstart"] as const;

/**
 * Idle after 10 minutes without input in the app, and online again at the next input. Nobody sets
 * it by hand.
 */
export function useActivity(): ActivePresence {
  const [presence, setPresence] = useState<ActivePresence>("online");

  useEffect(() => {
    const goIdle = () => {
      setPresence("idle");
    };
    let timer = setTimeout(goIdle, IDLE_AFTER_MS);
    const onInput = () => {
      clearTimeout(timer);
      timer = setTimeout(goIdle, IDLE_AFTER_MS);
      setPresence("online");
    };
    for (const type of INPUTS) {
      window.addEventListener(type, onInput, { capture: true, passive: true });
    }
    return () => {
      clearTimeout(timer);
      for (const type of INPUTS) window.removeEventListener(type, onInput, { capture: true });
    };
  }, []);

  return presence;
}
