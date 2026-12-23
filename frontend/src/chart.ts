// Today's readings as one line. Pointing at it, or the arrow keys, reads out a single one.
import { h, say, svg } from "./dom";
import type { ProviderView } from "./ipc";
import { amount, time } from "./reading";

const W = 280;
const H = 64;
const PAD = 6;

/** The reading being looked at, by provider, so a new one arriving does not take it away. */
const chosen = new Map<string, number>();

export function dayChart(view: ProviderView): [SVGSVGElement, HTMLElement] | null {
  const points = view.history.filter((p): p is { t: number; remaining: number } => p.remaining !== null);
  const first = points[0];
  const last = points[points.length - 1];
  if (!first || !last || points.length < 2) return null;

  let low = Infinity;
  let high = -Infinity;
  for (const p of points) {
    low = Math.min(low, p.remaining);
    high = Math.max(high, p.remaining);
  }
  const x = (t: number) => PAD + ((t - first.t) / Math.max(last.t - first.t, 1)) * (W - 2 * PAD);
  const y = (v: number) => (high === low ? H / 2 : PAD + (1 - (v - low) / (high - low)) * (H - 2 * PAD));
  const describe = (p: { t: number; remaining: number }) => `${amount(view, p.remaining)} left at ${time(p.t)}`;

  const path = points.map((p, i) => `${i ? "L" : "M"}${x(p.t).toFixed(1)},${y(p.remaining).toFixed(1)}`).join("");
  const cross = svg("line", { class: "cross", y1: 0, y2: H, visibility: "hidden" });
  const dot = svg("circle", { class: "dot", r: 4.5 });
  const node = svg(
    "svg",
    {
      class: "day",
      role: "img",
      tabindex: 0,
      "data-key": "chart",
      "aria-label": `Today: ${points.length} readings, from ${describe(first)} to ${describe(last)}. Arrow keys step through them.`,
    },
    // Only the line is stretched to the card's width. The dot stays round.
    svg("svg", { viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: "none", width: "100%", height: "100%" }, svg("path", { class: "line", d: path })),
    cross,
    dot,
  );
  const readout = h("p", "readout");

  let at = points.length - 1;
  const mark = (i: number) => {
    const p = points[i]!;
    const left = `${((x(p.t) / W) * 100).toFixed(2)}%`;
    dot.setAttribute("cx", left);
    dot.setAttribute("cy", y(p.remaining).toFixed(1));
    cross.setAttribute("x1", left);
    cross.setAttribute("x2", left);
  };
  const rest = () => {
    chosen.delete(view.id);
    at = points.length - 1;
    cross.setAttribute("visibility", "hidden");
    mark(at);
    readout.replaceChildren(h("span", "", `${time(first.t)}, ${amount(view, first.remaining)}`), h("span", "", `${time(last.t)}, ${amount(view, last.remaining)}`));
  };
  const show = (i: number) => {
    at = i;
    chosen.set(view.id, points[at]!.t);
    mark(at);
    cross.setAttribute("visibility", "visible");
    readout.replaceChildren(h("span", "", describe(points[at]!)));
  };

  node.addEventListener("pointermove", (ev) => {
    const box = node.getBoundingClientRect();
    const t = first.t + ((((ev.clientX - box.left) / box.width) * W - PAD) / (W - 2 * PAD)) * (last.t - first.t);
    let nearest = 0;
    points.forEach((p, i) => {
      if (Math.abs(p.t - t) < Math.abs(points[nearest]!.t - t)) nearest = i;
    });
    show(nearest);
  });
  node.addEventListener("pointerleave", rest);
  node.addEventListener("focus", () => show(at));
  node.addEventListener("blur", () => {
    if (node.isConnected) rest();
  });
  node.addEventListener("keydown", (ev) => {
    const step = ev.key === "ArrowLeft" ? -1 : ev.key === "ArrowRight" ? 1 : 0;
    if (!step) return;
    ev.preventDefault();
    show(Math.max(0, Math.min(points.length - 1, at + step)));
    say(describe(points[at]!));
  });
  const kept = points.findIndex((p) => p.t === chosen.get(view.id));
  if (kept >= 0) {
    show(kept);
    // The page may have moved away from under the pointer.
    window.setTimeout(() => {
      if (!node.matches(":hover, :focus")) rest();
    }, 200);
  } else rest();
  return [node, readout];
}
