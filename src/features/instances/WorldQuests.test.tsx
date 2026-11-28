import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { QuestItem, WorldQuests as Data } from '../../lib/contracts';
import { WorldQuests } from './WorldQuests';

const quest = (
  id: string,
  title: string | null,
  state: QuestItem['state'],
  extra: Partial<QuestItem> = {},
) =>
  ({
    id,
    title,
    description: title === null ? null : `${title} words`,
    icon: null,
    state,
    started: state === 'done',
    tasks: null,
    after: null,
    dependencies: [],
    x: 0,
    y: 0,
    size: 1,
    shape: 'circle',
    optional: false,
    ...extra,
  }) satisfies QuestItem;

const data: Data = {
  done: 2,
  total: 6,
  played: true,
  icons: { 'minecraft:bread': 'data:image/png;base64,AAAA' },
  look: null,
  pictures: {},
  next: ['02', '10'],
  chapters: [
    {
      id: 'A',
      title: 'Welcome',
      icon: null,
      done: 2,
      total: 4,
      quests: [
        quest('01', 'First steps', 'done'),
        quest('02', 'Food', 'open', {
          icon: 'minecraft:bread',
          tasks: [1, 3],
          left: [
            { name: 'Bread', icon: 'minecraft:bread' },
            { name: 'Apple', icon: null },
          ],
        }),
        quest('03', 'Third', 'locked', { after: 'Food' }),
        quest('04', null, 'done'),
      ],
      images: [],
    },
    {
      id: 'B',
      title: 'Farming',
      icon: null,
      done: 0,
      total: 2,
      quests: [quest('10', 'Seeds', 'open', { optional: true }), quest('11', 'Wheat', 'locked')],
      images: [],
    },
  ],
};

describe('WorldQuests', () => {
  it('shows the count, chapters begun, what is next and the whole book', async () => {
    const asked: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'world_quests') {
        asked.push(args);
        return data;
      }
      return null;
    });
    render(<WorldQuests instanceId="i" world="Base" worldName="Island" />);
    expect(await screen.findByText('2 of 6')).toBeInTheDocument();
    expect(asked).toEqual([{ instanceId: 'i', world: 'Base', language: 'en', chosen: null }]);
    expect(screen.getByRole('progressbar', { name: 'Quests done' })).toHaveAttribute('value', '2');
    // Only the begun chapter has a bar; the other is counted.
    expect(screen.getByRole('progressbar', { name: 'Welcome' })).toHaveAttribute('value', '2');
    expect(screen.queryByRole('progressbar', { name: 'Farming' })).not.toBeInTheDocument();
    expect(screen.getByText('Not started yet: 1')).toBeInTheDocument();
    expect(screen.getByText('Food')).toBeInTheDocument();
    expect(screen.getByText('Seeds')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'All quests' }));
    const dialog = screen.getByRole('dialog', { name: 'Quests: Island' });
    expect(within(dialog).getByText('First steps')).toBeInTheDocument();
    expect(within(dialog).getByText('Untitled quest')).toBeInTheDocument();
    expect(within(dialog).getByText('Opens after “Food”')).toBeInTheDocument();
    expect(within(dialog).getAllByText('Done')).toHaveLength(2 + 1);
    fireEvent.click(within(dialog).getByText('What’s left'));
    expect(within(dialog).getByText('Apple')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Not done' }));
    expect(within(dialog).queryByText('First steps')).not.toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('tab', { name: 'Farming' }));
    expect(within(dialog).getByText('Optional')).toBeInTheDocument();
  });

  it('lets the player choose whose progress a world played by several shows', async () => {
    const asked: Record<string, unknown>[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== 'world_quests') return null;
      const a = args as Record<string, unknown>;
      asked.push(a);
      const kira = a.chosen === 'Kira_Mine';
      return {
        ...data,
        done: kira ? 1 : 2,
        players: [
          { nick: 'Kira_Mine', done: 1, team: 'k', shown: kira },
          { nick: 'Alex', done: 2, team: 'a', shown: !kira },
        ],
      };
    });
    render(<WorldQuests instanceId="i" world="Base" worldName="Island" />);
    const whose = await screen.findByRole('combobox', { name: 'Whose progress' });
    expect(whose).toHaveTextContent('Alex');
    fireEvent.click(whose);
    fireEvent.click(screen.getByRole('option', { name: 'Kira_Mine, 1 of 6' }));
    await waitFor(() => {
      expect(screen.getByRole('progressbar', { name: 'Quests done' })).toHaveAttribute(
        'value',
        '1',
      );
    });
    expect(asked.map((a) => a.chosen)).toEqual([null, 'Kira_Mine']);
  });

  it('shows nothing without a quest book or when it cannot be read', async () => {
    mockIPC((cmd) => (cmd === 'world_quests' ? null : null));
    const { container, unmount } = render(<WorldQuests instanceId="i" world="Base" />);
    await Promise.resolve();
    expect(container).toBeEmptyDOMElement();
    unmount();
    mockIPC((cmd) => {
      if (cmd === 'world_quests') throw new Error('broken');
      return null;
    });
    const second = render(<WorldQuests instanceId="i" world="Base" />);
    await Promise.resolve();
    expect(second.container).toBeEmptyDOMElement();
  });

  it("draws a chapter as a map with the book's look", async () => {
    const png = (name: string) => `data:image/png;base64,${name}`;
    const shape = { shape: png('S'), background: png('B'), outline: png('O') };
    const look: NonNullable<Data['look']> = {
      background: png('BG'),
      tile: 64,
      tint: 'rgba(255, 255, 255, 0.863)',
      colours: {
        done: 'rgba(86, 255, 86, 0.784)',
        started: 'rgba(0, 255, 255, 0.784)',
        notStarted: 'rgba(255, 255, 255, 0.588)',
        locked: 'rgba(153, 153, 153, 1.000)',
        lineDone: 'rgba(100, 220, 100, 1.000)',
        lineOpen: 'rgba(204, 163, 163, 0.706)',
        lineLocked: 'rgba(204, 163, 163, 0.392)',
      },
      shapes: { circle: shape, hexagon: { ...shape, outline: png('HEX') } },
    };
    const welcome = data.chapters[0];
    if (welcome === undefined) throw new Error('no chapter');
    const mapped: Data = {
      ...data,
      look,
      pictures: { logo: png('LOGO') },
      chapters: [
        {
          ...welcome,
          images: [
            { picture: 'logo', x: 3, y: -2, width: 2, height: 1, rotation: 15 },
            // A picture the core could not draw is left out.
            { picture: 'gone', x: 0, y: 0, width: 1, height: 1, rotation: 0 },
          ],
          quests: [
            quest('01', 'First steps', 'done', { x: 0, y: 0 }),
            quest('02', 'Food', 'open', {
              x: 2,
              y: 0,
              started: true,
              shape: 'hexagon',
              dependencies: ['01'],
              icon: 'minecraft:bread',
            }),
            quest('03', 'Third', 'locked', {
              x: 2,
              y: 2,
              size: 2,
              shape: 'none',
              dependencies: ['02', 'elsewhere'],
              after: 'Food',
            }),
          ],
        },
      ],
    };
    mockIPC((cmd) => (cmd === 'world_quests' ? mapped : null));
    render(<WorldQuests instanceId="i" world="Base" worldName="Island" />);
    fireEvent.click(await screen.findByRole('button', { name: 'All quests' }));
    const dialog = screen.getByRole('dialog', { name: 'Quests: Island' });
    // With FTB Quests' textures the map comes first.
    expect(within(dialog).getByRole('radio', { name: 'Map' })).toBeChecked();
    const map = within(dialog).getByRole('group', { name: '“Welcome” map' });
    expect(map.closest('[dir]')).toHaveAttribute('dir', 'ltr');
    expect(within(dialog).queryByRole('radio', { name: 'Not done' })).not.toBeInTheDocument();
    expect(
      within(dialog).getByText('Click a quest on the map to see what it needs.'),
    ).toBeInTheDocument();

    const first = within(map).getByRole('button', { name: 'First steps, done' });
    const food = within(map).getByRole('button', { name: 'Food, open' });
    const third = within(map).getByRole('button', { name: 'Third, locked' });
    // Places at the game's pitch: 42 pixels a unit, a quest 36 pixels, from the margin.
    expect(first.style.left).toBe(`${String(0.75 * 42 + 0.5 * 42 - 18)}px`);
    expect(food.style.left).toBe(`${String(3.25 * 42 - 18)}px`);
    expect(third.style.getPropertyValue('inline-size')).toBe('72px');
    // Its shape, background and outline in the state's colour; a done quest has a check.
    expect(food.querySelector('img[src="data:image/png;base64,B"]')).not.toBeNull();
    const outline = [...food.querySelectorAll<HTMLElement>('span')].find((span) =>
      span.style.maskImage.includes('HEX'),
    );
    expect(outline?.style.backgroundColor).toBe('rgba(0, 255, 255, 0.784)');
    expect(first.querySelector('svg')).not.toBeNull();
    // `none` draws the icon only.
    expect(third.querySelector('img')).toBeNull();
    // One line for each dependency in the chapter, coloured by the quest that waits.
    const lines = map.querySelectorAll('line');
    expect(lines).toHaveLength(2);
    expect(lines[0]).toHaveAttribute('stroke', 'rgba(204, 163, 163, 0.706)');
    expect(lines[1]).toHaveAttribute('stroke', 'rgba(204, 163, 163, 0.392)');
    // The picture is placed, and the one not drawn is left out.
    const pictures = map.querySelectorAll('img[src="data:image/png;base64,LOGO"]');
    expect(pictures).toHaveLength(1);
    expect((pictures[0] as HTMLElement).style.transform).toBe('rotate(15deg)');

    fireEvent.click(third);
    expect(third).toHaveAttribute('aria-pressed', 'true');
    expect(within(dialog).getByText('Opens after “Food”')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('radio', { name: 'List' }));
    expect(within(dialog).getByText('First steps')).toBeInTheDocument();
    expect(
      within(dialog).queryByRole('group', { name: 'Map of “Welcome”' }),
    ).not.toBeInTheDocument();
  });

  it('says when the world has no quests started', async () => {
    mockIPC((cmd) =>
      cmd === 'world_quests'
        ? {
            ...data,
            done: 0,
            played: false,
            chapters: data.chapters.map((c) => ({ ...c, done: 0 })),
          }
        : null,
    );
    render(<WorldQuests instanceId="i" world="Base" />);
    expect(await screen.findByText('No quests started in this world yet.')).toBeInTheDocument();
  });
});
