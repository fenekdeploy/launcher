// Moving the focus with a gamepad's directions: to the nearest control the
// way the stick points, on the screen as it is drawn, so right to left needs nothing
// of its own. It moves the same focus the keyboard does, so every control the keyboard
// reaches is reached, and an open dialog or menu keeps the focus inside it.

export type Direction = 'up' | 'down' | 'left' | 'right';

const FOCUSABLE = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  'summary',
  '[tabindex]:not([tabindex="-1"])',
  '[role="menuitem"]',
  '[role="menuitemradio"]',
  '[role="menuitemcheckbox"]',
  '[role="option"]',
  '[role="tab"]',
].join(',');

/** Where the focus may go now: the topmost open dialog or menu, else the whole page. */
export function focusScope(doc: Document = document): ParentNode {
  const menus = doc.querySelectorAll<HTMLElement>('[role="menu"], [role="listbox"]');
  const openMenu = [...menus].reverse().find((menu) => visible(menu) && popup(menu, doc));
  if (openMenu !== undefined) return openMenu;
  const dialogs = doc.querySelectorAll<HTMLElement>('[aria-modal="true"], dialog[open]');
  const dialog = [...dialogs].reverse().find((d) => visible(d));
  return dialog ?? doc;
}

/** A menu always pops up; a list box only when an open control names it (a pick list or a
 * search's suggestions). A list that is part of the page, such as the servers list, keeps
 * the page's other controls reachable. */
function popup(menu: HTMLElement, doc: Document): boolean {
  if (menu.getAttribute('role') === 'menu') return true;
  if (menu.id === '') return false;
  return [...doc.querySelectorAll<HTMLElement>('[aria-expanded="true"][aria-controls]')].some(
    (control) => (control.getAttribute('aria-controls') ?? '').split(/\s+/).includes(menu.id),
  );
}

function visible(element: HTMLElement): boolean {
  if (element.closest('[inert], [aria-hidden="true"], [hidden]') !== null) return false;
  const rect = element.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

/** The controls the focus can land on in `scope`, in the page's order. */
export function focusables(scope: ParentNode): HTMLElement[] {
  return [...scope.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (element) =>
      visible(element) &&
      element.getAttribute('aria-disabled') !== 'true' &&
      // A radio group is one stop: its chosen choice, or its first.
      !(element instanceof HTMLInputElement && element.type === 'radio' && !groupStop(element)),
  );
}

function groupStop(radio: HTMLInputElement): boolean {
  if (radio.name === '') return true;
  const group = [
    ...(radio.form ?? radio.ownerDocument).querySelectorAll<HTMLInputElement>(
      `input[type="radio"][name="${CSS.escape(radio.name)}"]`,
    ),
  ];
  const checked = group.find((r) => r.checked);
  return (checked ?? group[0]) === radio;
}

interface Box {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

function box(element: Element): Box {
  // A choice drawn by its label (a pill with the real input hidden in a corner) is
  // where its label is.
  let r = element.getBoundingClientRect();
  if (element instanceof HTMLInputElement && (r.width < 8 || r.height < 8)) {
    const label = element.labels?.[0] ?? element.closest('label');
    if (label !== null) r = label.getBoundingClientRect();
  }
  return { left: r.left, right: r.right, top: r.top, bottom: r.bottom };
}

/**
 * How far `to` is from `from` going `direction`, or null when it is not that way. The
 * distance along the way counts once, the distance across it three times, so the
 * next row's control right below wins over a nearer one far to the side.
 */
export function distance(from: Box, to: Box, direction: Direction): number | null {
  const fromX = (from.left + from.right) / 2;
  const fromY = (from.top + from.bottom) / 2;
  const toX = (to.left + to.right) / 2;
  const toY = (to.top + to.bottom) / 2;
  let along: number;
  let across: number;
  switch (direction) {
    case 'down':
      if (to.top < from.bottom - 2 && toY <= fromY + 1) return null;
      along = Math.max(0, to.top - from.bottom);
      across = overlap(from.left, from.right, to.left, to.right) ? 0 : Math.abs(toX - fromX);
      break;
    case 'up':
      if (to.bottom > from.top + 2 && toY >= fromY - 1) return null;
      along = Math.max(0, from.top - to.bottom);
      across = overlap(from.left, from.right, to.left, to.right) ? 0 : Math.abs(toX - fromX);
      break;
    case 'right':
      if (to.left < from.right - 2 && toX <= fromX + 1) return null;
      along = Math.max(0, to.left - from.right);
      across = overlap(from.top, from.bottom, to.top, to.bottom) ? 0 : Math.abs(toY - fromY);
      break;
    case 'left':
      if (to.right > from.left + 2 && toX >= fromX - 1) return null;
      along = Math.max(0, from.left - to.right);
      across = overlap(from.top, from.bottom, to.top, to.bottom) ? 0 : Math.abs(toY - fromY);
      break;
  }
  return along + across * 3;
}

function overlap(a1: number, a2: number, b1: number, b2: number): boolean {
  return Math.min(a2, b2) - Math.max(a1, b1) > 4;
}

/** The control the focus goes to from `current` going `direction`, or null. */
export function nextFocus(
  current: HTMLElement | null,
  direction: Direction,
  scope: ParentNode = focusScope(),
): HTMLElement | null {
  const candidates = focusables(scope).filter((element) => element !== current);
  if (current === null || !candidates.length) return candidates[0] ?? null;
  // A control inside the current one (a row's buttons) is not a step away.
  return nearest(
    current,
    direction,
    candidates.filter((element) => !current.contains(element)),
  );
}

/** Of `candidates`, the nearest to `from` going `direction`, or null. */
export function nearest<T extends Element>(
  from: Element,
  direction: Direction,
  candidates: readonly T[],
): T | null {
  const start = box(from);
  let best: T | null = null;
  let bestScore = Infinity;
  for (const element of candidates) {
    if (element === from) continue;
    const score = distance(start, box(element), direction);
    if (score !== null && score < bestScore) {
      best = element;
      bestScore = score;
    }
  }
  return best;
}

/** The scrolling box around `element`, or the page's. */
export function scroller(element: Element | null): Element {
  // Nothing focused yet: the screen's own box, which scrolls under the launch bar.
  const from = element ?? document.querySelector('main');
  for (let node = from?.parentElement ?? null; node !== null; node = node.parentElement) {
    const style = getComputedStyle(node);
    if (/(auto|scroll)/.test(style.overflowY) && node.scrollHeight > node.clientHeight + 1)
      return node;
  }
  return document.scrollingElement ?? document.documentElement;
}
