import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { SaveSummary } from '../../../lib/contracts';
import { instanceFixture } from '../../../test/fixtures';
import { forgetMaps } from '../../worlds/pictures';
import { InstanceSaves } from './InstanceSaves';
import { playedText, saveLine, whenText } from './saveLine';

const NOW = new Date(2026, 10, 14, 12, 0).getTime();
const HOUR_TICKS = 72_000;
const PNG =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

function world(folder: string, extra: Partial<SaveSummary> = {}): SaveSummary {
  return {
    folder,
    name: folder,
    mode: 'survival',
    playedTicks: HOUR_TICKS,
    lastPlayed: NOW,
    icon: null,
    ...extra,
  };
}

const data = {
  worlds: ['Island', 'Town', 'Hard', 'Redstone'],
  mods: 0,
  resourcePacks: 0,
  shaderPacks: 0,
  screenshots: 0,
  bytes: 0,
};

function backend(answers: Record<string, unknown> = {}, quickPlay = true) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd in answers) return answers[cmd];
    if (cmd === 'instance_saves')
      return {
        worlds: [
          world('Island', { name: 'Island at the edge', playedTicks: 41 * HOUR_TICKS }),
          world('Town', { mode: 'creative' }),
          world('Hard', { mode: 'hardcore', playedTicks: 3 * HOUR_TICKS + 20 * 1200 }),
          world('Redstone', { mode: null, playedTicks: null, lastPlayed: null }),
        ],
        total: 4,
        quickPlay,
        sync: {},
      };
    if (cmd === 'mods_check') return [];
    if (cmd === 'launch_game') return { runId: 'r' };
    return null;
  });
  return calls;
}

const instance = instanceFixture();

/** A world's game rules when its files have none of them. */
const noRules = {
  keepInventory: null,
  daylightCycle: null,
  weatherCycle: null,
  mobGriefing: null,
  fireSpread: null,
  immediateRespawn: null,
};
describe('saveLine', () => {
  it('says mode, time played and when, briefly', () => {
    expect(playedText(0)).toBe('under a minute');
    expect(playedText(8 * 1200)).toBe('8 min');
    expect(playedText(3 * HOUR_TICKS + 20 * 1200)).toBe('3 h 20 min');
    expect(playedText(41 * HOUR_TICKS + 5 * 1200)).toBe('41 h');
    expect(whenText(NOW - 3_600_000, NOW)).toBe('today');
    expect(whenText(NOW - 86_400_000, NOW)).toBe('yesterday');
    expect(
      saveLine(world('W', { mode: null, playedTicks: null, lastPlayed: null }), null, NOW),
    ).toBe('');
    expect(saveLine(world('W'), null, NOW)).toBe('Survival · 1 h · today');
    expect(saveLine(world('W'), { state: 'cloud', device: null }, NOW)).toBe(
      'Survival · 1 h · today · in the cloud',
    );
    expect(saveLine(world('W'), { state: 'copy', device: 'Honor 200' }, NOW)).toBe(
      'copy from Honor 200',
    );
    expect(saveLine(world('W'), { state: 'copy', device: null }, NOW)).toBe(
      'copy from another device',
    );
    expect(saveLine(world('W'), { state: 'hereOnly', device: null }, NOW)).toBe(
      'this device only · today',
    );
  });
});

describe('InstanceSaves', () => {
  it('marks where each world stands with the cloud and keeps one here', async () => {
    const calls = backend({
      instance_saves: {
        worlds: [world('Island', { name: 'Island at the edge' }), world('Town')],
        total: 2,
        quickPlay: true,
        sync: {
          Island: { state: 'cloud', device: null },
          Town: { state: 'hereOnly', device: null },
        },
      },
    });
    render(<InstanceSaves instance={instance} data={data} />);
    const region = screen.getByRole('region', { name: 'Worlds' });
    expect(await within(region).findByText(/in the cloud$/)).toBeTruthy();
    expect(within(region).getByText(/^this device only/)).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Actions for “Island at the edge”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Keep on this device only' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'sync_world_keep_here')?.args).toEqual({
        instanceId: instance.id,
        folder: 'Island',
        keep: true,
      });
    });

    fireEvent.click(screen.getByRole('button', { name: 'Actions for “Town”' }));
    expect(screen.getByRole('menuitem', { name: 'Sync again' })).toBeTruthy();
  });

  it('warns when a world is open on another device', async () => {
    backend({
      instance_saves: {
        worlds: [world('Island', { name: 'Island at the edge' }), world('Town')],
        total: 2,
        quickPlay: true,
        sync: {
          Island: { state: 'openElsewhere', device: 'Honor 200' },
          Town: { state: 'openElsewhere', device: null },
        },
      },
    });
    render(<InstanceSaves instance={instance} data={data} />);
    const region = screen.getByRole('region', { name: 'Worlds' });
    expect(await within(region).findByText('open on Honor 200')).toBeTruthy();
    expect(within(region).getByText('open on another device')).toBeTruthy();
    expect(
      within(region).getByText(
        'One of these worlds is open on another device. Playing it here too will keep both copies.',
      ),
    ).toBeTruthy();
  });

  it('offers no sync item while the worlds do not sync', async () => {
    backend();
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    expect(screen.queryByRole('menuitem', { name: 'Keep on this device only' })).toBeNull();
  });

  it('shows the last three worlds and plays one straight away', async () => {
    const calls = backend();
    render(<InstanceSaves instance={instance} data={data} />);
    const region = screen.getByRole('region', { name: 'Worlds' });
    await within(region).findByText('Island at the edge');
    expect(within(region).getAllByRole('listitem')).toHaveLength(3);
    expect(within(region).queryByText('Redstone')).toBeNull();
    fireEvent.click(within(region).getByRole('button', { name: 'Play “Island at the edge”' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'launch_game')?.args).toMatchObject({
        request: { payload: { instanceId: instance.id, world: 'Island' } },
      });
    });
  });

  it('offers no Play where the game cannot open a world at once', async () => {
    backend({}, false);
    render(<InstanceSaves instance={instance} data={data} />);
    await screen.findByText('Island at the edge');
    expect(screen.queryByRole('button', { name: /^Play “/ })).toBeNull();
  });

  it('waits while something runs', async () => {
    const calls = backend();
    render(<InstanceSaves instance={instance} data={data} busy />);
    const play = await screen.findByRole('button', { name: 'Play “Town”' });
    expect(play).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(play);
    expect(calls.some((c) => c.cmd === 'launch_game')).toBe(false);
  });

  it('deletes after a backup and brings the world back', async () => {
    const calls = backend({
      save_delete: { deleted: true, backupId: 'b-1', copyFailed: null },
      save_undelete: 'Town',
    });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    const question = screen.getByRole('alertdialog', { name: 'Delete “Town”?' });
    expect(within(question).getByText(/The launcher will back up/)).toBeVisible();
    fireEvent.click(within(question).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('Deleted “Town”.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'save_delete')?.args).toMatchObject({
      request: { payload: { instanceId: instance.id, save: 'Town', withoutCopy: false } },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Bring back' }));
    expect(await screen.findByText('“Town” is back.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'save_undelete')?.args).toMatchObject({
      request: { payload: { instanceId: instance.id, backupId: 'b-1' } },
    });
  });

  it('says when files another program holds go later', async () => {
    backend({ save_delete: { deleted: true, backupId: 'b-1', copyFailed: null, leftFiles: true } });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText(/Another program is using some of its files\./)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Bring back' })).toBeVisible();
  });

  it('asks again when the backup fails', async () => {
    const answers: Record<string, unknown> = {
      save_delete: { deleted: false, backupId: null, copyFailed: 'The disk is full.' },
    };
    const calls = backend(answers);
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('Couldn’t make a backup: The disk is full.')).toBeVisible();
    answers.save_delete = { deleted: true, backupId: null, copyFailed: null };
    fireEvent.click(screen.getByRole('button', { name: 'Delete without a backup' }));
    expect(await screen.findByText('Deleted “Town” without a backup.')).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'save_delete').at(-1)?.args).toMatchObject({
      request: { payload: { save: 'Town', withoutCopy: true } },
    });
    expect(screen.queryByRole('button', { name: 'Bring back' })).toBeNull();
  });

  it('copies a world under a new name', async () => {
    const calls = backend({ save_duplicate: 'Town (copy)' });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Copy' }));
    expect(await screen.findByText('“Town (copy)” is ready.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'save_duplicate')?.args).toMatchObject({
      request: { payload: { save: 'Town', name: 'Town (copy)' } },
    });
  });

  it('shows the details with a seed to copy', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.assign(navigator, { clipboard: { writeText } });
    backend({
      save_details: {
        ...world('Island', { name: 'Island at the edge' }),
        seed: '-4172144997902289642',
        difficulty: 'normal',
        cheats: false,
        version: '1.21.10',
        dataVersion: 4556,
        bytes: 312 * 1024 * 1024,
      },
    });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByText('Island at the edge'));
    const details = await screen.findByRole('dialog', { name: 'Island at the edge' });
    expect(await within(details).findByText('-4172144997902289642')).toHaveAttribute('dir', 'ltr');
    expect(within(details).getByText('Normal')).toBeVisible();
    expect(within(details).getByText('1.21.10')).toBeVisible();
    fireEvent.click(within(details).getByRole('button', { name: 'Copy' }));
    expect(writeText).toHaveBeenCalledWith('-4172144997902289642');
    expect(await within(details).findByRole('button', { name: 'Copied' })).toBeVisible();
  });

  it('changes the difficulty, lock and cheats and puts them back', async () => {
    const rules = {
      layout: 'classic',
      difficulty: 'normal',
      locked: false,
      hardcore: false,
      cheats: false,
      mode: 'survival',
      gameRules: noRules,
      inUse: false,
      earlier: null,
    };
    const calls: { cmd: string; args: unknown }[] = [];
    let now: object = { ...rules };
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'save_set_rules') {
        const change = (args as { request: { payload: { change: object } } }).request.payload
          .change;
        now = { ...now, ...change, earlier: { ...rules, at: Date.now() } };
        return now;
      }
      if (cmd === 'instance_saves')
        return {
          worlds: [world('Island', { name: 'Island at the edge' })],
          total: 1,
          quickPlay: true,
          sync: {},
        };
      if (cmd === 'save_details')
        return {
          ...world('Island', { name: 'Island at the edge' }),
          seed: null,
          difficulty: 'normal',
          cheats: false,
          version: '1.21.10',
          dataVersion: 4556,
          bytes: null,
          rules,
        };
      return null;
    });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByText('Island at the edge'));
    const details = await screen.findByRole('dialog', { name: 'Island at the edge' });
    const block = await within(details).findByRole('region', { name: 'World rules' });
    // The facts make way for the block.
    expect(within(details).queryByText('Cheats')).toBeNull();
    fireEvent.click(within(block).getByRole('radio', { name: 'Hard' }));
    await within(block).findByText(
      'Changes saved. They’ll take effect the next time the world opens.',
    );
    expect(within(block).getByRole('radio', { name: 'Hard' })).toHaveAttribute(
      'aria-checked',
      'true',
    );
    fireEvent.click(within(block).getByRole('switch', { name: 'Allow cheats' }));
    await waitFor(() => {
      expect(within(block).getByRole('switch', { name: 'Allow cheats' })).toBeChecked();
    });
    const sent = calls
      .filter((c) => c.cmd === 'save_set_rules')
      .map((c) => (c.args as { request: { payload: unknown } }).request.payload);
    expect(sent).toEqual([
      { instanceId: instance.id, save: 'Island', change: { difficulty: 'hard' }, back: false },
      { instanceId: instance.id, save: 'Island', change: { cheats: true }, back: false },
    ]);
    fireEvent.click(within(block).getByRole('button', { name: 'Undo' }));
    await waitFor(() => {
      expect(within(block).getByRole('radio', { name: 'Normal' })).toHaveAttribute(
        'aria-checked',
        'true',
      );
    });
    expect(within(block).getByRole('switch', { name: 'Allow cheats' })).not.toBeChecked();
    expect(calls.filter((c) => c.cmd === 'save_set_rules').at(-1)?.args).toMatchObject({
      request: {
        payload: {
          change: { difficulty: 'normal', locked: false, cheats: false, mode: 'survival' },
          back: true,
        },
      },
    });
  });

  it('keeps a hardcore world on Hard and waits while the world is open', async () => {
    const answer = (rules: object) => ({
      ...world('Hard', { mode: 'hardcore' }),
      seed: null,
      difficulty: 'hard',
      cheats: false,
      version: '26.3',
      dataVersion: 4800,
      bytes: null,
      rules: {
        layout: 'settings',
        difficulty: 'hard',
        locked: false,
        hardcore: true,
        cheats: false,
        mode: 'spectator',
        gameRules: noRules,
        inUse: false,
        earlier: null,
        ...rules,
      },
    });
    backend({ save_details: answer({}) });
    const first = render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByText('Hard'));
    let block = await screen.findByRole('region', { name: 'World rules' });
    expect(within(block).getByRole('radio', { name: 'Easy' })).toBeDisabled();
    expect(within(block).queryByRole('switch', { name: 'Lock difficulty' })).toBeNull();
    expect(within(block).getByRole('switch', { name: 'Allow cheats' })).toBeEnabled();
    first.unmount();

    backend({ save_details: answer({ inUse: true, hardcore: false }) });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByText('Hard'));
    block = await screen.findByRole('region', { name: 'World rules' });
    expect(
      within(block).getByText('This world is open in the game. Close it to change its rules.'),
    ).toBeVisible();
    expect(within(block).getByRole('radio', { name: 'Easy' })).toBeDisabled();
    expect(within(block).getByRole('switch', { name: 'Lock difficulty' })).toBeDisabled();
    expect(within(block).getByRole('switch', { name: 'Allow cheats' })).toBeDisabled();
  });

  it('makes a hardcore world normal survival and puts back an earlier change', async () => {
    const before = {
      difficulty: 'hard',
      locked: false,
      hardcore: true,
      cheats: false,
      mode: 'survival',
      gameRules: noRules,
    };
    const rules = {
      ...before,
      layout: 'settings',
      mode: 'creative',
      inUse: false,
      earlier: { ...before, at: Date.now() - 3 * 86_400_000 },
    };
    const calls: { cmd: string; args: unknown }[] = [];
    let now: object = rules;
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'save_set_rules') {
        const { change, back } = (
          args as { request: { payload: { change: object; back: boolean } } }
        ).request.payload;
        now = back
          ? { ...rules, ...before, earlier: null }
          : { ...now, ...change, difficulty: 'hard' };
        return now;
      }
      if (cmd === 'instance_saves')
        return {
          worlds: [world('Hard', { mode: 'hardcore' })],
          total: 1,
          quickPlay: true,
          sync: {},
        };
      if (cmd === 'save_details')
        return {
          ...world('Hard', { mode: 'hardcore' }),
          seed: null,
          difficulty: 'hard',
          cheats: false,
          version: '26.3',
          dataVersion: 4800,
          bytes: null,
          rules,
        };
      return null;
    });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByText('Hard'));
    const block = await screen.findByRole('region', { name: 'World rules' });
    // A change of an earlier day can be put back.
    expect(within(block).getByText(/The launcher last changed these/)).toBeVisible();
    expect(within(block).getByRole('radio', { name: 'Creative' })).toHaveAttribute(
      'aria-checked',
      'true',
    );
    fireEvent.click(within(block).getByRole('button', { name: 'Switch to normal Survival' }));
    await waitFor(() => {
      expect(within(block).getByRole('radio', { name: 'Easy' })).toBeEnabled();
    });
    expect(within(block).getByRole('switch', { name: 'Lock difficulty' })).toBeVisible();
    fireEvent.click(within(block).getByRole('button', { name: 'Undo' }));
    await waitFor(() => {
      expect(within(block).getByRole('radio', { name: 'Easy' })).toBeDisabled();
    });
    const sent = calls
      .filter((c) => c.cmd === 'save_set_rules')
      .map((c) => (c.args as { request: { payload: unknown } }).request.payload);
    expect(sent).toEqual([
      {
        instanceId: instance.id,
        save: 'Hard',
        change: { hardcore: false, mode: 'survival' },
        back: false,
      },
      {
        instanceId: instance.id,
        save: 'Hard',
        change: { cheats: false, mode: 'survival', hardcore: true },
        back: true,
      },
    ]);
    expect(within(block).queryByRole('button', { name: 'Undo' })).toBeNull();
  });

  it('changes the game rules the world has and puts them back', async () => {
    const rules = {
      layout: 'settings',
      difficulty: 'normal',
      locked: false,
      hardcore: false,
      cheats: false,
      mode: 'survival',
      gameRules: { ...noRules, keepInventory: false, fireSpread: true },
      inUse: false,
      earlier: null,
    };
    const calls: { cmd: string; args: unknown }[] = [];
    let now: typeof rules = rules;
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'save_set_rules') {
        const { gameRules } = (args as { request: { payload: { change: { gameRules: object } } } })
          .request.payload.change;
        now = { ...now, gameRules: { ...now.gameRules, ...gameRules } };
        return now;
      }
      if (cmd === 'instance_saves')
        return { worlds: [world('Island')], total: 1, quickPlay: true, sync: {} };
      if (cmd === 'save_details')
        return {
          ...world('Island'),
          seed: null,
          difficulty: 'normal',
          cheats: false,
          version: '26.3',
          dataVersion: 4800,
          bytes: null,
          rules,
        };
      return null;
    });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByText('Island'));
    const block = await screen.findByRole('region', { name: 'World rules' });
    // Folded at first; only the rules the world's files have.
    fireEvent.click(within(block).getByText('Game rules'));
    const keep = within(block).getByRole('switch', { name: 'Keep inventory after death' });
    expect(keep).not.toBeChecked();
    expect(within(block).getByRole('switch', { name: 'Fire spreads' })).toBeChecked();
    expect(within(block).queryByRole('switch', { name: 'Mobs break blocks' })).toBeNull();
    fireEvent.click(keep);
    await waitFor(() => {
      expect(
        within(block).getByRole('switch', { name: 'Keep inventory after death' }),
      ).toBeChecked();
    });
    fireEvent.click(within(block).getByRole('button', { name: 'Undo' }));
    await waitFor(() => {
      expect(
        within(block).getByRole('switch', { name: 'Keep inventory after death' }),
      ).not.toBeChecked();
    });
    const sent = calls
      .filter((c) => c.cmd === 'save_set_rules')
      .map((c) => (c.args as { request: { payload: { change: unknown } } }).request.payload.change);
    expect(sent).toEqual([
      { gameRules: { keepInventory: true } },
      {
        difficulty: 'normal',
        locked: false,
        cheats: false,
        mode: 'survival',
        gameRules: { keepInventory: false },
      },
    ]);
  });

  it('shows the world’s advancements in its details', async () => {
    const calls = backend({
      save_details: { ...world('Island', { name: 'Island at the edge' }), seed: null },
      world_advancements: {
        done: 1,
        total: 2,
        played: true,
        other: null,
        playerName: 'Alex',
        icons: {},
        next: ['minecraft:story/smelt_iron'],
        tabs: [
          {
            id: 'minecraft:story/root',
            title: 'Minecraft',
            icon: null,
            origin: 'game',
            done: 1,
            total: 2,
            items: [
              {
                id: 'minecraft:story/root',
                title: 'Minecraft',
                description: 'The heart and story of the game',
                icon: null,
                frame: 'task',
                done: true,
                parts: null,
              },
              {
                id: 'minecraft:story/smelt_iron',
                title: 'Acquire Hardware',
                description: 'Smelt an Iron Ingot',
                icon: null,
                frame: 'task',
                done: false,
                parts: [1, 3],
                left: [
                  { name: 'Iron Ore', icon: null },
                  { name: 'Coal', icon: null },
                ],
              },
            ],
          },
        ],
      },
    });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByText('Island at the edge'));
    const details = await screen.findByRole('dialog', { name: 'Island at the edge' });
    expect(await within(details).findByText('1 of 2')).toBeVisible();
    expect(within(details).getByText('Acquire Hardware')).toBeVisible();
    // The parts left of one with many, named.
    fireEvent.click(within(details).getByRole('button', { name: 'All advancements' }));
    const all = await screen.findByRole('dialog', { name: /Advancements:/ });
    fireEvent.click(within(all).getByText('What’s left'));
    expect(within(all).getByText('Iron Ore')).toBeVisible();
    expect(within(all).getByText('Coal')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'world_advancements')?.args).toMatchObject({
      world: 'Island',
    });
  });

  it('lists all worlds and adds one from a zip', async () => {
    const calls = backend({ save_import_zip: 'Map' });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'All worlds (4)' }));
    const all = screen.getByRole('dialog', { name: `Worlds: ${instance.displayName}` });
    expect(within(all).getAllByRole('listitem')).toHaveLength(4);
    fireEvent.click(within(all).getByRole('button', { name: 'Add from zip' }));
    expect(await within(all).findByText('Added “Map”.')).toBeVisible();
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'instance_saves').length).toBeGreaterThan(1);
    });
  });

  it('renames a world in the game and keeps its folder', async () => {
    const calls = backend({ save_rename: null });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const dialog = screen.getByRole('dialog', { name: 'Rename “Town”' });
    const field = within(dialog).getByRole('textbox', { name: 'World name' });
    expect(within(dialog).getByRole('button', { name: 'Rename' })).toBeDisabled();
    fireEvent.change(field, { target: { value: '  Town by the river ' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Rename' }));
    expect(await screen.findByText('Renamed to “Town by the river”.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'save_rename')?.args).toMatchObject({
      request: { payload: { instanceId: instance.id, save: 'Town', name: 'Town by the river' } },
    });
    expect(screen.queryByRole('dialog', { name: 'Rename “Town”' })).toBeNull();
  });

  it('keeps the rename open with the reason when the core refuses', async () => {
    mockIPC((cmd) => {
      if (cmd === 'instance_saves')
        return { worlds: [world('Town')], total: 1, quickPlay: true, sync: {} };
      if (cmd === 'save_rename') return Promise.reject(new Error('This world name is too long.'));
      return null;
    });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    const dialog = screen.getByRole('dialog', { name: 'Rename “Town”' });
    fireEvent.change(within(dialog).getByRole('textbox'), { target: { value: 'Other' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Rename' }));
    expect(await within(dialog).findByText('This world name is too long.')).toBeVisible();
  });

  it('turns a data pack off', async () => {
    const calls = backend({
      save_datapacks: [
        { file: 'graves.zip', name: 'graves', description: 'Graves.', on: true, folder: false },
        { file: 'hud', name: 'hud', description: null, on: false, folder: true },
      ],
      save_set_datapack: null,
    });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Data packs' }));
    const dialog = screen.getByRole('dialog', { name: 'Data packs: Town' });
    const graves = await within(dialog).findByRole('switch', { name: /graves/ });
    expect(graves).toBeChecked();
    expect(within(dialog).getByRole('switch', { name: /hud/ })).not.toBeChecked();
    fireEvent.click(graves);
    expect(await within(dialog).findByText('“graves” is off.')).toBeVisible();
    expect(graves).not.toBeChecked();
    expect(calls.find((c) => c.cmd === 'save_set_datapack')?.args).toMatchObject({
      request: {
        payload: { instanceId: instance.id, save: 'Town', file: 'graves.zip', on: false },
      },
    });
  });

  it('says when a world has no data packs', async () => {
    backend({ save_datapacks: [] });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for “Town”' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Data packs' }));
    expect(await screen.findByText(/This world has no data packs/)).toBeVisible();
  });

  it('shows the world from above in its details', async () => {
    forgetMaps();
    const calls = backend({ save_details: null, worlds_map: PNG });
    render(<InstanceSaves instance={instance} data={data} />);
    fireEvent.click(await screen.findByText('Island at the edge'));
    const details = await screen.findByRole('dialog', { name: 'Island at the edge' });
    expect(
      await within(details).findByRole('img', {
        name: 'Map of the world “Island at the edge” around the spawn point',
      }),
    ).toHaveAttribute('src', PNG);
    expect(calls.find((c) => c.cmd === 'worlds_map')?.args).toMatchObject({
      of: { kind: 'save', instanceId: instance.id, save: 'Island' },
    });
  });
});
