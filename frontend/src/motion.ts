// Motion. Everything goes through the Web Animations API or a class, because
// the content security policy allows no style attribute.

export const EASE = {
  out: "cubic-bezier(.2,.8,.2,1)",
  spring: "cubic-bezier(.34,1.56,.64,1)",
  grow: "cubic-bezier(.7,0,.2,1)",
} as const;

const reduced = matchMedia("(prefers-reduced-motion: reduce)");

/** True when the system asks for less motion. */
export const calm = (): boolean => reduced.matches;

export function play(el: Element, frames: Keyframe[], options: KeyframeAnimationOptions): Animation | null {
  if (calm() || !el.isConnected) return null;
  return el.animate(frames, { fill: "backwards", easing: EASE.out, ...options });
}

/**
 * Resolves when the animation ends or is cancelled, and at once when there is
 * none. A busy computer or a hidden window may draw nothing for seconds, and
 * the next step does not wait for that.
 */
export async function done(animation: Animation | null): Promise<void> {
  if (!animation) return;
  const length = Number(animation.effect?.getComputedTiming().endTime ?? 0);
  const late = new Promise((resolve) => setTimeout(resolve, length + 100));
  await Promise.race([animation.finished.catch(() => undefined), late]);
}

export const fadeIn = (el: Element, options: KeyframeAnimationOptions = {}, from = "translateY(6px)"): Animation | null =>
  play(el, [{ opacity: 0, transform: from }, { opacity: 1, transform: "none" }], { duration: 220, ...options });

export const pop = (el: Element, delay = 0): Animation | null =>
  play(el, [{ opacity: 0, transform: "scale(.7)" }, { opacity: 1, transform: "none" }], { duration: 420, delay, easing: EASE.spring });

const sliding = new WeakMap<Element, Animation | null>();

/** Run `change`, then let each of `els` slide from where it was to where it is now. */
export function flip(els: readonly Element[], change: () => void): void {
  const before = els.map((el) => [el, el.getBoundingClientRect()] as const);
  change();
  // All writes, then all reads, then all writes. Mixed, every card costs a layout.
  const moved = before.filter(([el]) => el.isConnected && !el.classList.contains("lifted"));
  for (const [el] of moved) sliding.get(el)?.cancel();
  const after = moved.map(([el, was]) => [el, was, el.getBoundingClientRect()] as const);
  for (const [el, was, now] of after) {
    const x = was.left - now.left;
    const y = was.top - now.top;
    if (was.width && (x || y)) {
      sliding.set(el, play(el, [{ transform: `translate(${x}px,${y}px)` }, { transform: "none" }], { duration: 220 }));
    }
  }
}
