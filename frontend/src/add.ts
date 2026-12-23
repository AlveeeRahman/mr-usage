// Add a provider, or replace its key, in three steps: pick it, paste the key, see the first reading.
import { cardOf, tell } from "./cards";
import { $, button, h, say, svg, sync } from "./dom";
import { find } from "./find";
import { makeGauge } from "./gauge";
import { apply, jumpTo, providerRow } from "./home";
import { icon } from "./icons";
import { errorText, listProviders, saveKey, setProviderConfig, type ProviderView } from "./ipc";
import { fadeIn, play, pop } from "./motion";
import { pin } from "./pins";
import { amount, CATEGORIES, read, trouble } from "./reading";
import { marked } from "./search";
import { closeSheet, openSheet, sheetTop } from "./sheet";
import { announce } from "./notice";
import { storeName, ui, views } from "./state";

const sheet = $<HTMLDialogElement>("add");

interface Step {
  node: HTMLElement;
  head: HTMLElement;
  number: HTMLElement;
  title: HTMLElement;
  content: HTMLElement;
  state: "" | "on" | "done" | "wait";
}

/** One run through the sheet. A new one replaces it when the sheet opens again. */
interface Run {
  at: 1 | 2 | 3;
  id: string | null;
  steps: [Step, Step, Step];
  change: HTMLButtonElement;
  /** Said with the result: the key is in the store, and something else could not be saved. */
  warning: string;
  /** The first check is over and its result is on screen. */
  finished: boolean;
}

let run: Run | null = null;

const chosen = (r: Run): ProviderView | null => (r.id ? (views.get(r.id) ?? null) : null);

function makeStep(n: number, title: string, hint: string, ...content: Node[]): Step {
  const number = h("span", "step-number", String(n));
  const heading = h("h3", "", title);
  const head = h("div", "step-head", number, heading);
  const body = h("div", "step-content", ...content);
  const node = h("li", "card step", head, h("p", "step-hint", hint), h("div", "step-body", h("div", "", body)));
  return { node, head, number, title: heading, content: body, state: "" };
}

/** Open the sheet, on the key step at once when the provider is already known. */
export function openAdd(by: HTMLElement, id?: string): void {
  start(id ?? null);
  openSheet(sheet, by);
  focusStep();
}

// A key that was typed and not saved does not wait in the page.
sheet.addEventListener("close", () => {
  const key = document.getElementById("add-key");
  if (key instanceof HTMLInputElement) key.value = "";
});

function start(id: string | null): void {
  const change = button("Change", "", () => go(1));
  const [search, list] = picker();
  const steps: Run["steps"] = [
    makeStep(1, "Pick a provider", "", search, list),
    makeStep(2, "Paste the key", "You get it from the provider's own account page."),
    makeStep(3, "See what is left", "Your first reading shows here."),
  ];
  steps[0].head.append(change);
  run = { at: id ? 2 : 1, id, steps, change, finished: false, warning: "" };
  sheet.replaceChildren(h("div", "sheet-in", ...sheetTop(sheet, "Add a provider", "add-title"), h("ol", "steps", ...steps.map((s) => s.node))));
  if (id) steps[1].content.replaceWith((steps[1].content = keyForm(views.get(id)!)));
  paint();
}

/* ---------- step 1 ---------- */

function picker(): [HTMLElement, HTMLElement] {
  const input = h("input");
  input.id = "add-search";
  input.type = "text";
  input.inputMode = "search";
  input.placeholder = `Search ${views.size} APIs`;
  input.autocomplete = "off";
  input.spellcheck = false;
  input.setAttribute("autocapitalize", "off");
  input.setAttribute("aria-label", "Search APIs");
  const list = h("div", "picker");
  list.tabIndex = -1;

  const row = (view: ProviderView, query: string) => {
    const node = providerRow(view, view.hasKey ? "Replace key" : "", () => {
      if (!run) return;
      run.id = view.id;
      run.steps[1].content.replaceWith((run.steps[1].content = keyForm(view)));
      go(2);
    });
    node.querySelector(".row-name")!.replaceChildren(...marked(view.displayName, query));
    return node;
  };
  const rows = () => [...list.querySelectorAll<HTMLElement>(".row")];
  const fill = () => {
    const query = input.value.trim();
    if (query) {
      const { keyed, others } = find(views.values(), query);
      const best = [...keyed, ...others].sort((a, b) => b.score - a.score).map((m) => row(m.view, query));
      best[0]?.classList.add("active");
      sync(list, best.length ? best : [h("p", "fine", `No provider matches "${query}". Mr. Usage can read ${views.size} so far.`)]);
    } else {
      sync(
        list,
        CATEGORIES.flatMap(({ id, label }) => {
          const members = [...views.values()].filter((v) => v.category === id);
          return members.length ? [h("h4", "", label), ...members.map((v) => row(v, ""))] : [];
        }),
      );
    }
    list.scrollTop = 0;
  };
  input.addEventListener("input", fill);
  input.addEventListener("keydown", (ev) => {
    if (ev.isComposing) return;
    const all = rows();
    const at = all.findIndex((node) => node.classList.contains("active"));
    if (ev.key === "Enter") {
      ev.preventDefault();
      if (input.value.trim() || at >= 0) all[at]?.click();
      return;
    }
    const step = ev.key === "ArrowDown" ? 1 : ev.key === "ArrowUp" ? -1 : 0;
    if (!step || !all.length) return;
    ev.preventDefault();
    const next = all[Math.max(0, Math.min(all.length - 1, at + step))]!;
    all[at]?.classList.remove("active");
    next.classList.add("active");
    next.scrollIntoView({ block: "nearest" });
    say(next.querySelector(".row-name")?.textContent ?? "");
  });
  fill();
  return [h("label", "search-field", icon("search"), input), list];
}

/* ---------- step 2 ---------- */

function keyForm(view: ProviderView, problem = ""): HTMLElement {
  const key = h("input");
  key.id = "add-key";
  key.type = "password";
  key.autocomplete = "off";
  key.spellcheck = false;
  key.setAttribute("autocapitalize", "off");
  const keyLabel = h("label", "", "API key");
  keyLabel.htmlFor = key.id;
  const where = h("p", "", `It goes straight to ${storeName()}. This window never shows it again.`);
  where.id = "add-where";

  const field = view.configField;
  const config = h("input");
  config.id = "add-config";
  config.type = "text";
  config.autocomplete = "off";
  config.spellcheck = false;
  config.setAttribute("autocapitalize", "off");
  let configField: HTMLElement | null = null;
  if (field) {
    const label = h("label", "", field.label);
    label.htmlFor = config.id;
    config.placeholder = field.placeholder;
    config.value = view.config ?? "";
    const hint = h("p", "", field.hint);
    hint.id = "add-config-hint";
    config.setAttribute("aria-describedby", hint.id);
    configField = h("div", "field", label, config, hint);
    if (view.hasKey) where.append(" Leave it empty to keep the saved key.");
  }

  const error = h("p", "problem", problem);
  error.id = "add-error";
  error.setAttribute("role", "alert");
  const save = button(view.hasKey ? "Replace key" : "Save key", "gold", null);
  save.type = "submit";
  save.id = "add-save";
  // Which kind of key to make belongs here, before one is pasted.
  // Every provider gets the advice to make a key of its own.
  const advice = "Whoever has a key can use it, so make a separate one just for Mr. Usage if you can.";
  // Not where the note says it already, or that there is no key to use.
  const own = /just for Mr\. Usage|^Not available/.test(view.note ?? "");
  const note = h("p", "key-note", own ? view.note! : view.note ? `${advice} ${view.note}` : advice);
  note.id = "add-note";
  key.setAttribute("aria-describedby", "add-error add-note add-where");
  const form = h(
    "form",
    "step-content",
    note,
    h("div", "field", keyLabel, key, where),
    configField,
    error,
    save,
    h("p", "fine", "The only address this key is sent to:"),
    h("span", "address", view.endpoint),
    h("p", "fine", "The docs page this was checked against:"),
    h("span", "address", view.docsUrl.replace(/^https?:\/\//, "")),
  );
  form.noValidate = true;
  form.addEventListener("submit", (ev) => {
    ev.preventDefault();
    if (save.disabled) return;
    const typed = key.value;
    // Out of the page before anything else happens.
    key.value = "";
    const wanted = field ? config.value.trim() || null : null;
    const configChanged = field !== null && wanted !== view.config;
    if (!typed.trim() && !(view.hasKey && configChanged)) {
      error.textContent = "Paste a key first.";
      key.setAttribute("aria-invalid", "true");
      key.focus();
      return;
    }
    save.disabled = true;
    // Another provider now would get this one's answer.
    const change = run?.change;
    if (change) change.disabled = true;
    error.textContent = "";
    void submit(view, typed, configChanged ? { value: wanted } : null).then((failure) => {
      save.disabled = false;
      if (change) change.disabled = false;
      if (!failure) return;
      if (!form.isConnected || !sheet.open) {
        announce(`${view.displayName}: ${failure}`);
        return;
      }
      error.textContent = failure;
      (key.isConnected ? key : config).focus();
    });
  });
  return form;
}

/** The change is in, and only the settings file could not be written. */
const unsaved = (why: string): boolean => why.startsWith("Applied for this session");

/** Save what was typed. Returns the reason in words when something could not be saved. */
async function submit(view: ProviderView, key: string, config: { value: string | null } | null): Promise<string> {
  const mine = run;
  const showing = () => run === mine && sheet.open;
  let warning = "";
  if (config) {
    try {
      await apply(await setProviderConfig(view.id, config.value));
    } catch (err) {
      warning = errorText(err);
      // The key is not sent with an identifier that was refused.
      if (key.trim() && !unsaved(warning)) return `${warning} Paste the key again once that is fixed.`;
    }
  }
  if (!key.trim()) {
    if (warning) return warning;
    if (showing()) await closeSheet(sheet);
    if (views.get(view.id)?.hasKey) tell(cardOf(view.id), `Saved the ${view.configField?.label ?? "setting"}.`);
    return "";
  }
  let saved: ProviderView;
  const since = Date.now();
  try {
    saved = await saveKey(view.id, key);
  } catch (err) {
    warning = errorText(err);
    // The key went in, and only the settings file refused.
    const now = unsaved(warning) ? (await listProviders().catch(() => [])).find((v) => v.id === view.id) : null;
    if (!now?.hasKey) return warning;
    saved = now;
  }
  // A new key goes on Pinned. A replaced one stays where the user put it.
  if (!view.hasKey && !ui.pinned.includes(view.id)) pin(view.id);
  await apply(saved);
  if (showing() && mine) {
    mine.at = 3;
    mine.warning = warning;
    waitForReading(mine, saved, since);
    paint();
    mine.steps[2].title.tabIndex = -1;
    mine.steps[2].title.focus({ preventScroll: true });
    mine.steps[2].node.scrollIntoView({ block: "nearest" });
  }
  say("Key saved. Running the first check.");
  return "";
}

/* ---------- step 3 ---------- */

function waitForReading(mine: Run, view: ProviderView, since: number): void {
  const gauge = makeGauge();
  const content = mine.steps[2].content;
  content.replaceChildren(h("p", "plain", `Asking ${view.displayName}`), gauge.node, h("p", "fine", "This takes a few seconds. You can close this and it carries on."));
  const watch = window.setInterval(() => {
    const now = views.get(view.id);
    if (run !== mine || !sheet.open || !now?.hasKey) {
      window.clearInterval(watch);
      return;
    }
    const fresh = now.latest !== null && now.latest.takenAtMs >= since;
    if (!fresh && !now.error) {
      // Runs again and again until there is an answer, and never when motion is reduced.
      if (!gauge.node.getAnimations({ subtree: true }).length) gauge.sweep();
      return;
    }
    window.clearInterval(watch);
    if (now.error && !fresh) failed(mine, now, trouble(now), now.error.kind === "unauthorized");
    else landed(mine, now);
  }, 200);
}

/** A refused key goes back to the key step. Anything else keeps the key, because the app tries again by itself. */
function failed(mine: Run, view: ProviderView, message: string, refused: boolean): void {
  if (refused) {
    mine.steps[1].content.replaceWith((mine.steps[1].content = keyForm(view, `${message} Paste it again.`)));
    go(2);
    return;
  }
  const strip = h("div", "error-strip", icon("failed"), h("p", "", message));
  strip.setAttribute("role", "alert");
  mine.steps[2].content.replaceChildren(strip, h("p", "fine", view.error?.kind === "unsupported" ? "The key is saved. It is checked again once you change it or its settings." : "The key is saved, and Mr. Usage keeps trying."), endButtons(view));
  fadeIn(strip);
  mine.finished = true;
}

function endButtons(view: ProviderView): HTMLElement {
  const finish = button("Done", "gold", () => {
    void closeSheet(sheet).then(() => jumpTo(view.id));
  });
  const again = button("Add another", "", () => {
    start(null);
    focusStep();
  });
  queueMicrotask(() => finish.focus({ preventScroll: true }));
  return h("div", "", ...(run?.warning ? [h("p", "problem", run.warning)] : []), h("div", "actions", finish, again));
}

function landed(mine: Run, view: ProviderView): void {
  const reading = read(view);
  const ring = svg("circle", { class: "ring", cx: 26, cy: 26, r: 22, pathLength: 1, "stroke-dasharray": 1, transform: "rotate(-90 26 26)" });
  const tick = svg("path", { class: "tick", d: "M16 27l7 7 13-15", pathLength: 1, "stroke-dasharray": 1 });
  const words = h("div", "", h("p", "plain", ui.pinned.includes(view.id) ? `${view.displayName} is on Pinned` : `${view.displayName} is set up`));
  const content: HTMLElement[] = [h("div", "landed", svg("svg", { class: "tick-ring", viewBox: "0 0 52 52", "aria-hidden": "true" }, svg("circle", { cx: 26, cy: 26, r: 22 }), ring, tick), words)];
  const gauge = makeGauge();
  let said = `${view.displayName} is set up`;
  if (reading.value !== null) {
    const text = amount(view, reading.value);
    content.push(h("p", "figure", h("span", "value", text), h("span", "of", reading.of)));
    said = `${view.displayName}: ${text} ${reading.of}`;
  }
  const step = mine.steps[2];
  step.content.replaceChildren(...content, ...(reading.fraction !== null ? [gauge.node] : []), endButtons(view));
  if (reading.fraction !== null) gauge.set(reading.fraction, 300);
  const drawn = [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }];
  play(ring, drawn, { duration: 400 });
  play(tick, drawn, { duration: 260, delay: 400 });
  fadeIn(words, { duration: 260, delay: 600 });
  mine.finished = true;
  paint();
  say(said);
}

/* ---------- the three steps ---------- */

function go(at: Run["at"]): void {
  if (!run) return;
  run.at = at;
  paint();
  focusStep();
}

function focusStep(): void {
  if (!run) return;
  run.steps[run.at - 1]?.node.scrollIntoView({ block: "nearest" });
  if (run.at === 3) return;
  const field = document.getElementById(run.at === 1 ? "add-search" : "add-key");
  field?.focus({ preventScroll: true });
  const show = () => {
    if (field === document.activeElement) field?.scrollIntoView({ block: "nearest" });
  };
  show();
  // The step is still opening, so in a low window the field is not where it ends up yet.
  field?.closest(".step-body")?.addEventListener("transitionend", show, { once: true });
}

function paint(): void {
  if (!run) return;
  const { at, steps, change, finished } = run;
  const view = chosen(run);
  steps.forEach((step, i) => {
    const n = i + 1;
    const state = at > n ? "done" : at === n ? "on" : "wait";
    step.node.classList.remove("on", "done", "wait");
    step.node.classList.add(state);
    if (n === 3 && finished) step.node.classList.add("done");
    if (state === "on") step.node.setAttribute("aria-current", "step");
    else step.node.removeAttribute("aria-current");
    const ticked = state === "done" || (n === 3 && finished);
    if (step.state === state && !(ticked && step.number.textContent === String(n))) return;
    const before = step.state;
    step.state = state;
    step.number.replaceChildren(ticked ? icon("done") : String(n));
    if (ticked) {
      step.number.append(h("span", "sr", "Done"));
      if (before) pop(step.number);
    }
  });
  steps[0].title.textContent = at > 1 && view ? view.displayName : "Pick a provider";
  change.hidden = at !== 2;
  steps[1].title.textContent = at > 2 ? "Key saved" : view?.hasKey ? "Paste the new key" : "Paste the key";
}

