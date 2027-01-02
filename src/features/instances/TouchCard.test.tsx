import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { TouchLayoutView, TouchLoaded } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { TouchCard } from './TouchCard';

const usual: TouchLayoutView = {
  state: 'none',
  preset: null,
  scheme: null,
  layout: { version: 2, preset: 0 },
  undo: null,
};
const own: TouchLayoutView = {
  state: 'own',
  preset: null,
  scheme: 'crosshair',
  layout: { version: 2, scheme: 'crosshair', keys: [{ key: 45, x: 0.5, y: 0.5 }] },
  undo: null,
};
const fight: TouchLayoutView = {
  state: 'preset',
  preset: 'fight',
  scheme: 'crosshair',
  layout: { version: 2, preset: 2 },
  undo: 7,
};

type Answer = (args: Record<string, unknown>) => unknown;

/** A phone's core: the layouts it says one read after another, and what else it answers. */
function phone(views: TouchLayoutView[], answers: Record<string, Answer> = {}) {
  const calls: [string, unknown][] = [];
  let reads = 0;
  mockIPC((cmd, args) => {
    calls.push([cmd, args]);
    if (cmd === 'touch_layout') return views[Math.min(reads++, views.length - 1)];
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    const answer = answers[cmd];
    if (answer !== undefined) return answer(args as Record<string, unknown>);
    if (cmd === 'set_touch_layout' || cmd === 'put_touch_layout') return { undo: 7 };
    return null;
  });
  return {
    of: (cmd: string) => calls.filter(([name]) => name === cmd).map(([, args]) => args),
  };
}
const card = (busy = false) => (
  <TouchCard instance={instanceFixture({ id: 'i-1', displayName: 'Survival', busy })} />
);
const button = (name: string) => screen.findByRole<HTMLButtonElement>('button', { name });
const press = async (name: string) => {
  const found = await button(name);
  await waitFor(() => {
    expect(found.disabled).toBe(false);
  });
  fireEvent.click(found);
};

describe('TouchCard', () => {
  it('puts a ready layout in at once and takes it back with "Undo"', async () => {
    const core = phone([own, fight, own]);
    render(card());
    const combat = await screen.findByRole<HTMLInputElement>('radio', { name: /Combat/ });
    expect(screen.getAllByRole('radio')).toHaveLength(7);
    await waitFor(() => {
      expect(combat.disabled).toBe(false);
    });
    fireEvent.click(combat);
    expect(await screen.findByText('Layout applied')).toBeTruthy();
    await waitFor(() => {
      expect(combat.checked).toBe(true);
    });
    expect(core.of('set_touch_layout')).toMatchObject([
      { request: { payload: { instanceId: 'i-1', preset: 'fight' } } },
    ]);
    await press('Undo');
    await waitFor(() => {
      expect(screen.queryByText('Layout applied')).toBeNull();
    });
    expect(core.of('undo_touch_layout')).toMatchObject([{ request: { payload: { undo: 7 } } }]);
    await waitFor(() => {
      expect(combat.checked).toBe(false);
    });
  });

  it('takes "Undo" away once the layout was changed in the game', async () => {
    phone([usual, fight, own]);
    const { rerender } = render(card());
    await press('Arrange buttons');
    fireEvent.click(screen.getByRole('radio', { name: /Combat/ }));
    expect(await button('Undo')).toBeTruthy();
    rerender(card(true));
    expect((await button('Undo')).disabled).toBe(true);
    rerender(card());
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull();
    });
  });

  it('opens the game’s editor and reads the layout again once it is kept', async () => {
    const core = phone([usual, own], { arrange_touch_layout: () => true });
    render(card());
    await press('Arrange buttons');
    await waitFor(() => {
      expect(core.of('touch_layout')).toHaveLength(2);
    });
    expect(core.of('arrange_touch_layout')).toEqual([{ instanceId: 'i-1' }]);
  });

  it('changes nothing while the game runs, but still shares', async () => {
    phone([own]);
    render(card(true));
    expect(await screen.findByText(/The game is running\. Move the buttons/)).toBeTruthy();
    expect((await button('Arrange buttons')).disabled).toBe(true);
    expect((await button('Load')).disabled).toBe(true);
    await waitFor(async () => {
      expect((await button('Share')).disabled).toBe(false);
    });
    for (const radio of screen.getAllByRole<HTMLInputElement>('radio')) {
      expect(radio.disabled).toBe(true);
    }
  });

  it('says that a damaged file plays as the default, and that a change was not saved', async () => {
    phone([{ ...usual, state: 'broken' }], {
      set_touch_layout: () => Promise.reject(new Error('disk')),
    });
    render(card());
    expect(await screen.findByText(/The layout file is damaged/)).toBeTruthy();
    fireEvent.click(screen.getByRole('radio', { name: /Combat/ }));
    expect(await screen.findByText(/The layout wasn’t saved/)).toBeTruthy();
  });

  it('takes an old error away once a layout is on', async () => {
    let fails = true;
    phone([usual, fight], {
      set_touch_layout: () => {
        if (!fails) return { undo: 7 };
        fails = false;
        return Promise.reject(new Error('disk'));
      },
      load_touch_layout: () => ({
        kind: 'found',
        layout: fight.layout,
        scheme: 'crosshair',
        preset: 'fight',
        keys: 0,
        launcher: 'Fenek Launcher',
        lost: [],
      }),
    });
    render(card());
    await press('Arrange buttons');
    fireEvent.click(screen.getByRole('radio', { name: /Combat/ }));
    expect(await screen.findByText(/The layout wasn’t saved/)).toBeTruthy();
    await press('Load');
    await press('Choose a file');
    await press('Use this layout');
    expect(await screen.findByText('Layout applied')).toBeTruthy();
    expect(screen.queryByText(/The layout wasn’t saved/)).toBeNull();
  });

  it('gives this layout to every installation from the menu', async () => {
    const core = phone([own]);
    render(card());
    await press('Arrange buttons');
    fireEvent.click(await button('More'));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Use for all installations' }));
    await waitFor(() => {
      expect(core.of('put_touch_layout')).toMatchObject([
        { request: { payload: { instanceId: null, layout: own.layout } } },
      ]);
    });
  });
});

describe('sharing and loading a layout', () => {
  it('saves a file and copies the code', async () => {
    const copied = vi.fn(() => Promise.resolve());
    vi.stubGlobal('navigator', { userAgent: 'x', clipboard: { writeText: copied } });
    phone([own], {
      save_touch_layout: () => 'fenek-buttons.json',
      touch_code: () => 'LT2.abcdefgh',
    });
    render(card());
    await press('Share');
    await press('As a file');
    expect(await button('Saved')).toBeTruthy();
    await press('Copy code');
    expect(await button('Copied')).toBeTruthy();
    expect(copied).toHaveBeenCalledWith('LT2.abcdefgh');
    vi.unstubAllGlobals();
  });

  it('names what a wrong file, a wrong code and a newer layout are', async () => {
    const said: TouchLoaded[] = [
      { kind: 'not_a_layout' },
      { kind: 'not_a_layout' },
      { kind: 'newer', launcher: 'Zalith Launcher' },
      { kind: 'nothing' },
    ];
    phone([usual], { load_touch_layout: () => said.shift() });
    render(card());
    await press('Load');
    await press('Choose a file');
    expect(await screen.findByText(/no button layout in this file/)).toBeTruthy();
    await press('Paste a code');
    expect(await screen.findByText(/isn’t a layout code/)).toBeTruthy();
    await press('Choose a file');
    expect(await screen.findByText(/made in a newer version of Zalith Launcher/)).toBeTruthy();
    // Closing the next choice takes the old answer away.
    await press('Choose a file');
    await waitFor(() => {
      expect(screen.queryByText(/made in a newer/)).toBeNull();
    });
  });

  it('shows a loaded layout before it puts it in', async () => {
    let fails = true;
    const core = phone([usual, { ...own, undo: 7 }], {
      load_touch_layout: () => ({
        kind: 'found',
        layout: own.layout,
        scheme: 'crosshair',
        preset: null,
        keys: 1,
        launcher: 'PojavLauncher',
        lost: ['Mouse', 'Hide'],
      }),
      put_touch_layout: () => {
        if (!fails) return { undo: 7 };
        fails = false;
        return Promise.reject(new Error('disk'));
      },
    });
    render(card());
    await press('Load');
    await press('Choose a file');
    const window = within(
      await screen.findByRole('dialog', { name: /Layout from .?PojavLauncher/ }),
    );
    expect(window.getByText(/1 custom button/)).toBeTruthy();
    expect(window.getByText(/2 buttons couldn’t be imported/)).toBeTruthy();
    expect(window.getByText(/Mouse, Hide.*Fenek has its own way/)).toBeTruthy();
    await press('Use this layout');
    expect(await screen.findByText(/The layout didn’t change/)).toBeTruthy();
    // Another place to put it: the error was not about that one.
    fireEvent.click(window.getByRole('combobox'));
    fireEvent.click(screen.getByRole('option', { name: 'All installations' }));
    await waitFor(() => {
      expect(screen.queryByText(/The layout didn’t change/)).toBeNull();
    });
    fireEvent.click(window.getByRole('combobox'));
    fireEvent.click(screen.getByRole('option', { name: 'Survival' }));
    await act(async () => {
      await press('Use this layout');
    });
    expect(await screen.findByText('Layout applied')).toBeTruthy();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(core.of('put_touch_layout')).toMatchObject([
      { request: { payload: { instanceId: 'i-1' } } },
      { request: { payload: { instanceId: 'i-1', layout: own.layout } } },
    ]);
  });
});
