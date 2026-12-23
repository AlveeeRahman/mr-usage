// A row of choices with one thumb that slides to the chosen one.
import { h } from "./dom";
import { play } from "./motion";

/** Move the thumb of `row` under `to`. Its place is a class of its own, so a resize needs no script. */
export function slideThumb(row: HTMLElement, to: HTMLElement, animate: boolean): void {
  const thumb = row.querySelector<HTMLElement>(".thumb");
  const buttons = [...row.querySelectorAll("button")];
  if (!thumb) return;
  const before = thumb.dataset.at === undefined ? null : thumb.getBoundingClientRect().left;
  for (const animation of thumb.getAnimations()) animation.cancel();
  thumb.dataset.of = String(buttons.length);
  thumb.dataset.at = String(buttons.indexOf(to as HTMLButtonElement));
  const x = before === null ? 0 : before - thumb.getBoundingClientRect().left;
  if (animate && x) play(thumb, [{ transform: `translateX(${x}px)` }, { transform: "none" }], { duration: 350 });
}

export interface Option<T> {
  value: T;
  label: string;
  /** What a screen reader says when the label is short. */
  spoken?: string;
}

export function segment<T extends string | number>(label: string, options: readonly Option<T>[], chosen: T, onChoose: (value: T, by: HTMLElement) => void): HTMLElement {
  const row = h("div", "segment", h("span", "thumb"));
  row.setAttribute("role", "radiogroup");
  row.setAttribute("aria-label", label);
  const buttons = options.map(({ value, label: text, spoken }) => {
    const node = h("button", "", text);
    node.type = "button";
    node.dataset.value = String(value);
    node.setAttribute("role", "radio");
    if (spoken) node.setAttribute("aria-label", spoken);
    node.addEventListener("click", () => {
      mark(node, true);
      onChoose(value, node);
    });
    return node;
  });
  row.append(...buttons);

  const mark = (on: HTMLButtonElement | undefined, animate: boolean) => {
    buttons.forEach((node, i) => {
      node.setAttribute("aria-checked", String(node === on));
      node.tabIndex = node === on || (!on && i === 0) ? 0 : -1;
    });
    if (on) slideThumb(row, on, animate);
  };
  row.addEventListener("keydown", (ev) => {
    const step = ev.key === "ArrowLeft" || ev.key === "ArrowUp" ? -1 : ev.key === "ArrowRight" || ev.key === "ArrowDown" ? 1 : 0;
    if (!step) return;
    ev.preventDefault();
    const next = buttons[(buttons.indexOf(document.activeElement as HTMLButtonElement) + step + buttons.length) % buttons.length]!;
    next.focus();
    next.click();
  });
  mark(buttons[options.findIndex((o) => o.value === chosen)], false);
  return row;
}
