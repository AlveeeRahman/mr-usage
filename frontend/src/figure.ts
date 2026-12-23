// The big number. Its digits roll when the value changes, and only then.
import { h } from "./dom";
import { calm, EASE, flip } from "./motion";

const ROLL = 520;

function roll(strip: HTMLElement, percent: number, delay: number): Animation {
  return strip.animate([{ transform: "translateY(0)" }, { transform: `translateY(-${percent}%)` }], { duration: ROLL, delay, easing: EASE.out, fill: "both" });
}

const cell = (text: string) => h("span", "digit-row", text);

/** Show `text`. `direction` is the sign of the change, so a falling number rolls down. */
export function setFigure(node: HTMLElement, text: string, direction: number): void {
  const old = node.dataset.text;
  if (old === text) return;
  node.dataset.text = text;
  if (!old || calm() || !node.isConnected) {
    node.textContent = text;
    return;
  }
  const settle = () => {
    // A newer value may have started its own roll in the meantime.
    if (node.dataset.text === text) node.textContent = text;
  };

  // A digit appeared or went: the columns no longer line up, so the whole figure turns once.
  if (old.length !== text.length) {
    const strip = h("span", "digit-strip", cell(old), cell(text));
    node.replaceChildren(h("span", "digit", strip));
    const after = node.nextElementSibling;
    roll(strip, 50, 0).finished.then(() => flip(after ? [after] : [], settle), () => undefined);
    return;
  }

  const parts: Node[] = [];
  const runs: { strip: HTMLElement; percent: number }[] = [];
  for (let i = text.length - 1; i >= 0; i--) {
    const from = old[i]!;
    const to = text[i]!;
    if (from === to || !/\d/.test(from) || !/\d/.test(to)) {
      parts.push(document.createTextNode(to));
      continue;
    }
    const digits = [from];
    for (let d = Number(from); d !== Number(to); ) {
      d = (d + (direction < 0 ? 9 : 1)) % 10;
      digits.push(String(d));
    }
    const strip = h("span", "digit-strip", ...digits.map(cell));
    parts.push(h("span", "digit", strip));
    runs.push({ strip, percent: (100 * (digits.length - 1)) / digits.length });
  }
  node.replaceChildren(...parts.reverse());
  void Promise.allSettled(runs.map(({ strip, percent }, i) => roll(strip, percent, i * 60).finished)).then(settle);
}
