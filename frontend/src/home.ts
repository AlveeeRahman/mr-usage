// The page itself: the answer at the top, then Pinned or All APIs under it.
import { openAdd } from "./add";
import { cardOf, cards, patch, refreshAll, refreshCard, toggleOpen } from "./cards";
import { $, button, h, iconButton, isBusy, say, setBusy, sync } from "./dom";
import { dragging } from "./drag";
import { EXAMPLE, exampleReading } from "./example";
import { setFigure } from "./figure";
import { icon } from "./icons";
import { keyHint, type Category, type Level, type ProviderView, type View } from "./ipc";
import { calm, done, fadeIn, flip, play, pop } from "./motion";
import { shownPins } from "./pins";
import { CATEGORIES, categoryLabel, promise, read, soon } from "./reading";
import { endSearch, refreshHits, searching } from "./search";
import { slideThumb } from "./segment";
import { announce, notice } from "./notice";
import { openTour, saferKeys } from "./tour";
import { hints, keyed, needsUser, outage, saveLayout, storeName, ui, views } from "./state";

const page = $("view");
export const grid = h("div", "grid");

/* ---------- the answer ---------- */

interface Mark {
  view: ProviderView;
  kind: Exclude<Level, "ok"> | "error";
  text: string;
}

const RANK = { critical: 0, low: 1, error: 2 } as const;

/** One sentence for the whole window, and the providers it is about. */
function answer(): { text: string; marks: Mark[]; worst: Level; down: ReturnType<typeof outage> } {
  const all = keyed();
  const down = outage();
  const marks: Mark[] = [];
  for (const view of all) {
    const reading = read(view);
    if (reading.level !== "ok") marks.push({ view, kind: reading.level, text: reading.short });
    else if (view.error && (!down || needsUser(view))) marks.push({ view, kind: "error", text: "not checked" });
  }
  marks.sort((a, b) => RANK[a.kind] - RANK[b.kind]);
  const line = (kind: Mark["kind"], one: string, many: string): string | null => {
    const of = marks.filter((m) => m.kind === kind);
    return of.length === 0 ? null : of.length === 1 ? `${of[0]!.view.displayName} ${one}` : `${of.length} APIs ${many}`;
  };
  const text =
    (down === "transport" ? "No provider could be reached" : down === "keystore" ? "Your saved keys can’t be read" : null) ??
    line("critical", "is nearly out", "are nearly out") ??
    line("low", "is running low", "are running low") ??
    line("error", "couldn’t be checked", "couldn’t be checked") ??
    (all.some((v) => read(v).value !== null)
      ? "Nothing is running low"
      : all.every((v) => v.latest)
        ? "No provider here reports what is left"
        : all.some((v) => !v.latest && soon(v))
          ? "Running your first check"
          : "Waiting for the next check");
  const worst = marks.some((m) => m.kind === "critical") ? "critical" : marks.some((m) => m.kind === "low") ? "low" : "ok";
  return { text, marks, worst, down };
}

const headline = h("h2");
export const headlineText = (): string => headline.dataset.text ?? "";
export const checkAllButton = iconButton("refresh", "Check all now", "icon-btn", (by) => void refreshAll(by));
const downText = h("div", "down");
const jumps = h("div", "jumps");
const summary = h("section", "answer", h("div", "top", headline, checkAllButton), notice, downText, jumps);
summary.setAttribute("aria-label", "Summary");
const chips = new Map<string, HTMLButtonElement>();

function jumpChip(mark: Mark, arrive: boolean): HTMLButtonElement {
  const { id, displayName } = mark.view;
  let chip = chips.get(id);
  if (!chip) {
    chip = h("button", "jump", h("span", "jump-icon"), displayName, h("span", "jump-text"));
    chip.type = "button";
    chip.addEventListener("click", () => jumpTo(id));
    chips.set(id, chip);
    const added = chip;
    if (arrive) queueMicrotask(() => pop(added, 400));
  }
  if (chip.dataset.kind !== mark.kind) {
    chip.dataset.kind = mark.kind;
    chip.firstElementChild!.replaceChildren(
      icon(mark.kind === "error" ? "failed" : mark.kind, `sign ${mark.kind}`),
      h("span", "sr", mark.kind === "low" ? "Low, " : mark.kind === "critical" ? "Nearly out, " : ""),
    );
  }
  chip.lastElementChild!.textContent = mark.text;
  return chip;
}

function patchAnswer(first: boolean): void {
  const now = answer();
  document.body.dataset.worst = now.worst;
  const before = headline.dataset.text;
  if (before !== now.text) {
    headline.dataset.text = now.text;
    const words = now.text.split(" ").map((word) => h("span", "word", word));
    headline.replaceChildren(...words.flatMap((word, i) => (i ? [" ", word] : [word])));
    words.forEach((word, i) => fadeIn(word, { duration: 420, delay: i * 45 }, "translateY(.35em)"));
    if (before) say(now.text);
  }

  const down = now.down ?? "";
  let cleared = false;
  if (downText.dataset.kind !== down) {
    downText.dataset.kind = down;
    cleared = !down && downText.contains(document.activeElement);
    if (down) {
      const text = down === "transport" ? "Check your connection. The cards below show the last readings, and Mr. Usage keeps trying." : `Unlock ${storeName()}, then try again. Your keys are still there.`;
      downText.replaceChildren(h("p", "", text), button("Try again", "gold", (by) => void retryAll(by), "refresh"));
    } else downText.replaceChildren();
    // Each card says its own reason, or leaves it to the top.
    for (const card of cards.values()) if (card.node.isConnected) patch(card);
  }
  if (now.down && document.activeElement === checkAllButton) downText.querySelector("button")?.focus({ preventScroll: true });
  checkAllButton.hidden = now.down !== null;
  if (cleared) checkAllButton.focus({ preventScroll: true });

  const shown = now.marks.map((mark) => jumpChip(mark, !first));
  for (const [id, chip] of chips) if (!shown.includes(chip)) chips.delete(id);
  const held = jumps.contains(document.activeElement) ? document.activeElement : null;
  sync(jumps, shown);
  // A chip that moved or went away takes the focus with it.
  if (held && document.activeElement !== held) (shown.find((chip) => chip === held) ?? shown[0] ?? page).focus({ preventScroll: true });
}

async function retryAll(by: HTMLElement): Promise<void> {
  if (isBusy(by)) return;
  setBusy(by, true);
  const results = await Promise.all(keyed().filter((v) => !needsUser(v)).map((v) => refreshCard(v.id, true)));
  setBusy(by, false);
  if (!outage()) page.focus({ preventScroll: true });
  else announce(results.some(Boolean) ? "Still no answer" : "Checked less than a minute ago. Try again shortly.");
}

/** Bring a card into view, wherever it is. */
export function jumpTo(id: string, open = false): void {
  endSearch();
  if (!cards.get(id)?.node.isConnected) {
    const target: View = ui.pinned.includes(id) ? "pinned" : "all";
    ui.category = "all";
    if (ui.view === target) render();
    else setView(target);
  }
  if (open && !ui.open.has(id)) toggleOpen(id);
  const { node } = cardOf(id);
  node.scrollIntoView({ block: "center", behavior: calm() ? "auto" : "smooth" });
  node.focus({ preventScroll: true });
  play(node, [{ transform: "none" }, { transform: "scale(1.02)" }, { transform: "none" }], { duration: 500, delay: 260 });
}

/* ---------- screens ---------- */

/** Draw the current view. `arrive` plays the entrance, once per launch. */
export function render(arrive = false): void {
  for (const view of ["pinned", "all"] as const) {
    const tab = $(`tab-${view}`);
    tab.setAttribute("aria-selected", String(ui.view === view));
    tab.tabIndex = ui.view === view ? 0 : -1;
  }
  page.setAttribute("aria-labelledby", `tab-${ui.view}`);
  const any = keyed().length > 0;
  if (any) patchAnswer(arrive);
  else document.body.dataset.worst = "ok";

  if (!any && ui.loading && ui.storeSlow) {
    waitForKeys();
    return;
  }
  if (ui.view === "all") {
    renderAll(arrive, any);
    return;
  }
  if (!any) {
    if (ui.loading) page.replaceChildren();
    else firstRun();
    return;
  }
  const top = ui.tourSeen || ui.loading ? [summary] : [summary, saferKeys];
  const ids = shownPins();
  if (!ids.length) {
    sync(page, [...top, h("div", "none", h("p", "", "Nothing is pinned. Pin a card to keep it on this page."), button("Open All APIs", "gold", () => setView("all")))]);
    return;
  }
  sync(grid, ids.map((id) => cardOf(id).node));
  sync(page, [...top, grid]);
  showCards(ids, arrive);
}

function showCards(ids: readonly string[], arrive: boolean): void {
  ids.forEach((id, i) => {
    const card = cardOf(id);
    const wait = Math.min(i, 12) * 40;
    patch(card, arrive ? 120 + wait : 0);
    if (arrive) fadeIn(card.node, { duration: 360, delay: wait }, "translateY(8px)");
  });
}

export function setView(view: View): void {
  endSearch();
  if (ui.view === view) return;
  ui.view = view;
  saveLayout();
  render();
  slideThumb($("tabs"), $(`tab-${view}`), true);
  scrollTo(0, 0);
  for (const el of page.children) {
    if (el !== summary) play(el, [{ opacity: 0.3, transform: `translateX(${view === "all" ? 14 : -14}px)` }, { opacity: 1, transform: "none" }], { duration: 260 });
  }
}

/* ---------- All APIs ---------- */

const filters = h("div", "filters");
filters.setAttribute("role", "group");
filters.setAttribute("aria-label", "Category");
const list = h("div");
const lines = h("div", "grid lines");
const linesTitle = h("h2", "group-title first", "With a key", h("span"));
const preview = h("aside", "preview");
preview.setAttribute("aria-hidden", "true");
const split = h("div", "split");
let splitKey = "";

function buildFilters(): void {
  const options: [Category | "all", string][] = [["all", "All"], ...CATEGORIES.filter((c) => [...views.values()].some((v) => v.category === c.id)).map((c): [Category, string] => [c.id, c.short])];
  for (const [id, label] of options) {
    const filter = h("button", "filter", label, h("b"));
    filter.type = "button";
    filter.dataset.category = id;
    filter.addEventListener("click", () => {
      ui.category = id;
      render();
    });
    filters.append(filter);
  }
}

function renderAll(arrive: boolean, any: boolean): void {
  if (!filters.firstChild) buildFilters();
  const all = [...views.values()];
  for (const filter of filters.children as HTMLCollectionOf<HTMLButtonElement>) {
    const id = filter.dataset.category;
    filter.setAttribute("aria-pressed", String(id === ui.category));
    setFigure(filter.lastElementChild as HTMLElement, String(all.filter((v) => id === "all" || v.category === id).length), 1);
  }
  const shown = all.filter((v) => ui.category === "all" || v.category === ui.category);
  const mine = shown.filter((v) => v.hasKey);
  const rest = shown.filter((v) => !v.hasKey);
  linesTitle.lastElementChild!.textContent = String(mine.length);
  sync(lines, mine.map((v) => cardOf(v.id).node));
  renderRest(rest);
  sync(list, [...(mine.length ? [linesTitle, lines] : []), ...(rest.length ? [split] : [])]);
  sync(page, any ? [summary, ...(ui.tourSeen || ui.loading ? [] : [saferKeys]), filters, list] : [filters, list]);
  showCards(mine.map((v) => v.id), arrive);
}

/** The providers without a key. They change only when a key comes or goes, so they are drawn only then. */
function renderRest(rest: readonly ProviderView[]): void {
  const key = rest.map((v) => v.id).join();
  if (key === splitKey) return;
  splitKey = key;
  const sections = CATEGORIES.map(({ id, label }) => {
    const members = rest.filter((v) => v.category === id);
    if (!members.length) return null;
    const rows = members.map((v) => {
      const row = providerRow(v, "Add key", (by) => openAdd(by, v.id));
      row.addEventListener("pointerenter", () => showPreview(v));
      row.addEventListener("focus", () => showPreview(v));
      return row;
    });
    return h("section", "", h("h2", "group-title", label, h("span", "", String(members.length))), h("div", "rows", ...rows));
  }).filter((section) => section !== null);
  split.replaceChildren(h("div", "columns", ...sections), preview);
  const first = CATEGORIES.map((c) => rest.find((v) => v.category === c.id)).find((v) => v !== undefined);
  if (first) showPreview(first);
}

export function providerRow(view: ProviderView, action: string, onClick: (by: HTMLButtonElement) => void): HTMLButtonElement {
  const row = h("button", "row", h("span", "row-name", view.displayName), h("span", "row-action", action, icon("go")));
  row.type = "button";
  row.addEventListener("click", () => onClick(row));
  return row;
}

function showPreview(view: ProviderView): void {
  if (preview.dataset.id === view.id) return;
  preview.dataset.id = view.id;
  const box = h("div", "", h("h3", "", view.displayName), h("p", "", `${categoryLabel(view.category)}. Shows ${promise(view)} left.`), h("span", "address", view.endpoint), view.note ? h("p", "", view.note) : null);
  preview.replaceChildren(box);
  fadeIn(box);
}

/* ---------- the credential store takes its time ---------- */

function waitForKeys(): void {
  if (page.firstElementChild?.classList.contains("store-wait")) return;
  const title = "Waiting for your saved keys";
  const text = "Your system may be asking for your password. Your keys are still there.";
  const words = h("div", "none store-wait", h("h2", "", title), h("p", "", text));
  page.replaceChildren(words);
  fadeIn(words, { duration: 360 }, "translateY(8px)");
  say(`${title}. ${text}`);
}

/* ---------- first run ---------- */

function firstRun(): void {
  if (page.firstElementChild?.classList.contains("first-run")) return;
  const { parts, gauge } = exampleReading();
  const example = h("article", "card example", h("div", "head", h("h3", "", EXAMPLE.name), h("span", "space")), h("span", "example-tag", "Example"), ...parts);
  const step = (n: number, title: string, text: string) => h("li", "", h("span", "step-number", String(n)), h("div", "", title, h("p", "", text)));
  const steps = h(
    "ol",
    "how",
    step(1, "Pick a provider", `Search the ${views.size} APIs it can read.`),
    step(2, "Paste its key", `It goes straight to ${storeName()}.`),
    step(3, "See what is left", "The first reading usually takes a few seconds."),
  );
  const words = h(
    "div",
    "first-words",
    h("h2", "", "See what you have left on every paid API"),
    h("p", "", "Mr. Usage asks each provider how much is left and shows it here. Keys stay on this computer."),
    h("div", "actions", button("Add your first key", "gold big", (by) => openAdd(by)), button("Take the tour", "big", (by) => openTour(by))),
  );
  page.replaceChildren(h("div", "first-run", words, example, steps));
  gauge.set(EXAMPLE.fraction, 300);
  [...words.children, example, ...steps.children].forEach((el, i) => fadeIn(el, { duration: 360, delay: i * 40 }, "translateY(8px)"));
}

/* ---------- updates from the poller ---------- */

// Updates come in bursts, one event per provider, after a settings change or
// when several checks end together. They are taken in at once, so the page is
// measured and laid out once and not once per provider.
const waiting = new Map<string, ProviderView>();
let flushed: Promise<void> | null = null;

/** Take in a provider's new state. Resolves once the page shows it. */
export function apply(view: ProviderView): Promise<void> {
  waiting.set(view.id, view);
  // A timer and not an animation frame, which a minimized window never gets.
  flushed ??= new Promise((resolve) => {
    window.setTimeout(() => {
      flushed = null;
      resolve(flush());
    }, 16);
  });
  return flushed;
}

export function applyHeld(): void {
  if (waiting.size) void flush();
}

async function flush(): Promise<void> {
  // Kept until the card is let go.
  if (dragging()) return;
  const updates = [...waiting.values()];
  waiting.clear();
  const changed: string[] = [];
  const lost: string[] = [];
  let gained = false;
  for (const view of updates) {
    const hadKey = views.get(view.id)?.hasKey ?? false;
    views.set(view.id, view);
    if (view.hasKey && !hints.has(view.id)) void loadHint(view.id);
    if (view.hasKey && hadKey) changed.push(view.id);
    else if (view.hasKey) gained = true;
    else if (hadKey) lost.push(view.id);
  }
  if (changed.length) {
    flip(visible(page.querySelectorAll(".card, .filters, .split, .group-title.first")), () => {
      for (const id of changed) {
        const card = cards.get(id);
        if (card) patch(card);
      }
      patchAnswer(false);
    });
  }
  if (lost.length) await removeCards(lost);
  else if (gained) render();
  if (searching()) refreshHits();
}

/** Only what is on screen can be seen to slide. */
const visible = (els: Iterable<Element>): Element[] =>
  [...els].filter((el) => {
    const box = el.getBoundingClientRect();
    return box.bottom > 0 && box.top < innerHeight;
  });

async function loadHint(id: string): Promise<void> {
  const hint = await keyHint(id).catch(() => null);
  if (!hint || !views.get(id)?.hasKey) return;
  hints.set(id, hint);
  const card = cards.get(id);
  if (card) patch(card);
}

async function removeCards(ids: readonly string[]): Promise<void> {
  const gone = ids.map((id) => cards.get(id)?.node).filter((node) => node?.isConnected) as HTMLElement[];
  const hadFocus = gone.some((node) => node.contains(document.activeElement));
  for (const id of ids) {
    hints.delete(id);
    ui.open.delete(id);
    ui.asking.delete(id);
    cards.delete(id);
  }
  await Promise.all(gone.map((node) => done(play(node, [{ opacity: 1 }, { opacity: 0, transform: "scale(.96)" }], { duration: 160, fill: "both" }))));
  const stay = visible(page.querySelectorAll(".card, .filters, .split, .group-title.first")).filter((el) => !gone.includes(el as HTMLElement));
  flip(stay, () => render());
  if (hadFocus) page.focus({ preventScroll: true });
}
