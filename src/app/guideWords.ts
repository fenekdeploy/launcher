// A help guide's steps and rings (shared/help-guide.json) and what they say in the
// launcher's words. Pure: the launcher's runner (guide.ts) and the site's
// pictures (site/src/help/shotWords.ts) read it with their own catalogs.

/** A step to a screen: a rail item, a button, tab, list option, menu item or part
 * pressed, words typed or a demo scene (shared/help-guide.json). */
export type GuideStep =
  | { nav: string }
  | { button: string; within?: string; optional?: boolean; starts?: boolean; index?: number }
  | { tab: string; starts?: boolean }
  | { choose: string; option: number }
  | { menu: string; starts?: boolean }
  | { press: string; index?: number; within?: string }
  | { fill: string; value: string }
  | { scene: string };

/** What a step rings: a button by its name, words, a field by its label, an element by
 * its role, a tab, a heading or a part by its class; `up` takes the part around it. */
export type GuideRing = { up?: string } & (
  | { button: string; starts?: boolean }
  | { text: string; starts?: boolean }
  | { label: string }
  | { role: string }
  | { tab: string }
  | { heading: string }
  | { part: string; index?: number }
);

/** A demo scene that opens a screen of its own, by the words of that screen. */
const SCENE_WORDS = new Map([
  ['first-run', 'welcome.label'],
  ['update', 'updates.titleUnknown'],
]);

/** What a guide's screen shows, in the launcher's words: the way to it ("Installations →
 * Installation settings") and the part it rings ("Save"); `name` reads a catalog key as
 * a name, or null. */
export interface WayWords {
  /** The rail item and what is pressed after it, in order. */
  path: string[];
  /** The part ringed; null for a part with no words (a list, a dialog). */
  part: string | null;
}

export function wayWords(
  open: readonly GuideStep[],
  ring: GuideRing | undefined,
  name: (key: string) => string | null,
): WayWords {
  const path: string[] = [];
  for (const step of open) {
    let key: string | null = null;
    if ('nav' in step) key = `nav.${step.nav}`;
    else if ('tab' in step) key = step.tab;
    else if ('menu' in step) key = step.menu;
    else if ('scene' in step) key = SCENE_WORDS.get(step.scene) ?? null;
    // A button pressed only when shown (signing in, putting hints away), one inside a
    // row (a section's "Open") and a card's "Open" are not the way.
    else if (
      'button' in step &&
      step.optional !== true &&
      step.within === undefined &&
      step.button !== 'mods.catalog.open'
    )
      key = step.button;
    const said = key === null ? null : name(key);
    if (said === null || path.at(-1) === said) continue;
    // An item of the rail found by its first words ("Friends and chats, 3 unread") is
    // where the way starts: the rail item before it only signed in.
    if ('button' in step && step.starts === true) path.length = 0;
    // A rail item is where the way starts: the one before it only set the screen up.
    if ('nav' in step) path.length = 0;
    path.push(said);
  }
  let part: string | null = null;
  if (ring !== undefined) {
    if ('button' in ring) part = name(ring.button);
    else if ('text' in ring) part = name(ring.text);
    else if ('label' in ring) part = name(ring.label);
    else if ('heading' in ring) part = name(ring.heading);
    else if ('tab' in ring) part = name(ring.tab);
  }
  return { path, part };
}

/** A word of the launcher's interface that reads as a name: no placeholder, no «…». */
export function nameIn(words: (key: string) => string | undefined, key: string): string | null {
  const said = words(key);
  if (said === undefined || said.includes('{')) return null;
  const trimmed = said.replace(/[…:]+$/u, '').trim();
  return trimmed === '' ? null : trimmed;
}

/** The steps the launcher takes on a screen's way, as its core keeps them
 * (src-tauri/src/help_guide.rs): the demo's optional presses left out, and null when a
 * step changes something or is not on the list of presses, so the screen is not shown. */
export function launcherWay(
  open: readonly GuideStep[],
  presses: readonly string[],
): GuideStep[] | null {
  const kept: GuideStep[] = [];
  for (const step of open) {
    if ('button' in step && step.optional === true) continue;
    const fits =
      'nav' in step ||
      'tab' in step ||
      ('button' in step && presses.includes(step.button)) ||
      ('menu' in step && presses.includes(step.menu)) ||
      ('press' in step && presses.includes(step.press));
    if (!fits) return null;
    kept.push(step);
  }
  return kept;
}
