// Add a provider and Settings: full-window sheets that grow out of the button that opened them.
import { $, h, iconButton } from "./dom";
import { done, EASE, play } from "./motion";

interface Opened {
  by: HTMLElement;
  scroll: number;
  closing: boolean;
}

const opened = new WeakMap<HTMLDialogElement, Opened>();

/** The middle of the button that opened the sheet, wherever a resize has moved it. */
function origin(by: HTMLElement): { x: number; y: number; radius: number } {
  const box = (by.isConnected ? by : $("open-add")).getBoundingClientRect();
  return { x: box.left + box.width / 2, y: box.top + box.height / 2, radius: box.width / 2 };
}

const circle = (radius: number, x: number, y: number): string => `circle(${radius}px at ${x}px ${y}px)`;

/** Far enough to cover the window from that point. */
const cover = (x: number, y: number): number => Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));

export function openSheet(sheet: HTMLDialogElement, by: HTMLElement): void {
  opened.set(sheet, { by, scroll: scrollY, closing: false });
  const { x, y, radius } = origin(by);
  sheet.showModal();
  sheet.scrollTop = 0;
  play(sheet, [{ clipPath: circle(Math.min(radius, 60), x, y) }, { clipPath: circle(cover(x, y), x, y) }], { duration: 620, easing: EASE.grow });
}

export async function closeSheet(sheet: HTMLDialogElement): Promise<void> {
  const state = opened.get(sheet);
  if (!sheet.open || !state || state.closing) return;
  state.closing = true;
  const now = getComputedStyle(sheet).clipPath;
  for (const animation of sheet.getAnimations()) animation.cancel();
  const { x, y } = origin(state.by);
  const from = now === "none" ? circle(cover(x, y), x, y) : now;
  const shrink = play(sheet, [{ clipPath: from }, { clipPath: circle(0, x, y) }], { duration: 420, easing: EASE.grow, fill: "both" });
  await done(shrink);
  sheet.close();
  shrink?.cancel();
  scrollTo(0, state.scroll);
  (state.by.isConnected ? state.by : $("view")).focus({ preventScroll: true });
}

/** The close button, the title and the sheet's own live region. */
export function sheetTop(sheet: HTMLDialogElement, title: string, titleId: string): HTMLElement[] {
  const heading = h("h2", "", title);
  heading.id = titleId;
  heading.tabIndex = -1;
  const live = h("p", "sr dialog-live");
  live.setAttribute("role", "status");
  return [live, h("div", "sheet-top", iconButton("close", "Close", "round", () => void closeSheet(sheet))), heading];
}

export function initSheets(): void {
  for (const sheet of document.querySelectorAll("dialog")) {
    sheet.addEventListener("cancel", (ev) => {
      ev.preventDefault();
      void closeSheet(sheet);
    });
  }
}
