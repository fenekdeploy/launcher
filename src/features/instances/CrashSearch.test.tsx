import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { beforeAll, describe, expect, it } from 'vitest';
import type { BisectStatus } from '../../lib/contracts';
import { loadLanguage, setLanguage } from '../../lib/strings';
import { CrashSearch, CrashSearchOffer } from './CrashSearch';

const ID = '0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0';
const RUN = '0b5c1c1e-5f53-4c35-9d0a-6c7c0f1d2e3a';
const restored = { missing: [], changed: [], stuck: [] };

function backend(answers: Record<string, unknown> = {}) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    return answers[cmd] ?? null;
  });
  return calls;
}

/** What a command was sent: a change's payload, or its plain arguments. */
const sent = (calls: { cmd: string; args: Record<string, unknown> }[], cmd: string) =>
  calls
    .filter((c) => c.cmd === cmd)
    .map((c) => (c.args.request as { payload?: unknown } | undefined)?.payload ?? c.args);

beforeAll(async () => {
  setLanguage(await loadLanguage('en'));
});

describe('CrashSearchOffer', () => {
  it('offers a search only when the core says it can help, and starts it', async () => {
    const calls = backend({ bisect_offer: { mods: 42, runs: 8, minutes: 6 } });
    render(<CrashSearchOffer instanceId={ID} runId={RUN} busy={false} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Find the culprit' }));
    // The game will open and close by itself: the player hears of it before it starts.
    expect(screen.getByText('about 8 runs, ~6 min')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByText('about 8 runs, ~6 min')).toBeNull();
    expect(calls.some((c) => c.cmd === 'bisect_start')).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Find the culprit' }));
    fireEvent.click(screen.getByRole('button', { name: 'Start the search' }));
    await waitFor(() => {
      expect(sent(calls, 'bisect_start')).toEqual([
        expect.objectContaining({ instanceId: ID, runId: RUN }),
      ]);
    });
  });

  it('searches a crash in a world in a copy of it, where the game can', async () => {
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
      if (cmd === 'bisect_offer') {
        return (args as { world?: string | null }).world === 'home'
          ? { mods: 12, runs: 6, minutes: 14 }
          : { mods: 12, runs: 6, minutes: 3 };
      }
      return null;
    });
    render(
      <CrashSearchOffer instanceId={ID} runId={RUN} busy={false} world="home" worldName="Home" />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Search in this world' }));
    expect(screen.getByText('about 6 runs, ~14 min')).toBeVisible();
    expect(screen.getByText(/runs a copy of .*Home/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Start the search' }));
    await waitFor(() => {
      expect(sent(calls, 'bisect_start')).toEqual([
        expect.objectContaining({ instanceId: ID, runId: RUN, world: 'home' }),
      ]);
    });
  });

  it('falls back to the search to the menu when the world cannot be played', async () => {
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
      if (cmd === 'bisect_offer') {
        return (args as { world?: string | null }).world === null
          ? { mods: 12, runs: 6, minutes: 3 }
          : null;
      }
      return null;
    });
    render(<CrashSearchOffer instanceId={ID} runId={RUN} busy={false} world="home" />);
    fireEvent.click(await screen.findByRole('button', { name: 'Find the culprit' }));
    expect(screen.getByText('about 6 runs, ~3 min')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Start the search' }));
    await waitFor(() => {
      expect(sent(calls, 'bisect_start')).toHaveLength(1);
    });
    expect(sent(calls, 'bisect_start')[0]).not.toHaveProperty('world');
  });

  it('shows nothing when no search can help', async () => {
    const calls = backend({ bisect_offer: null });
    const { container } = render(<CrashSearchOffer instanceId={ID} runId={RUN} busy={false} />);
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'bisect_offer')).toBe(true);
    });
    expect(container).toBeEmptyDOMElement();
  });
});

describe('CrashSearch', () => {
  const show = (status: BisectStatus, busy = false) =>
    render(<CrashSearch instanceId={ID} status={status} busy={busy} />);

  it('is not there while no search is', () => {
    backend();
    const { container } = show({ state: 'idle' });
    expect(container).toBeEmptyDOMElement();
  });

  it('asks whether the game opened only when asked, and can stop', async () => {
    const calls = backend({ bisect_answer: true, bisect_stop: true });
    const { rerender } = show({ state: 'running', run: 3, about: 8, suspects: 11, asking: false });
    expect(screen.queryByRole('button', { name: 'Yes, close it' })).toBeNull();
    rerender(
      <CrashSearch
        instanceId={ID}
        status={{ state: 'running', run: 5, about: 8, suspects: 3, asking: true }}
        busy={false}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Yes, close it' }));
    await waitFor(() => {
      expect(sent(calls, 'bisect_answer')).toEqual([
        expect.objectContaining({ instanceId: ID, opened: true }),
      ]);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Stop and undo' }));
    await waitFor(() => {
      expect(sent(calls, 'bisect_stop')).toHaveLength(1);
    });
  });

  it('asks whether the world played in a search in a world', () => {
    backend();
    show({ state: 'running', run: 2, about: 6, suspects: 5, asking: true, world: true });
    expect(screen.getByText('Did the world run for a few minutes without crashing?')).toBeVisible();
    expect(screen.queryByText('Did the game open?')).toBeNull();
  });

  it('turns off the mod found, by its file', async () => {
    const calls = backend();
    show({
      state: 'done',
      end: 'found',
      runs: 7,
      restored,
      mods: [{ file: 'entityculling-fabric-1.7.2.jar', title: 'Entity Culling' }],
    });
    fireEvent.click(screen.getByRole('button', { name: 'Turn off Entity Culling' }));
    expect(await screen.findByText('Turned off. Start the game to check.')).toBeVisible();
    expect(sent(calls, 'mods_set_enabled')).toEqual([
      expect.objectContaining({
        instanceId: ID,
        path: 'mods/entityculling-fabric-1.7.2.jar',
        enabled: false,
      }),
    ]);
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(sent(calls, 'bisect_dismiss')).toHaveLength(1);
    });
  });

  it('says what did not come back instead of «every mod is back»', () => {
    backend();
    show({
      state: 'done',
      end: 'stopped',
      why: 'player',
      runs: 3,
      restored: { missing: [], changed: ['lithium.jar'], stuck: [] },
    });
    expect(screen.getByText(/Some files weren’t put back: .?lithium\.jar/)).toBeVisible();
    expect(screen.queryByText('All your mods are back as they were.')).toBeNull();
    expect(screen.getByText('3 runs')).toBeVisible();
  });

  it('goes on with or puts back a search left unfinished, never while busy', () => {
    backend();
    show({ state: 'unfinished', runs: 4 }, true);
    expect(screen.getByRole('button', { name: 'Resume' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Restore mods' })).toBeDisabled();
  });
});

describe('every state of the search', () => {
  const mod = (file: string, title: string) => ({ file, title });
  it.each<[string, BisectStatus, RegExp]>([
    ['reading the mods', { state: 'reading' }, /./],
    [
      'two mods together',
      {
        state: 'done',
        end: 'found',
        runs: 7,
        mods: [mod('a.jar', 'Create'), mod('b.jar', 'Sodium')],
        restored,
      },
      /Create/,
    ],
    [
      'not the mods',
      {
        state: 'done',
        end: 'notMods',
        runs: 3,
        restored,
        crashRun: RUN,
      },
      /./,
    ],
    ['the crash did not come back', { state: 'done', end: 'notAgain', runs: 2, restored }, /./],
    ...(['limit', 'unclear', 'changed', 'failed', 'player'] as const).map(
      (why): [string, BisectStatus, RegExp] => [
        `stopped: ${why}`,
        { state: 'done', end: 'stopped', why, runs: 9, restored },
        /9/,
      ],
    ),
    ['a damaged record', { state: 'damaged' }, /./],
  ])('says it: %s', async (_, status, said) => {
    mockIPC(() => {
      throw new Error('The files are in use.');
    });
    const { container } = render(<CrashSearch instanceId={ID} status={status} busy={false} />);
    expect(container).toHaveTextContent(said);
    expect(container.textContent).not.toMatch(/\{|undefined/);
    // A press that fails says why.
    const [first] = screen.getAllByRole('button');
    if (first === undefined) throw new Error('no button');
    fireEvent.click(first);
    expect(await screen.findByText(/in use/)).toBeVisible();
  });
});
