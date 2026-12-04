import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ModsMoodBlock, ModsMoodNews, ModsMoodReport } from '../../../lib/contracts';
import { isolate, strings } from '../../../lib/strings';
import { contentQueue } from '../../../test/contentQueue';
import { instanceFixture } from '../../../test/fixtures';
import { MoodNews } from './MoodNews';

const t = strings.instances.moods.news;

function block(key: string, world = false): ModsMoodBlock {
  return {
    key,
    titles: { en: `Block ${key}`, ru: `Блок ${key}`, ar: `كتلة ${key}` },
    notes: {},
    picture: null,
    world,
    mods: 3,
    size: 1000,
    checked: 0,
    projects: [],
  };
}

const instance = instanceFixture({ id: '11111111-2222-4333-8444-555555555555' });

type Answer = ModsMoodNews | Error | (() => ModsMoodNews | Error);

function setup(news: Answer, more: { update?: ModsMoodReport; held?: boolean } = {}) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  // The queue runs the update and counts what did not go in.
  const queue = contentQueue(() => ({
    failed: (more.update ?? { added: 2, skipped: [] }).skipped.filter((s) => s.reason !== 'there')
      .length,
  }));
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: args as Record<string, unknown> });
    switch (cmd) {
      case 'mods_mood_news': {
        const found = typeof news === 'function' ? news() : news;
        if (found instanceof Error) throw found;
        return found;
      }
      case 'mods_enqueue_content':
        return queue.answers.mods_enqueue_content(args as Record<string, unknown>);
      case 'get_app_snapshot':
        return queue.answers.get_app_snapshot();
      default:
        return null;
    }
  });
  const onChanged = vi.fn();
  render(
    <MoodNews instance={instance} revision={0} held={more.held ?? false} onChanged={onChanged} />,
  );
  return { calls, onChanged };
}

const named = (cmd: string, calls: { cmd: string; args: Record<string, unknown> }[]) =>
  calls.filter((c) => c.cmd === cmd);

const offerText = (key: string) =>
  t.addon({ name: isolate(`Block ${key}`), mods: strings.instances.moods.mods({ count: 3 }) });

afterEach(() => {
  cleanup();
});

describe('MoodNews', () => {
  it('offers a block of the mood with its mods, and adds it after asking the core', async () => {
    let added = false;
    const { calls, onChanged } = setup(() =>
      added ? { addon: null, updates: 0 } : { addon: block('loot'), updates: 0 },
    );
    const heading = await screen.findByRole('heading', { name: offerText('loot') });
    expect(heading).toBeTruthy();
    // A plain block says nothing about new worlds.
    expect(screen.queryByText(t.addonWorld)).toBeNull();
    added = true;
    fireEvent.click(screen.getByRole('button', { name: t.add }));
    await screen.findByText(t.added({ name: isolate('Block loot') }));
    // The block goes in through the queue in "Downloads".
    const add = named('mods_enqueue_content', calls)[0]?.args.request as { payload: unknown };
    expect(add.payload).toEqual({
      instanceId: instance.id,
      title: 'Block loot',
      work: { kind: 'mood_add', block: 'loot' },
    });
    expect(onChanged).toHaveBeenCalledTimes(1);
    // Asked again: nothing more is offered.
    await waitFor(() => {
      expect(screen.queryByRole('heading', { name: offerText('loot') })).toBeNull();
    });
    expect(named('mods_mood_news', calls).length).toBeGreaterThanOrEqual(2);
  });

  it('says a world block is best tried in a new world', async () => {
    setup({ addon: block('biomes', true), updates: 0 });
    await screen.findByRole('heading', { name: offerText('biomes') });
    expect(screen.getByText(t.addonWorld)).toBeTruthy();
  });

  it('declines a block at once and tells the core', async () => {
    const { calls, onChanged } = setup({ addon: block('loot'), updates: 0 });
    await screen.findByRole('heading', { name: offerText('loot') });
    fireEvent.click(screen.getByRole('button', { name: t.decline }));
    expect(screen.queryByRole('heading', { name: offerText('loot') })).toBeNull();
    await waitFor(() => {
      expect(named('mods_mood_decline', calls)).toHaveLength(1);
    });
    const declined = named('mods_mood_decline', calls)[0]?.args.request as { payload: unknown };
    expect(declined.payload).toEqual({ instanceId: instance.id, block: 'loot' });
    expect(named('mods_enqueue_content', calls)).toHaveLength(0);
    expect(onChanged).not.toHaveBeenCalled();
  });

  it('offers the set’s update and says what did not go in', async () => {
    const { calls, onChanged } = setup(
      { addon: null, updates: 4 },
      { update: { added: 3, skipped: [{ title: 'A', reason: 'in_the_way' }] } },
    );
    await screen.findByRole('heading', { name: t.update });
    expect(screen.getByText(t.updateHint({ count: 4 }))).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: t.updateRun }));
    await screen.findByText(`${t.updated} ${strings.instances.moods.skipped({ count: 1 })}`);
    const update = named('mods_enqueue_content', calls)[0]?.args.request as { payload: unknown };
    expect(update.payload).toEqual({
      instanceId: instance.id,
      title: expect.any(String) as string,
      work: { kind: 'mood_update' },
    });
    expect(onChanged).toHaveBeenCalledTimes(1);
  });

  it('shows the core’s refusal of a block', async () => {
    const refusal = { code: 'INVALID_INPUT' as const, message: 'This block cannot be added.' };
    // The queue ends the job with the core's refusal.
    const queue = contentQueue(() => ({
      state: 'failed',
      error: { ...refusal, retryable: false, diagnosticId: 'd' },
    }));
    mockIPC((cmd, args) => {
      if (cmd === 'mods_mood_news') return { addon: block('loot'), updates: 0 };
      if (cmd === 'mods_enqueue_content')
        return queue.answers.mods_enqueue_content(args as Record<string, unknown>);
      if (cmd === 'get_app_snapshot') return queue.answers.get_app_snapshot();
      return null;
    });
    render(<MoodNews instance={instance} revision={0} held={false} onChanged={vi.fn()} />);
    await screen.findByRole('heading', { name: offerText('loot') });
    fireEvent.click(screen.getByRole('button', { name: t.add }));
    expect(await screen.findByRole('alert')).toBeTruthy();
    // The offer stays to try again.
    expect(screen.getByRole('heading', { name: offerText('loot') })).toBeTruthy();
  });

  it('waits while something else changes the installation', async () => {
    const { calls } = setup({ addon: block('loot'), updates: 2 }, { held: true });
    await screen.findByRole('heading', { name: offerText('loot') });
    fireEvent.click(screen.getByRole('button', { name: t.add }));
    fireEvent.click(screen.getByRole('button', { name: t.updateRun }));
    fireEvent.click(screen.getByRole('button', { name: t.decline }));
    expect(named('mods_enqueue_content', calls)).toHaveLength(0);
    expect(named('mods_mood_decline', calls)).toHaveLength(0);
  });

  it('shows nothing offline, without a mood or with nothing new', async () => {
    for (const news of [
      new Error('offline'),
      { addon: null, updates: 0 },
      null as unknown as ModsMoodNews,
    ]) {
      const { calls } = setup(news);
      await waitFor(() => {
        expect(named('mods_mood_news', calls)).toHaveLength(1);
      });
      expect(screen.queryByRole('heading')).toBeNull();
      expect(screen.queryByRole('button')).toBeNull();
      cleanup();
    }
  });
});
