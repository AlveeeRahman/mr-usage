// One field on every screen that finds any provider, with a key or without.
import { openAdd } from "./add";
import { $, button, h, say } from "./dom";
import { find, spot, type Match } from "./find";
import { jumpTo, setView } from "./home";
import { icon } from "./icons";
import type { ProviderView } from "./ipc";
import { fadeIn } from "./motion";
import { amount, categoryLabel, read } from "./reading";
import { ui, views } from "./state";

const input = $<HTMLInputElement>("search");
const clear = $<HTMLButtonElement>("search-clear");
const results = $("results");
const listbox = $("matches");
const guess = $("guess");
const nothing = $("no-match");

let options: { node: HTMLElement; id: string }[] = [];
let active = 0;
let spokenTimer = 0;

export const searching = (): boolean => !results.hidden;

/** A provider's name with the typed letters underlined. */
export function marked(name: string, query: string): (Node | string)[] {
  const at = spot(name, query);
  if (!at) return [name];
  const [from, to] = at;
  return [name.slice(0, from), h("mark", "", name.slice(from, to)), name.slice(to)].filter((part) => part !== "");
}

/** The words a provider's state can be found by. */
function stateWords(view: ProviderView): string {
  const { level } = read(view);
  const words = level === "low" ? ["low"] : level === "critical" ? ["nearly out", "low"] : [];
  if (view.error) words.push("error", "rejected", "not checked");
  if (ui.pinned.includes(view.id)) words.push("pinned");
  return words.join(" ");
}

function option(match: Match, query: string): HTMLElement {
  const { view, via } = match;
  const index = options.length;
  const category = categoryLabel(view.category);
  let sign: SVGSVGElement;
  let end: HTMLElement;
  let line = category;
  if (view.hasKey) {
    const reading = read(view);
    sign = reading.level !== "ok" ? icon(reading.level, `sign ${reading.level}`) : view.error ? icon("failed", "sign error") : icon("done", "sign");
    if (reading.level !== "ok") line = reading.level === "low" ? "Low" : "Nearly out";
    else if (view.error) line = "Couldn’t be checked";
    end = h("span", "match-value");
    if (reading.value !== null) end.append(h("b", "", amount(view, reading.value)), reading.kind === "spend" ? " spent" : " left");
    else end.append(reading.kind === "waiting" ? "Waiting" : reading.kind === "plain" ? "No count" : "No reading");
  } else {
    sign = icon("add", "sign");
    end = h("span", "row-action", "Add key", icon("go"));
  }
  if (via && !view.displayName.toLowerCase().includes(via)) line = `${line === category ? "" : `${line}. `}${category}, matches "${via}"`;

  const node = h("div", "match", h("span", "match-icon", sign), h("span", "match-name", h("span", "", ...marked(view.displayName, query)), h("span", "match-line", line)), end);
  node.id = `match-${index}`;
  node.setAttribute("role", "option");
  node.addEventListener("click", () => choose(index));
  // Only a real movement picks a row, not the list sliding under a pointer at rest.
  node.addEventListener("pointermove", () => {
    if (active !== index) activate(index, false);
  });
  options.push({ node, id: view.id });
  return node;
}

function activate(index: number, scroll = true): void {
  active = index;
  options.forEach(({ node }, i) => {
    node.classList.toggle("active", i === index);
    node.setAttribute("aria-selected", String(i === index));
  });
  const on = options[index];
  if (on) input.setAttribute("aria-activedescendant", on.node.id);
  else input.removeAttribute("aria-activedescendant");
  if (scroll) on?.node.scrollIntoView({ block: "nearest" });
}

function group(label: string, matches: readonly Match[], query: string): HTMLElement | null {
  if (!matches.length) return null;
  const title = h("div", "group-title", label, h("span", "", String(matches.length)));
  title.setAttribute("aria-hidden", "true");
  const node = h("div", "", title, h("div", "match-list", ...matches.map((m) => option(m, query))));
  node.setAttribute("role", "group");
  node.setAttribute("aria-label", label);
  return node;
}

function draw(query: string): void {
  const found = find(views.values(), query, stateWords);
  options = [];
  guess.textContent = found.guess ? `Nothing is spelled "${query}". Closest match:` : "";
  const groups = [group("With a key", found.keyed, query), group("Not set up yet", found.others, query)].filter((g) => g !== null);
  listbox.replaceChildren(...groups);
  listbox.hidden = !options.length;
  if (options.length) {
    nothing.replaceChildren();
    return;
  }
  nothing.replaceChildren(
    h(
      "div",
      "none",
      h("h2", "", `No provider matches "${query}"`),
      h("p", "", `Mr. Usage can read ${views.size} providers so far, and this isn’t one of them. Try a shorter word, or look through the list.`),
      button("See all providers", "gold", () => {
        endSearch();
        setView("all");
        input.blur();
      }),
    ),
  );
}

function update(): void {
  const query = input.value.trim();
  const on = query !== "";
  const arriving = on && !searching();
  clear.hidden = input.value === "";
  $("search-key").hidden = input.value !== "";
  results.hidden = !on;
  $("view").hidden = on;
  input.setAttribute("aria-expanded", String(on));
  document.body.classList.toggle("searching", on);
  window.clearTimeout(spokenTimer);
  if (!on) {
    options = [];
    listbox.replaceChildren();
    nothing.replaceChildren();
    input.removeAttribute("aria-activedescendant");
    return;
  }
  draw(query);
  activate(0, false);
  scrollTo(0, 0);
  if (arriving) fadeIn(results, { duration: 180 });
  // Said once the typing pauses, not at every letter.
  spokenTimer = window.setTimeout(() => {
    const first = options[0];
    say(first ? `${options.length} found. ${views.get(first.id)?.displayName} is first.` : "No provider matches");
  }, 500);
}

/** New readings while the results are open: the same list, and the same row stays picked. */
export function refreshHits(): void {
  const id = options[active]?.id;
  draw(input.value.trim());
  activate(Math.max(0, options.findIndex((o) => o.id === id)), false);
}

export function endSearch(): void {
  if (input.value === "" && !searching()) return;
  input.value = "";
  update();
}

export function focusSearch(): void {
  input.focus();
  input.select();
}

function choose(index: number): void {
  const picked = options[index];
  if (!picked) return;
  if (views.get(picked.id)?.hasKey) jumpTo(picked.id, true);
  else openAdd(picked.node, picked.id);
}

export function initSearch(): void {
  $("search-icon").append(icon("search"));
  clear.append(icon("close"));
  clear.addEventListener("click", () => {
    endSearch();
    input.focus();
  });
  input.addEventListener("input", update);
  input.addEventListener("keydown", (ev) => {
    // Enter and the arrows belong to the input method while it composes a word.
    if (ev.isComposing) return;
    const step = ev.key === "ArrowDown" ? 1 : ev.key === "ArrowUp" ? -1 : 0;
    if (step && options.length) {
      ev.preventDefault();
      activate((active + step + options.length) % options.length);
    } else if (ev.key === "Enter") {
      ev.preventDefault();
      choose(active);
    } else if (ev.key === "Escape") {
      ev.preventDefault();
      if (input.value) endSearch();
      else input.blur();
    }
  });
}
