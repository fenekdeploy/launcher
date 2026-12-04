import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ModsMoodPlan, ModsMoods } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';
import { instanceFixture } from '../../../test/fixtures';
import { MoodBuilder } from './MoodBuilder';
import { forgetMoods } from './useMoods';

const t = strings.instances.moods;

function block(key: string) {
  return {
    key,
    titles: { en: key, ru: key, ar: key },
    notes: {},
    picture: null,
    world: false,
    mods: 2,
    size: 1000,
    checked: 0,
    projects: [],
  };
}

const moods: ModsMoods = {
  games: [{ game: '1.21.1', loader: 'neoforge' }],
  game: '1.21.1',
  loader: 'neoforge',
  base: { mods: 3, size: 3000, projects: ['JEI'] },
  moods: [
    {
      key: 'adventure',
      titles: { en: 'Adventure', ru: 'Приключения', ar: 'مغامرة' },
      notes: {},
      icon: 'compass',
      blocks: ['dungeons', 'structures', 'bosses'],
      preset: ['dungeons', 'structures'],
    },
  ],
  blocks: [block('dungeons'), block('structures'), block('bosses')],
  apart: [],
};

const plan: ModsMoodPlan = {
  game: '1.21.1',
  loader: 'neoforge',
  mods: 7,
  files: 7,
  totalBytes: 5000,
  approval: null,
};

function setup(answers: { plan?: ModsMoodPlan; enqueue?: () => unknown }) {
  forgetMoods();
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  const created = instanceFixture({ id: '11111111-2222-4333-8444-555555555555' });
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: args as Record<string, unknown> });
    switch (cmd) {
      case 'mods_moods':
        return moods;
      case 'mods_mood_plan':
        return answers.plan ?? plan;
      case 'mods_enqueue_mood_install':
        return (
          answers.enqueue?.() ?? {
            instance: created,
            operation: { operationId: 'op-mood', queued: false },
          }
        );
      default:
        return null;
    }
  });
  const onDone = vi.fn();
  render(<MoodBuilder initialMood="adventure" maxBlocks={6} onDone={onDone} />);
  return { calls, onDone, created };
}

const named = (cmd: string, calls: { cmd: string; args: Record<string, unknown> }[]) =>
  calls.filter((c) => c.cmd === cmd);

afterEach(() => {
  cleanup();
});

describe('MoodBuilder', () => {
  it('checks the set, queues the mood installation in Downloads, and opens it immediately', async () => {
    const { calls, onDone, created } = setup({});
    fireEvent.click(await screen.findByRole('button', { name: t.create }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith(created.id);
    });
    const order = calls
      .map((c) => c.cmd)
      .filter((c) => c.startsWith('mods_') && c !== 'mods_moods');
    expect(order).toEqual(['mods_mood_plan', 'mods_enqueue_mood_install']);
    const choice = { mood: 'adventure', game: '1.21.1', blocks: ['dungeons', 'structures'] };
    expect(named('mods_mood_plan', calls)[0]?.args.payload).toEqual(choice);
    const enqueued = named('mods_enqueue_mood_install', calls)[0]?.args.request as {
      requestId: string;
      payload: unknown;
    };
    expect(enqueued.payload).toEqual({
      ...choice,
      displayName: 'Adventure 1.21.1',
      surprise: false,
    });
  });

  it('asks first on a metered connection and goes on when pressed again', async () => {
    const { calls, onDone } = setup({
      plan: {
        ...plan,
        approval: { bytes: 5000, files: 7, reason: 'large', monthBytes: 0, monthlyLimitMib: 0 },
      },
    });
    fireEvent.click(await screen.findByRole('button', { name: t.create }));
    const again = await screen.findByRole('button', { name: t.createAnyway });
    fireEvent.click(again);
    await waitFor(() => {
      expect(onDone).toHaveBeenCalled();
    });
    expect(named('mods_mood_plan', calls)).toHaveLength(1);
    expect(named('mods_enqueue_mood_install', calls)).toHaveLength(1);
  });

  it('shows an error if queueing fails and lets the player retry cleanly', async () => {
    let failing = true;
    const { calls, onDone, created } = setup({
      enqueue: () => {
        if (failing) {
          failing = false;
          // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- mirrors the IPC error envelope
          return Promise.reject({
            code: 'NETWORK_ERROR',
            message: 'The catalog of mods could not be reached.',
            retryable: true,
            diagnosticId: 'x',
          });
        }
        return {
          instance: created,
          operation: { operationId: 'op-mood-2', queued: false },
        };
      },
    });
    fireEvent.click(await screen.findByRole('button', { name: t.create }));
    expect(await screen.findByText('The catalog of mods could not be reached.')).toBeVisible();
    expect(onDone).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: t.create }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith(created.id);
    });
    expect(named('mods_enqueue_mood_install', calls)).toHaveLength(2);
  });
});
