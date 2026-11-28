import { fireEvent, render, screen, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { AdvancementItem, WorldAdvancements as Data } from '../../lib/contracts';
import { WorldAdvancements } from './WorldAdvancements';

const item = (
  id: string,
  title: string | null,
  done: boolean,
  extra: Partial<AdvancementItem> = {},
) =>
  ({
    id,
    title,
    description: title === null ? null : `${title} words`,
    icon: null,
    frame: 'task',
    done,
    parts: null,
    ...extra,
  }) satisfies AdvancementItem;

const data: Data = {
  done: 2,
  total: 6,
  played: true,
  other: null,
  playerName: 'Alex',
  icons: { 'minecraft:diamond': 'data:image/png;base64,AAAA' },
  next: ['minecraft:story/smelt_iron', 'minecraft:story/goal'],
  tabs: [
    {
      id: 'minecraft:story/root',
      title: 'Minecraft',
      icon: null,
      origin: 'game',
      done: 2,
      total: 5,
      items: [
        item('minecraft:story/root', 'Minecraft', true),
        item('minecraft:story/mine_stone', 'Stone Age', true),
        item('minecraft:story/smelt_iron', 'Acquire Hardware', false, {
          icon: 'minecraft:diamond',
        }),
        item('minecraft:story/goal', 'Big Goal', false, { frame: 'goal', parts: [12, 50] }),
        item('minecraft:story/secret', null, false),
      ],
    },
    {
      id: 'farmersdelight:main/root',
      title: "Farmer's Delight",
      icon: null,
      origin: 'mod',
      done: 0,
      total: 1,
      items: [item('farmersdelight:main/root', "Farmer's Delight", false)],
    },
  ],
};

describe('WorldAdvancements', () => {
  it('shows the count, what is next and all of them by tab', async () => {
    const asked: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'world_advancements') {
        asked.push(args);
        return data;
      }
      return null;
    });
    render(<WorldAdvancements instanceId="i" world="Base" worldName="Island" />);
    expect(await screen.findByText('2 of 6')).toBeInTheDocument();
    expect(asked).toEqual([{ instanceId: 'i', world: 'Base', language: 'en' }]);
    expect(screen.getByRole('progressbar', { name: 'Advancements earned' })).toHaveAttribute(
      'value',
      '2',
    );
    const next = screen.getAllByRole('listitem').map((li) => li.textContent);
    expect(next).toEqual([
      'Acquire HardwareAcquire Hardware words',
      'Big GoalGoalBig Goal words12 of 50',
    ]);

    fireEvent.click(screen.getByRole('button', { name: 'All advancements' }));
    const dialog = screen.getByRole('dialog', { name: 'Advancements: Island' });
    const tabs = within(dialog).getAllByRole('tab');
    expect(tabs.map((tab) => tab.textContent)).toEqual(['Minecraft', "Farmer's Delight"]);
    const panel = within(dialog).getByRole('tabpanel');
    expect(within(panel).getAllByRole('listitem')).toHaveLength(5);
    expect(within(panel).getByText('Secret advancement')).toBeInTheDocument();
    expect(within(within(panel).getByRole('list')).getAllByText('Earned')).toHaveLength(2);

    fireEvent.click(within(dialog).getByRole('radio', { name: 'Earned' }));
    expect(within(panel).getAllByRole('listitem')).toHaveLength(2);
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Not earned' }));
    expect(within(panel).getAllByRole('listitem')).toHaveLength(3);

    fireEvent.click(within(dialog).getByRole('tab', { name: "Farmer's Delight" }));
    const modPanel = within(dialog).getByRole('tabpanel');
    expect(within(modPanel).getByText('0 of 1')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Earned' }));
    expect(within(modPanel).getByText('You haven’t earned anything here yet.')).toBeInTheDocument();
  });

  it('shows nothing for an old game and a line when reading fails', async () => {
    mockIPC(() => null);
    const { container, unmount } = render(<WorldAdvancements instanceId="i" world="Old" />);
    await new Promise((r) => setTimeout(r, 0));
    expect(container).toBeEmptyDOMElement();
    unmount();
    mockIPC(() => {
      throw new Error('no');
    });
    render(<WorldAdvancements instanceId="i" world="Base" />);
    expect(await screen.findByText('Couldn’t load the advancements.')).toBeInTheDocument();
  });

  it('says when this nick has not played the world', async () => {
    mockIPC(() => ({ ...data, played: false, done: 0 }));
    render(<WorldAdvancements instanceId="i" world="Base" />);
    expect(
      await screen.findByText('No one has played this world with this nick yet.'),
    ).toBeInTheDocument();
  });

  it('offers to move the advancements of another nick, after which they show', async () => {
    localStorage.clear();
    const calls: { cmd: string; args: unknown }[] = [];
    let moved = false;
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'world_advancements')
        return moved ? data : { ...data, played: false, done: 0, other: 'Steve' };
      if (cmd === 'world_advancements_move') {
        moved = true;
        return null;
      }
      return null;
    });
    render(<WorldAdvancements instanceId="i" world="Base" />);
    expect(
      await screen.findByText(
        'Advancements and statistics in this world are saved under the nick Steve.',
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText('No one has played this world with this nick yet.')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Move to Alex' }));
    expect(await screen.findByText('2 of 6')).toBeInTheDocument();
    expect(screen.getByText(/Done\. The launcher backed up/)).toBeInTheDocument();
    const move = calls.find((c) => c.cmd === 'world_advancements_move');
    expect(move?.args).toMatchObject({
      request: { payload: { instanceId: 'i', world: 'Base', from: 'Steve' } },
    });
  });

  it('remembers «No, thanks» for that world and nick', async () => {
    localStorage.clear();
    mockIPC(() => ({ ...data, played: false, other: 'Steve' }));
    const first = render(<WorldAdvancements instanceId="i" world="Base" />);
    fireEvent.click(await screen.findByRole('button', { name: 'No, thanks' }));
    expect(screen.queryByRole('button', { name: 'Move to Alex' })).toBeNull();
    first.unmount();
    render(<WorldAdvancements instanceId="i" world="Base" />);
    expect(
      await screen.findByText('No one has played this world with this nick yet.'),
    ).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Move to Alex' })).toBeNull();
  });
});
