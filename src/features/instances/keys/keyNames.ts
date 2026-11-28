// The game's key names (`key.keyboard.r`, `key.mouse.left`) for what the window
// catches, and the label shown for one. The names are the game's own, as the
// core lists them in `src-tauri/src/game_settings/keys.rs`.
import type { KeyAction } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';

/** The key name for a browser key code, or null for a key the game has no name for. */
export function keyFromCode(code: string): string | null {
  const letter = /^Key([A-Z])$/.exec(code);
  if (letter !== null) return `key.keyboard.${(letter[1] ?? '').toLowerCase()}`;
  const digit = /^Digit([0-9])$/.exec(code);
  if (digit !== null) return `key.keyboard.${digit[1] ?? ''}`;
  const f = /^F([1-9]|1[0-9])$/.exec(code);
  if (f !== null) return `key.keyboard.f${f[1] ?? ''}`;
  const pad = /^Numpad([0-9])$/.exec(code);
  if (pad !== null) return `key.keyboard.keypad.${pad[1] ?? ''}`;
  return Object.hasOwn(CODES, code) ? (CODES[code] ?? null) : null;
}

const CODES: Readonly<Record<string, string>> = {
  Minus: 'key.keyboard.minus',
  Equal: 'key.keyboard.equal',
  Backspace: 'key.keyboard.backspace',
  Tab: 'key.keyboard.tab',
  BracketLeft: 'key.keyboard.left.bracket',
  BracketRight: 'key.keyboard.right.bracket',
  Enter: 'key.keyboard.enter',
  ControlLeft: 'key.keyboard.left.control',
  ControlRight: 'key.keyboard.right.control',
  Semicolon: 'key.keyboard.semicolon',
  Quote: 'key.keyboard.apostrophe',
  Backquote: 'key.keyboard.grave.accent',
  ShiftLeft: 'key.keyboard.left.shift',
  ShiftRight: 'key.keyboard.right.shift',
  Backslash: 'key.keyboard.backslash',
  Comma: 'key.keyboard.comma',
  Period: 'key.keyboard.period',
  Slash: 'key.keyboard.slash',
  NumpadMultiply: 'key.keyboard.keypad.multiply',
  NumpadSubtract: 'key.keyboard.keypad.subtract',
  NumpadAdd: 'key.keyboard.keypad.add',
  NumpadDecimal: 'key.keyboard.keypad.decimal',
  NumpadDivide: 'key.keyboard.keypad.divide',
  NumpadEnter: 'key.keyboard.keypad.enter',
  NumpadEqual: 'key.keyboard.keypad.equal',
  AltLeft: 'key.keyboard.left.alt',
  AltRight: 'key.keyboard.right.alt',
  Space: 'key.keyboard.space',
  CapsLock: 'key.keyboard.caps.lock',
  NumLock: 'key.keyboard.num.lock',
  ScrollLock: 'key.keyboard.scroll.lock',
  PrintScreen: 'key.keyboard.print.screen',
  Pause: 'key.keyboard.pause',
  Home: 'key.keyboard.home',
  End: 'key.keyboard.end',
  PageUp: 'key.keyboard.page.up',
  PageDown: 'key.keyboard.page.down',
  Insert: 'key.keyboard.insert',
  Delete: 'key.keyboard.delete',
  ArrowUp: 'key.keyboard.up',
  ArrowDown: 'key.keyboard.down',
  ArrowLeft: 'key.keyboard.left',
  ArrowRight: 'key.keyboard.right',
  MetaLeft: 'key.keyboard.left.win',
  MetaRight: 'key.keyboard.right.win',
};

/** Whether a browser key code is a modifier key itself. */
export function isModifierKey(code: string): boolean {
  return Object.hasOwn(MODIFIER_KEYS, code);
}

/** The modifier keys themselves, which Forge also takes as a modifier of another. */
export const MODIFIER_KEYS: Readonly<Record<string, 'CONTROL' | 'SHIFT' | 'ALT'>> = {
  ControlLeft: 'CONTROL',
  ControlRight: 'CONTROL',
  ShiftLeft: 'SHIFT',
  ShiftRight: 'SHIFT',
  AltLeft: 'ALT',
  AltRight: 'ALT',
};

/** The key name for a mouse button (`MouseEvent.button`), or null past the eighth. */
export function keyFromButton(button: number): string | null {
  if (button === 0) return 'key.mouse.left';
  if (button === 1) return 'key.mouse.middle';
  if (button === 2) return 'key.mouse.right';
  // The browser counts from 0 (back is 3); the game names the fourth button 4.
  if (button >= 3 && button <= 7) return `key.mouse.${String(button + 1)}`;
  return null;
}

const SYMBOLS: Readonly<Record<string, string>> = {
  minus: '-',
  equal: '=',
  'left.bracket': '[',
  'right.bracket': ']',
  semicolon: ';',
  apostrophe: "'",
  'grave.accent': '`',
  backslash: '\\',
  comma: ',',
  period: '.',
  slash: '/',
  up: '↑',
  down: '↓',
  left: '←',
  right: '→',
  'print.screen': 'Print Screen',
  'page.up': 'Page Up',
  'page.down': 'Page Down',
  'num.lock': 'Num Lock',
  'scroll.lock': 'Scroll Lock',
  'caps.lock': 'Caps Lock',
  home: 'Home',
  end: 'End',
  insert: 'Insert',
  delete: 'Delete',
  pause: 'Pause',
  enter: 'Enter',
  tab: 'Tab',
  backspace: 'Backspace',
  escape: 'Esc',
};

const KEYPAD_MARKS: Readonly<Record<string, string>> = {
  'keypad.multiply': '*',
  'keypad.subtract': '-',
  'keypad.add': '+',
  'keypad.decimal': '.',
  'keypad.divide': '/',
  'keypad.equal': '=',
  'keypad.enter': 'Enter',
};

const SIDE_MODIFIERS: Readonly<Record<string, readonly ['left' | 'right', string]>> = {
  'left.control': ['left', 'Ctrl'],
  'right.control': ['right', 'Ctrl'],
  'left.shift': ['left', 'Shift'],
  'right.shift': ['right', 'Shift'],
  'left.alt': ['left', 'Alt'],
  'right.alt': ['right', 'Alt'],
  'left.win': ['left', 'Win'],
  'right.win': ['right', 'Win'],
};

const MODIFIER_LABELS = { CONTROL: 'Ctrl', SHIFT: 'Shift', ALT: 'Alt' } as const;

/** A key as the window shows it: `R`, `Space`, `Shift + R`, "Mouse button 4". */
export function keyLabel(key: string, modifier?: string | null): string {
  const t = strings.keyConflicts.keyNames;
  const k = strings.voice.keys;
  let label: string;
  if (key.startsWith('key.mouse.')) {
    const button = key.slice('key.mouse.'.length);
    label =
      button === 'left'
        ? t.mouseLeft
        : button === 'right'
          ? t.mouseRight
          : button === 'middle'
            ? t.mouseMiddle
            : t.mouseButton({ n: button });
  } else if (key.startsWith('key.keyboard.')) {
    const name = key.slice('key.keyboard.'.length);
    const pad = /^keypad\.([0-9])$/.exec(name);
    const side = Object.hasOwn(SIDE_MODIFIERS, name) ? SIDE_MODIFIERS[name] : undefined;
    if (name === 'space') {
      label = t.space;
    } else if (pad !== null) {
      label = k.numpad({ key: pad[1] ?? '' });
    } else if (Object.hasOwn(KEYPAD_MARKS, name)) {
      label = k.numpad({ key: KEYPAD_MARKS[name] ?? '' });
    } else if (side !== undefined) {
      label = side[0] === 'left' ? k.left({ key: side[1] }) : k.right({ key: side[1] });
    } else if (Object.hasOwn(SYMBOLS, name)) {
      label = SYMBOLS[name] ?? name;
    } else if (/^[a-z0-9]+$/.test(name)) {
      label = name.toUpperCase();
    } else {
      label = name;
    }
  } else {
    label = key;
  }
  const extra =
    modifier === 'CONTROL' || modifier === 'SHIFT' || modifier === 'ALT'
      ? MODIFIER_LABELS[modifier]
      : null;
  return extra === null ? label : `${extra} + ${label}`;
}

/** An action's name: the game's own from the launcher's catalog, a mod's from its files. */
export function actionName(action: KeyAction): string {
  const t = strings.keyConflicts;
  if (action.vanilla) {
    const hotbar = /^key\.hotbar\.([1-9])$/.exec(action.id);
    if (hotbar !== null) return t.vanilla.hotbar({ n: hotbar[1] ?? '' });
    const names = t.vanilla as unknown as Record<string, string | undefined>;
    const short = action.id.replace(/^key\./, '');
    const own = Object.hasOwn(names, short) ? names[short] : undefined;
    if (typeof own === 'string') return own;
  }
  return action.name ?? action.id;
}
