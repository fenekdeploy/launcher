import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { CrashDiagnosis, RunChange } from '../../lib/contracts';
import { isolate } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { changeText as isolated } from './changeText';

/** The row's words without the bidi isolates around names and values. */
const changeText = (change: RunChange) => isolated(change).replace(/[\u2068\u2069]/g, '');
import { CrashChanges } from './CrashChanges';

const base: CrashDiagnosis = {
  kind: 'ticking_entity',
  details: { entity: 'alexsmobs:crow', position: '10, 64, -3' },
  evidence: [],
  suspects: [],
  report: 'crash-2026-11-15_12.00.00-server.txt',
  actions: [],
  notes: [],
};

const added: RunChange = {
  kind: 'modAdded',
  name: 'Sodium',
  modId: 'sodium',
  to: '0.6.0',
  file: 'mods/sodium.jar',
};
const updated: RunChange = {
  kind: 'modUpdated',
  name: 'Alex’s Mobs',
  modId: 'alexsmobs',
  from: '1.22.8',
  to: '1.22.9',
  file: 'mods/alexsmobs.jar',
  back: { project: 'alexs-mobs', version: 'v-1228' },
};
const memoryRow: RunChange = { kind: 'memory', from: '4096', to: '2048' };
const jvm: RunChange = { kind: 'jvmArgs' };
const items = [added, updated, memoryRow, jvm];

function show(diagnosis: CrashDiagnosis) {
  return render(
    <CrashChanges
      instance={instanceFixture({ id: 'i-1' })}
      diagnosis={diagnosis}
      busy={false}
      onOpenBackups={vi.fn()}
    />,
  );
}

describe('CrashChanges', () => {
  it('shows nothing without a record or a world', () => {
    mockIPC(() => null);
    const { container } = show(base);
    expect(container).toBeEmptyDOMElement();
  });

  it('reads every kind of change in words', () => {
    expect(changeText(added)).toBe('Added Sodium 0.6.0');
    expect(changeText(updated)).toBe('Updated Alex’s Mobs: 1.22.8 → 1.22.9');
    expect(changeText(memoryRow)).toBe('Memory: 4.0 GiB → 2.0 GiB');
    expect(changeText(jvm)).toBe('Java arguments changed');
    expect(changeText({ kind: 'switch', name: 'compat', from: '', to: 'on' })).toBe(
      'Compatibility mode: off → on',
    );
    expect(changeText({ kind: 'loader', from: '', to: 'Fabric 0.17' })).toBe(
      'Mod loader: — → Fabric 0.17',
    );
  });

  it('puts the crash’s mod first and offers its fixes', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return null;
    });
    show({
      ...base,
      changes: { since: '2026-11-14T10:00:00Z', items, more: 3 },
      inWorld: {
        world: 'Island',
        folder: 'Island',
        mod: { id: 'alexsmobs', name: 'Alex’s Mobs', version: '1.22.9', by: 'thing' },
      },
    });
    const rows = screen.getAllByRole('listitem');
    expect(rows[0]).toHaveTextContent(`Updated ${isolate('Alex’s Mobs')}`);
    expect(rows[0]).toHaveTextContent(`Go back to ${isolate('1.22.8')}`);
    expect(screen.getByText(/This mod has changed since the game last worked/)).toBeInTheDocument();
    // The world and the place are in the cause's Details (CrashHelp), not said twice.
    expect(screen.queryByText(/10, 64, -3/)).toBeNull();
    expect(screen.getByText(/3 more changes/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Turn off' }));
    await waitFor(() => {
      expect(screen.getByText('Done. Start the game to check.')).toBeInTheDocument();
    });
    expect(calls.find((c) => c.cmd === 'mods_set_enabled')?.args).toMatchObject({
      request: { payload: { instanceId: 'i-1', path: 'mods/sodium.jar', enabled: false } },
    });
    expect(screen.queryByRole('button', { name: 'Turn off' })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: `Go back to ${isolate('4.0 GiB')}` }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'update_instance_settings')).toBe(true);
    });
    // Anonymous counts: what was shown and each press, as words only.
    const counted = calls.filter((c) => c.cmd === 'stats_crash_changes').map((c) => c.args);
    expect(counted).toEqual(
      expect.arrayContaining([
        { step: 'changed' },
        { step: 'world_mod' },
        { step: 'turn_off' },
        { step: 'memory' },
      ]),
    );
  });

  it('copies the world, then turns the guard on', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return cmd === 'set_instance_guard' ? instanceFixture({ guard: true }) : null;
    });
    render(
      <CrashChanges
        instance={instanceFixture({ id: 'i-1', guardOffered: true })}
        diagnosis={{
          ...base,
          changes: { since: '2026-11-14T10:00:00Z', items: [] },
          inWorld: { world: 'Island', folder: 'Island' },
        }}
        busy={false}
        onOpenBackups={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Freeze the broken creature' }));
    await waitFor(() => {
      expect(
        screen.getByText('Done. The world is backed up and the guard is on. Start the game.'),
      ).toBeInTheDocument();
    });
    const order = calls.map((c) => c.cmd).filter((c) => c !== 'stats_crash_changes');
    expect(order.indexOf('create_backup')).toBeLessThan(order.indexOf('set_instance_guard'));
    expect(calls.find((c) => c.cmd === 'create_backup')?.args).toMatchObject({
      request: { payload: { instanceId: 'i-1', scope: { kind: 'world', name: 'Island' } } },
    });
    expect(calls.find((c) => c.cmd === 'set_instance_guard')?.args).toMatchObject({
      request: { payload: { instanceId: 'i-1', on: true } },
    });
  });

  it('names a block the guard stops as a block', () => {
    mockIPC(() => null);
    render(
      <CrashChanges
        instance={instanceFixture({ guardOffered: true })}
        diagnosis={{
          ...base,
          kind: 'ticking_block_entity',
          details: { block: 'create:mechanical_press', position: '12, 64, -30' },
          inWorld: { world: 'Island', folder: 'Island' },
        }}
        busy={false}
        onOpenBackups={vi.fn()}
      />,
    );
    expect(screen.getByRole('button', { name: 'Freeze the broken block' })).toBeInTheDocument();
  });

  it('offers no guard where the game cannot have it', () => {
    mockIPC(() => null);
    show({
      ...base,
      changes: { since: '2026-11-14T10:00:00Z', items: [] },
      inWorld: { world: 'Island', folder: 'Island' },
    });
    expect(screen.queryByRole('button', { name: 'Freeze the broken creature' })).toBeNull();
  });

  it('says when nothing changed and points at the world', () => {
    mockIPC(() => null);
    const onOpenBackups = vi.fn();
    render(
      <CrashChanges
        instance={instanceFixture({ id: 'i-1' })}
        diagnosis={{
          ...base,
          details: { entity: 'minecraft:player' },
          changes: { since: '2026-11-14T10:00:00Z', items: [] },
          inWorld: { world: 'Island', folder: 'Island' },
        }}
        busy={false}
        onOpenBackups={onOpenBackups}
      />,
    );
    expect(
      screen.getByText('Nothing in the installation has changed since the game last worked'),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /world/i }));
    expect(onOpenBackups).toHaveBeenCalled();
  });

  // Every kind of change in one list, as a long pause between two games leaves it.
  it('names every kind of change, and puts back what it can', async () => {
    mockIPC((cmd) => {
      if (cmd === 'use_launcher_java') throw new Error('The disk is full.');
      return null;
    });
    const rows: RunChange[] = [
      { kind: 'modReplaced', name: 'Iris', from: '1.8.0', back: { project: 'iris', version: 'v' } },
      { kind: 'modRemoved', name: 'JourneyMap' },
      { kind: 'modOn', name: 'Jade' },
      { kind: 'modOff', name: 'Lithium', file: 'mods/lithium.jar' },
      { kind: 'loader', from: 'Fabric 0.16.9', to: 'Fabric 0.17.0' },
      { kind: 'liteloader', from: '', to: '1.12.2' },
      { kind: 'game', from: '1.21.1', to: '1.21.4' },
      { kind: 'java', name: 'launcher>launcher', from: '17', to: '21' },
      { kind: 'gameArgs' },
      ...['graphics', 'compat', 'smooth', 'gamepad'].map((name): RunChange => ({
        kind: 'switch',
        name,
        from: '',
        to: 'on',
      })),
      { kind: 'packAdded', name: 'Faithful 64x' },
      { kind: 'packRemoved', name: 'Bare Bones' },
      { kind: 'packChanged', name: 'Fresh Animations' },
      { kind: 'configAdded', name: 'config/sodium.json' },
      { kind: 'configRemoved', name: 'config/iris.properties' },
      { kind: 'configChanged', name: 'config/jade.json' },
      { kind: 'launcher', from: '1.2.9', to: '1.3.0' },
    ];
    show({ ...base, changes: { since: '2026-11-12T18:00:00Z', items: rows } });
    const list = screen.getAllByRole('listitem');
    expect(list).toHaveLength(rows.length);
    for (const row of list) expect(row.textContent).not.toMatch(/\{|undefined/);
    fireEvent.click(screen.getByRole('button', { name: 'Turn on' }));
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Turn on' })).toBeNull();
    });
    fireEvent.click(screen.getByRole('button', { name: /Java 17/ }));
    expect(await screen.findByText(/disk is full/)).toBeVisible();
  });

  it('offers the mod’s update, and says the guard is on already', async () => {
    mockIPC((cmd) =>
      cmd === 'mods_fix'
        ? {
            modId: 'alexsmobs',
            projectId: 'p',
            title: 'Alex’s Mobs',
            icon: null,
            versionId: 'v2',
            number: '2',
            installed: 'mods/alexsmobs.jar',
            replaces: null,
          }
        : null,
    );
    render(
      <CrashChanges
        instance={instanceFixture({ id: 'i-1', guard: true, guardOffered: true })}
        diagnosis={{
          ...base,
          changes: { since: '2026-11-12T18:00:00Z', items: [] },
          inWorld: {
            world: 'Home',
            folder: 'home',
            mod: { id: 'alexsmobs', name: 'Alex’s Mobs', version: '1.22.9', by: 'thing' },
          },
        }}
        busy={false}
        onOpenBackups={vi.fn()}
      />,
    );
    expect(await screen.findByRole('button', { name: /Update/ })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: /^Help: / }));
    expect(screen.getByRole('tooltip')).toBeVisible();
  });
});
