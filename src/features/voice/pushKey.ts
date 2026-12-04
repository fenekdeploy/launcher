import { useEffect, useRef } from 'react';
import type { VoiceSettings } from '../../lib/contracts';
import { typing } from '../../lib/focus';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useVoice } from './useVoice';

/** `KeyboardEvent.code` to the name the core reads the key by (voice::key,
 * device_query's names). Keys the core cannot read are left out. */
const CODES: Readonly<Record<string, string>> = {
  Space: 'Space',
  Enter: 'Enter',
  Backspace: 'Backspace',
  Tab: 'Tab',
  CapsLock: 'CapsLock',
  ShiftLeft: 'LShift',
  ShiftRight: 'RShift',
  ControlLeft: 'LControl',
  ControlRight: 'RControl',
  AltLeft: 'LAlt',
  AltRight: 'RAlt',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  Insert: 'Insert',
  Delete: 'Delete',
  Backquote: 'Grave',
  Minus: 'Minus',
  Equal: 'Equal',
  BracketLeft: 'LeftBracket',
  BracketRight: 'RightBracket',
  Backslash: 'BackSlash',
  Semicolon: 'Semicolon',
  Quote: 'Apostrophe',
  Comma: 'Comma',
  Period: 'Dot',
  Slash: 'Slash',
  NumpadAdd: 'NumpadAdd',
  NumpadSubtract: 'NumpadSubtract',
  NumpadMultiply: 'NumpadMultiply',
  NumpadDivide: 'NumpadDivide',
  NumpadDecimal: 'NumpadDecimal',
  NumpadEqual: 'NumpadEquals',
};

/** The first group of `pattern` in `text`, if it matches. */
const group = (pattern: RegExp, text: string) => pattern.exec(text)?.[1];

/** The name of the key pressed, or null for one that cannot be the key. */
export function keyName(code: string): string | null {
  const letter = group(/^Key([A-Z])$/, code);
  if (letter !== undefined) return letter;
  const digit = group(/^Digit([0-9])$/, code);
  if (digit !== undefined) return `Key${digit}`;
  const pad = group(/^Numpad([0-9])$/, code);
  if (pad !== undefined) return `Numpad${pad}`;
  if (/^F([1-9]|1[0-9]|20)$/.test(code)) return code;
  return Object.hasOwn(CODES, code) ? (CODES[code] ?? null) : null;
}

/** The name of a mouse button (`MouseEvent.button`): the middle and the side ones. */
export function buttonName(button: number): string | null {
  if (button === 1) return 'MouseMiddle';
  if (button === 3) return 'Mouse4';
  if (button === 4) return 'Mouse5';
  return null;
}

/** How a key's name reads to the player. */
export function keyLabel(name: string): string {
  const k = strings.voice.keys;
  const side = /^([LR])(Shift|Control|Alt)$/.exec(name);
  if (side !== null) {
    const key = side[2] === 'Control' ? 'Ctrl' : (side[2] ?? '');
    return side[1] === 'L' ? k.left({ key }) : k.right({ key });
  }
  if (name === 'MouseMiddle') return k.mouseMiddle;
  if (name === 'Mouse4') return k.mouse({ number: 4 });
  if (name === 'Mouse5') return k.mouse({ number: 5 });
  if (name === 'Space') return k.space;
  const digit = group(/^Key([0-9])$/, name);
  if (digit !== undefined) return digit;
  const pad = group(/^Numpad([0-9])$/, name);
  if (pad !== undefined) return k.numpad({ key: pad });
  const padMarks: Readonly<Record<string, string>> = {
    NumpadAdd: '+',
    NumpadSubtract: '-',
    NumpadMultiply: '*',
    NumpadDivide: '/',
    NumpadDecimal: '.',
    NumpadEquals: '=',
  };
  if (Object.hasOwn(padMarks, name)) return k.numpad({ key: padMarks[name] ?? '' });
  const marks: Readonly<Record<string, string>> = {
    Grave: '`',
    Minus: '-',
    Equal: '=',
    LeftBracket: '[',
    RightBracket: ']',
    BackSlash: '\\',
    Semicolon: ';',
    Apostrophe: "'",
    Comma: ',',
    Dot: '.',
    Slash: '/',
    Up: '↑',
    Down: '↓',
    Left: '←',
    Right: '→',
    CapsLock: 'Caps Lock',
    PageUp: 'Page Up',
    PageDown: 'Page Down',
  };
  return Object.hasOwn(marks, name) ? (marks[name] ?? name) : name;
}

/** While a call or the microphone check uses push-to-talk, the key pressed in the
 * launcher's own window holds the microphone open too: the core reads the key over
 * other windows, and under Wayland it hears only this way. When the system refuses
 * global reads (`keyWindowOnly`), the mute and deafen hotkeys also toggle here. The
 * key still does what it does here (it types, it scrolls). */
export function usePushToTalk(voice: VoiceSettings) {
  const { state } = useVoice();
  const live = state.room !== null || state.testing;
  const key = voice.activation === 'push' && live ? voice.pushKey : null;
  const mutedRef = useRef(state.muted);
  const deafenedRef = useRef(state.deafened);
  useEffect(() => {
    mutedRef.current = state.muted;
    deafenedRef.current = state.deafened;
  }, [state.muted, state.deafened]);

  useEffect(() => {
    if (key === null) return;
    let held = false;
    const hold = (on: boolean) => {
      if (held === on) return;
      held = on;
      void ipc.voiceHold(on).catch(() => undefined);
    };
    const down = (event: KeyboardEvent) => {
      if (!event.repeat && keyName(event.code) === key) hold(true);
    };
    const up = (event: KeyboardEvent) => {
      if (keyName(event.code) === key) hold(false);
    };
    const press = (event: MouseEvent) => {
      if (buttonName(event.button) === key) hold(true);
    };
    const release = (event: MouseEvent) => {
      if (buttonName(event.button) === key) hold(false);
    };
    const away = () => {
      hold(false);
    };
    window.addEventListener('keydown', down, true);
    window.addEventListener('keyup', up, true);
    window.addEventListener('mousedown', press, true);
    window.addEventListener('mouseup', release, true);
    window.addEventListener('blur', away);
    return () => {
      window.removeEventListener('keydown', down, true);
      window.removeEventListener('keyup', up, true);
      window.removeEventListener('mousedown', press, true);
      window.removeEventListener('mouseup', release, true);
      window.removeEventListener('blur', away);
      hold(false);
    };
  }, [key]);

  const muteKey = state.room !== null && state.keyWindowOnly ? voice.muteKey : null;
  const deafenKey = state.room !== null && state.keyWindowOnly ? voice.deafenKey : null;
  useEffect(() => {
    if (muteKey === null && deafenKey === null) return;
    const trigger = (pressed: string | null) => {
      if (pressed === null) return;
      if (pressed === muteKey) {
        const next = !mutedRef.current;
        mutedRef.current = next;
        void ipc.voiceSet({ muted: next }).catch(() => undefined);
      }
      if (pressed === deafenKey) {
        const next = !deafenedRef.current;
        deafenedRef.current = next;
        void ipc.voiceSet({ deafened: next }).catch(() => undefined);
      }
    };
    // A key typed into a field (the chat, a search) is a letter there, not a toggle.
    const down = (event: KeyboardEvent) => {
      if (!event.repeat && !typing(event.target)) trigger(keyName(event.code));
    };
    const press = (event: MouseEvent) => {
      trigger(buttonName(event.button));
    };
    window.addEventListener('keydown', down, true);
    window.addEventListener('mousedown', press, true);
    return () => {
      window.removeEventListener('keydown', down, true);
      window.removeEventListener('mousedown', press, true);
    };
  }, [muteKey, deafenKey]);
}
