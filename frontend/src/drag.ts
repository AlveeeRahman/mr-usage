// Reordering the pinned cards, by dragging the grip or with the arrow keys.
import { cards, patch, type Card } from "./cards";
import { say } from "./dom";
import { applyHeld, grid } from "./home";
import { calm, flip, play } from "./motion";
import { setPinOrder, shownPins } from "./pins";
import { saveLayout, views } from "./state";

let active = false;

/** New readings wait while a card is held, so nothing changes size under the pointer. */
export const dragging = (): boolean => active;

/** Put the cards in `order` around `held`, which itself never leaves the document: moving it would end the drag. */
function arrange(held: Card, order: readonly string[]): void {
  const place = order.indexOf(held.id);
  flip([...grid.children], () => {
    order.forEach((id, i) => {
      const node = cards.get(id)?.node;
      if (!node || node === held.node) return;
      if (i < place) grid.insertBefore(node, held.node);
      else grid.append(node);
    });
  });
}

const position = (card: Card, order: readonly string[]): string => `${views.get(card.id)?.displayName} is now ${order.indexOf(card.id) + 1} of ${order.length}`;

function moved(order: readonly string[], from: number, to: number): string[] {
  const next = [...order];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

export function moveBy(card: Card, step: number): void {
  const order = shownPins();
  const from = order.indexOf(card.id);
  const to = from + step;
  if (active || from < 0 || to < 0 || to >= order.length) return;
  const next = moved(order, from, to);
  const before = card.node.getBoundingClientRect();
  arrange(card, next);
  const after = card.node.getBoundingClientRect();
  play(card.node, [{ transform: `translate(${before.left - after.left}px,${before.top - after.top}px)` }, { transform: "none" }], { duration: 220 });
  setPinOrder(next);
  saveLayout();
  card.node.scrollIntoView({ block: "nearest" });
  say(position(card, next));
}

const EDGE = 56;
const MAX_SCROLL = 14;

export function startDrag(card: Card, start: PointerEvent): void {
  if (start.button !== 0 || active) return;
  start.preventDefault();
  const { node, grip } = card;
  grip.focus({ preventScroll: true });
  const original = shownPins();
  let order = original;
  const scale = calm() ? 1 : 1.03;
  // Where in the card it is held, in page coordinates.
  const holdX = start.clientX - node.offsetLeft;
  const holdY = start.clientY + scrollY - node.offsetTop;
  let pointerX = start.clientX;
  let pointerY = start.clientY;
  let held: Animation | null = null;
  let frame = 0;
  let stopped = false;
  active = true;
  grip.setPointerCapture(start.pointerId);
  node.classList.add("lifted");

  // A finished animation holds the card in place, since style attributes are not allowed.
  const hold = (x: number, y: number) => {
    const at = { transform: `translate(${x}px,${y}px) scale(${scale})` };
    const next = node.animate([at, at], { duration: 1, fill: "both" });
    held?.cancel();
    held = next;
  };

  const move = () => {
    const left = pointerX - holdX;
    const top = pointerY + scrollY - holdY;
    const bottom = top + node.offsetHeight;
    const middle = left + node.offsetWidth / 2;
    const from = order.indexOf(card.id);
    for (const other of grid.children) {
      if (!(other instanceof HTMLElement) || other === node) continue;
      const to = order.indexOf(other.dataset.id ?? "");
      const otherTop = other.offsetTop;
      const otherBottom = otherTop + other.offsetHeight;
      const inColumn = middle > other.offsetLeft && middle < other.offsetLeft + other.offsetWidth;
      if (to < 0 || !inColumn || top >= otherBottom || bottom <= otherTop) continue;
      // Beside each other, touching is enough. Above or below, the leading edge has to pass the other card's middle.
      const beside = Math.abs(otherTop - node.offsetTop) < 4;
      const half = (otherTop + otherBottom) / 2;
      if (beside || (to > from ? bottom > half : top < half)) {
        order = moved(order, from, to);
        arrange(card, order);
        break;
      }
    }
    hold(left - node.offsetLeft, top - node.offsetTop);
  };

  /** Near the top or bottom edge the page scrolls under the held card. */
  let last = 0;
  const follow = (now: number) => {
    // By time and not by frame, so it is as fast on every screen.
    const frames = last ? Math.min(now - last, 100) / (1000 / 60) : 1;
    last = now;
    const limit = grid.offsetTop + grid.offsetHeight - innerHeight + EDGE;
    const topEdge = (document.querySelector(".bar")?.getBoundingClientRect().bottom ?? 0) + 40;
    const over = pointerY < topEdge ? pointerY - topEdge : pointerY > innerHeight - EDGE ? pointerY - innerHeight + EDGE : 0;
    const before = scrollY;
    if (over) {
      const target = scrollY + Math.max(-MAX_SCROLL, Math.min(MAX_SCROLL, over / 4)) * frames;
      scrollTo(0, Math.max(0, over > 0 ? Math.max(scrollY, Math.min(limit, target)) : target));
    }
    if (scrollY !== before) move();
    frame = requestAnimationFrame(follow);
  };

  const onMove = (ev: PointerEvent) => {
    pointerX = ev.clientX;
    pointerY = ev.clientY;
    move();
  };
  const stop = (keep: boolean) => {
    if (stopped) return;
    stopped = true;
    cancelAnimationFrame(frame);
    grip.removeEventListener("pointermove", onMove);
    grip.removeEventListener("pointerup", drop);
    grip.removeEventListener("lostpointercapture", drop);
    grip.removeEventListener("pointercancel", cancel);
    removeEventListener("keydown", onKey, true);
    const from = node.getBoundingClientRect();
    if (!keep && order !== original) {
      order = original;
      arrange(card, order);
    }
    held?.cancel();
    const to = node.getBoundingClientRect();
    if (order !== original) {
      setPinOrder(order);
      saveLayout();
    }
    const settle = play(node, [{ transform: `translate(${from.left - to.left}px,${from.top - to.top}px) scale(${scale})` }, { transform: "none" }], { duration: 260 });
    const finish = () => {
      node.classList.remove("lifted");
      active = false;
      patch(card);
      applyHeld();
    };
    if (settle) settle.finished.then(finish, finish);
    else finish();
    say(keep ? position(card, order) : "Move cancelled");
  };
  const drop = () => stop(true);
  const cancel = () => stop(false);
  const onKey = (ev: KeyboardEvent) => {
    if (ev.key !== "Escape") return;
    ev.preventDefault();
    stop(false);
  };
  grip.addEventListener("pointermove", onMove);
  grip.addEventListener("pointerup", drop);
  grip.addEventListener("lostpointercapture", drop);
  grip.addEventListener("pointercancel", cancel);
  addEventListener("keydown", onKey, true);
  hold(0, 0);
  frame = requestAnimationFrame(follow);
}
