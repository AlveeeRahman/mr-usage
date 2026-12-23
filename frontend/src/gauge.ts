// The gauge under a number: a fill, and a needle that settles on the reading.
// Every position is a percentage, so a resize moves it without script.
import { svg } from "./dom";
import { play } from "./motion";

export interface Gauge {
  node: SVGSVGElement;
  /** Move to `fraction` of the width. */
  set(fraction: number, delay?: number): void;
  /** Run once across and back while there is nothing to show yet. */
  sweep(): void;
  /** Empty, for a reading that belonged to another key. */
  reset(): void;
}

let count = 0;

export function makeGauge(): Gauge {
  const clip = `gauge-${++count}`;
  const track = { y: 6, width: "100%", height: 8, rx: 4 };
  const fill = svg("rect", { ...track, class: "fill", x: "-100%" });
  const mark = svg("svg", { width: 1, height: 20, overflow: "visible", x: "0%" }, svg("rect", { x: -2.5, y: 0, width: 5, height: 20, rx: 2.5 }));
  const needle = svg("g", { class: "needle" }, mark);
  const node = svg(
    "svg",
    { class: "gauge", "aria-hidden": "true" },
    svg("defs", {}, svg("clipPath", { id: clip }, svg("rect", track))),
    svg("rect", { ...track, class: "track" }),
    svg("g", { "clip-path": `url(#${clip})` }, fill),
    needle,
  );

  let at = 0;
  let running: (Animation | null)[] = [];

  /** Where the fill is right now, so a new reading picks up from there. */
  const shown = () => {
    if (running[0]?.playState !== "running") return at;
    return at + (new DOMMatrix(getComputedStyle(fill).transform).m41 / (node.clientWidth || 1)) * 100;
  };

  return {
    node,
    set(fraction, delay = 0) {
      // Kept a little inside both ends, so the needle is never cut off.
      const to = Math.min(99.2, Math.max(0.8, fraction * 100));
      if (to === at) return;
      const from = shown();
      for (const animation of running) animation?.cancel();
      at = to;
      fill.setAttribute("x", `${to - 100}%`);
      mark.setAttribute("x", `${to}%`);
      const gap = to - from;
      if (Math.abs(gap) < 0.05) return;
      const past = gap * Math.min(0.03, 3 / Math.abs(gap));
      running = [fill, needle].map((el) =>
        play(
          el,
          [
            { transform: `translateX(${-gap}%)` },
            { transform: `translateX(${past}%)`, offset: 0.62, easing: "ease-in-out" },
            { transform: "none" },
          ],
          { duration: 900, delay, easing: "cubic-bezier(.3,.7,.3,1)" },
        ),
      );
    },
    sweep() {
      const frames = ["translateX(0)", "translateX(98.4%)", "translateX(0)"].map((transform) => ({ transform }));
      running = [fill, needle].map((el) => play(el, frames, { duration: 1500, easing: "ease-in-out" }));
    },
    reset() {
      for (const animation of running) animation?.cancel();
      at = 0;
      fill.setAttribute("x", "-100%");
      mark.setAttribute("x", "0%");
    },
  };
}
