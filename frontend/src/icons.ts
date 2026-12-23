// Every picture in the window, named by what it means. To swap the set, change
// the drawings here. No screen knows how one looks.
import { svg } from "./dom";

/** Our own drawings on a 24 by 24 grid, in the colour of the text around them.
 * Lines, all but `critical`, which is solid so it is the one seen first. */
const ICONS = {
  add: "M12 4.5v15M4.5 12h15",
  close: "M6.2 6.2 17.8 17.8M17.8 6.2 6.2 17.8",
  expand: "M6 9.2 12 15.2 18 9.2",
  go: "M4 12H14.8M13 6 19 12 13 18",
  done: "M4.5 12.5 9.5 17.5 19.5 7",
  settings: "M14.667 5V11M4 8H10.9M18.4 8H20M9.333 13V19M4 16H5.6M13.1 16H20",
  pin: "M8.5 4h7M9.5 4V9.5L6.5 13.5H17.5L14.5 9.5V4ZM12 17.2V21",
  move: "M7.333 6.667H8.667M15.333 6.667H16.667M7.333 12H8.667M15.333 12H16.667M7.333 17.333H8.667M15.333 17.333H16.667",
  search: "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13ZM17.6 17.6 20.5 20.5",
  newVersion: "M12 20V8.7M6 10.5 12 4.5 18 10.5",
  refresh: "M12.65 4.53A7.5 7.5 0 1 0 19.49 12.4M18.9 3.6V8.1H14.4",
  low: "M7.5 19.5H4.7A1.6 1.6 0 0 1 3.3 17.1L10.6 4.5A1.6 1.6 0 0 1 13.4 4.5L20.7 17.1A1.6 1.6 0 0 1 19.3 19.5H16.5M12 9.75V13.5M12 18V18.01",
  critical: "M8.69 3H15.31A1 1 0 0 1 16.02 3.29L20.71 7.98A1 1 0 0 1 21 8.69V15.31A1 1 0 0 1 20.71 16.02L16.02 20.71A1 1 0 0 1 15.31 21H8.69A1 1 0 0 1 7.98 20.71L3.29 16.02A1 1 0 0 1 3 15.31V8.69A1 1 0 0 1 3.29 7.98L7.98 3.29A1 1 0 0 1 8.69 3ZM12 6A1.5 1.5 0 0 0 10.5 7.5V12A1.5 1.5 0 0 0 13.5 12V7.5A1.5 1.5 0 0 0 12 6ZM12 15A1.5 1.5 0 1 0 12 18A1.5 1.5 0 0 0 12 15Z",
  failed: "M4 4 20 20M9.78 4.84A7.5 7.5 0 0 1 19.16 14.22M14.22 19.16A7.5 7.5 0 0 1 4.84 9.78",
} as const;

export type IconName = keyof typeof ICONS;

export function icon(name: IconName, className = "icon"): SVGSVGElement {
  return svg("svg", { viewBox: "0 0 24 24", class: `${className} icon-${name}`, "aria-hidden": "true" }, svg("path", { d: ICONS[name], "fill-rule": "evenodd" }));
}

/** The app's own icon in its 32 px drawing: three gauges, one with its needle. */
export function logo(): SVGSVGElement {
  const bar = (className: string, y: number, width: number) => svg("rect", { class: className, x: 6, y, width, height: 4, rx: 2 });
  return svg(
    "svg",
    { class: "logo", viewBox: "0 0 32 32", "aria-hidden": "true" },
    svg("rect", { class: "tile", width: 32, height: 32, rx: 7 }),
    svg("rect", { class: "rim", x: 0.25, y: 0.25, width: 31.5, height: 31.5, rx: 6.75 }),
    bar("groove", 5, 20),
    bar("bar", 5, 18),
    bar("groove", 12, 20),
    bar("bar", 12, 12),
    svg("path", { class: "last", d: "M8 21h3v4H8a2 2 0 0 1 0-4Z" }),
    svg("path", { class: "groove", d: "M16 21h8a2 2 0 0 1 0 4h-8Z" }),
    svg("rect", { class: "bar", x: 12, y: 18, width: 3, height: 10, rx: 1.5 }),
  );
}
