import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  buttonsOf,
  DEAD_ZONE,
  FIRST_REPEAT_MS,
  glyphOf,
  padLayout,
  padMemory,
  readPads,
  REPEAT_MS,
  type PadLike,
} from './padInput';
import { PadHints } from './PadHints';
import { allowPadMode, padModeAllowed, padModeState, setPadMode } from './padMode';
import { PadModeSettings } from './PadModeSettings';
import { distance, focusables, focusScope, nextFocus } from './spatial';
import { runPadAction, type PadHandlers } from './useGamepadMode';

/** A pad in the standard mapping with `pressed` buttons down and the sticks at `axes`. */
function pad(pressed: number[] = [], axes: number[] = [0, 0, 0, 0], mapping = 'standard'): PadLike {
  return {
    connected: true,
    mapping,
    buttons: Array.from({ length: 17 }, (_, i) => ({
      pressed: pressed.includes(i),
      value: pressed.includes(i) ? 1 : 0,
    })),
    axes,
  };
}

/** Gives `element` a box on the screen, as jsdom draws none. */
function place(element: Element, left: number, top: number, width = 100, height = 30) {
  element.getBoundingClientRect = () => ({
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
    x: left,
    y: top,
    toJSON: () => ({}),
  });
}

function byId(id: string): HTMLElement {
  const element = document.getElementById(id);
  if (element === null) throw new Error(`no #${id}`);
  return element;
}

function handlers(): PadHandlers & { calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    onSearch: () => calls.push('search'),
    onSection: (step) => calls.push(`section ${String(step)}`),
    onBack: () => calls.push('back'),
  };
}

// jsdom draws nothing, so it scrolls nothing into view.
Element.prototype.scrollIntoView = () => undefined;

afterEach(() => {
  document.body.innerHTML = '';
  setPadMode({ on: false, layout: 'xbox' });
  localStorage.clear();
});

describe('reading the pads', () => {
  it('knows a pad by its name', () => {
    expect(padLayout(null)).toBe('xbox');
    expect(padLayout('Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e)')).toBe('xbox');
    expect(padLayout('Steam Deck Controller')).toBe('xbox');
    expect(padLayout('DualSense Wireless Controller')).toBe('playstation');
    expect(padLayout('Wireless Controller')).toBe('playstation');
    expect(padLayout('Nintendo Switch Pro Controller')).toBe('nintendo');
    expect(padLayout('057e-2009-Pro Controller')).toBe('nintendo');
    expect(padLayout('<img src=x onerror=alert(1)>')).toBe('xbox');
  });

  it('swaps the face buttons on a Nintendo pad and on the player’s choice', () => {
    expect(buttonsOf('xbox').accept).toBe(0);
    expect(buttonsOf('xbox').back).toBe(1);
    expect(buttonsOf('nintendo').accept).toBe(1);
    expect(buttonsOf('nintendo').back).toBe(0);
    expect(buttonsOf('xbox', true).accept).toBe(1);
    expect(buttonsOf('nintendo', true).accept).toBe(0);
    expect(buttonsOf('playstation')).toEqual(buttonsOf('xbox'));
  });

  it('names the buttons as each pad prints them', () => {
    expect(glyphOf('xbox', 'accept')).toBe('A');
    expect(glyphOf('playstation', 'accept')).toBe('✕');
    expect(glyphOf('playstation', 'back')).toBe('○');
    expect(glyphOf('nintendo', 'accept')).toBe('A');
    expect(glyphOf('nintendo', 'search')).toBe('Y');
    expect(glyphOf('nintendo', 'nextSection')).toBe('R');
    expect(glyphOf('xbox', 'play')).toBe('☰');
  });

  it('fires a press once and repeats a held direction', () => {
    const memory = padMemory();
    expect(readPads([pad([0, 13])], memory, 0, 'xbox').actions).toEqual(['down', 'accept']);
    expect(readPads([pad([0, 13])], memory, 16, 'xbox').actions).toEqual([]);
    expect(readPads([pad([0, 13])], memory, FIRST_REPEAT_MS, 'xbox').actions).toEqual(['down']);
    expect(readPads([pad([0, 13])], memory, FIRST_REPEAT_MS + 16, 'xbox').actions).toEqual([]);
    expect(readPads([pad([0, 13])], memory, FIRST_REPEAT_MS + REPEAT_MS, 'xbox').actions).toEqual([
      'down',
    ]);
    // Let go and pressed again: a new press.
    expect(readPads([pad()], memory, 1000, 'xbox').actions).toEqual([]);
    expect(readPads([pad([0])], memory, 1016, 'xbox').actions).toEqual(['accept']);
  });

  it('turns up and down into moving a row while View is held', () => {
    const memory = padMemory();
    expect(readPads([pad([8, 13])], memory, 0, 'xbox').actions).toEqual(['view', 'moveDown']);
    expect(readPads([pad([8, 13])], memory, FIRST_REPEAT_MS, 'xbox').actions).toEqual(['moveDown']);
    // The stick too, and left and right stay what they are.
    expect(readPads([pad([8], [-1, -1, 0, 0])], memory, 2000, 'xbox').actions).toEqual([
      'left',
      'moveUp',
    ]);
    expect(glyphOf('xbox', 'view')).toBe('⧉');
    expect(glyphOf('nintendo', 'view')).toBe('−');
  });

  it('reads the left stick past its dead zone only', () => {
    const memory = padMemory();
    expect(readPads([pad([], [DEAD_ZONE - 0.01, 0, 0, 0])], memory, 0, 'xbox')).toMatchObject({
      actions: [],
      touched: false,
    });
    expect(readPads([pad([], [-0.9, 0, 0, 0])], memory, 16, 'xbox').actions).toEqual(['left']);
    expect(readPads([pad([], [0, 0.9, 0, 0])], memory, 32, 'xbox').actions).toEqual(['down']);
  });

  it('scrolls with the triggers and the right stick, by the time gone', () => {
    const memory = padMemory();
    const press = (value: number, axes = [0, 0, 0, 0]) => {
      const p = pad([], axes);
      return { ...p, buttons: p.buttons.map((b, i) => (i === 7 ? { pressed: true, value } : b)) };
    };
    expect(readPads([press(1)], memory, 0, 'xbox').scroll).toBe(0);
    const down = readPads([press(1)], memory, 50, 'xbox');
    expect(down.scroll).toBeGreaterThan(0);
    expect(down.touched).toBe(true);
    const up = readPads([pad([], [0, 0, 0, -1])], memory, 100, 'xbox');
    expect(up.scroll).toBeLessThan(0);
    // A frame after a long pause does not jump the page.
    expect(readPads([press(1)], memory, 10_000, 'xbox').scroll).toBe(down.scroll * 2);
  });

  it('reads only pads in the standard mapping, and survives junk', () => {
    const memory = padMemory();
    expect(readPads([pad([0], [0, 0, 0, 0], '')], memory, 0, 'xbox').actions).toEqual([]);
    const junk = {
      connected: true,
      mapping: 'standard',
      buttons: [],
      axes: [Number.NaN, Infinity],
    } as PadLike;
    expect(readPads([null, junk], memory, 16, 'xbox')).toMatchObject({
      actions: ['down'],
      scroll: 0,
    });
  });
});

describe('moving the focus', () => {
  it('goes to the nearest control the way pointed, the row below before the far side', () => {
    document.body.innerHTML = `
      <button id="a">A</button><button id="b">B</button>
      <button id="c">C</button><button id="d">D</button>`;
    const [a, b, c, d] = ['a', 'b', 'c', 'd'].map(byId) as [
      HTMLElement,
      HTMLElement,
      HTMLElement,
      HTMLElement,
    ];
    place(a, 0, 0);
    place(b, 400, 0);
    place(c, 0, 60);
    place(d, 400, 60);
    expect(nextFocus(a, 'down', document)).toBe(c);
    expect(nextFocus(a, 'right', document)).toBe(b);
    expect(nextFocus(d, 'up', document)).toBe(b);
    expect(nextFocus(d, 'left', document)).toBe(c);
    expect(nextFocus(a, 'up', document)).toBeNull();
    expect(
      distance(
        { left: 0, right: 10, top: 0, bottom: 10 },
        { left: 0, right: 10, top: -20, bottom: -10 },
        'down',
      ),
    ).toBeNull();
  });

  it('goes from a dialog that holds the focus itself to its first control', () => {
    document.body.innerHTML = `
      <div aria-modal="true" role="dialog" id="dialog" tabindex="-1">
        <p>Text</p><button id="yes">Yes</button><button id="no">No</button>
      </div>`;
    for (const element of document.querySelectorAll('*')) place(element, 0, 0);
    place(byId('yes'), 0, 100);
    place(byId('no'), 120, 100);
    byId('dialog').focus();
    runPadAction('down', handlers());
    expect(document.activeElement).toBe(byId('yes'));
    runPadAction('right', handlers());
    expect(document.activeElement).toBe(byId('no'));
  });

  it('stays inside an open dialog and skips what cannot be reached', () => {
    document.body.innerHTML = `
      <button id="page">Page</button>
      <div aria-modal="true" role="dialog" id="dialog">
        <button id="ok">OK</button>
        <button id="off" aria-disabled="true">Off</button>
        <button id="hidden" hidden>Hidden</button>
        <input type="radio" name="r" id="r1"><input type="radio" name="r" id="r2" checked>
      </div>`;
    for (const element of document.querySelectorAll('*')) place(element, 0, 0);
    const scope = focusScope();
    expect(scope).toBe(document.getElementById('dialog'));
    expect(focusables(scope).map((e) => e.id)).toEqual(['ok', 'r2']);
  });
  it('keeps a list that is part of the page in the page, and an open pick list on its own', () => {
    document.body.innerHTML = `
      <input id="search" type="text">
      <ul role="listbox" id="servers"><li role="option" id="row" tabindex="0">A</li></ul>
      <button id="play">Play</button>`;
    for (const element of document.querySelectorAll('*')) place(element, 0, 0);
    expect(focusScope()).toBe(document);
    document.body.insertAdjacentHTML(
      'beforeend',
      `<button id="pick" aria-expanded="true" aria-controls="picks">Pick</button>
       <ul role="listbox" id="picks"><li role="option" id="one">One</li></ul>`,
    );
    for (const element of document.querySelectorAll('*')) place(element, 0, 0);
    expect(focusScope()).toBe(document.getElementById('picks'));
    byId('pick').setAttribute('aria-expanded', 'false');
    expect(focusScope()).toBe(document);
  });
});

describe('the pad’s actions', () => {
  it('presses what has the focus, and gives text fields to the keyboard', () => {
    document.body.innerHTML = `<button id="b">Go</button><input id="t" type="text">`;
    const button = byId('b');
    const field = byId('t');
    const click = vi.fn();
    button.addEventListener('click', click);
    button.focus();
    runPadAction('accept', handlers());
    expect(click).toHaveBeenCalledTimes(1);
    const keyboard = vi.fn();
    field.addEventListener('pad-keyboard', keyboard);
    field.focus();
    runPadAction('accept', handlers());
    expect(keyboard).toHaveBeenCalledTimes(1);
  });

  it('changes a list with left and right, as React hears it', () => {
    document.body.innerHTML = `<select id="s"><option>a</option><option disabled>b</option><option>c</option></select>`;
    const select = byId('s') as HTMLSelectElement;
    const change = vi.fn();
    select.addEventListener('change', change);
    select.focus();
    runPadAction('right', handlers());
    // The disabled choice stops it.
    expect(select.value).toBe('a');
    runPadAction('accept', handlers());
    expect(select.value).toBe('c');
    runPadAction('accept', handlers());
    expect(select.value).toBe('a');
    expect(change).toHaveBeenCalled();
  });

  it('gives a plain button no arrows, so a menu button does not open on Down', () => {
    document.body.innerHTML = `<button id="more" aria-haspopup="menu">More</button><button id="next">Next</button>`;
    place(byId('more'), 0, 0);
    place(byId('next'), 0, 60);
    const opened = vi.fn((event: KeyboardEvent) => {
      event.preventDefault();
    });
    byId('more').addEventListener('keydown', opened);
    byId('more').focus();
    runPadAction('down', handlers());
    expect(opened).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(byId('next'));
  });

  it('moves along a group of choices and takes each, then leaves it', () => {
    document.body.innerHTML = `
      <label id="l1"><input type="radio" name="loader" id="r1" checked>None</label>
      <label id="l2"><input type="radio" name="loader" id="r2">Fabric</label>
      <label id="l3"><input type="radio" name="loader" id="r3" disabled>Forge</label>
      <input id="name" type="text">`;
    // The real inputs are hidden in the pills' corners: their labels are where they are.
    for (const [id, left] of [
      ['r1', 0],
      ['r2', 120],
      ['r3', 240],
    ] as const) {
      place(byId(id), left, 0, 4, 4);
    }
    place(byId('l1'), 0, 0, 100, 30);
    place(byId('l2'), 120, 0, 100, 30);
    place(byId('l3'), 240, 0, 100, 30);
    place(byId('name'), 0, 60, 300, 30);
    const change = vi.fn();
    byId('r2').addEventListener('change', change);
    byId('r1').focus();
    runPadAction('right', handlers());
    expect(document.activeElement).toBe(byId('r2'));
    expect((byId('r2') as HTMLInputElement).checked).toBe(true);
    expect(change).toHaveBeenCalledTimes(1);
    // Forge cannot be chosen: nothing more that way, so the move stays.
    runPadAction('right', handlers());
    expect(document.activeElement).toBe(byId('r2'));
    // Down leaves the group for the field under the pills, not the pill's corner.
    runPadAction('down', handlers());
    expect(document.activeElement).toBe(byId('name'));
  });

  it('leaves a column of tabs or a row of choices across it and past its ends', () => {
    document.body.innerHTML = `
      <div role="tablist"><button role="tab" id="t1">A</button><button role="tab" id="t2">B</button></div>
      <button id="panel">In the section</button>
      <div role="radiogroup"><button role="radio" id="c1">Light</button><button role="radio" id="c2">Dark</button></div>`;
    place(byId('t1'), 0, 0);
    place(byId('t2'), 0, 40);
    place(byId('panel'), 200, 0);
    place(byId('c1'), 200, 100);
    place(byId('c2'), 320, 100);
    const keys: string[] = [];
    // Both go round their ends by the keys, as the settings' tabs and Segmented do.
    for (const id of ['t1', 't2', 'c1', 'c2']) {
      byId(id).addEventListener('keydown', (event) => {
        keys.push(`${id}:${event.key}`);
        event.preventDefault();
      });
    }
    byId('t1').focus();
    runPadAction('down', handlers());
    expect(keys).toEqual(['t1:ArrowDown']);
    runPadAction('up', handlers());
    expect(keys).toEqual(['t1:ArrowDown']);
    keys.length = 0;
    byId('t1').focus();
    runPadAction('right', handlers());
    expect(keys).toEqual([]);
    expect(document.activeElement).toBe(byId('panel'));
    byId('c1').focus();
    runPadAction('right', handlers());
    expect(keys).toEqual(['c1:ArrowRight']);
    byId('c1').focus();
    runPadAction('up', handlers());
    expect(document.activeElement).toBe(byId('panel'));
  });

  it('goes back only when nothing is open to close', () => {
    const h = handlers();
    runPadAction('back', h);
    expect(h.calls).toEqual(['back']);
    document.body.innerHTML = `<div aria-modal="true"><button id="x">X</button></div>`;
    byId('x').focus();
    runPadAction('back', h);
    runPadAction('nextSection', h);
    expect(h.calls).toEqual(['back']);
    document.body.innerHTML = '';
    const escape = vi.fn((event: KeyboardEvent) => {
      event.preventDefault();
    });
    document.addEventListener('keydown', escape);
    runPadAction('back', h);
    document.removeEventListener('keydown', escape);
    expect(escape).toHaveBeenCalled();
    expect(h.calls).toEqual(['back']);
  });

  it('types in an empty search with the keyboard and takes a choice of an open list', () => {
    document.body.innerHTML = `<input id="q" role="combobox" aria-activedescendant="r1" value=""><button id="pick" role="combobox" aria-expanded="true">Pick</button>`;
    const field = byId('q');
    const pick = byId('pick');
    const got: string[] = [];
    field.addEventListener('pad-keyboard', () => got.push('keyboard'));
    field.addEventListener('keydown', (event) => {
      got.push(`field ${event.key}`);
      event.preventDefault();
    });
    pick.addEventListener('keydown', (event) => {
      got.push(`list ${event.key}`);
      event.preventDefault();
    });
    pick.addEventListener('click', () => got.push('list closed'));
    field.focus();
    runPadAction('accept', handlers());
    pick.focus();
    runPadAction('accept', handlers());
    expect(got).toEqual(['keyboard', 'list Enter']);
  });

  it('lets a control that takes the arrows move by itself', () => {
    document.body.innerHTML = `<input id="q" role="combobox" aria-activedescendant="r1" value="sk"><button id="b">B</button>`;
    const field = byId('q');
    place(field, 0, 0);
    place(byId('b'), 0, 60);
    const keys: string[] = [];
    field.addEventListener('keydown', (event) => {
      keys.push(event.key);
      if (event.key !== 'ArrowLeft') event.preventDefault();
    });
    field.focus();
    runPadAction('down', handlers());
    expect(document.activeElement).toBe(field);
    runPadAction('accept', handlers());
    expect(keys).toEqual(['ArrowDown', 'Enter']);
    // Not taken: the screen decides, and nothing is that way.
    runPadAction('left', handlers());
    expect(document.activeElement).toBe(field);
  });

  it('plays, searches and changes screens', () => {
    document.body.innerHTML = `<button data-pad-play disabled id="off">Off</button><button data-pad-play id="on">Play</button>`;
    const play = vi.fn();
    byId('on').addEventListener('click', play);
    const h = handlers();
    runPadAction('play', h);
    runPadAction('search', h);
    runPadAction('prevSection', h);
    runPadAction('nextSection', h);
    expect(play).toHaveBeenCalledTimes(1);
    expect(h.calls).toEqual(['search', 'section -1', 'section 1']);
    // Under a dialog the launch bar waits.
    document.body.insertAdjacentHTML(
      'beforeend',
      `<div aria-modal="true"><button>OK</button></div>`,
    );
    expect(runPadAction('play', h)).toBe(false);
    expect(play).toHaveBeenCalledTimes(1);
  });
});

describe('the special parts of screens', () => {
  it('moves a row of a list the player orders as Alt and the arrows do', () => {
    document.body.innerHTML = `<ul data-pad-move><li><button id="row">Row</button></li></ul><button id="plain">Plain</button>`;
    const keys: string[] = [];
    document.addEventListener('keydown', (event) => {
      keys.push(`${event.altKey ? 'Alt+' : ''}${event.key}`);
    });
    byId('row').focus();
    runPadAction('moveDown', handlers());
    runPadAction('moveUp', handlers());
    // Not a row that moves: nothing.
    byId('plain').focus();
    runPadAction('moveDown', handlers());
    expect(keys).toEqual(['Alt+ArrowDown', 'Alt+ArrowUp']);
  });

  it('turns a viewer’s pictures with the shoulders, and no screen changes under a dialog', () => {
    document.body.innerHTML = `<div role="dialog" aria-modal="true"><figure data-pad-pages id="pictures"><button id="close">Close</button></figure></div>`;
    const keys: string[] = [];
    byId('pictures').addEventListener('keydown', (event) => keys.push(event.key));
    byId('close').focus();
    const h = handlers();
    runPadAction('nextSection', h);
    runPadAction('prevSection', h);
    expect(keys).toEqual(['ArrowRight', 'ArrowLeft']);
    expect(h.calls).toEqual([]);
  });

  it('shows only the buttons that do something where the focus is', () => {
    document.body.innerHTML = `<ul data-pad-move><li><button id="row">Row</button></li></ul><button id="plain">Plain</button>`;
    setPadMode({ on: true, layout: 'xbox' });
    render(<PadHints />);
    const hints = () => screen.getByRole('note').textContent;
    expect(hints()).toContain('LBRBSections');
    expect(hints()).not.toContain('Move');
    act(() => {
      byId('row').focus();
    });
    expect(hints()).toContain('⧉↕Move');
    act(() => {
      byId('plain').focus();
    });
    expect(hints()).not.toContain('Move');
  });

  it('shows the shoulders as turning pictures in a viewer, and no Play under a dialog', () => {
    setPadMode({ on: true, layout: 'xbox' });
    const { rerender } = render(<PadHints />);
    const dialog = document.createElement('div');
    dialog.setAttribute('aria-modal', 'true');
    dialog.innerHTML = `<figure data-pad-pages><button id="close">Close</button></figure>`;
    document.body.append(dialog);
    act(() => {
      byId('close').focus();
    });
    rerender(<PadHints />);
    const hints = screen.getByRole('note').textContent;
    expect(hints).toContain('LBRBFlip pictures');
    expect(hints).not.toContain('Sections');
    expect(hints).not.toContain('Play');
  });
});

describe('the mode', () => {
  it('marks the page while on and shows the pad’s own buttons', () => {
    const { rerender } = render(<PadHints />);
    expect(screen.queryByRole('note')).toBeNull();
    setPadMode({ on: true, layout: 'playstation' });
    rerender(<PadHints />);
    expect(document.documentElement.dataset.pad).toBe('on');
    const hints = screen.getByRole('note', { name: 'Gamepad buttons' });
    expect(hints.textContent).toContain('✕Choose');
    expect(hints.textContent).toContain('L1R1Sections');
    setPadMode({ on: false });
    expect(document.documentElement.dataset.pad).toBeUndefined();
  });

  it('is turned off in Settings and stays off', () => {
    setPadMode({ on: true });
    render(<PadModeSettings />);
    const toggle = screen.getByRole('switch', { name: 'Control the launcher with a gamepad' });
    expect(toggle).toBeChecked();
    fireEvent.click(toggle);
    expect(padModeAllowed()).toBe(false);
    expect(padModeState().on).toBe(false);
    allowPadMode(true);
    expect(padModeAllowed()).toBe(true);
  });
});
