// The launcher with a gamepad: while a pad is connected and the window has the
// focus, its buttons move the keyboard's focus and press what it is on. The mode turns
// on at the first press and off at the first mouse move, key or touch; nothing of the
// pad leaves this window (its name stays on this computer, as).
import { useEffect, useRef } from 'react';
import { ipc } from '../../../lib/ipc';
import { connectedPad } from '../gamepad';
import { padLayout, padMemory, readPads, type PadAction, type PadLike } from './padInput';
import { padModeAllowed, padModeState, setPadMode } from './padMode';
import { playPadSound, soundOf } from './padSounds';
import { focusScope, focusables, nearest, nextFocus, scroller, type Direction } from './spatial';

/** What the launcher does for the presses that are not about the focus. */
export interface PadHandlers {
  /** Y: the search (the command palette). */
  onSearch: () => void;
  /** LB and RB: the screen before or after in the rail. */
  onSection: (step: -1 | 1) => void;
  /** B with nothing open to close: back to Installations. */
  onBack: () => void;
  /** View alone: the big screen on or off. */
  onBigScreen?: () => void;
}

/** A pointer that moved less than this did not move (a table knocked). */
const STILL_PX = 6;

function active(): HTMLElement | null {
  const element = document.activeElement;
  return element instanceof HTMLElement && element !== document.body ? element : null;
}

function show(element: HTMLElement) {
  // Shown as a key's move is, so a control that draws its own ring for the keys
  // (a pill over a hidden choice) draws it for the pad too.
  element.focus({ preventScroll: true, focusVisible: true });
  element.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}

/** After a change of screen: the new screen's first control takes the focus, once it is
 * drawn, unless something took it already. */
function focusPage() {
  setTimeout(() => {
    if (active() !== null) return;
    const main = document.querySelector('main');
    const first = main === null ? undefined : focusables(main)[0];
    const target = first ?? document.querySelector<HTMLElement>('nav [aria-current="page"]');
    if (target !== null) show(target);
  }, 60);
}

/** Sets a form control's value as typing would, so React hears it. */
function setValue(element: HTMLInputElement | HTMLSelectElement, value: string) {
  const proto =
    element instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(element, value);
  element.dispatchEvent(new Event('input', { bubbles: true }));
  element.dispatchEvent(new Event('change', { bubbles: true }));
}

const TEXT_TYPES = new Set(['text', 'search', 'email', 'url', 'number', 'password', 'tel', '']);

/** Left and right on a slider or a list change it, as the arrow keys do. */
function adjust(element: HTMLElement, direction: Direction): boolean {
  // A choice of a group moves to the next choice that way and takes it, as the arrows
  // do; past the group's end the move leaves it.
  if (element instanceof HTMLInputElement && element.type === 'radio' && element.name !== '') {
    const group = [
      ...(element.form ?? document).querySelectorAll<HTMLInputElement>(
        `input[type="radio"][name="${CSS.escape(element.name)}"]`,
      ),
    ].filter((radio) => !radio.disabled && radio.getAttribute('aria-disabled') !== 'true');
    const next = nearest(element, direction, group);
    if (next === null) return false;
    show(next);
    next.click();
    return true;
  }
  if (direction !== 'left' && direction !== 'right') return false;
  // On the screen right is more, whatever the writing direction.
  const rtl = getComputedStyle(element).direction === 'rtl';
  const more = (direction === 'right') !== rtl;
  if (element instanceof HTMLInputElement && element.type === 'range') {
    if (more) element.stepUp();
    else element.stepDown();
    setValue(element, element.value);
    return true;
  }
  if (element instanceof HTMLSelectElement) {
    const next = element.selectedIndex + (more ? 1 : -1);
    const option = element.options[next];
    if (option === undefined || option.disabled) return true;
    setValue(element, option.value);
    return true;
  }
  return false;
}

/** The "…" menu nearest to the focus: in its row, else further out. */
function moreButton(from: HTMLElement | null): HTMLElement | null {
  for (let node = from; node !== null; node = node.parentElement) {
    const found = [...node.querySelectorAll<HTMLElement>('button[aria-haspopup="menu"]')].find(
      (button) => button.getBoundingClientRect().width > 0 && !button.closest('nav'),
    );
    if (found !== undefined) return found;
  }
  return null;
}

const ARROWS: Record<Direction, string> = {
  up: 'ArrowUp',
  down: 'ArrowDown',
  left: 'ArrowLeft',
  right: 'ArrowRight',
};

/** Roles whose controls move by the arrows themselves (WAI-ARIA's composite widgets). */
const ARROW_ROLES = new Set([
  'combobox',
  'menuitem',
  'menuitemradio',
  'menuitemcheckbox',
  'option',
  'tab',
  'radio',
  'slider',
  'spinbutton',
  'gridcell',
  'treeitem',
]);
const ARROW_WIDGETS =
  '[role="menu"], [role="menubar"], [role="listbox"], [role="tablist"], [role="radiogroup"], [role="grid"], [role="tree"], [role="treegrid"], [role="toolbar"], [data-pad-arrows]';

/** A box whose pictures turn with the arrows (a viewer); LB and RB turn them. */
export const PAGES = '[data-pad-pages]';
/** A list whose rows move with Alt and the arrows; View and up or down move them. */
export const MOVABLE = '[data-pad-move]';

/** The topmost open dialog, or null. */
export function topModal(): HTMLElement | null {
  const dialogs = [...document.querySelectorAll<HTMLElement>('[aria-modal="true"]')];
  return dialogs.at(-1) ?? null;
}

/** Whether the arrows are the control's own: a widget's part, or a part marked for it.
 * A plain button gets none (a menu button would open on Down). */
function takesArrows(element: HTMLElement): boolean {
  const role = element.getAttribute('role');
  if (role !== null && ARROW_ROLES.has(role)) return true;
  return element.closest(ARROW_WIDGETS) !== null;
}

/**
 * Whether a tab or a choice of a row has no neighbour of its group that way: across the
 * group (left from a column of tabs) or past its end. Its arrows would go round the group
 * or change the choice, so the pad's move leaves it for the screen instead.
 */
function atGroupEdge(element: HTMLElement, direction: Direction): boolean {
  const role = element.getAttribute('role');
  if (role !== 'tab' && role !== 'radio') return false;
  if (element instanceof HTMLInputElement) return false;
  const group = element.closest(role === 'tab' ? '[role="tablist"]' : '[role="radiogroup"]');
  if (group === null) return false;
  const items = [...group.querySelectorAll<HTMLElement>(`[role="${role}"]`)].filter(
    (item) =>
      !(item instanceof HTMLButtonElement && item.disabled) &&
      item.getAttribute('aria-disabled') !== 'true',
  );
  return nearest(element, direction, items) === null;
}

/** Sends a key as if pressed; true when something took it (prevented its default). */
function key(target: HTMLElement | Document, name: string, alt = false) {
  const event = new KeyboardEvent('keydown', {
    key: name,
    altKey: alt,
    bubbles: true,
    cancelable: true,
  });
  target.dispatchEvent(event);
  return event.defaultPrevented;
}

/** The launcher's keyboard while it is open: the pad's other buttons are its keys. */
export const KEYS = '[data-pad-keys]';

const KEYBOARD_ACTIONS: Partial<Record<PadAction, string>> = {
  more: 'erase',
  search: 'space',
  play: 'done',
};

/** Sends a press to the open keyboard; true when one is open and the press is its. */
function keyboardAction(action: PadAction): boolean {
  const keyboard = topModal();
  if (keyboard?.matches(KEYS) !== true) return false;
  let name = KEYBOARD_ACTIONS[action];
  if (action === 'prevSection' || action === 'nextSection') {
    // The shoulders move the caret the way they are drawn: the left one to the left.
    const left = action === 'prevSection';
    name = left !== (document.documentElement.dir === 'rtl') ? 'caretBack' : 'caretOn';
  }
  if (name === undefined) return false;
  keyboard.dispatchEvent(new CustomEvent('pad-key', { detail: name }));
  return true;
}

/** Runs one action of the pad; false when it did nothing (the focus at an edge). */
export function runPadAction(action: PadAction, handlers: PadHandlers): boolean {
  const current = active();
  if (keyboardAction(action)) return true;
  switch (action) {
    case 'up':
    case 'down':
    case 'left':
    case 'right': {
      if (current !== null && adjust(current, action)) return true;
      // A control that takes the arrows itself (a menu, a list, tabs, the search's rows)
      // moves as with the keys; one that does not, or a key it lets pass, leaves the
      // move to the screen.
      if (
        current !== null &&
        takesArrows(current) &&
        !atGroupEdge(current, action) &&
        key(current, ARROWS[action])
      )
        return true;
      const scope = focusScope();
      // Nothing in the scope has the focus yet, or a box around its controls has it (a
      // dialog that took the focus itself): its first control takes it.
      const controls = focusables(scope);
      const inside =
        current !== null &&
        (scope === document || scope.contains(current)) &&
        !controls.some((control) => control !== current && current.contains(control));
      const next = inside ? nextFocus(current, action, scope) : (controls[0] ?? null);
      if (next !== null) {
        show(next);
        return true;
      }
      if (action === 'left' || action === 'right') return false;
      // Nothing that way: the page scrolls, while it can.
      const page = scroller(current);
      const down = action === 'down';
      const can = down
        ? page.scrollTop + page.clientHeight < page.scrollHeight - 1
        : page.scrollTop > 0;
      if (can) page.scrollBy({ top: (down ? 1 : -1) * innerHeight * 0.4 });
      return can;
    }
    case 'accept': {
      if (current === null) {
        const first = focusables(focusScope())[0];
        if (first !== undefined) show(first);
        return true;
      }
      // An open list of choices: its highlighted choice, as Enter.
      if (
        current.getAttribute('role') === 'combobox' &&
        current.getAttribute('aria-expanded') === 'true' &&
        !(current instanceof HTMLInputElement) &&
        key(current, 'Enter')
      )
        return true;
      // A field with rows under it (the search): its chosen row, as Enter, once something
      // is typed; an empty one takes the keyboard below, to type in.
      if (
        current instanceof HTMLInputElement &&
        current.value !== '' &&
        (current.getAttribute('role') === 'combobox' ||
          current.hasAttribute('aria-activedescendant')) &&
        key(current, 'Enter')
      )
        return true;
      if (
        (current instanceof HTMLInputElement && TEXT_TYPES.has(current.type)) ||
        current instanceof HTMLTextAreaElement
      ) {
        // The launcher's own keyboard (keyboard/PadKeyboard.tsx).
        current.dispatchEvent(new CustomEvent('pad-keyboard', { bubbles: true }));
        return true;
      }
      if (current instanceof HTMLSelectElement) {
        // The next choice that can be chosen, round to the first.
        const count = current.options.length;
        for (let step = 1; step < count; step += 1) {
          const option = current.options[(current.selectedIndex + step) % count];
          if (option !== undefined && !option.disabled) {
            setValue(current, option.value);
            break;
          }
        }
        return true;
      }
      current.click();
      return true;
    }
    case 'back': {
      // A dialog, a menu or a form closes on Escape; nothing to close goes back.
      const modal = document.querySelector('[aria-modal="true"], [role="menu"]') !== null;
      const handled = key(current ?? document, 'Escape');
      if (!handled && !modal) {
        handlers.onBack();
        focusPage();
      }
      return true;
    }
    case 'more':
      moreButton(current)?.click();
      return true;
    case 'search':
      handlers.onSearch();
      return true;
    case 'prevSection':
    case 'nextSection': {
      const modal = topModal();
      if (modal === null) {
        handlers.onSection(action === 'nextSection' ? 1 : -1);
        focusPage();
        return true;
      }
      // A viewer turns its pictures with the arrows wherever the focus is in it; the
      // shoulders turn them too, as drawn: the left one to the left.
      const pages = modal.matches(PAGES) ? modal : modal.querySelector<HTMLElement>(PAGES);
      if (pages !== null) key(pages, action === 'nextSection' ? 'ArrowRight' : 'ArrowLeft');
      return true;
    }
    case 'moveUp':
    case 'moveDown':
      // A row of a list the player orders moves as with Alt and the arrows.
      return (
        current?.closest(MOVABLE) != null &&
        key(current, action === 'moveUp' ? 'ArrowUp' : 'ArrowDown', true)
      );
    case 'play':
      // Under a dialog the launch bar waits, as its hint says.
      if (topModal() !== null) return false;
      document.querySelector<HTMLElement>('[data-pad-play]:not([disabled])')?.click();
      return true;
    case 'view':
      return true;
    case 'bigScreen':
      if (topModal() !== null || handlers.onBigScreen === undefined) return false;
      handlers.onBigScreen();
      return true;
  }
}

/**
 * Drives the launcher from a gamepad while one is connected: polls the pads once a
 * frame, turns the mode on at a press and off at the mouse, keys or touch.
 */
export function useGamepadMode(handlers: PadHandlers) {
  const latest = useRef(handlers);
  // The handlers of the last render, for the loop that outlives it.
  useEffect(() => {
    latest.current = handlers;
  });
  useEffect(() => {
    if (typeof navigator.getGamepads !== 'function') return;
    const memory = padMemory();
    let frame: number | null = null;
    let counted = false;
    const pads = (): (PadLike | null)[] => {
      try {
        return [...navigator.getGamepads()];
      } catch {
        return [];
      }
    };
    const tick = (now: number) => {
      frame = null;
      const list = pads();
      if (!list.some((pad) => pad?.connected === true)) return;
      frame = requestAnimationFrame(tick);
      if (!document.hasFocus() || !padModeAllowed()) return;
      const layout = padLayout(connectedPad());
      const { actions, scroll, touched } = readPads(list, memory, now, layout);
      if (touched && !padModeState().on) {
        setPadMode({ on: true, layout });
        if (!counted) {
          counted = true;
          void ipc.statsPadMode().catch(() => undefined);
        }
        // The first press shows where the focus is; it does nothing else, nor does View
        // held for it when it is let go.
        if (memory.view !== null) memory.view.used = true;
        if (active() === null) {
          const first = focusables(focusScope())[0];
          if (first !== undefined) show(first);
        }
        return;
      }
      if (padModeState().layout !== layout) setPadMode({ layout });
      for (const action of actions) {
        const did = runPadAction(action, latest.current);
        const sound = soundOf(action, did);
        if (sound !== null) playPadSound(sound);
      }
      if (scroll !== 0) scroller(active()).scrollBy({ top: scroll });
    };
    const start = () => {
      frame ??= requestAnimationFrame(tick);
    };
    // The mouse, the keys or a touch: the player left the pad.
    let pointer: { x: number; y: number } | null = null;
    const leave = () => {
      if (padModeState().on) setPadMode({ on: false });
    };
    const onMove = (event: MouseEvent) => {
      if (!event.isTrusted) return;
      if (pointer === null) pointer = { x: event.screenX, y: event.screenY };
      if (Math.hypot(event.screenX - pointer.x, event.screenY - pointer.y) > STILL_PX) {
        pointer = { x: event.screenX, y: event.screenY };
        leave();
      }
    };
    const onInput = (event: Event) => {
      if (event.isTrusted) leave();
    };
    window.addEventListener('gamepadconnected', start);
    window.addEventListener('focus', start);
    window.addEventListener('mousemove', onMove, { passive: true });
    window.addEventListener('mousedown', onInput, { passive: true });
    window.addEventListener('keydown', onInput, { passive: true });
    window.addEventListener('touchstart', onInput, { passive: true });
    window.addEventListener('wheel', onInput, { passive: true });
    start();
    return () => {
      if (frame !== null) cancelAnimationFrame(frame);
      window.removeEventListener('gamepadconnected', start);
      window.removeEventListener('focus', start);
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mousedown', onInput);
      window.removeEventListener('keydown', onInput);
      window.removeEventListener('touchstart', onInput);
      window.removeEventListener('wheel', onInput);
      setPadMode({ on: false });
    };
  }, []);
}
