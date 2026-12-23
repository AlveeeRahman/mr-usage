// Search over every provider: its name, other names people use for it, its
// category and its state. A typo is forgiven when nothing matches as typed.
import type { Category, ProviderView } from "./ipc";

/** Other names people type. A provider missing here is still found by its own name, category and address. */
const ALSO: Readonly<Record<string, string>> = {
  ahrefs: "backlinks",
  apify: "scraper crawler actors",
  azurequantum: "microsoft",
  bfl: "bfl flux images",
  brave: "web search",
  brevo: "sendinblue mail newsletter",
  brightdata: "luminati proxy",
  context7: "upstash docs mcp",
  crawlbase: "proxycrawl scraper",
  dataforseo: "data for seo serp",
  deepgram: "voice speech transcription stt",
  deepseek: "r1 v3",
  deepl: "translate translator translation",
  did: "d-id avatar talking head",
  digitalocean: "droplets gradient cloud",
  elevenlabs: "11labs eleven labs voice speech tts",
  elicit: "papers literature",
  fal: "flux images video",
  firecrawl: "crawler scraper",
  fishaudio: "fish voice speech tts",
  gradium: "voice speech tts stt",
  heygen: "avatar video",
  higgsfield: "video",
  hunter: "hunter.io email finder",
  ibmquantum: "qiskit",
  keywordseverywhere: "ke keywords",
  kling: "kuaishou video",
  linkup: "web search",
  luma: "dream machine video",
  majestic: "backlinks",
  mangools: "kwfinder",
  meshy: "3d models",
  moonshot: "kimi k2",
  moz: "domain authority",
  nanogpt: "nano gpt",
  novita: "gpu models",
  ollama: "local llama cloud",
  openrouter: "router models",
  openseo: "open seo",
  openuncensored: "uncensored",
  poe: "quora points",
  recraft: "images vector logo",
  resend: "email mail",
  runpod: "gpu pods",
  runway: "gen video",
  scrapingbee: "scraper",
  searchapi: "google search serp",
  semrush: "sem rush keywords",
  sendgrid: "twilio email mail",
  seranking: "rank tracker",
  serpapi: "google search results serp",
  serpstat: "keywords",
  siliconflow: "silicon cloud",
  similarweb: "website traffic",
  soniox: "voice speech transcription stt",
  stability: "stable diffusion sdxl images",
  tavily: "agent search",
  vast: "vast gpu rental",
  venice: "private uncensored",
  vercelgateway: "ai gateway v0",
  wavespeed: "wave speed images video",
  youcom: "you search",
};

const CATEGORY_WORDS: Readonly<Record<Category, string>> = {
  search: "search scraping web",
  data: "research data",
  llm: "llm language models inference",
  media: "media speech",
  email: "email mail",
  compute: "compute gpu cloud",
  quantum: "quantum",
  seo: "seo marketing",
};

const plain = (text: string): string => text.toLowerCase().normalize("NFKD").replace(/[^a-z0-9]+/g, "");
const words = (text: string): string[] => text.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);

/** Edits between two short words, a swapped pair counting as one. Gives up past `max`. */
function edits(a: string, b: string, max: number): number {
  if (Math.abs(a.length - b.length) > max) return max + 1;
  let before: number[] = [];
  let previous = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const row = [i];
    let best = i;
    for (let j = 1; j <= b.length; j++) {
      const change = a[i - 1] === b[j - 1] ? 0 : 1;
      let n = Math.min(previous[j]! + 1, row[j - 1]! + 1, previous[j - 1]! + change);
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) n = Math.min(n, before[j - 2]! + 1);
      row.push(n);
      best = Math.min(best, n);
    }
    if (best > max) return max + 1;
    before = previous;
    previous = row;
  }
  return previous[b.length]!;
}

/** The fewest edits that turn `query` into the start of `name`, since the name may still be half typed. */
function editsToStart(query: string, name: string, max: number): number {
  let best = max + 1;
  for (let n = Math.max(1, query.length - max); n <= Math.min(name.length, query.length + max); n++) {
    best = Math.min(best, edits(query, name.slice(0, n), max));
  }
  return best;
}

export interface Match {
  view: ProviderView;
  score: number;
  /** The other name that matched, when it was not the provider's own. */
  via: string | null;
}

/** Scores at or above this are matches as typed. Below it are guesses, shown only when there is nothing better. */
const AS_TYPED = 58;

function rate(view: ProviderView, raw: string, state: string): { score: number; via?: string } | null {
  const query = plain(raw);
  if (!query) return null;
  const name = plain(view.displayName);
  const nameWords = words(view.displayName);
  const also = ALSO[view.id] ?? "";
  const starts = (text: string) => words(text).some((w) => w.startsWith(query));

  if (name === query) return { score: 100 };
  if (name.startsWith(query)) return { score: 90 };
  if (nameWords.some((w) => w.startsWith(query))) return { score: 84 };
  if (query.length > 1) {
    const via = words(also).find((w) => w.startsWith(query)) ?? (query.length > 3 && plain(also).includes(query) ? raw.trim().toLowerCase() : undefined);
    if (via) return { score: via === query ? 80 : 76, via };
    if (name.includes(query)) return { score: 70 };
    if (starts(state)) return { score: 66 };
  }
  if (query.length > 2 && starts(CATEGORY_WORDS[view.category])) return { score: 60 };
  const parts = words(raw);
  if (parts.length > 1 && parts.every((part) => rate(view, part, state))) return { score: AS_TYPED };
  if (query.length > 3) {
    const max = query.length > 6 ? 2 : 1;
    const off = Math.min(editsToStart(query, name, max), ...nameWords.map((w) => editsToStart(query, w, max)));
    if (off <= max) return { score: 40 - off * 5 };
    if (plain(view.endpoint.split("/")[2] ?? "").includes(query)) return { score: 20 };
  }
  return null;
}

export interface Found {
  keyed: Match[];
  others: Match[];
  /** True when every result is a guess at a misspelled name. */
  guess: boolean;
}

/** `stateOf` gives the words a provider's state can be found by, such as "low". */
export function find(views: Iterable<ProviderView>, raw: string, stateOf: (view: ProviderView) => string = () => ""): Found {
  let matches: Match[] = [];
  for (const view of views) {
    const rated = rate(view, raw, view.hasKey ? stateOf(view) : "");
    if (rated) matches.push({ view, score: rated.score, via: rated.via ?? null });
  }
  if (matches.some((m) => m.score >= AS_TYPED)) matches = matches.filter((m) => m.score >= AS_TYPED);
  matches.sort((a, b) => b.score - a.score || a.view.displayName.localeCompare(b.view.displayName));
  return {
    keyed: matches.filter((m) => m.view.hasKey),
    others: matches.filter((m) => !m.view.hasKey),
    guess: matches.length > 0 && matches.every((m) => m.score < AS_TYPED && m.score > 20),
  };
}

/** Where the typed letters sit in the shown name, ignoring dots, dashes and spaces. */
export function spot(name: string, raw: string): [number, number] | null {
  const query = plain(raw);
  if (!query) return null;
  let letters = "";
  const at: number[] = [];
  for (let i = 0; i < name.length; i++) {
    const letter = plain(name[i]!);
    if (letter.length !== 1) continue;
    letters += letter;
    at.push(i);
  }
  const start = letters.indexOf(query);
  return start < 0 ? null : [at[start]!, at[start + query.length - 1]! + 1];
}
