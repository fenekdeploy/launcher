import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { AchievementsCheck, DecorCatalog, DecorItem } from '../../lib/contracts';
import { Dialog } from '../../components/Dialog';
import { AchievementToast } from './AchievementToast';
import { checkAchievements, resetAchievements } from './achievements';
import { onePerSlot, rewardsOf } from './rewards';

const decor = (
  id: string,
  slot: DecorItem['slot'],
  unlock: DecorItem['unlock'],
  achievement: string | null,
): DecorItem => ({
  id,
  slot,
  unlock,
  achievement,
  autoColour: true,
  preview: 'a'.repeat(64),
  model: 'b'.repeat(64),
  slim: null,
  texture: { hash: 'c'.repeat(64), width: 64, height: 64, frames: 1, frameMs: [] },
  slots: null,
  place: null,
  otherHip: null,
});

const catalog: DecorCatalog = {
  items: [
    decor('scarf', 'neck', 'free', null),
    decor('bunny_ears', 'head', 'reward', 'hours_10'),
    decor('dragon_wings', 'back', 'reward', 'hours_100'),
    decor('crown', 'head', 'reward', null),
    decor('halo', 'head', 'special', 'beta_tester'),
  ],
  trophyItems: [],
  trophyForms: { items: {}, rules: [], default: 'charm' },
};

const fresh = (ids: string[]): AchievementsCheck => ({
  fresh: ids.map((id) => ({ id, icon: 'fenek_flex', need: 1, trophy: null })),
  unseen: ids.length,
  earned: ids.length,
  total: 18,
  game: 0,
  mods: 0,
  latest: [],
  icons: {},
  sent: {},
});

function answer(check: AchievementsCheck, worn: string[] = ['halo', 'scarf'], signedIn = true) {
  const wore: string[][] = [];
  mockIPC((cmd, args) => {
    if (cmd === 'achievements_check') return check;
    if (cmd === 'skins_decor_catalog') return catalog;
    if (cmd === 'skins_decor_mine' && !signedIn) throw new Error('signed_out');
    if (cmd === 'skins_decor_mine')
      return { worn, open: ['bunny_ears', 'dragon_wings'], trophies: [] };
    if (cmd === 'skins_decor_wear') {
      const ids = (args as { ids: string[] }).ids;
      wore.push(ids);
      return { worn: ids, open: ['bunny_ears', 'dragon_wings'], trophies: [] };
    }
    if (cmd === 'skins_mine') return { skin: null, cape: null, uploads: null };
    return null;
  });
  return wore;
}

afterEach(() => {
  act(() => {
    resetAchievements();
  });
});

describe('rewards of achievements', () => {
  it('knows which cosmetics each achievement opens', () => {
    const rewards = rewardsOf(catalog);
    expect([...rewards.keys()]).toEqual(['hours_10', 'hours_100', 'beta_tester']);
    expect(rewards.get('hours_10')?.map((i) => i.id)).toEqual(['bunny_ears']);
    expect(rewardsOf(null).size).toBe(0);
    expect(onePerSlot(catalog.items).map((i) => i.id)).toEqual([
      'scarf',
      'bunny_ears',
      'dragon_wings',
    ]);
  });

  it('shows the reward window and puts the cosmetic on in its slot', async () => {
    const wore = answer(fresh(['hours_10']));
    render(<AchievementToast onOpen={() => undefined} onCosmetics={() => undefined} />);
    await act(() => checkAchievements());
    const window = await screen.findByRole('dialog');
    expect(window).toHaveTextContent('Bunny ears');
    expect(window).toHaveTextContent('Warming up');
    fireEvent.click(await screen.findByRole('button', { name: 'Put on' }));
    // The halo leaves the head for the ears; the scarf stays.
    await waitFor(() => {
      expect(wore).toEqual([['scarf', 'bunny_ears']]);
    });
    expect(await screen.findAllByText('Wearing')).not.toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('asks to sign in to wear it when no Fenek account is signed in', async () => {
    answer(fresh(['hours_10']), [], false);
    let signIn = 0;
    render(
      <AchievementToast
        onOpen={() => {
          signIn += 1;
        }}
        onCosmetics={() => undefined}
      />,
    );
    await act(() => checkAchievements());
    fireEvent.click(await screen.findByRole('button', { name: 'Sign in and wear' }));
    expect(signIn).toBe(1);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Put on' })).toBeNull();
  });

  it('lists several at once and puts them all on', async () => {
    const wore = answer(fresh(['hours_10', 'hours_100', 'first_game']), []);
    render(<AchievementToast onOpen={() => undefined} onCosmetics={() => undefined} />);
    await act(() => checkAchievements());
    const window = await screen.findByRole('dialog');
    expect(window).toHaveTextContent('3 new achievements');
    // Which ones: the names under the title, those without a reward too.
    expect(window).toHaveTextContent('Warming up, Old hand, First block');
    fireEvent.click(await screen.findByRole('button', { name: 'Put them all on' }));
    await waitFor(() => {
      expect(wore).toEqual([['bunny_ears', 'dragon_wings']]);
    });
  });

  it('folds the trophies of simple achievements into one row', async () => {
    const check = fresh(['hours_10', 'first_game', 'friend']);
    check.fresh = check.fresh.map((f) =>
      f.id === 'hours_10' ? f : { ...f, trophy: 'minecraft:cake' },
    );
    answer(check);
    render(<AchievementToast onOpen={() => undefined} onCosmetics={() => undefined} />);
    await act(() => checkAchievements());
    const window = await screen.findByRole('dialog');
    expect(window).toHaveTextContent('+2 trophies');
  });

  it('waits while another window is open, where it could not be pressed', async () => {
    answer(fresh(['hours_10']));
    const both = (crash: boolean) => (
      <>
        <AchievementToast onOpen={() => undefined} onCosmetics={() => undefined} />
        {crash && (
          <Dialog title="The game closed" onClose={() => undefined}>
            {null}
          </Dialog>
        )}
      </>
    );
    const { rerender } = render(both(true));
    await act(() => checkAchievements());
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    expect(screen.getByRole('dialog')).toHaveTextContent('The game closed');
    rerender(both(false));
    expect(await screen.findByRole('dialog')).toHaveTextContent('Bunny ears');
  });

  it('keeps the plain toast when nothing earned brings a cosmetic', async () => {
    answer(fresh(['first_game']));
    render(<AchievementToast onOpen={() => undefined} onCosmetics={() => undefined} />);
    await act(() => checkAchievements());
    expect(await screen.findByRole('status')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
