// One card per saved key. A card is built once and then patched, so a new
// reading keeps focus, an open card and running motion as they are.
import { dayChart } from "./chart";
import { button, h, iconButton, isBusy, say, setBusy, sync } from "./dom";
import { setFigure } from "./figure";
import { makeGauge, type Gauge } from "./gauge";
import { moveBy, startDrag } from "./drag";
import { errorText, forgetKey, listProviders, refresh, type ProviderView } from "./ipc";
import { fadeIn, play, pop } from "./motion";
import { amount, extraText, interval, read, soon, time, trouble, when, type Reading } from "./reading";
import { announce } from "./notice";
import { hints, keyed, needsUser, outage, ui, views } from "./state";
import { openAdd } from "./add";
import { apply, headlineText } from "./home";
import { icon } from "./icons";
import { shownPins, togglePin, unpin } from "./pins";

export interface Card {
  id: string;
  node: HTMLElement;
  gauge: Gauge;
  grip: HTMLButtonElement;
  pin: HTMLButtonElement;
  chevron: HTMLButtonElement;
  details: HTMLElement;
  last: Reading | null;
  busy: boolean;
  /** A short message from the last thing the user asked of this card. */
  message: string;
  parts: {
    badge: HTMLElement;
    body: HTMLElement;
    figure: HTMLElement;
    spoken: HTMLElement;
    value: HTMLElement;
    of: HTMLElement;
    plain: HTMLElement;
    under: HTMLElement;
    error: HTMLElement;
    note: HTMLElement;
  };
  /** What the error strip and the details were last built from. */
  errorKey: string;
  detailsKey: string;
}

export const cards = new Map<string, Card>();

export function cardOf(id: string): Card {
  return cards.get(id) ?? makeCard(views.get(id)!);
}

function makeCard(view: ProviderView): Card {
  const { id, displayName } = view;
  const name = h("h3", "", displayName);
  name.id = `name-${id}`;
  const badge = h("span", "badge-slot");
  const grip = iconButton("move", `Move ${displayName}. Use the arrow keys or drag.`, "icon-btn grip");
  const pin = iconButton("pin", "Pin", "icon-btn", () => void togglePin(id));
  const chevron = iconButton("expand", "More", "icon-btn chevron", () => toggleOpen(id));
  chevron.setAttribute("aria-controls", `more-${id}`);

  const spoken = h("span", "sr");
  const value = h("span", "value");
  // The digits are cut into columns while they roll. Screen readers get the plain number.
  value.setAttribute("aria-hidden", "true");
  const of = h("span", "of");
  const figure = h("p", "figure", spoken, value, of);
  const plain = h("p", "plain");
  const under = h("p", "under");
  const gauge = makeGauge();
  const body = h("div", "body");
  const error = h("div", "error-slot");
  const note = h("p", "fine card-note");
  const details = h("div");
  const more = h("div", "more", details);
  more.id = `more-${id}`;

  const node = h("article", "card keyed", h("div", "head", name, badge, h("span", "space"), h("div", "controls", grip, pin, chevron)), body, error, note, more);
  node.dataset.id = id;
  node.tabIndex = -1;
  node.setAttribute("aria-labelledby", name.id);

  const card: Card = {
    id,
    node,
    gauge,
    grip,
    pin,
    chevron,
    details,
    last: null,
    busy: false,
    message: "",
    parts: { badge, body, figure, spoken, value, of, plain, under, error, note },
    errorKey: "",
    detailsKey: "",
  };
  grip.addEventListener("pointerdown", (ev) => startDrag(card, ev));
  grip.addEventListener("keydown", (ev) => {
    const step = ev.key === "ArrowUp" || ev.key === "ArrowLeft" ? -1 : ev.key === "ArrowDown" || ev.key === "ArrowRight" ? 1 : 0;
    if (!step) return;
    ev.preventDefault();
    moveBy(card, step);
  });
  cards.set(id, card);
  return card;
}

/** Keys on their way out of the credential store. */
const forgetting = new Set<string>();

/** Bring a card up to date with its provider. `delay` holds the needle back while the card itself arrives. */
export function patch(card: Card, delay = 0): void {
  const view = views.get(card.id);
  if (!view) return;
  const { node, parts } = card;
  const reading = read(view);
  const before = card.last;
  card.last = reading;
  const down = outage();
  const open = ui.open.has(card.id);
  const pinned = ui.pinned.includes(card.id);
  const failed = view.error !== null && (down === null || needsUser(view));

  node.classList.toggle("low", reading.level === "low");
  node.classList.toggle("critical", reading.level === "critical");
  node.classList.toggle("stale", view.error !== null && reading.value !== null);
  node.classList.toggle("failed", failed);
  node.classList.toggle("open", open);
  card.grip.hidden = ui.view !== "pinned" || shownPins().length < 2;
  card.pin.setAttribute("aria-pressed", String(pinned));
  card.pin.title = pinned ? "Unpin" : "Pin";
  // The pressed state says the rest.
  card.pin.setAttribute("aria-label", `Pin ${view.displayName}`);
  card.chevron.setAttribute("aria-expanded", String(open));
  card.chevron.title = open ? "Less" : "More";
  card.chevron.setAttribute("aria-label", `${card.chevron.title} about ${view.displayName}`);

  if (before?.level !== reading.level) {
    parts.badge.replaceChildren();
    if (reading.level !== "ok") {
      const badge = h("span", `badge ${reading.level}`, icon(reading.level), reading.level === "low" ? "Low" : "Nearly out");
      parts.badge.append(badge);
      if (before) pop(badge, 520);
    }
  }
  const badge = parts.badge.firstElementChild;
  if (badge instanceof HTMLElement) badge.title = reading.why;

  if (reading.value !== null) {
    sync(parts.body, reading.fraction === null ? [parts.figure, parts.under] : [parts.figure, card.gauge.node, parts.under]);
    const text = amount(view, reading.value);
    parts.spoken.textContent = `${text} `;
    parts.value.classList.toggle("long", text.length > 12);
    parts.of.textContent = reading.of;
    setFigure(parts.value, text, before?.value != null ? reading.value - before.value : 1);
    if (reading.fraction !== null) card.gauge.set(reading.fraction, delay);
  } else {
    // An empty gauge would say that nothing is left. It shows only while the first reading is on its way.
    sync(parts.body, reading.kind === "waiting" && soon(view) ? [parts.plain, card.gauge.node, parts.under] : [parts.plain, parts.under]);
    if (before?.value != null) card.gauge.reset();
    parts.plain.textContent = reading.kind === "plain" ? "This plan reports no count" : reading.kind === "waiting" ? (soon(view) ? "Waiting for the first check" : "Waiting for the next check") : "No reading yet";
  }

  const lines =
    reading.kind === "waiting"
      ? [soon(view) ? "It takes a few seconds" : `At ${time(view.nextPollMs!)}`]
      : down
        ? [view.lastSuccessMs ? `Last reading ${when(view.lastSuccessMs)}` : ""]
        : [reading.left, reading.right];
  parts.under.replaceChildren(...lines.filter(Boolean).map((line) => h("span", "", line)));

  patchError(card, view, failed, before !== null);
  parts.note.textContent = open ? "" : card.message;
  if (open) fillDetails(card, view);
}

function patchError(card: Card, view: ProviderView, failed: boolean, animate: boolean): void {
  const slot = card.parts.error;
  const error = failed ? view.error : null;
  const text = error ? trouble(view) + (view.lastSuccessMs && view.latest ? ` Last reading ${when(view.lastSuccessMs)}.` : "") : "";
  const key = error ? `${error.kind}:${text}` : "";
  if (card.errorKey !== key) {
    const hadFocus = slot.contains(document.activeElement);
    card.errorKey = key;
    slot.replaceChildren();
    if (error) {
      const message = h("p", "", text);
      message.setAttribute("role", "alert");
      const act =
        error.kind === "unauthorized"
          ? button("Replace key", "", (by) => openAdd(by, card.id))
          : button("Try again", "retry", () => void refreshCard(card.id), "refresh");
      const strip = h("div", "error-strip", icon("failed"), message, act);
      slot.append(strip);
      if (animate) fadeIn(strip, { duration: 300 }, "translateY(-6px)");
      if (hadFocus) act.focus({ preventScroll: true });
    } else if (hadFocus) card.node.focus({ preventScroll: true });
  }
  const retry = slot.querySelector<HTMLElement>(".retry");
  if (retry) setBusy(retry, card.busy);
}

function fillDetails(card: Card, view: ProviderView): void {
  const asking = ui.asking.has(card.id);
  const key = JSON.stringify([view.latest, view.history.length, view.lastSuccessMs, view.error, view.pollIntervalSecs, view.config, hints.get(card.id), asking, card.busy, card.message]);
  if (card.detailsKey === key) return;
  const inside = document.activeElement instanceof Element && card.details.contains(document.activeElement) ? document.activeElement.getAttribute("data-key") : null;
  card.detailsKey = key;

  const latest = view.latest;
  const facts = h("dl", "facts");
  const fact = (label: string, value: string) => facts.append(h("div", "", h("dt", "", label), h("dd", "", value)));
  if (latest && latest.remaining !== null && latest.spent !== null) fact("Spent this period", amount(view, latest.spent));
  if (latest && latest.spendPerHour !== null && card.last?.kind !== "balance") fact("Spend per hour", amount(view, latest.spendPerHour));
  for (const [label, value] of latest?.extra ?? []) fact(label, extraText(value));
  if (view.configField && view.config) fact(view.configField.label, view.config);
  fact("Last reading", view.lastSuccessMs ? when(view.lastSuccessMs) : "None yet");
  fact("Checks every", interval(view.pollIntervalSecs));
  if (view.error) fact("Last check", view.error.message);
  const hint = hints.get(card.id);
  if (hint) fact("Key", hint);

  const act = (id: string, node: HTMLButtonElement) => {
    node.dataset.key = id;
    return node;
  };
  const actions = h("div", "actions");
  if (asking) {
    const yes = act("yes", button("Forget key", "danger", () => void forget(card.id)));
    setBusy(yes, forgetting.has(card.id));
    actions.append(
      h("p", "ask", `Forget the ${view.displayName} key?`),
      yes,
      act(
        "no",
        button("Keep it", "", () => {
          if (forgetting.has(card.id)) return;
          ui.asking.delete(card.id);
          patch(card);
          focusIn(card, "forget");
        }),
      ),
    );
  } else {
    const again = act("refresh", button("Refresh", "", () => void refreshCard(card.id), "refresh"));
    setBusy(again, card.busy);
    actions.append(
      again,
      act("replace", button("Replace key", "", (by) => openAdd(by, card.id))),
      act(
        "forget",
        button("Forget key", "quiet", () => {
          ui.asking.add(card.id);
          patch(card);
          focusIn(card, "no");
        }),
      ),
    );
    if (card.message) actions.append(h("p", "fine full", card.message));
  }
  card.details.replaceChildren(...(dayChart(view) ?? []), facts, ...(view.note ? [h("p", "vendor-note", view.note)] : []), actions);
  if (inside) focusIn(card, inside);
}

const focusIn = (card: Card, key: string): void => card.details.querySelector<HTMLElement>(`[data-key="${key}"]`)?.focus({ preventScroll: true });

export function toggleOpen(id: string): void {
  const card = cardOf(id);
  const open = !ui.open.has(id);
  if (open) ui.open.add(id);
  else ui.open.delete(id);
  ui.asking.delete(id);
  patch(card);
  const line = open ? card.details.querySelector(".day") : null;
  if (line) play(line, [{ clipPath: "inset(-8px 100% -8px -8px)" }, { clipPath: "inset(-8px -8px -8px -8px)" }], { duration: 620, delay: 120 });
}

/** Show a line on the card for six seconds. */
export function tell(card: Card, text: string): void {
  card.message = text;
  patch(card);
  say(text);
  window.setTimeout(() => {
    if (card.message !== text) return;
    card.message = "";
    patch(card);
  }, 6000);
}

/** Ask one provider now. `quiet` leaves the talking to whoever asked for several at once. */
export async function refreshCard(id: string, quiet = false): Promise<boolean> {
  const card = cardOf(id);
  if (card.busy) return false;
  card.busy = true;
  patch(card);
  if (!views.get(id)?.latest) card.gauge.sweep();
  let failure = "";
  try {
    await apply(await refresh(id));
  } catch (err) {
    failure = errorText(err);
  }
  card.busy = false;
  // The key may have been forgotten while this ran.
  if (cards.get(id) !== card) return false;
  patch(card);
  if (failure && !quiet) tell(card, failure);
  else if (!quiet) {
    const view = views.get(id);
    if (view?.error) say(trouble(view));
    else if (view) say(`${view.displayName} checked. ${read(view).level === "ok" ? "Up to date" : read(view).short}`);
  }
  return !failure;
}

/** Every key the vendor has not already refused. */
export async function refreshAll(by: HTMLElement): Promise<void> {
  if (isBusy(by)) return;
  setBusy(by, true);
  say("Checking every provider");
  const before = headlineText();
  const results = await Promise.all(
    keyed()
      .filter((v) => v.error?.kind !== "unauthorized")
      .map((v) => refreshCard(v.id, true)),
  );
  setBusy(by, false);
  const failed = keyed().filter((v) => v.error).length;
  const news = headlineText();
  announce(
    !results.length
      ? "Every key here was refused. Replace a key to check again."
      : !results.some(Boolean)
      ? "Checked less than a minute ago. Try again shortly."
      : outage()
        ? "Still no answer"
        : failed
          ? `Checked. ${failed === 1 ? "1 provider" : `${failed} providers`} couldn’t be read.`
          : "All providers checked",
    news === before ? "" : news,
  );
}

async function forget(id: string): Promise<void> {
  if (forgetting.has(id)) return;
  forgetting.add(id);
  const card = cardOf(id);
  const name = views.get(id)?.displayName ?? id;
  card.detailsKey = "";
  patch(card);
  let next: ProviderView | undefined;
  let failure = "";
  try {
    next = await forgetKey(id);
  } catch (err) {
    failure = errorText(err);
    // The key may be gone, with only the settings file refusing.
    next = (await listProviders().catch(() => [])).find((v) => v.id === id && !v.hasKey);
  }
  forgetting.delete(id);
  ui.asking.delete(id);
  if (!next) {
    tell(card, failure);
    focusIn(card, "forget");
    return;
  }
  unpin([id]);
  await apply(next);
  if (failure) announce(failure);
  else say(`${name} key forgotten`);
}
