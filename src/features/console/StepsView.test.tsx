import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConsoleStep, ConsoleTask, RunSummary } from '../../lib/contracts';
import { onOpenCrashSheet } from '../instances/crashSheetOpen';
import { ConsoleApp, STEPS_POLL_MS } from './ConsoleApp';
import { StepsView } from './StepsView';
import { isolate } from '../../lib/strings';

const START = Date.parse('2026-12-23T10:00:00.000Z');
const at = (seconds: number) => new Date(START + seconds * 1000).toISOString();

const step = (id: ConsoleStep['id'], state: ConsoleStep['state'], more = {}): ConsoleStep => ({
  id,
  state,
  startedAt: state === 'later' ? null : at(0),
  endedAt: state === 'done' ? at(402) : null,
  counts: { files: 0, totalFiles: 0, bytes: 0, totalBytes: 0 },
  listed: 0,
  ...more,
});

const install = (more: Partial<ConsoleTask> = {}): ConsoleTask => ({
  id: 1,
  kind: 'install',
  instanceId: 'a',
  name: 'Big pack',
  versionId: '1.21.1',
  loader: { kind: 'neoforge', version: '21.1.1' },
  state: 'running',
  startedAt: at(0),
  endedAt: null,
  java: 21,
  steps: [
    step('catalog', 'done', {
      counts: { files: 388, totalFiles: 388, bytes: 0, totalBytes: 0 },
    }),
    step('mods', 'now', {
      startedAt: at(402),
      counts: {
        files: 207,
        totalFiles: 389,
        bytes: 50 * 1024 * 1024,
        totalBytes: 100 * 1024 * 1024,
        bytesPerSecond: 1024 * 1024,
      },
      files: [
        { id: 7, name: 'jei.jar', size: 1024, state: 'now' },
        { id: 6, name: 'quests.jar', size: 1024, state: 'again' },
        { id: 5, name: 'sodium.jar', size: 2048, state: 'done' },
      ],
      listed: 12,
    }),
    step('game', 'later'),
    step('loader', 'later'),
  ],
  error: null,
  reason: null,
  files: 0,
  bytes: 0,
  run: null,
  openedAt: null,
  errors: 0,
  ...more,
});

const crashed = (kind: string, details: Record<string, string>): ConsoleTask =>
  install({
    id: 2,
    kind: 'start',
    state: 'failed',
    endedAt: at(20),
    steps: [],
    errors: 3,
    run: {
      runId: 'r',
      kind: 'game',
      instanceId: 'a',
      state: 'exited',
      startedAt: at(0),
      endedAt: at(20),
      error: null,
      startup: { spawnedMs: 1600, firstLineMs: 4100, mods: 386, modsMs: 6000, lines: 90 },
      diagnosis: { kind, details, actions: ['update_mod'], notes: [], suspects: [], evidence: [] },
    } as unknown as RunSummary,
  });

interface Core {
  tasks: ConsoleTask[];
  revision: number;
  calls: { cmd: string; args: unknown }[];
}
let core: Core;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'], now: START + 441_000 });
  core = { tasks: [], revision: 1, calls: [] };
  mockIPC((cmd, args) => {
    core.calls.push({ cmd, args });
    if (cmd === 'read_console')
      return {
        entries: [
          { seq: 1, at: at(1), source: 'launcher', level: 'info', text: 'Checked' },
          { seq: 2, at: at(7), source: 'game', level: 'error', text: '[main/ERROR]: no lib' },
        ],
        lastSeq: 2,
        missed: 0,
      };
    if (cmd !== 'read_console_steps') return null;
    const { after } = args as { after: number | null };
    return after === core.revision ? null : { revision: core.revision, tasks: core.tasks };
  });
});
afterEach(() => {
  vi.useRealTimers();
});
const called = (cmd: string) => core.calls.filter((call) => call.cmd === cmd);

describe('ConsoleApp, steps', () => {
  it('opens on the steps and reads no lines for them', async () => {
    core.tasks = [install()];
    render(<ConsoleApp />);
    const card = await screen.findByRole('region', { name: 'Big pack' });
    expect(card).toHaveTextContent('Installing · Minecraft 1.21.1, NeoForge');
    expect(card).toHaveTextContent('7:21');
    expect(card).toHaveTextContent('The catalog got the files ready · 388');
    expect(card).toHaveTextContent('Downloading the mods · 207 of 389');
    expect(card).toHaveTextContent(
      `${isolate('50.0 MiB')} of ${isolate('100.0 MiB')} · ${isolate('1.0 MiB')}/s`,
    );
    expect(within(card).getByRole('progressbar')).toHaveAttribute('value', '50');
    expect(within(card).getByText('Trying again')).toBeVisible();
    expect(card).toHaveTextContent('Download Minecraft and Java 21');
    expect(card).toHaveTextContent('Set up NeoForge');
    expect(called('read_console')).toHaveLength(0);

    // All files of the step, once asked for; the next reading names it.
    fireEvent.click(within(card).getByRole('button', { name: 'All files' }));
    await waitFor(
      () => {
        expect(called('read_console_steps').at(-1)?.args).toEqual({
          after: null,
          whole: { task: 1, step: 'mods' },
        });
      },
      { timeout: STEPS_POLL_MS * 3 },
    );

    fireEvent.click(within(card).getByRole('button', { name: 'Cancel' }));
    expect(called('console_cancel_task')).toEqual([
      { cmd: 'console_cancel_task', args: { task: 1 } },
    ]);
  });

  it('says that the game is closing under the steps too', async () => {
    const start = (state: 'running' | 'stopping') =>
      install({
        kind: 'start',
        steps: [],
        run: { runId: 'r', kind: 'game', instanceId: 'a', state } as unknown as RunSummary,
      });
    core.tasks = [start('running')];
    render(<ConsoleApp />);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop game' }));
    core.tasks = [start('stopping')];
    core.revision += 1;
    expect(
      await screen.findByText('The game is saving the world and closing', undefined, {
        timeout: STEPS_POLL_MS * 3,
      }),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Stop game' })).toBeNull();
  });

  it('animates no grid beside a file, and none at all on a phone', () => {
    const grids = (phone: boolean, now: number) => {
      const { container, unmount } = render(
        <StepsView
          tasks={[install()]}
          now={now}
          phone={phone}
          whole={null}
          onWhole={vi.fn()}
          onCancel={vi.fn()}
          onFix={vi.fn()}
        />,
      );
      const all = [...container.querySelectorAll('[class*="grid"][aria-hidden]')];
      const seen = {
        all: all.length,
        animated: all.filter((grid) => !grid.className.includes('still')).length,
        light: all.at(-1)?.innerHTML,
      };
      unmount();
      return seen;
    };
    const first = START + 441_000;
    expect(grids(false, first)).toMatchObject({ all: 2, animated: 1 });
    expect(grids(true, first)).toMatchObject({ all: 2, animated: 0 });
    // Each reading moves the light.
    expect(grids(true, first + 1000).light).not.toBe(grids(true, first).light);
  });

  it('says why a start failed, with the fix in the main window', async () => {
    core.tasks = [
      crashed('missing_dependency', {
        mod: 'FTB Quests',
        dependency: 'FTB Library',
        dependencyId: 'ftblibrary',
      }),
      install({ state: 'done', endedAt: at(480), files: 4405, bytes: 1024 ** 3 }),
    ];
    render(<ConsoleApp />);
    const [failed, done] = await screen.findAllByRole('region', { name: 'Big pack' });
    if (failed === undefined || done === undefined) throw new Error('two cards');
    expect(failed).toHaveTextContent('The game didn’t start');
    expect(failed).toHaveTextContent('A mod needs another mod');
    expect(failed).toHaveTextContent('Installation checked1.6 s');
    expect(failed).toHaveTextContent('Loading mods · 386 mods · 3 errors14 s');
    fireEvent.click(within(failed).getByRole('button', { name: 'Install FTB Library' }));
    expect(called('console_open_crash')).toEqual([
      { cmd: 'console_open_crash', args: { install: true } },
    ]);
    // The step that broke off opens on its own lines.
    fireEvent.click(within(failed).getByRole('button', { name: /^Loading mods/ }));
    expect(await within(failed).findByText('[main/ERROR]: no lib')).toBeVisible();
    expect(within(failed).queryByText('Checked')).toBeNull();

    expect(done).toHaveTextContent(`Installed in 8 min · 4,405 files, ${isolate('1.0 GiB')}`);
    expect(within(done).queryByRole('list')).toBeNull();
    fireEvent.click(within(done).getByRole('button', { expanded: false }));
    expect(within(done).getAllByRole('list')[0]).toBeVisible();
  });

  it('asks the crash window for any other cause, and on a phone opens it right there', async () => {
    const opened = vi.fn();
    const off = onOpenCrashSheet(opened);
    core.tasks = [crashed('out_of_memory', {})];
    render(<ConsoleApp onBack={() => undefined} />);
    fireEvent.click(await screen.findByRole('button', { name: 'How to fix it' }));
    expect(opened).toHaveBeenCalledWith(false);
    expect(called('console_open_crash')).toHaveLength(0);
    off();
  });

  it('says why an installation failed', async () => {
    core.tasks = [install({ state: 'failed', endedAt: at(9), reason: 'too_big', steps: [] })];
    render(<ConsoleApp />);
    expect(await screen.findByText('Couldn’t install')).toBeVisible();
    expect(screen.getByText('This modpack is too large for the catalog.')).toBeVisible();
  });

  it('reads nothing while the window is hidden, and at once when it is back', async () => {
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    render(<ConsoleApp />);
    await act(() => Promise.resolve());
    expect(called('read_console_steps')).toHaveLength(0);
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(
      await screen.findByText(
        'Nothing yet. Install or start a game, and every step will show up here.',
      ),
    ).toBeVisible();
    hidden.mockRestore();
  });
});
