// The made-up reading that the first screen and the tour show.
import { h } from "./dom";
import { makeGauge, type Gauge } from "./gauge";
import { day, time } from "./reading";

export const EXAMPLE = { name: "Firecrawl", fraction: 12_480 / 20_000 };

export function exampleReading(): { parts: Element[]; gauge: Gauge } {
  const gauge = makeGauge();
  const number = new Intl.NumberFormat();
  const morning = new Date().setHours(9, 2, 0, 0);
  const figure = h("p", "figure", h("span", "value", number.format(12_480)), h("span", "of", `of ${number.format(20_000)} credits left`));
  const under = h("p", "under", h("span", "", `Down ${number.format(780)} since ${time(morning)}`), h("span", "", `Period ends ${day(Date.now() + 17 * 86_400_000)}`));
  return { parts: [figure, gauge.node, under], gauge };
}
