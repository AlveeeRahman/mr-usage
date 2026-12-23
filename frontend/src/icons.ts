// Every picture in the window, named by what it means. To swap the set, change
// the drawings here. No screen knows how one looks.
import { svg } from "./dom";

/** Drawn on a 24 by 24 grid as lines, in the colour of the text around them. */
const ICONS = {
  add: "M12 5v14M5 12h14",
  close: "M6 6l12 12M18 6 6 18",
  expand: "m6 9 6 6 6-6",
  go: "M5 12h14m-6-6 6 6-6 6",
  done: "m5 12.5 4.5 4.5L19 7.5",
  settings: "M4 8h9m5 0h2M4 16h2m5 0h9M13 8a2.5 2.5 0 1 0 5 0 2.5 2.5 0 0 0-5 0M6 16a2.5 2.5 0 1 0 5 0 2.5 2.5 0 0 0-5 0",
  pin: "M9 4h6l-1 6 3.5 3.5h-11L10 10 9 4ZM12 13.5V20",
  move: "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
  search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14Zm5-2 4.5 4.5",
  newVersion: "M12 4v11m-5-5 5 5 5-5M5 20h14",
  refresh: "M20 11a8 8 0 1 0-2.3 6.3M20 5v6h-6",
  low: "M12 4 2.8 20h18.4L12 4Zm0 6v4.5m0 2.6v.1",
  critical: "M8.2 3h7.6L21 8.2v7.6L15.8 21H8.2L3 15.8V8.2L8.2 3ZM12 7.5v5.5m0 3.2v.1",
  failed: "M9 9 5.5 12.5a4 4 0 0 0 5.6 5.6l1.6-1.6M15 15l3.5-3.5a4 4 0 0 0-5.6-5.6l-1.6 1.6M4 4l16 16",
} as const;

export type IconName = keyof typeof ICONS;

export function icon(name: IconName, className = "icon"): SVGSVGElement {
  return svg("svg", { viewBox: "0 0 24 24", class: `${className} icon-${name}`, "aria-hidden": "true" }, svg("path", { d: ICONS[name] }));
}

/** The three bars of the app's own icon. */
export function logo(): SVGSVGElement {
  const bar = (className: string, y: number, width: number) => svg("rect", { class: className, x: 6, y, width, height: 3.4, rx: 1.7 });
  return svg("svg", { class: "logo", viewBox: "0 0 28 28", "aria-hidden": "true" }, svg("rect", { class: "tile", width: 28, height: 28, rx: 8 }), bar("bar-1", 7, 16), bar("bar-1", 12.3, 11), bar("bar-2", 17.6, 5));
}
