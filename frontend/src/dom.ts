// Element helpers. Text always goes in as a text node, never as markup, so
// nothing a vendor sends can become part of the page.
import { icon, type IconName } from "./icons";

type Child = Node | string | null | undefined;

export const $ = <T extends HTMLElement = HTMLElement>(id: string): T => {
  const node = document.getElementById(id);
  if (!node) throw new Error(`missing #${id}`);
  return node as T;
};

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, className = "", ...children: Child[]): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children.filter((c): c is Node | string => c !== null && c !== undefined));
  return node;
}

const SVG = "http://www.w3.org/2000/svg";

export function svg<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>, ...children: Node[]): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(attrs)) node.setAttribute(name, String(value));
  node.append(...children);
  return node;
}

export function button(label: string, className: string, onClick: ((by: HTMLButtonElement) => void) | null, withIcon?: IconName): HTMLButtonElement {
  const node = h("button", `btn ${className}`.trim(), withIcon ? icon(withIcon) : null, h("span", "", label));
  node.type = "button";
  if (onClick) node.addEventListener("click", () => onClick(node));
  return node;
}

export function setLabel(node: HTMLButtonElement, label: string): void {
  node.lastElementChild!.textContent = label;
}

export function iconButton(name: IconName, label: string, className: string, onClick?: (by: HTMLButtonElement) => void): HTMLButtonElement {
  const node = h("button", className, icon(name));
  node.type = "button";
  node.title = label;
  node.setAttribute("aria-label", label);
  if (onClick) node.addEventListener("click", () => onClick(node));
  return node;
}

/** Busy buttons stay focusable, so keyboard focus is not lost while they work. */
export function setBusy(node: HTMLElement, busy: boolean): void {
  node.classList.toggle("spin", busy);
  if (busy) node.setAttribute("aria-disabled", "true");
  else node.removeAttribute("aria-disabled");
}

export const isBusy = (node: HTMLElement): boolean => node.getAttribute("aria-disabled") === "true";

/** Give `parent` exactly these children in this order, moving only what differs. Focus and running motion survive. */
export function sync(parent: Element, children: readonly Element[]): void {
  const keep = new Set<Node>(children);
  for (const node of [...parent.childNodes]) if (!keep.has(node)) node.remove();
  children.forEach((node, i) => {
    if (parent.childNodes[i] !== node) parent.insertBefore(node, parent.childNodes[i] ?? null);
  });
}

/** Tell screen readers. Behind an open dialog the page's own live region is silent, so each dialog carries one. */
export function say(text: string): void {
  const open = [...document.querySelectorAll("dialog[open] .dialog-live")].at(-1);
  (open ?? $("live")).textContent = text;
}
