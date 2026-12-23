import { h, say } from "./dom";
import { fadeIn } from "./motion";

/** One line under the headline for six seconds, for a press that otherwise changes nothing. */
export const notice = h("p", "notice");
let noticeTimer = 0;
export function announce(text: string): void {
  say(text);
  window.clearTimeout(noticeTimer);
  notice.textContent = text;
  fadeIn(notice, { duration: 220 });
  noticeTimer = window.setTimeout(() => (notice.textContent = ""), 6000);
}
