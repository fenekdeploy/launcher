import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ModsMoodPlan, ModsMoodReport, ModsMoods } from '../../../lib/contracts';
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

function setup(answers: { plan?: ModsMoodPlan; report?: ModsMoodReport; apply?: () => unknown }) {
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
      case 'mods_create_mood_instance':
        return created;
      case 'mods_apply_mood':
        return answers.apply?.() ?? answers.report ?? { added: 7, skipped: [] };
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
  it('checks the set, creates the installation, then puts its mods in', async () => {
    const { calls, onDone, created } = setup({});
    fireEvent.click(await screen.findByRole('button', { name: t.create }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith(created.id);
    });
    const order = calls
      .map((c) => c.cmd)
      .filter((c) => c.startsWith('mods_') && c !== 'mods_moods');
    expect(order).toEqual(['mods_mood_plan', 'mods_create_mood_instance', 'mods_apply_mood']);
    const choice = { mood: 'adventure', game: '1.21.1', blocks: ['dungeons', 'structures'] };
    expect(named('mods_mood_plan', calls)[0]?.args.payload).toEqual(choice);
    const create = named('mods_create_mood_instance', calls)[0]?.args.request as {
      requestId: string;
      payload: unknown;
    };
    expect(create.payload).toEqual({ ...choice, displayName: 'Adventure 1.21.1', surprise: false });
    const apply = named('mods_apply_mood', calls)[0]?.args.request as { payload: unknown };
    expect(apply.payload).toEqual({ ...choice, instanceId: created.id });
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
    expect(named('mods_create_mood_instance', calls)).toHaveLength(0);
    fireEvent.click(again);
    await waitFor(() => {
      expect(onDone).toHaveBeenCalled();
    });
    expect(named('mods_mood_plan', calls)).toHaveLength(1);
  });

  it('shows what was left out, and keeps the installation after an error', async () => {
    let failing = true;
    const { calls, onDone, created } = setup({
      apply: () => {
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
        return { added: 6, skipped: [{ title: 'Odd <b>mod</b>', reason: 'in_the_way' }] };
      },
    });
    fireEvent.click(await screen.findByRole('button', { name: t.create }));
    fireEvent.click(await screen.findByRole('button', { name: t.retry }));
    expect(await screen.findByText('Odd <b>mod</b>')).toBeTruthy();
    expect(named('mods_create_mood_instance', calls)).toHaveLength(1);
    expect(named('mods_apply_mood', calls)).toHaveLength(2);
    expect(onDone).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: t.open }));
    expect(onDone).toHaveBeenCalledWith(created.id);
  });
});
