import { useEffect, useEffectEvent, useState } from "react";
import { setZoom } from "./backend";

const storageKey = "zoom";
// Above 300%, the disclaimer would cover most of the window.
const levels = [1, 1.25, 1.5, 1.75, 2, 2.5, 3];

function startingZoom(): number {
  const saved = Number(localStorage.getItem(storageKey));
  return levels.includes(saved) ? saved : 1;
}

function nextZoom(zoom: number, event: KeyboardEvent): number | undefined {
  const isMac = navigator.platform.startsWith("Mac");
  const isShortcut = isMac ? event.metaKey : event.ctrlKey;
  // Windows also reports Ctrl for AltGr, which types characters.
  if (!isShortcut || event.altKey) return undefined;
  const level = levels.indexOf(zoom);
  switch (event.key) {
    // On many keyboards, "+" is "=" with Shift.
    case "+":
    case "=":
      return levels[level + 1] ?? zoom;
    case "-":
      return levels[level - 1] ?? zoom;
    case "0":
      return 1;
    default:
      return undefined;
  }
}

// Makes everything in the window larger or smaller, with the shortcuts of a web browser or with the
// functions that it returns. At either end, one of them is missing. The app remembers the size.
export function useZoom() {
  const [zoom, setLevel] = useState(startingZoom);

  useEffect(() => void setZoom(zoom), [zoom]);

  function choose(next: number) {
    localStorage.setItem(storageKey, String(next));
    setLevel(next);
  }

  const handleKey = useEffectEvent((event: KeyboardEvent) => {
    const next = nextZoom(zoom, event);
    if (next === undefined) return;
    event.preventDefault();
    choose(next);
  });
  useEffect(() => {
    const listener = (event: KeyboardEvent) => handleKey(event);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);

  const change = (next: number | undefined) =>
    next === undefined ? undefined : () => choose(next);
  const level = levels.indexOf(zoom);
  return {
    larger: change(levels[level + 1]),
    smaller: change(levels[level - 1]),
  };
}
