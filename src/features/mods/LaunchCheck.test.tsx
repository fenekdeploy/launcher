import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { ModsFix, ModsPlan, ModsSetProblem } from '../../lib/contracts';
import { contentQueue } from '../../test/contentQueue';
import { instanceFixture } from '../../test/fixtures';
import { ipc } from '../../lib/ipc';
import { LaunchCheck } from './LaunchCheck';

const INSTANCE = '00000000-0000-4000-8000-000000000001';

const problem: ModsSetProblem = {
  kind: 'missing',
  titles: ['Extra'],
  id: 'cloth-config',
  versions: [],
  found: null,
  from: null,
  loader: null,
};

const FIX: ModsFix = {
  modId: 'cloth-config',
  projectId: '00000000-0000-4000-8000-0000000000c1',
  title: 'Cloth Config',
  icon: null,
  versionId: '00000000-0000-4000-8000-0000000000c2',
  number: '15.0',
  installed: null,
  replaces: null,
};

const PLAN: ModsPlan = {
  items: [
    {
      projectId: FIX.projectId,
      title: 'Cloth Config',
      kind: 'mod',
      icon: null,
      versionId: FIX.versionId,
      number: '15.0',
      published: 0,
      fileName: 'cloth-config.jar',
      size: 1000,
      kept: true,
      dependency: false,
      path: 'mods/cloth-config.jar',
      replaces: null,
      present: false,
    },
  ],
  missing: [],
  conflicts: [],
  misfit: null,
  totalBytes: 1000,
  approval: null,
  turnOn: [],
  problems: [],
  instead: null,
};

function setup(
  problems: ModsSetProblem[],
  { fixes = {} }: { fixes?: Record<string, ModsFix | null> } = {},
) {
  const launches: unknown[] = [];
  const asked: unknown[] = [];
  const turnedOff: { paths: string[]; enabled: boolean }[] = [];
  let put = false;
  const queue = contentQueue();
  mockIPC((cmd, args) => {
    if (cmd === 'mods_check') return put ? [] : problems;
    if (cmd === 'mods_fix') {
      const id = (args as { modId: string }).modId;
      asked.push(id);
      return fixes[id] ?? null;
    }
    if (cmd === 'mods_plan') return PLAN;
    if (cmd === 'mods_set_enabled_many') {
      const { request } = args as { request: { payload: { paths: string[]; enabled: boolean } } };
      turnedOff.push({ paths: request.payload.paths, enabled: request.payload.enabled });
      put = true;
      return 1;
    }
    if (cmd === 'mods_enqueue_content') {
      put = true;
      return queue.answers.mods_enqueue_content(args as Record<string, unknown>);
    }
    if (cmd === 'get_app_snapshot') return queue.answers.get_app_snapshot();
    if (cmd === 'launch_game') {
      launches.push(args);
      return { runId: 'r' };
    }
    return null;
  });
  const onOpenMods = vi.fn();
  render(
    <LaunchCheck
      instances={[instanceFixture({ id: INSTANCE, displayName: 'Survival' })]}
      onOpenMods={onOpenMods}
    />,
  );
  return { launches, onOpenMods, asked, turnedOff };
}

const BROKEN: ModsSetProblem = {
  kind: 'known_broken',
  titles: ['Sodium'],
  id: 'sodium',
  versions: ['0.6.3'],
  found: '0.6.2',
  from: null,
  loader: null,
  fix: 'newer',
  file: 'mods/sodium-0.6.2.jar',
};

const strip = (text: string | null) => (text ?? '').replace(/[⁨⁩]/g, '');

describe('the check before a launch', () => {
  it('starts at once when the mods’ files say nothing', async () => {
    const { launches } = setup([]);
    await act(async () => {
      await ipc.launchGame(INSTANCE, 'a');
    });
    expect(launches).toHaveLength(1);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('asks first, and starts anyway only when the player says so', async () => {
    const { launches, onOpenMods } = setup([problem]);
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(INSTANCE, 'b');
    });
    const dialog = await screen.findByRole('dialog', { name: 'The game may not start' });
    expect(strip(dialog.textContent)).toContain(
      'Extra needs cloth-config, but it isn’t in the installation.',
    );
    // The cross: nothing starts.
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    await act(async () => {
      expect(await started).toBeNull();
    });
    expect(launches).toHaveLength(0);
    expect(screen.queryByRole('dialog')).toBeNull();

    // Looking at the mods instead.
    act(() => {
      started = ipc.launchGame(INSTANCE, 'c');
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Open this installation’s mods' }));
    await act(async () => {
      expect(await started).toBeNull();
    });
    expect(onOpenMods).toHaveBeenCalledWith(INSTANCE);

    // Start anyway: it starts, and the same problems are not asked about again.
    act(() => {
      started = ipc.launchGame(INSTANCE, 'd');
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Start anyway' }));
    await act(async () => {
      await started;
    });
    expect(launches).toHaveLength(1);
    await act(async () => {
      await ipc.launchGame(INSTANCE, 'e');
    });
    expect(launches).toHaveLength(2);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('names a mod for computers only, with nothing to put in for it', async () => {
    const { launches } = setup([
      {
        ...problem,
        kind: 'pc_only',
        titles: ['Physics Mod'],
        id: 'physicsmod',
        versions: ['windows', 'linux'],
      },
    ]);
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(INSTANCE, 'p');
    });
    const dialog = await screen.findByRole('dialog', { name: 'The game may not start' });
    expect(strip(dialog.textContent)).toContain(
      'Physics Mod only has libraries for Windows and Linux on a computer, so the mod won’t start on a phone.',
    );
    expect(within(dialog).queryByRole('button', { name: /^Install/ })).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Start anyway' }));
    await act(async () => {
      await started;
    });
    expect(launches).toHaveLength(1);
  });

  it('warns on desktop when a mod only ships native libraries for another OS or architecture', async () => {
    const { launches } = setup([
      {
        ...problem,
        kind: 'other_platform',
        titles: ['Physics Mod'],
        id: '',
        versions: ['macos-x64'],
      },
    ]);
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(INSTANCE, 'mac');
    });
    const dialog = await screen.findByRole('dialog', { name: 'The game may not start' });
    expect(strip(dialog.textContent)).toContain(
      'Physics Mod only includes native libraries for macOS (Intel), so it may not start on this computer.',
    );
    expect(within(dialog).queryByRole('button', { name: /^Install/ })).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Start anyway' }));
    await act(async () => {
      await started;
    });
    expect(launches).toHaveLength(1);
  });

  it('puts in from the catalog what is missing, then plays', async () => {
    const { launches, asked } = setup(
      [
        problem,
        { ...problem, titles: ['Other'] },
        { ...problem, id: 'minecraft', versions: ['>=1.21'], found: '1.20.1' },
        { ...problem, id: 'nothing-here' },
      ],
      { fixes: { 'cloth-config': FIX } },
    );
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(INSTANCE, 'f');
    });
    // One button for the mod, however many rows name it; nothing for the game itself
    // or for a mod the catalog does not have.
    fireEvent.click(
      await screen.findByRole('button', { name: /^Install \u2068?Cloth Config\u2069?$/ }),
    );
    expect(screen.getAllByRole('button', { name: /^Install / })).toHaveLength(1);
    expect(asked.sort()).toEqual(['cloth-config', 'nothing-here']);
    const add = await screen.findByRole('dialog', { name: 'Add Cloth Config to Survival' });
    // The dialog closes at once; the queue puts the mod in.
    fireEvent.click(await within(add).findByRole('button', { name: 'Install' }));
    // Read again: nothing in the way now, so it just plays.
    const check = await screen.findByRole('dialog', { name: 'Everything’s ready' });
    expect(launches).toHaveLength(0);
    fireEvent.click(within(check).getByRole('button', { name: 'Play' }));
    await act(async () => {
      await started;
    });
    expect(launches).toHaveLength(1);
  });

  it('offers to install all the missing ones when there are several', async () => {
    const other: ModsFix = { ...FIX, modId: 'fabric-api', title: 'Fabric API', versionId: 'v2' };
    setup([problem, { ...problem, id: 'fabric-api' }], {
      fixes: { 'cloth-config': FIX, 'fabric-api': { ...other, installed: 'mods/old.jar' } },
    });
    act(() => {
      void ipc.launchGame(INSTANCE, 'g');
    });
    expect(
      await screen.findByRole('button', { name: /^Update \u2068?Fabric API\u2069?$/ }),
    ).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Install and update everything (2)' })).toBeTruthy();
  });

  it('offers the version that works for a version known to crash the game', async () => {
    const { launches } = setup([BROKEN], {
      fixes: {
        sodium: {
          ...FIX,
          modId: 'sodium',
          title: 'Sodium',
          number: '0.6.3',
          installed: BROKEN.file ?? null,
        },
      },
    });
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(INSTANCE, 'k');
    });
    const dialog = await screen.findByRole('dialog', { name: 'This mod version crashes the game' });
    expect(strip(dialog.textContent)).toContain(
      'Sodium 0.6.2 crashes the game. Version 0.6.3 fixes it.',
    );
    expect(strip(dialog.textContent)).not.toContain('The game may not start');
    await within(dialog).findByRole('button', { name: /^Update to .?0\.6\.3.? and play$/ });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Start anyway' }));
    await act(async () => {
      await started;
    });
    expect(launches).toHaveLength(1);
  });

  it('turns off a version with nothing that works, then starts', async () => {
    const off: ModsSetProblem = { ...BROKEN, versions: [], fix: 'off' };
    const { launches, turnedOff } = setup([off]);
    let started: Promise<unknown> = Promise.resolve();
    act(() => {
      started = ipc.launchGame(INSTANCE, 'o');
    });
    const dialog = await screen.findByRole('dialog', { name: 'This mod version crashes the game' });
    expect(strip(dialog.textContent)).toContain(
      'Sodium 0.6.2 crashes the game, and there’s no working version yet.',
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Turn it off and play' }));
    await act(async () => {
      await started;
    });
    expect(turnedOff).toEqual([{ paths: ['mods/sodium-0.6.2.jar'], enabled: false }]);
    expect(launches).toHaveLength(1);
  });
});
