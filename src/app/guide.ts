// A help guide's screen shown in the launcher: the steps that open the
// screen, then a ring around the part a step names until the next click or key. Fenek's
// "Show me" (FenekChat) walks the ways the core gives (`fenek_show_way`, which keeps only
// steps that open things), and the site's demo walks the help's own list
// (site/demo/showGuide.ts). Both find the screens by the launcher's words in its
// language, as the help's pictures were taken.
import { strings } from '../lib/strings';
import { nameIn, type GuideRing, type GuideStep } from './guideWords';

export type { GuideRing, GuideStep } from './guideWords';

/** How long a guide waits for a screen or a part to show. */
const WAIT_MS = 15_000;
/** Between the steps, so a screen settles before the next press. */
const STEP_MS = 300;

/** A word of the interface by its key under `ui` (`instances.create`). */
function word(key: string): string | undefined {
  let at: unknown = strings;
  for (const part of key.split('.')) {
    if (typeof at !== 'object' || at === null) return undefined;
    at = (at as Record<string, unknown>)[part];
  }
  return typeof at === 'string' ? at : undefined;
}

/** Where a word's value goes, so the words before it can be cut off. */
const PLACE = '\u0001';

/** The words of a key before its first value (a count, a nick): "Actions: " of
 * "Actions: {nick}". A word with values is a function of them in the catalog. */
export function wordHead(key: string): string | undefined {
  let at: unknown = strings;
  for (const part of key.split('.')) {
    if (typeof at !== 'object' || at === null) return undefined;
    at = (at as Record<string, unknown>)[part];
  }
  if (typeof at === 'string') return at;
  if (typeof at !== 'function') return undefined;
  // Every value the message asks for is there, as the place.
  const values = new Proxy(
    {},
    {
      get: () => PLACE,
      has: () => true,
      getOwnPropertyDescriptor: () => ({ value: PLACE, enumerable: true, configurable: true }),
    },
  );
  try {
    const made: unknown = (at as (values: object) => unknown)(values);
    return typeof made === 'string' ? made.split(PLACE)[0] : undefined;
  } catch {
    return undefined;
  }
}

const shown = (element: Element) => element.getClientRects().length > 0;
/** The launcher's elements shown: its page, and the dialogs and menus it puts on the body. */
function inLauncher<E extends Element>(selector: string): E[] {
  return [...document.querySelectorAll<E>(selector)].filter(
    (element) =>
      shown(element) &&
      element.closest('#root, [role="dialog"], [role="menu"], [role="listbox"]') !== null,
  );
}
/** What a reader hears: its label, or its words without the parts hidden from them. */
function nameOf(element: Element): string {
  const label = element.getAttribute('aria-label');
  if (label !== null) return label.trim();
  const copy = element.cloneNode(true) as Element;
  for (const hidden of copy.querySelectorAll('[aria-hidden="true"]')) hidden.remove();
  return copy.textContent.trim();
}

function buttonNamed(
  name: string,
  role = 'button',
  within?: string,
  starts = false,
  index = 0,
): HTMLElement | null {
  // A tab step also takes a choice of a segmented control ("From the server" in a dialog).
  const selector = role === 'tab' ? '[role="tab"], [role="radio"]' : 'button, a, [role="button"]';
  const near = inLauncher<HTMLElement>(selector).filter(
    (b) => within === undefined || b.closest(`[class*="_${within}_"]`) !== null,
  );
  const named = near.filter((b) => (starts ? nameOf(b).startsWith(name) : nameOf(b) === name));
  // A row whose name is its title and then the hint under it ("New installation", "Any
  // version, loader and icon") is found by its title.
  return (named.length > 0 ? named : near.filter((b) => nameOf(b).startsWith(name)))[index] ?? null;
}

/** The first heading shown that starts with these words (a count may follow them). */
function headingNamed(text: string): HTMLElement | null {
  return (
    inLauncher<HTMLElement>('h1, h2, h3, h4, [role="heading"]').find((h) =>
      nameOf(h).startsWith(text),
    ) ?? null
  );
}

/** The innermost element shown whose text is these words, or starts with them (a count
 * may follow them). */
function textNamed(text: string, starts = false): HTMLElement | null {
  const fits = (words: string) => (starts ? words.startsWith(text) : words === text);
  for (const element of inLauncher<HTMLElement>('*')) {
    if (!fits(element.textContent.trim())) continue;
    if ([...element.children].some((child) => fits(child.textContent.trim()))) continue;
    return element;
  }
  return null;
}

function fieldNamed(text: string): HTMLElement | null {
  for (const label of inLauncher<HTMLLabelElement>('label')) {
    if (label.textContent.trim() === text && label.control && shown(label.control))
      return label.control;
  }
  return (
    inLauncher<HTMLElement>('input, select, textarea').find(
      (field) => field.getAttribute('aria-label') === text,
    ) ?? null
  );
}

function ringed(ring: GuideRing): HTMLElement | null {
  let found: HTMLElement | null;
  if ('button' in ring) {
    const starts = ring.starts === true;
    const name = starts ? wordHead(ring.button) : word(ring.button);
    found = name === undefined ? null : buttonNamed(name, 'button', undefined, starts);
  } else if ('text' in ring) {
    const text = word(ring.text);
    found = text === undefined ? null : textNamed(text, ring.starts === true);
  } else if ('label' in ring) {
    const text = word(ring.label);
    found = text === undefined ? null : fieldNamed(text);
  } else if ('heading' in ring) {
    const text = word(ring.heading);
    found = text === undefined ? null : headingNamed(text);
  } else if ('tab' in ring) {
    const name = word(ring.tab);
    found = name === undefined ? null : buttonNamed(name, 'tab');
  } else {
    const selector = 'part' in ring ? `[class*="_${ring.part}_"]` : `[role="${ring.role}"]`;
    found = inLauncher<HTMLElement>(selector).at('part' in ring ? (ring.index ?? 0) : 0) ?? null;
  }
  if (found === null || ring.up === undefined) return found;
  return found.closest<HTMLElement>(`[class*="_${ring.up}_"]`);
}

/** A rail item by its key of `ui.nav`; "More" holds the ones that do not fit. */
async function openNav(key: string): Promise<boolean> {
  const name = word(`nav.${key}`);
  if (name === undefined) return false;
  const more = word('nav.more');
  const moreButton = () =>
    [...document.querySelectorAll<HTMLElement>('#root button')].find(
      (b) => more !== undefined && shown(b) && nameOf(b).startsWith(more),
    ) ?? null;
  // A phone's tab bar holds only a few screens; its rail stays in the page, hidden.
  const railItem = () =>
    document.documentElement.dataset.android === undefined
      ? null
      : ([...document.querySelectorAll<HTMLElement>('#root nav button')].find(
          (b) => nameOf(b) === name,
        ) ?? null);
  // The rail shows the item, or "More" holds it: whichever is there first. A phone's rail
  // item goes first: a button of the screen can start with the same words ("Worlds folder").
  const item = await until(() => railItem() ?? buttonNamed(name) ?? moreButton());
  if (item === null) return false;
  if (item !== moreButton()) {
    item.click();
    return true;
  }
  const menu = item;
  menu.click();
  const entry = await until(() => menuItem(name));
  entry?.click();
  return entry !== null;
}

/** An item of the menu open now; one with a hint under it is found by its name's start. */
function menuItem(name: string, starts = false): HTMLElement | null {
  return (
    inLauncher<HTMLElement>('[role="menuitem"]').find((m) =>
      starts ? nameOf(m).startsWith(name) : nameOf(m) === name,
    ) ?? null
  );
}

/** Looks until it finds, or for WAIT_MS. */
function until<T>(find: () => T | null): Promise<T | null> {
  const end = Date.now() + WAIT_MS;
  return new Promise((done) => {
    const look = () => {
      const found = find();
      if (found !== null) done(found);
      else if (Date.now() > end) done(null);
      else window.setTimeout(look, 100);
    };
    look();
  });
}

const pause = (ms: number) =>
  new Promise<void>((done) => {
    window.setTimeout(done, ms);
  });

/** Puts away the first visit's hints, as a player who read them. */
function noHints(): void {
  const gotIt = word('welcome.hints.gotIt');
  if (gotIt === undefined) return;
  for (const hint of document.querySelectorAll<HTMLElement>('#root button'))
    if (shown(hint) && nameOf(hint) === gotIt) hint.click();
}

/** Chooses a list's option by its place, as a player picks it. */
async function choose(label: string, option: number): Promise<boolean> {
  const name = word(label);
  if (name === undefined) return false;
  const list = await until(() => fieldNamed(name));
  if (!(list instanceof HTMLSelectElement)) return false;
  const value = list.options.item(option)?.value;
  if (value === undefined) return false;
  list.value = value;
  list.dispatchEvent(new Event('change', { bubbles: true }));
  return true;
}

async function walk(step: GuideStep): Promise<boolean> {
  if ('nav' in step) return openNav(step.nav);
  if ('choose' in step) return choose(step.choose, step.option);
  if ('menu' in step) {
    const name = word(step.menu);
    if (name === undefined) return false;
    const entry = await until(() => menuItem(name, step.starts === true));
    entry?.click();
    return entry !== null;
  }
  if ('press' in step) {
    const part = await until(
      () =>
        inLauncher<HTMLElement>(`[class*="_${step.press}_"]`)
          .filter(
            (part) =>
              step.within === undefined || part.closest(`[class*="_${step.within}_"]`) !== null,
          )
          .at(step.index ?? 0) ?? null,
    );
    part?.click();
    return part !== null;
  }
  if ('tab' in step) {
    const name = word(step.tab);
    if (name === undefined) return false;
    const tab = await until(() => buttonNamed(name, 'tab', undefined, step.starts === true));
    tab?.click();
    return tab !== null;
  }
  if ('scene' in step) {
    // The demo's scene (main.tsx hears it); a name off the list does nothing.
    window.dispatchEvent(new CustomEvent('demo-scene', { detail: step.scene }));
    return true;
  }
  if ('fill' in step) {
    const label = word(step.fill);
    if (label === undefined) return false;
    const field = await until(() => fieldNamed(label));
    const kind =
      field instanceof HTMLInputElement
        ? HTMLInputElement
        : field instanceof HTMLTextAreaElement
          ? HTMLTextAreaElement
          : null;
    if (field === null || kind === null) return false;
    // The launcher's form is React's: the value goes in as typed.
    Object.getOwnPropertyDescriptor(kind.prototype, 'value')?.set?.call(field, step.value);
    field.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
  }
  const name = step.starts === true ? wordHead(step.button) : word(step.button);
  if (name === undefined) return false;
  const find = () =>
    buttonNamed(name, 'button', step.within, step.starts === true, step.index ?? 0);
  // An optional step is pressed only when the screen already shows it.
  const button = step.optional === true ? find() : await until(find);
  button?.click();
  return button !== null || step.optional === true;
}

let shownRing: HTMLElement | null = null;

/** A ring drawn over the part, until the next click or key. */
function drawRing(target: HTMLElement): void {
  shownRing?.remove();
  const ring = document.createElement('div');
  ring.setAttribute('aria-hidden', 'true');
  Object.assign(ring.style, {
    position: 'fixed',
    zIndex: '2147483646',
    pointerEvents: 'none',
    border: '3px solid var(--color-accent)',
    borderRadius: '10px',
  });
  document.body.append(ring);
  shownRing = ring;
  const place = () => {
    if (shownRing !== ring) return;
    const box = target.getBoundingClientRect();
    Object.assign(ring.style, {
      left: `${String(box.left - 6)}px`,
      top: `${String(box.top - 6)}px`,
      width: `${String(box.width + 12)}px`,
      height: `${String(box.height + 12)}px`,
      display: target.isConnected && shown(target) ? 'block' : 'none',
    });
    window.requestAnimationFrame(place);
  };
  place();
  const away = () => {
    if (shownRing === ring) shownRing = null;
    ring.remove();
    window.removeEventListener('pointerdown', away, true);
    window.removeEventListener('keydown', away, true);
  };
  window.addEventListener('pointerdown', away, true);
  window.addEventListener('keydown', away, true);
}

/** Walks the steps to a screen; false at a step it cannot find. `hints` as `runGuide`'s. */
export async function openSteps(open: readonly GuideStep[], hints = false): Promise<boolean> {
  if ((await until(() => document.querySelector('#root nav'))) === null) return false;
  await pause(STEP_MS);
  if (hints) noHints();
  for (const step of open) {
    if (!(await walk(step))) return false;
    await pause(STEP_MS);
    if (hints) noHints();
  }
  return true;
}

/** Brings a part into sight without a ring; false when it is not there. */
export async function showPart(ring: GuideRing): Promise<boolean> {
  const target = await until(() => ringed(ring));
  target?.scrollIntoView({ block: 'start', inline: 'nearest' });
  return target !== null;
}

/** Walks the steps and rings the part; quietly stops at a step or part it cannot find.
 * `hints`: put away the first visit's hints on the way, as the demo's visitor who read
 * them (the launcher leaves a player's hints as they are). True when the ring is drawn. */
export async function runGuide(
  open: readonly GuideStep[],
  ring: GuideRing,
  hints = false,
): Promise<boolean> {
  if (!(await openSteps(open, hints))) return false;
  const target = await until(() => ringed(ring));
  if (target === null) return false;
  target.scrollIntoView({ block: 'center', inline: 'nearest' });
  drawRing(target);
  return true;
}

/** The launcher's own name of a catalog key, in its language now. */
export const launcherName = (key: string): string | null => nameIn(word, key);
