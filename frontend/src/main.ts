// Mr. Usage frontend. Text from vendors is inserted as text nodes only.
import "./styles.css";
import { openAdd } from "./add";
import { refreshAll, refreshCard } from "./cards";
import { $, button, h } from "./dom";
import { dragging } from "./drag";
import { apply, checkAllButton, render, setView } from "./home";
import { icon, logo } from "./icons";
import { errorText, getSettings, listProviders, onUpdate, type SettingsView } from "./ipc";
import { focusSearch, initSearch } from "./search";
import { slideThumb } from "./segment";
import { openSettings, setTheme } from "./settings";
import { closing, initSheets } from "./sheet";
import { keyed, mac, shortcut, ui, views } from "./state";
import { openTour } from "./tour";

const TABS = ["pinned", "all"] as const;

/** How long the credential store may take before the window says what it is waiting for. */
const STORE_SLOW = 4000;

let ready = false;
let listening = false;

function initHeader(): void {
  $("brand").prepend(logo());
  const add = $<HTMLButtonElement>("open-add");
  const settings = $<HTMLButtonElement>("open-settings");
  add.append(icon("add"));
  settings.append(icon("settings"));
  add.addEventListener("click", () => openAdd(add));
  settings.addEventListener("click", () => openSettings(settings));

  for (const view of TABS) {
    const tab = $(`tab-${view}`);
    tab.addEventListener("click", () => setView(view));
    tab.addEventListener("keydown", (ev) => {
      if (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight") return;
      ev.preventDefault();
      const other = view === "all" ? "pinned" : "all";
      setView(other);
      $(`tab-${other}`).focus();
    });
  }

  const label = (id: string, key: string, name: string) => {
    $(id).title = `${name} (${shortcut(key)})`;
    $(id).setAttribute("aria-keyshortcuts", `${mac ? "Meta" : "Control"}+${key}`);
  };
  label("open-add", "N", "Add a provider");
  label("open-settings", ",", "Settings");
  label("tab-pinned", "1", "Pinned");
  label("tab-all", "2", "All APIs");
  $("search-key").textContent = shortcut("F");
  $("search").setAttribute("aria-keyshortcuts", `${mac ? "Meta" : "Control"}+F /`);

  const bar = $("bar");
  addEventListener("scroll", () => bar.classList.toggle("stuck", scrollY > 4), { passive: true });
}

function onKey(ev: KeyboardEvent): void {
  // The web view's own reload would empty the window for a moment.
  if (ev.key === "F5" || ((ev.ctrlKey || ev.metaKey) && ev.code === "KeyR")) ev.preventDefault();
  if (!ready || dragging() || ev.altKey || ev.shiftKey || ev.isComposing) return;
  if (ev.key === "F5") {
    if (keyed().length && !document.querySelector("dialog[open]")) void refreshAll(checkAllButton);
    return;
  }
  const command = mac ? ev.metaKey && !ev.ctrlKey : ev.ctrlKey && !ev.metaKey;
  const sheet = document.querySelector<HTMLDialogElement>("dialog[open]");
  const sheetOpen = sheet !== null;
  if (!command) {
    const typing = ev.target instanceof HTMLInputElement;
    if (ev.key === "/" && !typing && !sheetOpen && !ev.ctrlKey && !ev.metaKey) {
      ev.preventDefault();
      focusSearch();
    }
    return;
  }
  // The digit keys by their place, since some layouts need Shift for a digit.
  const key = /^(Digit|Numpad)[12]$/.test(ev.code) ? ev.code.slice(-1) : ev.key.toLowerCase();
  const actions: Record<string, () => void> = {
    n: () => openAdd($("open-add")),
    ",": () => openSettings($("open-settings")),
    "1": () => setView("pinned"),
    "2": () => setView("all"),
    f: focusSearch,
    k: focusSearch,
    r: () => {
      const id = document.activeElement?.closest<HTMLElement>(".card[data-id]")?.dataset.id;
      if (id) void refreshCard(id);
      else if (keyed().length) void refreshAll(checkAllButton);
    },
  };
  const action = actions[key];
  if (!action) return;
  // Also with a sheet open, so the web view never reloads or opens a find bar of its own.
  ev.preventDefault();
  if (!sheet) action();
  // Pressed right after leaving a sheet, it waits for the sheet to be gone.
  else void closing(sheet)?.then(() => document.querySelector("dialog[open]") || action());
}

/** Ends the pause below early. */
let nudge = () => undefined as void;
const pause = (ms: number) =>
  new Promise<void>((resolve) => {
    nudge = resolve;
    window.setTimeout(resolve, ms);
  });

/** Wait until the credential store has said which keys exist, and show them. */
async function settle({ settings, keysKnown }: SettingsView): Promise<void> {
  const show = () => {
    render(true);
    slideThumb($("tabs"), $(`tab-${ui.view}`), false);
  };
  // With no provider in use nobody is expecting a key, so the window opens at once.
  if (settings.enabled.length && !keysKnown) {
    const slow = window.setTimeout(() => {
      ui.storeSlow = true;
      if (!keyed().length) show();
    }, STORE_SLOW);
    while (!(await getSettings()).keysKnown) await pause(ui.storeSlow ? 1000 : 50);
    clearTimeout(slow);
  }
  // Their events may still be on the way.
  await Promise.all((await listProviders()).filter((view) => view.hasKey && !views.get(view.id)?.hasKey).map(apply));
  ui.loading = false;
  // Nothing to list yet, so the window opens on how to begin.
  if (!keyed().length) ui.view = "pinned";
  show();
  // Nobody has used this copy before. A moment later, because keys from a
  // lost settings file come in only once the store has answered.
  if (!ui.tourSeen && !settings.enabled.length)
    window.setTimeout(() => {
      const start = document.querySelector<HTMLElement>(".first-words .gold");
      // Not over something the user has already opened.
      if (start?.checkVisibility() && !keyed().length && !document.querySelector("dialog[open]")) openTour(start);
    }, 700);
}

async function start(): Promise<void> {
  if (!listening) {
    await onUpdate((view) => {
      void apply(view);
      nudge();
    });
    listening = true;
  }
  const opened = await getSettings();
  const { settings, storeLabel } = opened;
  setTheme(settings.theme);
  ui.store = storeLabel;
  ui.interval = settings.pollIntervalSecs;
  ui.alerts = settings.alerts;
  ui.view = settings.view;
  ui.tourSeen = settings.tourSeen;
  ui.pinned = settings.pinned;
  ui.collapsed = settings.collapsed;
  $("footer").textContent = `Keys are in ${storeLabel} under "mr-usage".`;
  for (const view of await listProviders()) if (!views.has(view.id)) views.set(view.id, view);
  for (const view of keyed()) void apply(view);
  $<HTMLInputElement>("search").placeholder = `Find any of ${views.size} providers`;
  ready = true;
  await settle(opened);
}

function failed(err: unknown): void {
  const problem = h(
    "div",
    "none",
    h("h2", "", "Mr. Usage couldn’t start"),
    h("p", "", errorText(err)),
    h("p", "", "Your keys are safe. They are kept apart from the app’s own files."),
    button("Try again", "gold", () => {
      document.body.removeAttribute("data-failed");
      start().catch(failed);
    }, "refresh"),
  );
  problem.setAttribute("role", "alert");
  document.body.setAttribute("data-failed", "");
  $("view").replaceChildren(problem);
}

setTheme("system");
initHeader();
initSearch();
initSheets();
addEventListener("keydown", onKey);
// The web view's own menu has Back and Reload on it. Text fields and selected text keep theirs.
addEventListener("contextmenu", (ev) => {
  if (!(ev.target instanceof HTMLInputElement) && !getSelection()?.toString()) ev.preventDefault();
});
start().catch(failed);
