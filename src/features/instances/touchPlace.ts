import type { TouchItem, TouchLayoutFile, TouchPlaceFile } from '../../lib/contracts';
import { strings } from '../../lib/strings';

/**
 * Where a layout's touch controls are on a usual phone, for a picture where there is no
 * phone to ask (a layout from a friend in a chat on a computer). On a phone the
 * game screen's own code places them (`touch_pictures`). These are the rules of `place()`,
 * `arrange()` and `picture()` in TouchControls.kt and `preset()` in TouchLayout.kt, without
 * the buttons of mods; touchPlace.test.ts holds the sizes to the ones there.
 */

/** The phone the controls are designed on, in dp, and the game's own pixel there. */
export const SCREEN = { width: 888, height: 400 } as const;
const GAME_PIXEL = 16 / 11;

/** The sizes of TouchControls.kt, in dp. */
export const SIZES = {
  MAIN: 50,
  SMALL: 34,
  PAD: 150,
  STICK: 124,
  KNOB: 52,
  ATTACK: 56,
  TOUCH: 44,
  EDGE: 14,
} as const;
const GAP = 10;

type Preset = Pick<TouchLayoutFile, 'scheme' | 'opacity' | 'leftHanded'> & {
  controls?: Readonly<Record<string, TouchPlaceFile>>;
};

const sized = (size: number): TouchPlaceFile => ({ size });
const off: TouchPlaceFile = { hidden: true };

/** What each ready layout changes, in the game screen's order. */
const PRESETS: readonly Preset[] = [
  {},
  { controls: { sprint: off, jump: sized(1.2) } },
  { scheme: 'crosshair', controls: { attack: sized(1.25), use: sized(1.1) } },
  { controls: { pick: { x: 0.94, y: 0.38 }, swap: { x: 0.86, y: 0.38 } } },
  {
    // The buttons to hit and to use come out with their size, as on the game screen.
    controls: Object.fromEntries(
      [
        ...['pad', 'jump', 'sprint', 'sneak', 'attack', 'use'],
        ...['inventory', 'chat', 'view', 'pause', 'more'],
      ].map((id) => [id, { size: 1.3, hidden: false }]),
    ),
  },
  { opacity: 0.7, controls: { chat: off, view: off, more: off, sprint: off } },
  { leftHanded: true },
];

/** The buttons a layout may put on the screen besides, by their icons. */
const EXTRAS: Readonly<Record<string, string>> = {
  drop: 'drop',
  swap: 'swap',
  players: 'players',
  pick: 'pick',
  screenshot: 'screenshot',
  hideHud: 'hide-hud',
};

/** The names of the keys a player's own button presses, as the game screen shows them. */
function keyWord(code: number): string {
  if (code >= 29 && code <= 54) return String.fromCharCode(65 + code - 29);
  if (code >= 7 && code <= 16) return String(code - 7);
  if (code >= 131 && code <= 142) return `F${String(code - 130)}`;
  const t = strings.native.phoneEditor;
  const mouse = [t.mouseLeft, t.mouseRight, t.mouseMiddle, t.wheelUp, t.wheelDown];
  return mouse[code - 10_000] ?? NAMED[code] ?? '';
}
const NAMED: Readonly<Record<number, string>> = {
  19: '↑',
  20: '↓',
  21: '←',
  22: '→',
  55: ',',
  56: '.',
  57: 'Alt',
  59: 'Shift',
  61: 'Tab',
  62: '␣',
  66: 'Enter',
  67: 'Backspace',
  68: '`',
  69: '-',
  70: '=',
  71: '[',
  72: ']',
  73: '\\',
  74: ';',
  75: "'",
  76: '/',
  111: 'Esc',
  113: 'Ctrl',
};
/** A button of the mouse alone has its icon here, in place of its words. */
const MOUSE: Readonly<Record<number, string>> = { 10000: 'attack', 10001: 'use', 10002: 'pick' };

interface Box {
  x: number;
  y: number;
  size: number;
}

/** The controls of a layout, as shares of the screen. */
export function placeLayout(file: TouchLayoutFile): TouchItem[] {
  const { width: w, height: h } = SCREEN;
  const { MAIN, SMALL, PAD, STICK, KNOB, ATTACK, TOUCH, EDGE } = SIZES;
  // A ready layout is written by its place alone.
  const ready =
    file.preset !== undefined && file.controls === undefined && file.keys === undefined
      ? PRESETS[file.preset]
      : undefined;
  const from: TouchLayoutFile = { ...file, ...ready };
  const places = from.controls ?? {};
  const cross = from.scheme === 'pad';
  const aims = from.scheme === 'crosshair';
  const left = from.leftHanded === true;
  const safe = { left: EDGE, top: EDGE, wide: w - 2 * EDGE, tall: h - 2 * EDGE };

  const row = EDGE + TOUCH / 2 + (left ? 66 : 0);
  const along = (n: number) => EDGE + TOUCH * (n + 0.5) + GAP * n;
  const hotbarEnd = (Math.floor(Math.ceil(w / GAME_PIXEL) / 2 - 91) + 182) * GAME_PIXEL;
  const usual: Record<string, Box> = {
    pad: { x: 102, y: h - 130, size: cross ? PAD : STICK },
    jump: { x: w - 64, y: h - 148, size: MAIN },
    sprint: { x: w - 124, y: h - 118, size: MAIN },
    sneak: { x: w - 64, y: h - 89, size: MAIN },
    attack: { x: w - 64, y: h - 224, size: ATTACK },
    use: { x: w - 136, y: h - 195, size: MAIN },
    inventory: { x: hotbarEnd + GAP + TOUCH / 2, y: h - 36, size: SMALL },
    pause: { x: along(0), y: row, size: SMALL },
    chat: { x: along(1), y: row, size: SMALL },
    view: { x: along(2), y: row, size: SMALL },
    more: { x: along(3), y: row, size: SMALL },
  };
  const shown: Record<string, boolean> = {
    sneak: !cross,
    attack: aims || places.attack?.hidden === false,
    use: aims || places.use?.hidden === false,
  };

  const items: TouchItem[] = [];
  const add = (kind: TouchItem['kind'], box: Box, seen: number, face: Partial<TouchItem> = {}) => {
    items.push({
      kind,
      x: (box.x - box.size / 2) / w,
      y: (box.y - box.size / 2) / h,
      w: box.size / w,
      h: box.size / h,
      seen: seen * (from.opacity ?? 1),
      ...face,
    });
  };
  // A control at its place, inside the safe area.
  const fit = (box: Box, at: TouchPlaceFile | undefined): Box => {
    const size = box.size * (at?.size ?? 1);
    const inside = (middle: number, start: number, room: number) =>
      Math.min(Math.max(middle, start + size / 2), start + room - size / 2);
    return {
      size,
      x: inside(at?.x === undefined ? box.x : safe.left + at.x * safe.wide, safe.left, safe.wide),
      y: inside(at?.y === undefined ? box.y : safe.top + at.y * safe.tall, safe.top, safe.tall),
    };
  };

  for (const [id, box] of Object.entries(usual)) {
    const at = places[id];
    if (shown[id] === false || (at?.hidden === true && id !== 'pause')) continue;
    const there = fit(left ? { ...box, x: w - box.x } : box, at);
    const seen = at?.opacity ?? 1;
    if (id !== 'pad') {
      add('key', there, seen, { icon: id });
    } else if (cross) {
      const gap = (GAP * there.size) / PAD;
      const cell = (there.size - 2 * gap) / 3;
      const part = (column: number, line: number, icon: string) => {
        const step = cell + gap;
        const x = there.x + (column - 1) * step;
        add('key', { x, y: there.y + (line - 1) * step, size: cell }, seen, { icon });
      };
      part(1, 0, 'dpad-up');
      part(0, 1, 'dpad-left');
      part(2, 1, 'dpad-right');
      part(1, 2, 'dpad-down');
      part(1, 1, 'sneak');
    } else {
      add('base', there, seen);
      add('key', { ...there, size: (KNOB * there.size) / STICK }, seen);
    }
  }
  for (const [id, icon] of Object.entries(EXTRAS)) {
    const at = places[id];
    if (at?.x === undefined || at.y === undefined || at.hidden === true) continue;
    add('key', fit({ x: 0, y: 0, size: MAIN }, at), at.opacity ?? 1, { icon });
  }
  for (const key of from.keys ?? []) {
    const word = key.label ?? [key.key, ...(key.with ?? [])].map(keyWord).join(' + ');
    const alone = key.label === undefined && (key.with ?? []).length === 0;
    const icon = alone ? MOUSE[key.key] : undefined;
    add(
      'key',
      fit({ x: 0, y: 0, size: MAIN }, key),
      key.opacity ?? 1,
      icon === undefined ? { word } : { icon },
    );
  }
  if (aims) items.push({ kind: 'cross', x: 0.5, y: 0.5, w: 0, h: 0, seen: 1 });
  return items;
}
