// Which cards are on Pinned, and in which order.
import { cardOf, patch } from "./cards";
import { say } from "./dom";
import { grid, render } from "./home";
import { done, EASE, flip, play } from "./motion";
import { saveLayout, ui, views } from "./state";

/** Pins that have a card. A pin whose key is gone keeps its place in the file. */
export const shownPins = (): string[] => ui.pinned.filter((id) => views.get(id)?.hasKey);

/** Put the shown pins in this order. */
export function setPinOrder(ids: readonly string[]): void {
  ui.pinned = [...ids, ...ui.pinned.filter((id) => !ids.includes(id))];
}

export function pin(id: string): void {
  if (!ui.pinned.includes(id)) ui.pinned.push(id);
  saveLayout();
}

export function unpin(ids: readonly string[]): void {
  ui.pinned = ui.pinned.filter((id) => !ids.includes(id));
  saveLayout();
}

const leaving = new Set<string>();

export async function togglePin(id: string): Promise<void> {
  if (leaving.has(id)) return;
  const card = cardOf(id);
  const name = views.get(id)?.displayName ?? id;
  if (!ui.pinned.includes(id)) {
    pin(id);
    say(`${name} pinned`);
    patch(card);
    play(card.pin.firstElementChild!, [{ transform: "scale(.7)" }, { transform: "none" }], { duration: 420, easing: EASE.spring });
    return;
  }
  unpin([id]);
  say(`${name} unpinned`);
  if (ui.view !== "pinned") {
    patch(card);
    return;
  }
  const neighbour = card.node.nextElementSibling ?? card.node.previousElementSibling;
  leaving.add(id);
  const fade = play(card.node, [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(.96)" }], { duration: 160, fill: "both" });
  await done(fade);
  leaving.delete(id);
  flip([...grid.children].filter((el) => el !== card.node), () => render());
  fade?.cancel();
  const next = neighbour?.isConnected ? neighbour.querySelector<HTMLElement>("[aria-pressed]") : document.querySelector<HTMLElement>("#view .none .btn");
  next?.focus({ preventScroll: true });
}
