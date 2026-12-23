// Turns one provider's state into the words and numbers a card shows.
import type { Category, Level, ProviderView, Unit } from "./ipc";

export const CATEGORIES: readonly { id: Category; label: string; short: string }[] = [
  { id: "search", label: "Search and scraping", short: "Search" },
  { id: "data", label: "Research and data", short: "Research" },
  { id: "llm", label: "LLM inference", short: "LLM" },
  { id: "media", label: "Speech and media", short: "Media" },
  { id: "email", label: "Email", short: "Email" },
  { id: "compute", label: "Compute", short: "Compute" },
  { id: "quantum", label: "Quantum", short: "Quantum" },
  { id: "seo", label: "SEO and marketing", short: "SEO" },
];

export const categoryLabel = (id: Category): string => CATEGORIES.find((c) => c.id === id)?.label ?? id;

const numberFmt = new Intl.NumberFormat();
const currency = (code: string) => new Intl.NumberFormat(undefined, { style: "currency", currency: code });
const moneyFmt: Partial<Record<Unit, Intl.NumberFormat>> = { usd: currency("USD"), cny: currency("CNY"), eur: currency("EUR") };
const timeFmt = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
// Billing dates are UTC. In local time they would show the day before west of UTC.
const dayFmt = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", timeZone: "UTC" });
const localDayFmt = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const dayYearFmt = new Intl.DateTimeFormat(undefined, { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" });

export const time = (ms: number): string => timeFmt.format(ms);

/** When something was read: the time, with the day in front once it is no longer today. */
export function when(ms: number): string {
  const date = new Date(ms);
  return date.toDateString() === new Date().toDateString() ? time(ms) : `${localDayFmt.format(date)}, ${time(ms)}`;
}

/** The day alone, with the year once it is far enough away to matter. */
export function day(ms: number): string {
  return Math.abs(ms - Date.now()) > 300 * 24 * 3_600_000 ? dayYearFmt.format(ms) : dayFmt.format(ms);
}

/** Plain integers and ISO dates inside a vendor's extra lines, shown the way the rest of the card shows them. */
export function extraText(value: string): string {
  if (/^\d{4}-\d{2}-\d{2}$/.test(value)) {
    const ms = Date.parse(`${value}T00:00:00Z`);
    return Number.isNaN(ms) ? value : day(ms);
  }
  return value.replace(/[\d.,-]+/g, (n) => (/^\d{4,}$/.test(n) ? numberFmt.format(Number(n)) : n));
}

/** The reading's own unit when it has one, since a currency can differ per account. */
export const unitOf = (view: ProviderView): Unit => view.latest?.unit ?? view.unit;

/** The noun after a number, or "" for money, time and percentages. */
function unitWord(view: ProviderView): string {
  const unit = unitOf(view);
  return unit === "credits" || unit === "searches" || unit === "requests" || unit === "emails" || unit === "characters" ? unit : "";
}

/** A length of time, never rounded up: "1 min 30 s", "9 h 5 min", "3 days 4 h". */
function duration(secs: number): string {
  const steps: [string, number][] = [["days", 86_400], ["h", 3600], ["min", 60], ["s", 1]];
  // Days only from two on, so a day and a half reads as 36 h.
  const start = secs >= 2 * 86_400 ? 0 : secs >= 3600 ? 1 : secs >= 60 ? 2 : 3;
  const [unit, size] = steps[start]!;
  const whole = `${numberFmt.format(Math.floor(secs / size))} ${unit}`;
  const next = steps[start + 1];
  const rest = next ? Math.floor((secs % size) / next[1]) : 0;
  return next && rest ? `${whole} ${rest} ${next[0]}` : whole;
}

export function amount(view: ProviderView, value: number): string {
  const unit = unitOf(view);
  if (unit === "percent") return `${value}%`;
  if (unit === "seconds") return duration(value);
  return moneyFmt[unit]?.format(value / 100) ?? numberFmt.format(value);
}

export const interval = (secs: number): string => (secs % 3600 === 0 ? `${secs / 3600} h` : `${Math.round(secs / 60)} min`);

export interface Reading {
  /** `quota` counts down from a limit, `balance` has none, `spend` counts up, `plain` has no count at all. */
  kind: "quota" | "balance" | "spend" | "plain" | "waiting" | "none";
  level: Level;
  /** How full the gauge is, or null when there is nothing to measure against. */
  fraction: number | null;
  value: number | null;
  /** The words after the figure. */
  of: string;
  /** The two short lines under the gauge. */
  left: string;
  right: string;
  /** The same news in two or three words, for the summary at the top. */
  short: string;
  /** Why the card is marked, for the badge's tooltip. */
  why: string;
}

const EMPTY: Reading = { kind: "none", level: "ok", fraction: null, value: null, of: "", left: "", right: "", short: "", why: "" };

/** Whole percent, never rounded up. Multiplied first: 0.29 * 100 is 28.999... */
const percentOf = (part: number, whole: number): number => Math.floor((part * 100) / whole);

function timeLeft(days: number): string {
  if (days < 1 / 24) return "under 1 h left";
  return days < 2 ? `${Math.floor(days * 24)} h left` : `${numberFmt.format(Math.floor(days))} days left`;
}

function changeToday(view: ProviderView): { text: string; perDay: number | null } {
  const points = view.history.filter((p): p is { t: number; remaining: number } => p.remaining !== null);
  const first = points[0];
  const last = points[points.length - 1];
  if (!first || !last || last.t <= first.t) return { text: "", perDay: null };
  const drop = first.remaining - last.remaining;
  const since = `since ${time(first.t)}`;
  const text = drop > 0 ? `Down ${amount(view, drop)} ${since}` : drop < 0 ? `Up ${amount(view, -drop)} ${since}` : `No change ${since}`;
  const hours = (last.t - first.t) / 3_600_000;
  // The same rule as the core's level: every drop counts, a top-up does not, and two hours at least.
  let used = 0;
  points.forEach((p, i) => (used += i ? Math.max(0, points[i - 1]!.remaining - p.remaining) : 0));
  return { text, perDay: used > 0 && hours >= 2 ? (used / hours) * 24 : null };
}

/** The next check is about to run, and not an hour away as it can be after midnight. */
export const soon = (view: ProviderView): boolean => view.nextPollMs === null || view.nextPollMs - Date.now() < 60_000;

export function read(view: ProviderView): Reading {
  const { latest } = view;
  const level = view.level ?? "ok";
  if (!latest) return { ...EMPTY, kind: view.error ? "none" : "waiting" };

  const today = changeToday(view);
  const ended = latest.periodEndMs !== null && latest.periodEndMs < Date.now();
  const periodEnd = latest.periodEndMs ? `${ended ? "Period ended" : view.id === "serpapi" ? "Renews" : "Period ends"} ${day(latest.periodEndMs)}` : "";
  const word = unitWord(view);
  const limit = latest.limit !== null && latest.limit > 0 ? latest.limit : null;

  if (latest.remaining !== null && limit !== null) {
    const fraction = latest.remaining / limit;
    const percent = percentOf(latest.remaining, limit);
    return {
      kind: "quota",
      level,
      fraction,
      value: latest.remaining,
      of: unitOf(view) === "percent" ? "of plan left" : `of ${amount(view, limit)}${word ? ` ${word}` : ""} left`,
      left: today.text,
      right: periodEnd,
      short: latest.remaining === 0 ? "none left" : `${percent < 1 ? "under 1" : percent}% left`,
      why: level === "critical" ? "Under 5 percent is left" : "Under 20 percent is left",
    };
  }

  if (latest.remaining !== null) {
    const rate = latest.spendPerHour !== null && latest.spendPerHour > 0 ? latest.spendPerHour : null;
    const perDay = rate !== null ? rate * 24 : today.perDay;
    const days = perDay !== null ? latest.remaining / perDay : null;
    const empty = latest.remaining === 0;
    const short = empty ? "none left" : days === null ? "" : timeLeft(days);
    return {
      kind: "balance",
      level,
      fraction: null,
      value: latest.remaining,
      of: (unitOf(view) === "percent" ? "of plan left" : word ? `${word} left` : "left") + (rate !== null ? ` at ${amount(view, rate)} an hour` : ""),
      left: today.text,
      right: periodEnd || (days === null || empty ? "" : short.startsWith("under") ? `Under ${short.slice(6)}` : `About ${short}`),
      short,
      why: empty ? "Nothing is left" : level === "critical" ? "Under a day is left at this pace" : "Under 3 days are left at this pace",
    };
  }

  if (latest.spent !== null) {
    if (limit === null) {
      return { ...EMPTY, kind: "spend", value: latest.spent, of: "spent this period", left: "Spend only, no balance to show", right: periodEnd };
    }
    const fraction = latest.spent / limit;
    return {
      kind: "spend",
      level,
      fraction,
      value: latest.spent,
      of: `spent of ${amount(view, limit)} cap`,
      left: latest.spent >= limit ? "The cap is reached" : `${amount(view, limit - latest.spent)} before the cap`,
      right: periodEnd,
      short: `${percentOf(latest.spent, limit)}% of cap spent`,
      why: level === "critical" ? "95 percent or more of the cap is spent" : "80 percent or more of the cap is spent",
    };
  }

  const first = latest.extra[0];
  return { ...EMPTY, kind: "plain", left: first ? `${first[0]}: ${extraText(first[1])}` : "", right: periodEnd };
}

/** What went wrong with the last check, in words that say who and what to do. The core's own message is in the details. */
export function trouble(view: ProviderView): string {
  const { kind, message } = view.error!;
  const name = view.displayName;
  if (kind === "unauthorized") return `${name} rejected this key.`;
  if (kind === "transport") {
    if (message.includes("timed out")) return `${name} took too long to answer.`;
    if (message.includes("could not connect")) return `Couldn’t reach ${name}. Check your internet connection.`;
    return `The answer from ${name} didn’t come through.`;
  }
  const status = /^The vendor returned HTTP (\d+)\.$/.exec(message)?.[1];
  if (status) return Number(status) >= 500 ? `${name} is having trouble right now (HTTP ${status}).` : `${name} refused the request (HTTP ${status}).`;
  if (message.startsWith("The vendor's response did not match")) return `${name} sent an answer that Mr. Usage can’t read.`;
  return message.replace(/^The vendor\b/, name).replace("Rate limited by the vendor", `${name} wants fewer checks`);
}

/** What a provider will show once it has a key. */
export function promise(view: ProviderView): string {
  switch (view.unit) {
    case "usd":
    case "cny":
    case "eur":
      return "money";
    case "percent":
      return "the share of your plan";
    case "seconds":
      return "time";
    default:
      return view.unit;
  }
}
