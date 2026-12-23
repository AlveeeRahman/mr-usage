// The Settings sheet.
import { $, button, h, isBusy, say, setBusy, setLabel } from "./dom";
import { apply } from "./home";
import { icon, type IconName } from "./icons";
import { checkForUpdates, errorText, forgetAllKeys, listProviders, updateSettings, wipeNow, type Alerts, type Theme } from "./ipc";
import { calm, EASE, fadeIn, play } from "./motion";
import { unpin } from "./pins";
import { interval } from "./reading";
import { segment, type Option } from "./segment";
import { openSheet, sheetTop } from "./sheet";
import { keyed, storeName, ui, views } from "./state";
import { openTour } from "./tour";

const sheet = $<HTMLDialogElement>("settings");

const INTERVALS: Option<number>[] = [
  { value: 60, label: "1 min", spoken: "1 minute" },
  { value: 300, label: "5 min", spoken: "5 minutes" },
  { value: 900, label: "15 min", spoken: "15 minutes" },
  { value: 1800, label: "30 min", spoken: "30 minutes" },
  { value: 3600, label: "1 h", spoken: "1 hour" },
];
const THEMES: Option<Theme>[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];
const ALERTS: Option<Alerts>[] = [
  { value: "off", label: "Never" },
  { value: "low", label: "When low" },
  { value: "critical", label: "Nearly out" },
];

export function openSettings(by: HTMLElement): void {
  build();
  openSheet(sheet, by);
  $("settings-title").focus({ preventScroll: true });
}

const box = (title: string, ...content: Node[]) => h("section", "card", h("h3", "", title), ...content);
const text = (words: string) => h("p", "", words);

function build(): void {
  // A place for each choice to report that it could not be written to the file.
  const saver = () => {
    const problem = h("p", "problem");
    problem.setAttribute("role", "alert");
    const save = (change: () => void) => {
      change();
      updateSettings(ui.interval, ui.theme, ui.alerts)
        .then(() => problem.replaceChildren())
        .catch((err: unknown) => problem.replaceChildren(errorText(err)));
    };
    return { problem, save };
  };
  const checks = saver();
  const theme = saver();
  const alerts = saver();
  const custom = !INTERVALS.some((o) => o.value === ui.interval);

  sheet.replaceChildren(
    h(
      "div",
      "sheet-in",
      ...sheetTop(sheet, "Settings", "settings-title"),
      h(
        "div",
        "settings",
        box(
          "Check every",
          segment("Check every", INTERVALS, ui.interval, (value) => checks.save(() => (ui.interval = value))),
          text(`${custom ? `Now every ${interval(ui.interval)}. ` : ""}Some providers allow fewer checks. Their cards show the real interval.`),
          checks.problem,
        ),
        box(
          "Theme",
          segment("Theme", THEMES, ui.theme, (value, by) => {
            setTheme(value, by);
            theme.save(() => (ui.theme = value));
          }),
          text("Dark uses true black, so it stays dark on an OLED screen."),
          theme.problem,
        ),
        box(
          "Notify me",
          segment("Notify me", ALERTS, ui.alerts, (value) => alerts.save(() => (ui.alerts = value))),
          text("You get one when a provider crosses the line. A balance can tell you again when half of the rest is gone, and once it is empty."),
          alerts.problem,
        ),
        box("History", text("Today's readings stay in memory. They are wiped at midnight and when you quit."), wipeHistory()),
        box("Updates", text("Asks GitHub once, only when you press this. Nothing is downloaded."), updates()),
        box("Keys", text(`Your keys are in ${ui.store} under "mr-usage". Mr. Usage never writes them to its own files.`), removeAll()),
        box("Tour", text("Find an API, make a safe key, paste it, and what to do if one leaks."), h("div", "actions", button("Take the tour", "", (by) => openTour(by)))),
      ),
    ),
  );
}

/* ---------- a button that asks before it acts ---------- */

interface Question {
  id: string;
  label: string;
  className: string;
  ask(): { question: string; detail?: string; yes: string; no: string };
  /** Returns the line to show afterwards. A thrown error is shown as it is. */
  act(): Promise<string>;
  available?(): boolean;
}

function asks(q: Question): HTMLElement {
  const slot = h("div", "actions");
  const rest = (): HTMLButtonElement => {
    const open = button(q.label, q.className, question);
    open.id = q.id;
    open.disabled = q.available ? !q.available() : false;
    slot.replaceChildren(open);
    return open;
  };
  const question = () => {
    const words = q.ask();
    const no = button(words.no, "", () => rest().focus());
    const yes = button(words.yes, "danger", () => {
      if (isBusy(yes)) return;
      setBusy(yes, true);
      no.disabled = true;
      void q
        .act()
        .then((line) => ({ line, className: "fine full" }))
        .catch((err: unknown) => ({ line: errorText(err), className: "problem full" }))
        .then(({ line, className }) => {
          const open = rest();
          slot.append(h("p", className, line));
          say(line);
          (open.disabled ? $("settings-title") : open).focus({ preventScroll: true });
        });
    });
    slot.replaceChildren(h("p", "ask", words.question), ...(words.detail ? [h("p", "fine full", words.detail)] : []), yes, no);
    // The safe answer has the focus, so Enter by habit changes nothing.
    no.focus();
  };
  rest();
  return slot;
}

function wipeHistory(): HTMLElement {
  return asks({
    id: "wipe-history",
    label: "Wipe today's history",
    className: "",
    ask: () => ({ question: "Wipe today's history?", yes: "Wipe it", no: "Keep it" }),
    act: async () => {
      await wipeNow();
      return "History wiped.";
    },
  });
}

function removeAll(): HTMLElement {
  return asks({
    id: "remove-keys",
    label: "Remove all keys",
    className: "quiet danger-text",
    available: () => keyed().length > 0,
    ask: () => {
      const count = keyed().length;
      return {
        question: count === 1 ? `Remove the only key from ${storeName()}?` : `Remove all ${count} keys from ${storeName()}?`,
        detail: "Do this before you uninstall or hand over this computer. The keys keep working with each provider, and you would paste them again to use them here.",
        yes: count === 1 ? "Remove 1 key" : `Remove ${count} keys`,
        no: "Keep them",
      };
    },
    act: async () => {
      const had = keyed().map((v) => v.id);
      try {
        await forgetAllKeys();
      } finally {
        // Some keys may be gone even when others stayed.
        await Promise.all((await listProviders()).filter((v) => had.includes(v.id)).map(apply));
        unpin(had.filter((id) => !views.get(id)?.hasKey));
      }
      return `Removed. ${storeName().replace(/^the /, "The ")} holds no Mr. Usage keys now.`;
    },
  });
}

/* ---------- updates ---------- */

function updates(): HTMLElement {
  const answer = h("div", "answer-box");
  const show = (kind: "ok" | "new" | "error", sign: IconName, title: string, words: string, more?: HTMLElement) => {
    answer.className = `answer-box ${kind}`;
    answer.replaceChildren(h("span", "answer-icon", icon(sign)), h("div", "", h("b", "", title), h("p", "", words), more));
    fadeIn(answer);
    say(`${title}. ${words}`);
  };
  const check = button(
    "Check for updates",
    "",
    async () => {
      if (isBusy(check)) return;
      setBusy(check, true);
      setLabel(check, "Checking GitHub");
      answer.className = "answer-box";
      answer.replaceChildren();
      say("Checking GitHub");
      try {
        const found = await checkForUpdates();
        if (found.updateAvailable) {
          show("new", "newVersion", `Version ${found.latest} is out`, `You have ${found.current}. Get the new one from this page:`, releasesPage(found.releasesPage));
        } else show("ok", "done", "You have the newest version", `This is ${found.current}.`);
      } catch (err) {
        const why = errorText(err);
        show("error", "failed", "The check didn’t finish", why.startsWith("Network error") ? "Couldn’t reach GitHub. Check your internet connection." : why);
      }
      setBusy(check, false);
      setLabel(check, "Check again");
    },
    "refresh",
  );
  check.id = "check-updates";
  return h("div", "updates", answer, h("div", "actions", check));
}

/** The window opens no links, so the address is there to select or copy. */
function releasesPage(url: string): HTMLElement {
  const address = h("span", "address", url.replace(/^https:\/\//, ""));
  const copy = button("Copy address", "", () => {
    navigator.clipboard.writeText(url).then(
      () => {
        setLabel(copy, "Copied");
        say("Address copied");
      },
      () => {
        getSelection()?.selectAllChildren(address);
        setLabel(copy, "Selected, now copy it");
      },
    );
  });
  return h("div", "", address, copy);
}

/* ---------- theme ---------- */

const root = document.documentElement;
const systemDark = matchMedia("(prefers-color-scheme: dark)");

/** WebKitGTK 2.52 crashes the whole app on a view transition when there is no graphics acceleration, so Linux fades instead. */
const canReveal = "startViewTransition" in document && !navigator.userAgent.includes("Linux");

/** `by` is the button pressed. The new theme opens from there as a circle. */
export function setTheme(theme: Theme, by?: HTMLElement): void {
  ui.theme = theme;
  const next = theme === "dark" || (theme === "system" && systemDark.matches) ? "dark" : "light";
  const now = root.dataset.theme;
  const change = () => {
    root.dataset.theme = next;
  };
  if (next === now || !by || calm()) {
    change();
    return;
  }
  if (!canReveal) {
    const veil = h("div", "veil");
    const before = getComputedStyle(root).backgroundColor;
    sheet.append(veil);
    change();
    const fade = play(veil, [{ backgroundColor: before, opacity: 1 }, { backgroundColor: before, opacity: 0 }], { duration: 320, easing: "ease-out" });
    const drop = () => veil.remove();
    if (fade) fade.finished.then(drop, drop);
    else drop();
    return;
  }
  const box = by.getBoundingClientRect();
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  const radius = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
  document
    .startViewTransition(change)
    .ready.then(() =>
      root.animate({ clipPath: [`circle(0 at ${x}px ${y}px)`, `circle(${radius}px at ${x}px ${y}px)`] }, { duration: 700, easing: EASE.grow, pseudoElement: "::view-transition-new(root)" }),
    )
    .catch(() => undefined);
}

systemDark.addEventListener("change", () => {
  if (ui.theme === "system") setTheme("system");
});
