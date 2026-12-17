// An old Safari on a Mac: the launcher's window is drawn by the system's WebKit,
// and a Mac on macOS 11 or 12 that never updated Safari lacks what the screens are laid
// out with (Safari 16.4: color-mix, container queries, :has, dvh). Such a Mac gets one
// window that asks to update Safari instead of broken screens; "Open anyway" is kept.

const ANYWAY = 'oldSafari.anyway';

/** What the screens need of the browser, each checked as the browser itself answers. */
const NEEDED: readonly [string, string?][] = [
  ['color', 'color-mix(in srgb, red 50%, blue)'],
  ['container-type', 'inline-size'],
  ['selector(:has(a))'],
  ['height', '100dvh'],
];

type Supports = (property: string, value?: string) => boolean;

/** Whether this window runs on a Mac whose WebKit lacks any of `NEEDED`. */
export function safariTooOld(
  agent: string = navigator.userAgent,
  supports: Supports | undefined = typeof CSS === 'undefined'
    ? undefined
    : (property, value) =>
        value === undefined ? CSS.supports(property) : CSS.supports(property, value),
): boolean {
  if (!/Macintosh/.test(agent) || /Android/.test(agent)) return false;
  if (!supports) return true;
  return NEEDED.some(([property, value]) => {
    try {
      return !supports(property, value);
    } catch {
      return true;
    }
  });
}

/** The player chose to open the launcher with the old Safari. */
export function openedAnyway(): boolean {
  try {
    return localStorage.getItem(ANYWAY) === '1';
  } catch {
    return false;
  }
}

export function openAnyway(): void {
  try {
    localStorage.setItem(ANYWAY, '1');
  } catch {
    // Without storage the window asks again at the next start.
  }
}
