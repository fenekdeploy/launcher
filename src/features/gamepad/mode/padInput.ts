// Reading a gamepad for the launcher's gamepad mode: the window's own Gamepad
// API in the standard mapping, no library. The pure part, `readPads`, turns the pads'
// buttons and sticks into the mode's actions, with a held direction repeating as a held
// key does; `useGamepadMode` polls it once a frame while the window has the focus.

import { strings } from '../../../lib/strings';

/** What a press asks the launcher. */
export type PadAction =
  | 'up'
  | 'down'
  | 'left'
  | 'right'
  | 'accept'
  | 'back'
  | 'more'
  | 'search'
  | 'prevSection'
  | 'nextSection'
  | 'play'
  | 'view'
  // Up and down with View held: the focused row moves in its list.
  | 'moveUp'
  | 'moveDown'
  // View pressed and let go with nothing else: the big screen on or off.
  | 'bigScreen';

/** How a pad names its face buttons: Nintendo swaps A with B and X with Y. */
export type PadLayout = 'xbox' | 'playstation' | 'nintendo';

/** The layout a pad's name says; Xbox's (and Steam Deck's) by default. */
export function padLayout(name: string | null): PadLayout {
  if (name === null) return 'xbox';
  if (/xbox|x-box|xinput|steam deck|valve/i.test(name)) return 'xbox';
  if (/nintendo|switch|joy-?con|pro controller|\b057e\b/i.test(name)) return 'nintendo';
  if (/playstation|dualsense|dualshock|sony|\b054c\b|^wireless controller$/i.test(name))
    return 'playstation';
  return 'xbox';
}

/** Standard mapping: the face buttons by place (south, east, west, north), then the rest. */
const SOUTH = 0;
const EAST = 1;
const WEST = 2;
const NORTH = 3;
const LB = 4;
const RB = 5;
const LT = 6;
const RT = 7;
const VIEW = 8;
const MENU = 9;
const DPAD_UP = 12;
const DPAD_DOWN = 13;
const DPAD_LEFT = 14;
const DPAD_RIGHT = 15;

/** Which button does what. Accept is the south button everywhere but on a Nintendo pad,
 * where A is east; `swap` (the player's "Nintendo buttons" choice) turns it either way. */
export function buttonsOf(layout: PadLayout, swap = false): Record<PadAction, number | null> {
  const nintendo = (layout === 'nintendo') !== swap;
  return {
    up: DPAD_UP,
    down: DPAD_DOWN,
    left: DPAD_LEFT,
    right: DPAD_RIGHT,
    accept: nintendo ? EAST : SOUTH,
    back: nintendo ? SOUTH : EAST,
    more: nintendo ? NORTH : WEST,
    search: nintendo ? WEST : NORTH,
    prevSection: LB,
    nextSection: RB,
    play: MENU,
    view: VIEW,
    moveUp: null,
    moveDown: null,
    bigScreen: null,
  };
}

/** What each pad prints on a button of the standard mapping. */
const PRINTED: Record<PadLayout, Partial<Record<number, string>>> = {
  xbox: { 0: 'A', 1: 'B', 2: 'X', 3: 'Y', 4: 'LB', 5: 'RB', 8: '⧉', 9: '☰' },
  playstation: { 0: '✕', 1: '○', 2: '□', 3: '△', 4: 'L1', 5: 'R1', 9: '≡' },
  nintendo: { 0: 'B', 1: 'A', 2: 'Y', 3: 'X', 4: 'L', 5: 'R', 8: '−', 9: '+' },
};

/** The word a pad prints on the button of `action`. */
export function glyphOf(layout: PadLayout, action: PadAction): string {
  const button = buttonsOf(layout)[action];
  if (button === null) return '';
  if (layout === 'playstation' && button === 8) return strings.gamepad.createButton;
  return PRINTED[layout][button] ?? '';
}

/** A stick inside this is at rest. */
export const DEAD_ZONE = 0.5;
/** A held direction repeats after this, then every `REPEAT_MS`. */
export const FIRST_REPEAT_MS = 420;
export const REPEAT_MS = 110;
/** Triggers and the right stick scroll this many pixels a second at full press. */
export const SCROLL_SPEED = 1400;

/** What the reader remembers between frames. */
export interface PadMemory {
  /** Actions held, with when they next fire. */
  held: Map<PadAction, number>;
  last: number | null;
  /** View is down, and whether it moved a row (or anything else was pressed) meanwhile. */
  view: { used: boolean } | null;
}

export function padMemory(): PadMemory {
  return { held: new Map(), last: null, view: null };
}

/** The part of a pad the reader looks at, so tests can hand plain objects. */
export interface PadLike {
  connected: boolean;
  mapping: string;
  buttons: readonly { pressed: boolean; value: number }[];
  axes: readonly number[];
}

export interface PadFrame {
  /** Actions that fire this frame. */
  actions: PadAction[];
  /** Pixels to scroll this frame: down is positive. */
  scroll: number;
  /** Any button pressed or stick moved: the player is on the pad. */
  touched: boolean;
}

const REPEATING: ReadonlySet<PadAction> = new Set([
  'up',
  'down',
  'left',
  'right',
  'moveUp',
  'moveDown',
]);

/**
 * One frame of the pads: what fires, from all connected pads together. A press fires
 * once; a direction held repeats. Only pads in the standard mapping are read: another
 * mapping's buttons mean other things.
 */
export function readPads(
  pads: readonly (PadLike | null)[],
  memory: PadMemory,
  now: number,
  layout: PadLayout,
  swap = false,
): PadFrame {
  const buttons = buttonsOf(layout, swap);
  const down = new Set<PadAction>();
  let scroll = 0;
  let touched = false;
  for (const pad of pads) {
    if (pad?.connected !== true || pad.mapping !== 'standard') continue;
    const pressed = (index: number | null) =>
      index !== null && pad.buttons[index]?.pressed === true;
    for (const [action, index] of Object.entries(buttons) as [PadAction, number | null][]) {
      if (pressed(index)) down.add(action);
    }
    const [lx = 0, ly = 0, , ry = 0] = pad.axes;
    if (lx <= -DEAD_ZONE) down.add('left');
    if (lx >= DEAD_ZONE) down.add('right');
    if (ly <= -DEAD_ZONE) down.add('up');
    if (ly >= DEAD_ZONE) down.add('down');
    // View held turns up and down into moving the focused row.
    if (down.has('view')) {
      if (down.delete('up')) down.add('moveUp');
      if (down.delete('down')) down.add('moveDown');
    }
    const lt = pad.buttons[LT]?.value ?? 0;
    const rt = pad.buttons[RT]?.value ?? 0;
    const stick = Math.abs(ry) >= 0.2 ? ry : 0;
    const push = rt - lt + stick;
    if (Math.abs(push) > 0.1) scroll += push;
    if (
      down.size > 0 ||
      Math.abs(push) > 0.1 ||
      pad.buttons.some((b) => b.pressed) ||
      pad.axes.some((a) => Math.abs(a) >= DEAD_ZONE)
    )
      touched = true;
  }
  const elapsed = memory.last === null ? 0 : Math.min(now - memory.last, 100);
  memory.last = now;
  const actions: PadAction[] = [];
  for (const action of down) {
    const next = memory.held.get(action);
    if (next === undefined) {
      actions.push(action);
      memory.held.set(action, REPEATING.has(action) ? now + FIRST_REPEAT_MS : Infinity);
    } else if (now >= next) {
      actions.push(action);
      memory.held.set(action, now + REPEAT_MS);
    }
  }
  for (const action of [...memory.held.keys()]) {
    if (!down.has(action)) memory.held.delete(action);
  }
  // View alone, pressed and let go: the big screen. With anything else it was a chord.
  if (down.has('view')) {
    memory.view ??= { used: false };
    if (down.size > 1) memory.view.used = true;
  } else if (memory.view !== null) {
    if (!memory.view.used && down.size === 0) actions.push('bigScreen');
    memory.view = null;
  }
  return {
    actions,
    scroll: Math.max(-1, Math.min(1, scroll)) * SCROLL_SPEED * (elapsed / 1000),
    touched,
  };
}
