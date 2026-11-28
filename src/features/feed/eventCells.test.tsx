import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { FeedEvent } from '../../lib/contracts';
import { nearestEvent, useEventCells, watchTarget } from './eventCells';
import { forgetHiddenEvents } from './hiddenEvents';

const HOUR = 3600 * 1000;
const DAY = 24 * HOUR;
const at = (ms: number) => new Date(ms).toISOString();

function event(fields: Partial<FeedEvent> & { starts: string; ends: string }): FeedEvent {
  return {
    id: 'live-2026',
    kind: 'live',
    title: 'Minecraft Live',
    url: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
    text: null,
    image: null,
    ...fields,
  };
}

function backend(reminded: string[] = []) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  let ids = reminded;
  mockIPC((cmd, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args });
    if (cmd === 'feed_reminders') return ids;
    if (cmd === 'feed_remind') {
      const id = String(args.id);
      ids = args.on === true ? [...ids.filter((x) => x !== id), id] : ids.filter((x) => x !== id);
      return ids;
    }
    return null;
  });
  return calls;
}

function Harness({
  events,
  on = true,
  onLink,
  onWatch,
}: {
  events: FeedEvent[];
  on?: boolean;
  onLink: (url: string) => void;
  onWatch: (kind: 'yt' | 'twitch', id: string) => void;
}) {
  return <div role="list">{useEventCells(events, on, { onLink, onWatch })}</div>;
}

function show(events: FeedEvent[], on = true) {
  const onLink = vi.fn();
  const onWatch = vi.fn();
  render(<Harness events={events} on={on} onLink={onLink} onWatch={onWatch} />);
  return { onLink, onWatch };
}

describe('the events card in the feed', () => {
  afterEach(() => {
    forgetHiddenEvents();
  });

  it('counts down a week ahead, and reminds on request', async () => {
    const calls = backend();
    const { onLink } = show([
      event({ starts: at(Date.now() + 3 * DAY + HOUR), ends: at(Date.now() + 4 * DAY) }),
    ]);
    const card = screen.getByRole('article', { name: 'Minecraft Live in 3 days' });
    const remind = within(card).getByRole('button', { name: 'Remind me' });
    expect(remind).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(remind);
    expect(await within(card).findByRole('button', { name: 'I’ll remind you' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(calls.find((c) => c.cmd === 'feed_remind')?.args).toEqual({
      id: 'live-2026',
      on: true,
    });
    fireEvent.click(within(card).getByRole('button', { name: 'Details' }));
    expect(onLink).toHaveBeenCalledWith('https://www.youtube.com/watch?v=dQw4w9WgXcQ');
  });

  it('shows a reminder set earlier', async () => {
    backend(['live-2026']);
    show([event({ starts: at(Date.now() + 2 * DAY), ends: at(Date.now() + 3 * DAY) })]);
    expect(await screen.findByRole('button', { name: 'I’ll remind you' })).toBeVisible();
  });

  it('counts the minutes in the last hour', () => {
    backend();
    show([event({ starts: at(Date.now() + 42 * 60_000 + 20_000), ends: at(Date.now() + DAY) })]);
    expect(screen.getByRole('article', { name: 'Minecraft Live in 42 minutes' })).toBeVisible();
  });

  it('says it is on now and opens it in the player', () => {
    backend();
    const { onWatch } = show([
      event({ starts: at(Date.now() - HOUR), ends: at(Date.now() + HOUR) }),
    ]);
    const card = screen.getByRole('article', { name: 'Minecraft Live is on now' });
    expect(within(card).queryByRole('button', { name: 'Remind me' })).toBeNull();
    fireEvent.click(within(card).getByRole('button', { name: 'Watch' }));
    expect(onWatch).toHaveBeenCalledWith('yt', 'dQw4w9WgXcQ');
  });

  it('gives a free cape with its picture and how to get it', () => {
    backend();
    const { onLink } = show([
      event({
        id: 'cape',
        kind: 'cape',
        title: 'Live cape',
        starts: at(Date.now() - DAY),
        ends: '2026-12-15T12:00:00Z',
        url: 'https://www.minecraft.net/en-us/article/cape',
        text: 'Sign in before December 15',
        image: `img/${'a'.repeat(64)}.jpg`,
      }),
    ]);
    const card = screen.getByRole('article', { name: /^Live cape: free until / });
    expect(within(card).getByText('Sign in before December 15')).toBeVisible();
    expect(card.querySelector('img')?.getAttribute('src')).toContain(`img/${'a'.repeat(64)}.jpg`);
    fireEvent.click(within(card).getByRole('button', { name: 'How to get it' }));
    expect(onLink).toHaveBeenCalledWith('https://www.minecraft.net/en-us/article/cape');
  });

  it('shows nothing too early, after the end, when off, or once hidden', async () => {
    backend();
    const far = event({ starts: at(Date.now() + 8 * DAY), ends: at(Date.now() + 9 * DAY) });
    const ended = event({
      id: 'old',
      starts: at(Date.now() - 2 * DAY),
      ends: at(Date.now() - DAY),
    });
    const soon = event({
      id: 'soon',
      starts: at(Date.now() + DAY + HOUR),
      ends: at(Date.now() + 2 * DAY),
    });
    expect(nearestEvent([far, ended], Date.now())).toBeNull();
    const calls = backend();
    const first = render(<Harness events={[soon]} on={false} onLink={vi.fn()} onWatch={vi.fn()} />);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(screen.queryByRole('article')).toBeNull();
    expect(calls).toEqual([]);
    first.unmount();
    show([soon]);
    const card = screen.getByRole('article', { name: 'Minecraft Live tomorrow' });
    fireEvent.click(within(card).getByRole('button', { name: /More:/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Hide' }));
    await waitFor(() => {
      expect(screen.queryByRole('article')).toBeNull();
    });
  });

  it('puts an event going on first, then the nearest', () => {
    const now = Date.now();
    const later = event({ id: 'later', starts: at(now + 2 * DAY), ends: at(now + 3 * DAY) });
    const next = event({ id: 'next', starts: at(now + DAY), ends: at(now + 2 * DAY) });
    const going = event({ id: 'going', starts: at(now - DAY), ends: at(now + 5 * DAY) });
    expect(nearestEvent([later, next], now)?.id).toBe('next');
    expect(nearestEvent([later, going, next], now)?.id).toBe('going');
  });

  it('watches only real videos and channels', () => {
    expect(watchTarget('https://www.twitch.tv/Minecraft')).toEqual({
      kind: 'twitch',
      id: 'minecraft',
    });
    expect(watchTarget('https://youtu.be/dQw4w9WgXcQ')).toEqual({ kind: 'yt', id: 'dQw4w9WgXcQ' });
    expect(watchTarget('https://www.youtube.com/live/dQw4w9WgXcQ')).toEqual({
      kind: 'yt',
      id: 'dQw4w9WgXcQ',
    });
    for (const other of [
      'https://www.youtube.com/@minecraft',
      'https://www.twitch.tv/a/videos',
      'http://www.twitch.tv/minecraft',
      'https://www.youtube.com/watch?v=short',
      'https://evil.example/watch?v=dQw4w9WgXcQ',
      'not a url',
    ]) {
      expect(watchTarget(other)).toBeNull();
    }
  });
});
