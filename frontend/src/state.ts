// What the window knows, and the few lines every screen shares.
import { updateLayout, type Alerts, type Category, type ProviderView, type Theme, type View } from "./ipc";

export const views = new Map<string, ProviderView>();
/** The last four characters of each saved key, as the credential store gives them. */
export const hints = new Map<string, string>();

export const ui = {
  view: "all" as View,
  pinned: [] as string[],
  /** Written by earlier versions, which opened every card. Kept in the file, not used. */
  collapsed: [] as string[],
  /** Cards showing their details. Every start begins with all of them folded. */
  open: new Set<string>(),
  /** Cards asking whether to forget their key. */
  asking: new Set<string>(),
  category: "all" as Category | "all",
  interval: 300,
  theme: "system" as Theme,
  alerts: "off" as Alerts,
  /** The tour has opened once, or somebody with keys has answered its card. */
  tourSeen: true,
  /** The credential store's name, as the core gives it. */
  store: "",
  /** True until the credential store has said which keys exist. */
  loading: true,
  /** It is taking long, perhaps because it asks for a password first. */
  storeSlow: false,
};

export const mac = /mac/i.test(navigator.userAgent);

/** "⌘F" or "Ctrl+F". */
export const shortcut = (key: string): string => (mac ? `⌘${key}` : `Ctrl+${key}`);

/** The store's name without the examples in brackets, to use inside a sentence. */
export const storeName = (): string => ui.store.replace(/\s*\(.*\)$/, "");

export const keyed = (): ProviderView[] => [...views.values()].filter((v) => v.hasKey);

export function saveLayout(): void {
  updateLayout(ui.view, ui.pinned, ui.collapsed, ui.tourSeen).catch(() => {
    // The window keeps its state. Only the file write failed, and Settings reports those.
  });
}

/** An error only the user can clear, whatever else is going on: a refused key, or a setting that is wrong. */
export const needsUser = (view: ProviderView): boolean => view.error?.kind === "unauthorized" || view.error?.kind === "unsupported";

/** Cards that fail for one shared reason: no network, or a locked store. Said once at the top instead of on each card. */
export function outage(): "transport" | "keystore" | null {
  const all = keyed().filter((v) => !needsUser(v));
  const kind = all[0]?.error?.kind;
  if (all.length < 2 || (kind !== "transport" && kind !== "keystore")) return null;
  return all.every((v) => v.error?.kind === kind) ? kind : null;
}
