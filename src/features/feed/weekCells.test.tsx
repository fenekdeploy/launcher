import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppSnapshot, WeekSummary } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { compared, forgetHiddenWeek, playTime, shapedWeek, useWeekCells } from './weekCells';
import { dayAfter, dayMonth, weekdayName } from './when';

const ID = '0a1b2c3d-1111-4222-8333-444455556666';
const HOUR = 3600;
/** Matches a name or text with the RTL isolates around names left out. */
const bare = (want: string) => (text: string) => text.replace(/[⁦-⁩]/g, '') === want;

const lastWeek: WeekSummary = {
  firstDay: '2026-10-26',
  lastDay: '2026-11-01',
  seconds: 12 * HOUR + 40 * 60,
  games: 9,
  previousSeconds: 9 * HOUR + 30 * 60,
  days: [2 * HOUR, 0, 3 * HOUR, 0, 40 * 60, 4 * HOUR, 3 * HOUR],
  favorite: { instanceId: ID, seconds: 8 * HOUR + 10 * 60 },
  newWorlds: 2,
  friendsSeconds: 3 * HOUR + 20 * 60,
  screenshots: 14,
  advancements: 7,
};

function backend(week: unknown) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, payload) => {
    calls.push({ cmd, args: (payload ?? {}) as Record<string, unknown> });
    return cmd === 'feed_week' ? week : null;
  });
  return calls;
}

function snapshotWith(
  feed: Partial<AppSnapshot['settings']['feed']> = {},
  more: Partial<AppSnapshot> = {},
): AppSnapshot {
  const base = snapshotFixture();
  return {
    ...base,
    instances: [instanceFixture({ id: ID, displayName: 'Fabric 26.3' })],
    ...more,
    settings: { ...base.settings, feed: { ...base.settings.feed, ...feed } },
  };
}

function Harness({
  snapshot,
  ...actions
}: Parameters<typeof useWeekCells>[2] & { snapshot: AppSnapshot }) {
  return <div role="list">{useWeekCells(snapshot, 0, actions)}</div>;
}

function show(snapshot: AppSnapshot = snapshotWith()) {
  const onPlay = vi.fn();
  const onOpenScreenshots = vi.fn();
  render(<Harness snapshot={snapshot} onPlay={onPlay} onOpenScreenshots={onOpenScreenshots} />);
  return { onPlay, onOpenScreenshots };
}

describe('the week in review in the feed', () => {
  afterEach(() => {
    forgetHiddenWeek();
  });

  it('sums up last week and opens the favourite and its screenshots', async () => {
    backend(lastWeek);
    const { onPlay, onOpenScreenshots } = show();
    const card = await screen.findByRole('article', { name: '12 h 40 min played this past week' });
    expect(
      within(card).getByText(`${dayMonth('2026-10-26')} – ${dayMonth('2026-11-01')} · 9 launches`),
    ).toBeVisible();
    expect(within(card).getByText('3 h 10 min more than the week before')).toBeVisible();
    const days = within(within(card).getByRole('list', { name: 'Day by day' })).getAllByRole(
      'listitem',
    );
    expect(days).toHaveLength(7);
    expect(days[0]).toHaveAccessibleName(`${weekdayName('2026-10-26')}: 2 h`);
    expect(days[1]).toHaveAccessibleName(`${weekdayName('2026-10-27')}: 0 min`);
    expect(within(card).getByText(bare('Fabric 26.3 · 8 h 10 min'))).toBeVisible();
    expect(within(card).getByText('2 new worlds')).toBeVisible();
    expect(within(card).getByText('14 screenshots')).toBeVisible();
    expect(within(card).getByText('7 advancements')).toBeVisible();
    expect(within(card).getByText('3 h 20 min in worlds with friends')).toBeVisible();
    fireEvent.click(within(card).getByRole('button', { name: bare('Play Fabric 26.3') }));
    expect(onPlay).toHaveBeenCalledWith(ID);
    fireEvent.click(within(card).getByRole('button', { name: 'This week’s screenshots' }));
    expect(onOpenScreenshots).toHaveBeenCalled();
  });

  it('leaves out what there was none of', async () => {
    backend({
      ...lastWeek,
      previousSeconds: 0,
      favorite: { instanceId: 'gone', seconds: HOUR },
      newWorlds: 0,
      friendsSeconds: 0,
      screenshots: 0,
      advancements: 0,
    });
    show();
    const card = await screen.findByRole('article', { name: '12 h 40 min played this past week' });
    expect(within(card).queryByText(/the week before/)).toBeNull();
    expect(within(card).getAllByRole('list')).toHaveLength(1);
    expect(within(card).queryByText(/new world|screenshot|friends|advancement/)).toBeNull();
    const buttons = within(card).getAllByRole('button');
    expect(buttons).toHaveLength(1);
    expect(buttons[0]).toHaveAccessibleName(/More:/);
  });

  it('waits to play while the game runs', async () => {
    backend(lastWeek);
    const { onPlay } = show(
      snapshotWith({}, { currentRun: { instanceId: ID } as AppSnapshot['currentRun'] }),
    );
    const card = await screen.findByRole('article');
    const play = within(card).getByRole('button', { name: bare('Play Fabric 26.3') });
    expect(play).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(play);
    expect(onPlay).not.toHaveBeenCalled();
  });

  it('shows nothing when off, without a week, or once hidden', async () => {
    const calls = backend(lastWeek);
    const first = render(
      <Harness
        snapshot={snapshotWith({ week: false })}
        onPlay={vi.fn()}
        onOpenScreenshots={vi.fn()}
      />,
    );
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(screen.queryByRole('article')).toBeNull();
    expect(calls).toEqual([]);
    first.unmount();

    backend(null);
    const second = render(
      <Harness snapshot={snapshotWith()} onPlay={vi.fn()} onOpenScreenshots={vi.fn()} />,
    );
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(screen.queryByRole('article')).toBeNull();
    second.unmount();

    const turnedOff = backend(lastWeek);
    show();
    const card = await screen.findByRole('article');
    fireEvent.click(within(card).getByRole('button', { name: /More:/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Hide' }));
    await waitFor(() => {
      expect(screen.queryByRole('article')).toBeNull();
    });
    expect(localStorage.getItem('feed.weekHidden')).toBe('2026-10-26');
    expect(turnedOff.some((c) => c.cmd === 'set_app_settings')).toBe(false);
  });

  it('turns the card off from its menu', async () => {
    const calls = backend(lastWeek);
    show();
    const card = await screen.findByRole('article');
    fireEvent.click(within(card).getByRole('button', { name: /More:/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Don’t show weekly summaries' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { feed: { week: false } } },
      });
    });
  });

  it('reads only a sound answer', () => {
    expect(shapedWeek(lastWeek)).toEqual(lastWeek);
    for (const junk of [
      null,
      7,
      'week',
      { ...lastWeek, days: [1, 2, 3] },
      { ...lastWeek, days: [1, 2, 3, 4, 5, 6, -1] },
      { ...lastWeek, firstDay: '../x' },
      { ...lastWeek, seconds: Number.NaN },
      { ...lastWeek, seconds: 8 * 24 * HOUR },
      { ...lastWeek, games: 1.5 },
      { ...lastWeek, favorite: { instanceId: 7, seconds: 1 } },
      { ...lastWeek, favorite: 'x' },
    ]) {
      expect(shapedWeek(junk)).toBeNull();
    }
  });

  it('writes times and the comparison plainly', () => {
    expect(playTime(30)).toBe('1 min');
    expect(playTime(45 * 60)).toBe('45 min');
    expect(playTime(2 * HOUR)).toBe('2 h');
    expect(playTime(2 * HOUR + 5 * 60)).toBe('2 h 5 min');
    expect(compared({ ...lastWeek, seconds: 2 * HOUR, previousSeconds: 3 * HOUR })).toBe(
      '1 h less than the week before',
    );
    expect(compared({ ...lastWeek, seconds: 2 * HOUR, previousSeconds: 2 * HOUR + 20 })).toBe(
      'Same as the week before',
    );
    expect(compared({ ...lastWeek, previousSeconds: 0 })).toBeNull();
  });

  it('counts calendar days without the clock’s time zone', () => {
    expect(dayAfter('2026-10-26', 6)).toBe('2026-11-01');
    expect(dayAfter('2026-02-30', 1)).toBe('');
    expect(weekdayName('2026-10-26')).toBe('Mon');
    expect(weekdayName('junk')).toBe('');
  });
});
