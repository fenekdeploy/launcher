import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  InstallationHealth,
  ModsChanges,
  ModsPack,
  ModsPackDue,
  ModsVersion,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { PackUpdatePrompt } from './PackUpdatePrompt';

const instance = instanceFixture({ displayName: 'Room', health: 'ready' });
const duplicate = instanceFixture({
  id: '00000000-0000-4000-8000-0000000000d1',
  displayName: 'Room (duplicate)',
  health: 'ready',
});
const NEWER = '00000000-0000-4000-8000-000000000012';

const version: ModsVersion = {
  id: NEWER,
  projectId: '00000000-0000-4000-8000-000000000010',
  number: '1762500000',
  name: 'Room',
  changelog: [],
  channel: 'release',
  published: 1_762_500_000,
  downloads: 0,
  saved: 'all',
  games: ['1.21.4'],
  loaders: ['fabric'],
  files: [],
  dependencies: [],
  goneAt: null,
  source: null,
  phone: [],
  pcOnly: [],
};

const due: ModsPackDue = { version, code: 'K7QM-3XRP', auto: false };

const changes: ModsChanges = {
  game: { from: '1.21.1', to: '1.21.4' },
  loader: null,
  added: [{ title: 'Iris', icon: null, from: null, to: '1.8.0' }],
  updated: [{ title: 'Sodium', icon: null, from: '0.5.0', to: '0.6.0' }],
  removed: [],
  addedCount: 1,
  updatedCount: 1,
  removedCount: 0,
  yours: [],
};

const ready: ModsPack = {
  state: 'ready',
  error: null,
  game: '1.21.4',
  loader: { kind: 'fabric', version: '0.16.9' },
  kept: 2,
  total: 2,
  skipped: 0,
  mods: 2,
  totalBytes: 4096,
  approval: null,
};

interface Call {
  cmd: string;
  args: Record<string, unknown>;
}

function setup(
  found: ModsPackDue | null | (() => Promise<ModsPackDue | null>),
  after: InstallationHealth = 'ready',
  shown: ModsChanges = changes,
) {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    switch (cmd) {
      case 'mods_pack_due':
        return typeof found === 'function' ? found() : found;
      case 'mods_pack_changes':
        return shown;
      case 'mods_pack_answer':
        return null;
      case 'mods_pack':
        return ready;
      case 'mods_enqueue_pack_install': {
        const req = (args as { request?: { payload?: { instanceId?: string } } }).request?.payload;
        const target = req?.instanceId === duplicate.id ? duplicate : instance;
        return { instance: target, operation: { operationId: 'op-pack', queued: false } };
      }
      case 'get_app_snapshot':
        return snapshotFixture({ instances: [{ ...instance, health: after }, duplicate] });
      case 'install_instance':
        return { operationId: 'o' };
      case 'mods_check':
        return [];
      case 'launch_game':
        return { runId: 'r' };
      case 'instance_duplicate':
        return duplicate;
      case 'set_app_settings':
        return snapshotFixture().settings;
      default:
        return null;
    }
  });
  render(<PackUpdatePrompt instances={[instance]} />);
  return calls;
}

const named = (cmd: string, calls: Call[]) => calls.filter((c) => c.cmd === cmd);
const strip = (text: string | null) => (text ?? '').replace(/[⁨⁩]/g, '');

afterEach(() => {
  vi.useRealTimers();
});

describe('a new version of a pack by its code at Play', () => {
  it('starts at once when nothing is new', async () => {
    const calls = setup(null);
    await act(async () => {
      await ipc.launchGame(instance.id, 'a');
    });
    expect(named('launch_game', calls)).toHaveLength(1);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('starts when the answer is late', async () => {
    vi.useFakeTimers();
    const calls = setup(() => new Promise<ModsPackDue | null>(() => undefined));
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(instance.id, 'b');
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1500);
      await started;
    });
    expect(named('launch_game', calls)).toHaveLength(1);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows what changed and plays as it is, not asking about the version again', async () => {
    const calls = setup(due);
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(instance.id, 'c');
    });
    const dialog = await screen.findByRole('dialog', { name: 'The modpack was updated' });
    await screen.findByText('Added: 1 · Updated: 1');
    expect(strip(dialog.textContent)).toContain('Minecraft 1.21.1 → 1.21.4');
    // The version number is when it was shared: never shown.
    expect(dialog.textContent).not.toContain('1762500000');
    expect(named('mods_pack_changes', calls)[0]?.args).toEqual({
      instanceId: instance.id,
      version: NEWER,
    });
    fireEvent.click(screen.getByText('What changed'));
    expect(strip(dialog.textContent)).toContain('Sodium0.5.0 → 0.6.0');
    fireEvent.click(screen.getByRole('button', { name: 'Play as is' }));
    await act(async () => {
      await started;
    });
    expect(named('mods_pack_answer', calls)[0]?.args).toEqual({
      payload: { instanceId: instance.id, declined: NEWER, auto: false },
    });
    expect(named('launch_game', calls)).toHaveLength(1);
    expect(named('mods_enqueue_pack_install', calls)).toHaveLength(0);
  });

  it('queues background update with auto-launch, keeping «Update without asking»', async () => {
    const calls = setup(due);
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(instance.id, 'd');
    });
    fireEvent.click(await screen.findByRole('checkbox', { name: 'Always update without asking' }));
    fireEvent.click(screen.getByRole('button', { name: 'Update and play' }));
    await waitFor(() => {
      expect(named('mods_enqueue_pack_install', calls)).toHaveLength(1);
    });
    await act(async () => {
      expect(await started).toBeNull();
    });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(named('mods_pack_answer', calls)[0]?.args).toEqual({
      payload: { instanceId: instance.id, auto: true },
    });
    const update = named('mods_enqueue_pack_install', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(update.payload).toEqual({
      instanceId: instance.id,
      version: NEWER,
      share: 'K7QM-3XRP',
      update: true,
      launchAfter: true,
    });
    expect(named('launch_game', calls)).toHaveLength(0);
  });

  it("lists the player's own mods and sends what they picked", async () => {
    const yours: ModsChanges['yours'] = [
      {
        path: 'mods/journeymap.jar',
        title: 'JourneyMap',
        icon: null,
        note: 'newer',
        to: '00000000-0000-4000-8000-000000000031',
        toNumber: '6.0.1',
        pick: 'keep',
      },
      {
        path: 'mods/xaero.jar',
        title: "Xaero's Minimap",
        icon: null,
        note: 'in_pack',
        to: null,
        toNumber: null,
        pick: 'remove',
      },
      {
        path: 'mods/sword.jar',
        title: 'Super sword',
        icon: null,
        note: 'no_version',
        to: null,
        toNumber: null,
        pick: 'off',
      },
    ];
    const calls = setup(due, 'ready', { ...changes, yours });
    act(() => {
      void ipc.launchGame(instance.id, 'y');
    });
    const dialog = await screen.findByRole('dialog', { name: 'The modpack was updated' });
    await screen.findByText('Your mods');
    const text = strip(dialog.textContent);
    expect(text).toContain('Updates to 6.0.1 for Minecraft 1.21.4');
    expect(text).toContain('The modpack has it now too');
    expect(text).toContain('There’s no version for Minecraft 1.21.4');
    // The player keeps the sword after all.
    const sword = screen.getByRole('radiogroup', { name: 'Super sword' });
    fireEvent.click(within(sword).getByRole('radio', { name: 'Keep' }));
    fireEvent.click(screen.getByRole('button', { name: 'Update and play' }));
    await waitFor(() => {
      expect(named('mods_enqueue_pack_install', calls)).toHaveLength(1);
    });
    const update = named('mods_enqueue_pack_install', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(update.payload.yours).toEqual([
      { path: 'mods/journeymap.jar', pick: 'keep', to: '00000000-0000-4000-8000-000000000031' },
      { path: 'mods/xaero.jar', pick: 'remove' },
      { path: 'mods/sword.jar', pick: 'keep' },
    ]);
  });

  it('with updates going in without asking, queues update at once', async () => {
    const calls = setup({ ...due, auto: true });
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(instance.id, 'e');
    });
    await waitFor(() => {
      expect(named('mods_enqueue_pack_install', calls)).toHaveLength(1);
    });
    await act(async () => {
      expect(await started).toBeNull();
    });
    expect(named('mods_pack_changes', calls)).toHaveLength(0);
    expect(named('launch_game', calls)).toHaveLength(0);
  });

  it('without asking, still asks about risky mods, once, and stops on no', async () => {
    for (const goOn of [true, false]) {
      const calls = setup({ ...due, auto: true });
      const safe = vi.spyOn(ipc, 'modsSafeToStart').mockResolvedValue(goOn);
      let started: Promise<unknown> = Promise.resolve();
      act(() => {
        started = ipc.launchGame(instance.id, 'r');
      });
      await waitFor(() => {
        expect(safe).toHaveBeenCalled();
      });
      await waitFor(() => {
        expect(named('mods_enqueue_pack_install', calls)).toHaveLength(goOn ? 1 : 0);
      });
      await act(async () => {
        expect(await started).toBeNull();
      });
      expect(safe).toHaveBeenCalledTimes(1);
      expect(named('mods_enqueue_pack_install', calls)).toHaveLength(goOn ? 1 : 0);
      expect(screen.queryByRole('dialog')).toBeNull();
      expect(named('launch_game', calls)).toHaveLength(0);
      safe.mockRestore();
      cleanup();
    }
  });

  it('queues single-pass update + install without starting the game early', async () => {
    const calls = setup({ ...due, auto: true }, 'not_installed');
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(instance.id, 'f');
    });
    await waitFor(() => {
      expect(named('mods_enqueue_pack_install', calls)).toHaveLength(1);
    });
    await act(async () => {
      expect(await started).toBeNull();
    });
    expect(named('launch_game', calls)).toHaveLength(0);
  });

  it('closed without an answer, does not start', async () => {
    const calls = setup(due);
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(instance.id, 'g');
    });
    const dialog = await screen.findByRole('dialog', { name: 'The modpack was updated' });
    // The dialog is in the page before its effects run (the question comes from outside
    // act), and Escape is heard only from then on: the focus going in comes after it.
    await waitFor(() => {
      expect(dialog.contains(document.activeElement)).toBe(true);
    });
    fireEvent.keyDown(dialog, { key: 'Escape' });
    await act(async () => {
      expect(await started).toBeNull();
    });
    expect(named('launch_game', calls)).toHaveLength(0);
    expect(named('mods_pack_answer', calls)).toHaveLength(0);
  });

  it('first on a duplicate: duplicates, selects it, and queues update with auto-launch', async () => {
    const calls = setup(due);
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(instance.id, 'h');
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Try on a duplicate first' }));
    await waitFor(() => {
      expect(named('mods_enqueue_pack_install', calls)).toHaveLength(1);
    });
    await act(async () => {
      expect(await started).toBeNull();
    });
    const made = named('instance_duplicate', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(made.payload).toEqual({
      instanceId: instance.id,
      displayName: 'Room (duplicate)',
      worlds: true,
      screenshots: false,
      select: false,
    });
    const update = named('mods_enqueue_pack_install', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(update.payload).toMatchObject({
      instanceId: duplicate.id,
      share: 'K7QM-3XRP',
      update: true,
      launchAfter: true,
    });
    expect(named('set_app_settings', calls)[0]?.args).toMatchObject({
      request: { payload: { selectedInstanceId: duplicate.id } },
    });
    expect(named('launch_game', calls)).toHaveLength(0);
  });
});
