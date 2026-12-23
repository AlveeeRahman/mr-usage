// Four short steps for somebody new. It opens once by itself, and again from
// the first screen and from Settings.
import { openAdd } from "./add";
import { $, button, h, say, setLabel } from "./dom";
import { EXAMPLE, exampleReading } from "./example";
import { makeGauge } from "./gauge";
import { icon } from "./icons";
import { calm, EASE, fadeIn, play } from "./motion";
import { closeSheet, openSheet } from "./sheet";
import { keyed, mac, saveLayout, storeName, ui } from "./state";

const sheet = $<HTMLDialogElement>("tour");

interface Page {
  title: string;
  words(): string;
  /** Left out where there is no room for the picture, */
  more?: string;
  /** and this said instead. */
  unseen?: string;
  fine?: string;
  /** What the step shows, and the motion it arrives with. */
  picture(): { node: HTMLElement; arrive(): void };
}

const row = (name: HTMLElement, line: string, start: Node | null, end: Node | null): HTMLElement => h("li", "", start, h("div", "", name, h("p", "", line)), end);

const find: Page = {
  title: "Find your API",
  words: () => `Press ${mac ? "⌘F" : "Ctrl+F"} and type its name. A nickname works too, and so do most small typos.`,
  picture() {
    const word = "elevnlab";
    const typed = h("span", "", word);
    const hint = h("p", "fine", "Closest match");
    const found = h(
      "div",
      "tour-found",
      h("span", "match-icon", icon("add", "sign")),
      h("span", "match-name", h("span", "", "ElevenLabs"), h("span", "match-line", "Speech and media")),
      h("span", "row-action", "Add key", icon("go")),
    );
    return {
      node: h("div", "card tour-card", h("div", "tour-field", icon("search"), typed, h("i", "tour-caret")), h("div", "", hint, found)),
      arrive() {
        if (calm()) return;
        typed.textContent = "";
        for (let i = 1; i <= word.length; i++) window.setTimeout(() => (typed.textContent = word.slice(0, i)), 350 + i * 70);
        fadeIn(hint, { duration: 220, delay: 1050 });
        fadeIn(found, { duration: 320, delay: 1100 }, "translateY(8px)");
      },
    };
  },
};

const safeKey: Page = {
  title: "Make a safe key",
  words: () => "On the provider’s own site, make a new key just for Mr. Usage, if it lets you have more than one.",
  more: "Any note about that provider’s keys shows before you paste.",
  unseen: "Read-only and capped where you can.",
  picture() {
    const rows = [
      ["Only for Mr. Usage", "Don’t use this key anywhere else"],
      ["Read-only", "Where the provider offers it"],
      ["A spending cap", "Where the provider has one"],
    ].map(([name, line]) => row(h("b", "", name), line!, h("span", "tour-tick", icon("done")), null));
    return {
      node: h("div", "card tour-card", h("h3", "", "Your new key"), h("ul", "tour-list", ...rows)),
      arrive() {
        rows.forEach((el, i) => {
          fadeIn(el, { duration: 320, delay: 200 + i * 160 }, "translateX(-8px)");
          play(el.firstElementChild!, [{ transform: "scale(0.6)" }, { transform: "none" }], { duration: 420, delay: 260 + i * 160, easing: EASE.spring });
        });
      },
    };
  },
};

const paste: Page = {
  title: "Paste it and see what’s left",
  words: () => `The key goes straight to ${storeName()}. The first reading usually takes a few seconds.`,
  picture() {
    const { parts, gauge } = exampleReading();
    const dots = h("span", "tour-dots", "•".repeat(16));
    const reading = h("div", "", ...parts);
    return {
      node: h("div", "card tour-card", h("span", "example-tag", "Example"), h("h3", "", EXAMPLE.name), h("div", "tour-field", dots), reading),
      arrive() {
        fadeIn(dots, { duration: 200, delay: 260 });
        fadeIn(reading, { duration: 360, delay: 620 }, "translateY(8px)");
        gauge.set(EXAMPLE.fraction, 700);
      },
    };
  },
};

const leaked: Page = {
  title: "If a key leaks, delete it",
  words: () => "Delete it on the provider’s own site and make a new one. When only Mr. Usage uses that key, nothing else you run stops.",
  fine: "Forget key in Mr. Usage only takes a key off this computer.",
  picture() {
    const name = h("b", "struck", "Mr. Usage");
    const deleted = h("span", "tour-state gone", "Deleted");
    const works = h("span", "tour-state", "Still works");
    return {
      node: h(
        "div",
        "card tour-card",
        h("h3", "", "Your keys, on the provider’s site"),
        h("ul", "tour-list", row(name, "The key you pasted here", null, deleted), row(h("b", "", "Your website"), "A key of its own", null, works)),
      ),
      arrive() {
        play(name, [{ backgroundSize: "0 2px" }, { backgroundSize: "100% 2px" }], { duration: 450, delay: 420 });
        fadeIn(deleted, { duration: 260, delay: 520 });
        fadeIn(works, { duration: 260, delay: 820 });
      },
    };
  },
};

const ALL: readonly Page[] = [find, safeKey, paste, leaked];
/** For somebody whose keys are in already. */
const SAFETY: readonly Page[] = [safeKey, leaked];

const isNew = (): boolean => keyed().length === 0;

/** Kept in the settings file, so the tour does not open by itself again. */
function seen(): void {
  saferKeys.remove();
  if (ui.tourSeen) return;
  ui.tourSeen = true;
  saveLayout();
}

export function openTour(by: HTMLElement, pages: readonly Page[] = ALL): void {
  seen();
  let at = 0;
  const count = h("p", "tour-count");
  const progress = makeGauge();
  const skip = button("Skip", "", () => void closeSheet(sheet));
  const picture = h("div", "tour-picture");
  const title = h("h2");
  title.id = "tour-title";
  title.tabIndex = -1;
  const words = h("p", "tour-text");
  words.id = "tour-text";
  const fine = h("p", "fine tour-fine");
  const back = button("Back", "", () => go(at - 1));
  const next = button("Next", "gold", () => {
    if (at < pages.length - 1) go(at + 1);
    else void finish();
  });
  const live = h("p", "sr dialog-live");
  live.setAttribute("role", "status");

  // A second press while the tour closes would open the next screen twice.
  let finished = false;
  const finish = async () => {
    if (finished) return;
    finished = true;
    const add = isNew();
    const settings = $<HTMLDialogElement>("settings");
    const under = settings.open;
    await closeSheet(sheet);
    if (!add) return;
    // Settings would stay under the add screen.
    if (under) await closeSheet(settings);
    // A shortcut may have opened something in the meantime.
    if (!document.querySelector("dialog[open]")) openAdd($("open-add"));
  };

  const show = (from: string) => {
    const page = pages[at]!;
    const last = at === pages.length - 1;
    const { node, arrive } = page.picture();
    count.textContent = `Step ${at + 1} of ${pages.length}`;
    progress.set((at + 1) / pages.length);
    title.textContent = page.title;
    words.replaceChildren(page.words(), ...(page.more ? [h("span", "tour-more", ` ${page.more}`)] : []), ...(page.unseen ? [h("span", "tour-unseen", ` ${page.unseen}`)] : []));
    fine.textContent = page.fine ?? "";
    picture.replaceChildren(node);
    setLabel(skip, last ? "Close" : "Skip");
    back.hidden = at === 0;
    setLabel(next, last ? (isNew() ? "Add your first key" : "Done") : "Next");
    [node, title, words, fine].forEach((el, i) => fadeIn(el, { duration: 340, delay: i * 45 }, from));
    arrive();
  };
  const go = (to: number) => {
    const from = `translateX(${to < at ? -18 : 18}px)`;
    at = to;
    show(from);
    sheet.scrollTop = 0;
    // Read out from the top of the new step.
    title.focus({ preventScroll: true });
    say(count.textContent!);
  };

  sheet.replaceChildren(
    live,
    h("div", "tour-in", h("div", "tour-top", count, progress.node, skip), h("div", "tour-main", h("div", "tour-words", title, words, fine), picture), h("div", "tour-foot", back, next)),
  );
  show("translateY(8px)");
  openSheet(sheet, by);
  next.focus({ preventScroll: true });
}

/** Offered once to somebody who had keys before there was a tour. */
export const saferKeys = h(
  "section",
  "card tour-line",
  h("div", "", h("h3", "", "Make your keys safer"), h("p", "", "Two short steps: a key only for Mr. Usage, and what to do if one leaks.")),
  h(
    "div",
    "actions",
    button("Show me", "gold", () => openTour($("open-settings"), SAFETY)),
    button("Not now", "", () => {
      seen();
      $("view").focus({ preventScroll: true });
    }),
  ),
);
