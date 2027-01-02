import { strings } from '../../../lib/strings';
import {
  cleanup,
  fireEvent,
  render as draw,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import { openRows } from '../../../test/rows';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { KeyConflictsView } from '../../../lib/contracts';
import { instanceFixture } from '../../../test/fixtures';
import { KeyConflictsCard } from './KeyConflicts';

/** Renders and opens the option rows, as a player presses them to read. */
function render(...args: Parameters<typeof draw>): ReturnType<typeof draw> {
  const view = draw(...args);
  openRows();
  return view;
}

type Call = { cmd: string; args: Record<string, unknown> };

const jei = {
  id: 'key.jei.showRecipe',
  name: 'Show Recipe',
  owner: 'Just Enough Items',
  vanilla: false,
};
const create = {
  id: 'key.create.rotate_menu',
  name: 'Rotation menu',
  owner: 'Create',
  vanilla: false,
};
const waypoint = {
  id: 'key.xaero_new_waypoint',
  name: 'New waypoint',
  owner: 'Xaero’s Minimap',
  vanilla: false,
};

function view(over: Partial<KeyConflictsView> = {}): KeyConflictsView {
  return {
    running: false,
    modifiers: false,
    locked: false,
    conflicts: [{ key: 'key.keyboard.r', modifier: null, actions: [create, jei] }],
    fine: 0,
    ...over,
  };
}

function core(first: KeyConflictsView) {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    if (cmd === 'key_conflicts') return first;
    if (cmd === 'key_set') {
      const payload = (given.request as { payload: Record<string, unknown> }).payload;
      if (payload.key === 'key.keyboard.b' && payload.anyway !== true)
        return { taken: [waypoint], view: null };
      return { taken: [], view: view({ conflicts: [] }) };
    }
    if (cmd === 'key_fine') return view({ conflicts: [], fine: 1 });
    return null;
  });
  return calls;
}

const instance = instanceFixture({
  id: '44444444-4444-4444-8444-444444444444',
  displayName: 'Modded',
  health: 'ready',
});

function payloads(calls: Call[], cmd: string): Record<string, unknown>[] {
  return calls
    .filter((c) => c.cmd === cmd)
    .map((c) => (c.args.request as { payload: Record<string, unknown> }).payload);
}

async function openList() {
  fireEvent.click(await screen.findByRole('button', { name: 'View' }));
  return screen.getByRole('dialog', { name: 'Key conflicts' });
}

afterEach(() => {
  cleanup();
});

describe('Key conflicts', () => {
  it('shows no line without conflicts', async () => {
    const calls = core(view({ conflicts: [] }));
    render(<KeyConflictsCard instance={instance} running={false} />);
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'key_conflicts')).toBe(true);
    });
    expect(screen.queryByText(/Key conflicts/)).toBeNull();
    expect(calls.some((c) => c.cmd === 'key_conflicts_shown')).toBe(false);
  });

  it('counts the conflicts and names each action and its mod', async () => {
    const calls = core(view());
    render(<KeyConflictsCard instance={instance} running={false} />);
    expect(await screen.findByText('Key conflicts: 1')).toBeTruthy();
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'key_conflicts_shown')).toBe(true);
    });
    const list = await openList();
    expect(within(list).getByText('R')).toBeTruthy();
    expect(within(list).getByText('Show Recipe')).toBeTruthy();
    expect(within(list).getByText('Just Enough Items')).toBeTruthy();
    expect(within(list).getByText('Create')).toBeTruthy();
  });

  it('catches a key, says who has it, and writes it only when asked', async () => {
    const calls = core(view());
    render(<KeyConflictsCard instance={instance} running={false} />);
    const list = await openList();
    fireEvent.click(within(list).getByRole('button', { name: 'Change the key for “Show Recipe”' }));
    const catcher = within(list).getByRole('button', { name: 'Press a key' });
    expect(document.activeElement).toBe(catcher);
    fireEvent.keyDown(catcher, { code: 'KeyB', key: 'b' });
    expect(
      await within(list).findByText(
        (text) =>
          text.replace(/[\u2068\u2069]/g, '') ===
          'B is already used by: “New waypoint” (Xaero’s Minimap)',
      ),
    ).toBeTruthy();
    expect(payloads(calls, 'key_set')).toEqual([
      {
        instanceId: instance.id,
        action: 'key.jei.showRecipe',
        key: 'key.keyboard.b',
        modifier: null,
        anyway: false,
      },
    ]);
    fireEvent.click(within(list).getByRole('button', { name: 'Use anyway' }));
    await waitFor(() => {
      expect(payloads(calls, 'key_set')[1]?.anyway).toBe(true);
    });
    expect(await within(list).findByText('No more conflicts.')).toBeTruthy();
  });

  it('cancels with Esc and keeps the list open', async () => {
    const calls = core(view());
    render(<KeyConflictsCard instance={instance} running={false} />);
    const list = await openList();
    fireEvent.click(
      within(list).getByRole('button', { name: 'Change the key for “Rotation menu”' }),
    );
    const catcher = within(list).getByRole('button', { name: 'Press a key' });
    fireEvent.keyDown(catcher, { code: 'Escape', key: 'Escape' });
    expect(within(list).queryByRole('button', { name: 'Press a key' })).toBeNull();
    expect(screen.getByRole('dialog', { name: 'Key conflicts' })).toBeTruthy();
    expect(payloads(calls, 'key_set')).toEqual([]);
  });

  it('takes a mouse button and a modifier key let go alone', async () => {
    const calls = core(view());
    render(<KeyConflictsCard instance={instance} running={false} />);
    const list = await openList();
    fireEvent.click(
      within(list).getByRole('button', { name: 'Change the key for “Rotation menu”' }),
    );
    fireEvent.mouseDown(within(list).getByRole('button', { name: 'Press a key' }), { button: 3 });
    await waitFor(() => {
      expect(payloads(calls, 'key_set')[0]?.key).toBe('key.mouse.4');
    });
    cleanup();
    const again = core(view());
    render(<KeyConflictsCard instance={instance} running={false} />);
    const second = await openList();
    fireEvent.click(
      within(second).getByRole('button', { name: 'Change the key for “Rotation menu”' }),
    );
    const catcher = within(second).getByRole('button', { name: 'Press a key' });
    fireEvent.keyDown(catcher, { code: 'ShiftLeft', key: 'Shift', shiftKey: true });
    expect(payloads(again, 'key_set')).toHaveLength(0);
    fireEvent.keyUp(catcher, { code: 'ShiftLeft', key: 'Shift' });
    await waitFor(() => {
      expect(payloads(again, 'key_set')[0]?.key).toBe('key.keyboard.left.shift');
    });
  });

  it('clears a key and marks a pair not in the way', async () => {
    const calls = core(view());
    render(<KeyConflictsCard instance={instance} running={false} />);
    const list = await openList();
    fireEvent.click(within(list).getByRole('button', { name: 'Clear the key for “Show Recipe”' }));
    await waitFor(() => {
      expect(payloads(calls, 'key_set')[0]).toMatchObject({
        key: null,
        action: 'key.jei.showRecipe',
      });
    });
    cleanup();
    const again = core(view());
    render(<KeyConflictsCard instance={instance} running={false} />);
    const second = await openList();
    fireEvent.click(within(second).getByRole('button', { name: 'R isn’t in the way' }));
    await waitFor(() => {
      expect(payloads(again, 'key_fine')).toEqual([
        { instanceId: instance.id, key: 'key.keyboard.r', modifier: null },
      ]);
    });
    expect(await within(second).findByText('Marked “Not in the way”: 1')).toBeTruthy();
  });

  it('changes nothing while the game runs', async () => {
    const calls = core(view({ running: true }));
    render(<KeyConflictsCard instance={instance} running />);
    // The row opens once the list has loaded.
    await waitFor(() => {
      openRows();
      expect(
        screen.getByText('The game is running. You can change keys once it’s closed.'),
      ).toBeTruthy();
    });
    const list = await openList();
    const change = within(list).getByRole('button', { name: 'Change the key for “Show Recipe”' });
    expect(change.getAttribute('aria-disabled')).toBe('true');
    fireEvent.click(change);
    expect(within(list).queryByRole('button', { name: 'Press a key' })).toBeNull();
    expect(payloads(calls, 'key_set')).toEqual([]);
  });
});

describe('every action of the game', () => {
  it('names each by the game’s own words', async () => {
    const names = Object.keys(strings.keyConflicts.vanilla).filter((name) => name !== 'hotbar');
    core(
      view({
        conflicts: [...names, 'hotbar.3'].map((name, i) => ({
          key: [
            'key.keyboard.space',
            'key.mouse.left',
            'key.mouse.right',
            'key.mouse.middle',
            'key.mouse.4',
          ][i % 5] as string,
          modifier: null,
          actions: [{ id: `key.${name}`, name: '', owner: '', vanilla: true }, jei],
        })),
      }),
    );
    render(<KeyConflictsCard instance={instance} running={false} />);
    const dialog = await openList();
    expect(within(dialog).getAllByText(strings.keyConflicts.vanilla.sneak)[0]).toBeVisible();
  });
});
