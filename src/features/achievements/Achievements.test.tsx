import { strings } from '../../lib/strings';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { AchievementsCheck, AchievementsView, AdvancementItem } from '../../lib/contracts';
import { AchievementToast } from './AchievementToast';
import { AchievementsScreen } from './AchievementsScreen';
import { AchievementsStrip } from './AchievementsStrip';
import { forgetFriendsView } from '../friends/useFriends';
import { NickBadges } from './NickBadges';
import { checkAchievements, resetAchievements, useAchievements } from './achievements';
import { resetSent } from './sent';

const NOW = 1_765_000_000;

const check: AchievementsCheck = {
  fresh: [{ id: 'hours_10', icon: 'fenek_flex', need: 10, trophy: null }],
  unseen: 3,
  earned: 2,
  total: 18,
  game: 12,
  mods: 4,
  latest: [
    ['hours_10', 'fenek_flex'],
    ['first_game', 'fenek_party'],
  ],
  icons: { first_game: 'fenek_party', hours_10: 'fenek_flex', later: 'fenek_hi' },
  sent: {},
};

const advancement = (id: string, title: string, done: boolean): AdvancementItem => ({
  id,
  title,
  description: `${title} described`,
  icon: null,
  frame: 'task',
  done,
  parts: null,
});

const view: AchievementsView = {
  groups: [
    {
      id: 'start',
      items: [
        {
          id: 'first_game',
          icon: 'fenek_party',
          earnedAt: NOW - 86_400 * 3,
          need: 1,
          progress: null,
          trophy: null,
        },
        {
          id: 'unknown_later',
          icon: 'fenek_hi',
          earnedAt: null,
          need: 1,
          progress: null,
          trophy: null,
        },
      ],
    },
    {
      id: 'play',
      items: [
        {
          id: 'hours_10',
          icon: 'fenek_flex',
          earnedAt: NOW,
          need: 10,
          progress: null,
          trophy: null,
        },
        {
          id: 'hours_100',
          icon: 'fenek_hot',
          earnedAt: null,
          need: 100,
          progress: [37, 100],
          trophy: null,
        },
      ],
    },
  ],
  collection: {
    game: {
      done: 1,
      total: 2,
      tabs: [
        {
          id: 'minecraft:story/root',
          title: 'Minecraft',
          icon: null,
          origin: 'game',
          done: 1,
          total: 2,
          items: [
            advancement('minecraft:story/root', 'Minecraft', true),
            advancement('minecraft:story/mine_stone', 'Stone Age', false),
          ],
        },
      ],
    },
    mods: { done: 0, total: 0, tabs: [] },
    icons: {},
    blocks: {},
  },
  places: {
    'minecraft:story/root': { at: NOW, instance: 'Survival', world: 'Island' },
  },
  seenUntil: NOW - 60,
  sent: {},
};

function answer() {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    if (cmd === 'achievements_check') return check;
    if (cmd === 'achievements_view') return view;
    return null;
  });
  return calls;
}

function Count() {
  return <output>{useAchievements().unseen}</output>;
}

afterEach(() => {
  act(() => {
    resetAchievements();
    resetSent();
    forgetFriendsView();
  });
});

describe('achievements', () => {
  it('shows the count, what is new and the last badges in the strip', async () => {
    answer();
    render(
      <>
        <AchievementsStrip />
        <Count />
      </>,
    );
    expect(screen.queryByRole('button')).toBeNull();
    await act(() => checkAchievements());
    const strip = screen.getByRole('button', { name: 'Open achievements' });
    expect(strip).toHaveTextContent('2 of 18');
    expect(strip).toHaveTextContent('New 3');
    expect(strip).toHaveTextContent('Minecraft 12 · mods 4');
    expect(strip.querySelectorAll('img')).toHaveLength(2);
    // Opened: nothing is new any more.
    fireEvent.click(strip);
    expect(screen.getByRole('status')).toHaveTextContent('0');
  });

  it('greets an achievement just earned and lets it go', async () => {
    answer();
    let opened = 0;
    render(
      <AchievementToast
        onOpen={() => {
          opened += 1;
        }}
        onCosmetics={() => undefined}
      />,
    );
    await act(() => checkAchievements());
    const toast = screen.getByRole('status');
    expect(toast).toHaveTextContent('Warming up');
    expect(toast).toHaveTextContent('Play for 10 hours in total');
    fireEvent.click(within(toast).getByRole('button', { name: 'All achievements' }));
    expect(opened).toBe(1);
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('shows what is new above the tabs, and only achievements with words', async () => {
    const calls = answer();
    render(<AchievementsScreen />);
    const fresh = await screen.findByRole('heading', { name: /New/ });
    const block = fresh.closest('section');
    expect(block).not.toBeNull();
    // The launcher's one earned since the last look, and the game's one taken then.
    expect(block).toHaveTextContent('Warming up');
    expect(block).toHaveTextContent('“Island” · Survival');
    expect(block).not.toHaveTextContent('First block');
    expect(calls).toContain('achievements_seen');
    // An achievement this launcher has no words for is left out.
    expect(screen.getAllByRole('heading', { name: /Getting started/ })[0]).toHaveTextContent(
      '1 / 1',
    );
    expect(screen.getAllByText('37 / 100').length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole('tab', { name: /Minecraft/ }));
    expect(screen.getAllByText('Stone Age').length).toBe(1);
  });

  it('shows an achievement newer than the launcher with the words and drawing the book brought', async () => {
    const asked: unknown[] = [];
    const sent = {
      unknown_later: {
        name: 'Night owl',
        how: 'Play {count} nights',
        picture: true,
        moving: false,
      },
      // Its own words and drawing win over what the book sends.
      first_game: { name: 'Sent name', how: 'Sent how', picture: true, moving: false },
    };
    mockIPC((cmd, args) => {
      if (cmd === 'achievements_view') return { ...view, sent };
      if (cmd === 'achievements_picture') {
        asked.push(args);
        return 'data:image/webp;base64,UklGRg==';
      }
      return null;
    });
    render(<AchievementsScreen />);
    const [card] = await screen.findAllByRole('button', { name: /Night owl/ });
    if (card === undefined) throw new Error('no card');
    expect(card).toHaveTextContent('Play 1 nights');
    expect(card.querySelector('img')?.getAttribute('src')).toBe('data:image/webp;base64,UklGRg==');
    expect(screen.queryByText('Sent name')).toBeNull();
    expect(asked).toEqual([{ id: 'unknown_later', moving: false }]);
  });

  it('shows the badges a friend shows by the nick, only those it knows', async () => {
    answer();
    render(<NickBadges badges={['first_game', 'later', 'hours_10', 'first_mod']} />);
    expect(screen.queryByRole('img')).toBeNull();
    await act(() => checkAchievements());
    const badges = screen.getByRole('img', { name: 'Badges: First block, Warming up' });
    expect(badges.querySelectorAll('img')).toHaveLength(2);
  });

  it('shows an earned achievement by the nick from its card', async () => {
    const shown: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'achievements_view') return view;
      if (cmd === 'friends_state')
        return {
          signedIn: true,
          connected: true,
          me: { id: 'me', nick: 'Me' },
          friends: [],
          incoming: [],
          outgoing: [],
          blocked: [],
          rooms: [],
          unread: 0,
          visible: true,
          sanction: null,
          problem: null,
          badges: ['hours_10', 'first_game', 'first_mod'],
        };
      if (cmd === 'achievements_show') shown.push((args as { ids: string[] }).ids);
      return null;
    });
    render(<AchievementsScreen />);
    const [card] = await screen.findAllByRole('button', { name: /First block/ });
    if (card === undefined) throw new Error('no card');
    fireEvent.click(card);
    const dialog = await screen.findByRole('dialog');
    const toggle = await within(dialog).findByRole('switch', { name: 'Show next to my nick' });
    expect(toggle).toBeChecked();
    fireEvent.click(toggle);
    await act(async () => {
      await Promise.resolve();
    });
    expect(shown).toEqual([['hours_10', 'first_mod']]);
  });

  it('shows the confirm block in place of the switch when the email is not confirmed', async () => {
    mockIPC((cmd) => {
      if (cmd === 'achievements_view') return view;
      if (cmd === 'friends_state')
        return {
          signedIn: true,
          connected: false,
          me: null,
          friends: [],
          incoming: [],
          outgoing: [],
          blocked: [],
          rooms: [],
          unread: 0,
          visible: true,
          sanction: null,
          problem: 'email_not_confirmed',
          badges: [],
        };
      if (cmd === 'launcher_account_recheck') return false;
      return null;
    });
    render(<AchievementsScreen />);
    const [card] = await screen.findAllByRole('button', { name: /First block/ });
    if (card === undefined) throw new Error('no card');
    fireEvent.click(card);
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText(/once you confirm your email/)).toBeTruthy();
    expect(within(dialog).queryByRole('switch', { name: 'Show next to my nick' })).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Check again' }));
    expect(await within(dialog).findByText(/Not confirmed yet/)).toBeTruthy();
  });

  it('shows mod achievement rewards on the Mods tab even before those mods are installed', async () => {
    const decorItem = (id: string, achievement: string) => ({
      id,
      slot: 'back' as const,
      unlock: 'reward' as const,
      achievement,
      autoColour: false,
      preview: 'a'.repeat(64),
      model: 'b'.repeat(64),
      slim: null,
      texture: { hash: 'c'.repeat(64), width: 64, height: 64, frames: 1, frameMs: [] },
      slots: null,
      place: null,
      otherHip: null,
    });
    const catalog = {
      items: [
        decorItem('cincinnasite_pauldron', 'tab:betternether:root'),
        decorItem('photo_camera', 'exposure:adventure/wildlife_archivist'),
        decorItem('dragon_wings', 'tab:minecraft:story/root'),
      ],
      trophyItems: [],
      trophyForms: { items: {}, rules: [], default: 'charm' },
    };
    mockIPC((cmd) => {
      if (cmd === 'achievements_view') return view;
      if (cmd === 'skins_decor_catalog') return catalog;
      if (cmd === 'skins_decor_mine') return { worn: [], open: [], trophies: [] };
      if (cmd === 'skins_decor_preview') return 'data:image/png;base64,iVBORw0KGgo=';
      if (cmd === 'skins_mine') return { skin: null, cape: null, uploads: null };
      return null;
    });
    render(<AchievementsScreen />);
    const modsTab = await screen.findByRole('tab', { name: /Mods/ });
    await act(async () => {
      await Promise.resolve();
    });
    expect(modsTab).toHaveTextContent('0 of 2');
    fireEvent.click(modsTab);
    expect(await screen.findByText('Golden lantern pauldron')).toBeTruthy();
    expect(screen.getByText('BetterNether · All advancements')).toBeTruthy();
    expect(screen.getByText('Old camera')).toBeTruthy();
    expect(screen.getByText('Exposure · Mod advancement')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /Golden lantern pauldron/ }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveTextContent('BetterNether');
    expect(dialog).toHaveTextContent('Complete every advancement in BetterNether.');
    // Preview controls: Close-up / Full skin / Item only + Zoom + Expand lightbox.
    expect(within(dialog).getByRole('radio', { name: 'Close-up' })).toBeChecked();
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Item only' }));
    expect(within(dialog).getByRole('radio', { name: 'Item only' })).toBeChecked();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Larger preview' }));
    const dialogs = await screen.findAllByRole('dialog');
    expect(dialogs).toHaveLength(2);
    expect(dialogs[1]).toHaveTextContent('Golden lantern pauldron');
  });

  it('opens try-on dialogs from Minecraft advancement cards and Whole tab rewards without breaking details', async () => {
    const richView: AchievementsView = {
      ...view,
      collection: {
        ...view.collection,
        game: {
          done: 1,
          total: 2,
          tabs: [
            {
              id: 'minecraft:story/root',
              title: 'Minecraft',
              icon: 'minecraft:grass_block',
              origin: 'game',
              done: 1,
              total: 2,
              items: [
                {
                  ...advancement('minecraft:story/root', 'Minecraft', true),
                  icon: 'minecraft:grass_block',
                },
                {
                  ...advancement('minecraft:story/mine_stone', 'Stone Age', false),
                  icon: 'minecraft:wooden_pickaxe',
                  parts: [1, 3],
                  left: [{ name: 'Cobblestone', icon: null }],
                },
              ],
            },
          ],
        },
      },
    };
    mockIPC((cmd) => {
      if (cmd === 'achievements_view') return richView;
      if (cmd === 'skins_decor_mine') return { worn: [], open: [], trophies: [] };
      if (cmd === 'skins_decor_preview') return 'data:image/png;base64,iVBORw0KGgo=';
      if (cmd === 'skins_mine') return { skin: null, cape: null, uploads: null };
      return null;
    });
    render(<AchievementsScreen />);
    const mcTab = await screen.findByRole('tab', { name: /Minecraft/ });
    fireEvent.click(mcTab);

    // Clicking "What's left" disclosure inside an advancement card does NOT open the dialog.
    const summary = await screen.findByText(/What’s left/);
    fireEvent.click(summary);
    expect(screen.queryByRole('dialog')).toBeNull();

    // Clicking the advancement card opens its trophy try-on dialog.
    fireEvent.click(screen.getByRole('button', { name: 'Stone Age' }));
    const trophyDialog = await screen.findByRole('dialog');
    expect(trophyDialog).toHaveTextContent('Stone Age');
    expect(trophyDialog).toHaveTextContent('Trophy');
    expect(within(trophyDialog).getByRole('radio', { name: 'Close-up' })).toBeChecked();
    expect(within(trophyDialog).getByRole('radio', { name: 'Item only' })).toBeInTheDocument();
    fireEvent.click(within(trophyDialog).getByRole('button', { name: 'Close' }));

    // Clicking the "Whole tab" button opens the whole-tab cosmetic reward dialog.
    fireEvent.click(screen.getByRole('button', { name: /Whole tab/ }));
    const wholeDialog = await screen.findByRole('dialog');
    expect(wholeDialog).toHaveTextContent('Complete every advancement in “Minecraft”.');
    expect(wholeDialog).toHaveTextContent('1 / 2');
    expect(wholeDialog).toHaveTextContent('Dragon wings');
  });
});

describe('every achievement', () => {
  it('names each one and how to get it, in its group', async () => {
    const t = strings.achievements;
    const ids = Object.keys(t.items) as (keyof typeof t.items)[];
    const groups = Object.keys(t.groups);
    const item = (id: string, i: number) => ({
      id,
      icon: 'fenek_party',
      earnedAt: i % 2 === 0 ? NOW - 86_400 * i : null,
      need: 5,
      progress: i % 2 === 0 ? null : [2, 5],
      trophy: null,
    });
    mockIPC((cmd) =>
      cmd === 'achievements_view'
        ? {
            ...view,
            groups: groups.map((id, g) => ({
              id,
              items: ids.map(item).filter((_, i) => i % groups.length === g),
            })),
          }
        : null,
    );
    render(<AchievementsScreen />);
    for (const id of ids)
      expect((await screen.findAllByText(t.items[id].name))[0]).toBeInTheDocument();
  });

  it('says when they could not be read', async () => {
    mockIPC((cmd) => {
      if (cmd === 'achievements_view') throw new Error('The file is locked.');
      return null;
    });
    render(<AchievementsScreen />);
    expect(await screen.findByText(strings.achievements.failed)).toBeVisible();
  });
});
