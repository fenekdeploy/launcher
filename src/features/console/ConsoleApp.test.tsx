import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ConsoleEntry, ConsolePage, ConsoleRun, StopAnswer } from '../../lib/contracts';
import { THEME_STORAGE_KEY } from '../../lib/theme';
import { ConsoleApp, ON_TOP_STORAGE_KEY, POLL_MS, WRAP_STORAGE_KEY } from './ConsoleApp';

const at = '2026-10-17T12:00:00.000Z';
const entries: ConsoleEntry[] = [
  { seq: 4, at, source: 'launcher', level: 'info', text: 'Launcher 0.1.0 started' },
  { seq: 5, at, source: 'game', level: 'warn', text: '[main/WARN]: Low memory' },
  {
    seq: 6,
    at,
    source: 'game',
    level: 'error',
    stderr: true,
    text: '[Render thread/ERROR]: crash',
  },
];

/** The lines once, then nothing new. */
function firstPage(after: number, missed: number): ConsolePage {
  return after === 0 ? { entries, lastSeq: 6, missed } : { entries: [], lastSeq: 6, missed: 0 };
}

afterEach(() => {
  vi.useRealTimers();
  window.localStorage.removeItem(THEME_STORAGE_KEY);
  window.localStorage.removeItem(WRAP_STORAGE_KEY);
  window.localStorage.removeItem(ON_TOP_STORAGE_KEY);
  delete document.documentElement.dataset.theme;
});

describe('ConsoleApp', () => {
  it('polls the journal from where it stopped and filters lines', async () => {
    const reads: number[] = [];
    let delivered = false;
    mockIPC((cmd, args) => {
      if (cmd !== 'read_console') return null;
      const { after } = args as { after: number };
      reads.push(after);
      const page: ConsolePage = delivered
        ? { entries: [], lastSeq: 6, missed: 0 }
        : { entries, lastSeq: 6, missed: 3 };
      delivered = true;
      return page;
    });
    render(<ConsoleApp />);
    expect(await screen.findByText('Launcher 0.1.0 started')).toBeVisible();
    expect(
      screen.getByText('3 older lines were dropped (the console keeps the newest 10,000).'),
    ).toBeVisible();
    await waitFor(() => {
      expect(reads.slice(0, 2)).toEqual([0, 6]);
    });

    fireEvent.click(screen.getByRole('radio', { name: 'Game' }));
    expect(screen.queryByText('Launcher 0.1.0 started')).not.toBeInTheDocument();
    expect(screen.getByText('2 of 3 lines')).toBeVisible();

    fireEvent.change(screen.getByRole('combobox', { name: 'Show levels' }), {
      target: { value: 'error' },
    });
    expect(screen.queryByText('[main/WARN]: Low memory')).not.toBeInTheDocument();
    expect(screen.getByText('[Render thread/ERROR]: crash')).toBeVisible();

    fireEvent.click(screen.getByRole('radio', { name: 'All' }));
    fireEvent.change(screen.getByRole('combobox', { name: 'Show levels' }), {
      target: { value: 'all' },
    });
    fireEvent.change(screen.getByRole('searchbox', { name: 'Filter lines' }), {
      target: { value: 'memory' },
    });
    expect(screen.getByText('1 of 3 lines')).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    expect(screen.getByText(/^Nothing yet/)).toBeVisible();
  });

  it('names the log, tags lines in sentence case and copies them with the plain-text tags', async () => {
    mockIPC((cmd, args) =>
      cmd === 'read_console' ? firstPage((args as { after: number }).after, 2) : null,
    );
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(<ConsoleApp />);
    const log = await screen.findByRole('log', { name: 'Launcher and game output' });
    const first = (await within(log).findByText('Launcher 0.1.0 started')).parentElement;
    expect(first).not.toBeNull();
    expect(within(first as HTMLElement).getByText('Launcher')).toBeVisible();
    expect(screen.getByText('The console keeps the newest 10,000 lines')).toBeVisible();
    // The dropped count grows with each read: it is shown, not read out every time.
    const dropped = screen.getByText(/older lines were dropped/);
    expect(dropped.closest('[role]')).toBeNull();

    fireEvent.click(screen.getByRole('radio', { name: 'Game' }));
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    expect(await screen.findByRole('button', { name: 'Copied' })).toBeVisible();
    const time = within(log).getAllByText(/^\d\d:\d\d:\d\d\.\d{3}$/)[0]?.textContent ?? '';
    expect(writeText).toHaveBeenCalledWith(
      `${time} GAME [main/WARN]: Low memory\n${time} GAME [Render thread/ERROR]: crash`,
    );
  });

  it('bounds the filter text', async () => {
    mockIPC((cmd, args) =>
      cmd === 'read_console' ? firstPage((args as { after: number }).after, 0) : null,
    );
    render(<ConsoleApp />);
    const search = await screen.findByRole('searchbox', { name: 'Filter lines' });
    expect(search).toHaveAttribute('maxlength', '200');
    fireEvent.change(search, { target: { value: 'x'.repeat(500) } });
    expect(search).toHaveValue('x'.repeat(200));
  });

  it('follows the theme the launcher keeps for it', async () => {
    mockIPC((cmd) =>
      cmd === 'read_console'
        ? ({ entries: [], lastSeq: 0, missed: 0 } satisfies ConsolePage)
        : null,
    );
    // Kept by the main window after this one's first paint: taken when it starts listening.
    window.localStorage.setItem(THEME_STORAGE_KEY, 'light');
    render(<ConsoleApp />);
    await screen.findByText(/^Nothing yet/);
    expect(document.documentElement.dataset.theme).toBe('light');
    act(() => {
      window.localStorage.setItem(THEME_STORAGE_KEY, 'dark');
      window.dispatchEvent(new StorageEvent('storage', { key: THEME_STORAGE_KEY }));
    });
    expect(document.documentElement.dataset.theme).toBe('dark');
    act(() => {
      window.localStorage.setItem(THEME_STORAGE_KEY, 'system');
      window.dispatchEvent(new StorageEvent('storage', { key: THEME_STORAGE_KEY }));
    });
    expect(document.documentElement.dataset.theme).toBeUndefined();
  });

  it('says on the status line that a game runs and for how long', async () => {
    // Each step is the next read: the test moves the clock instead of waiting for it.
    vi.useFakeTimers();
    let run: ConsoleRun | undefined = { state: 'preflight' };
    let answers = true;
    mockIPC((cmd, args) => {
      if (cmd !== 'read_console') return null;
      if (!answers) throw new Error('gone');
      const page = firstPage((args as { after: number }).after, 0);
      return run === undefined ? page : { ...page, run };
    });
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    /** Lets `ms` go by, with the answers that come meanwhile shown. */
    const pass = async (ms: number) => {
      await act(async () => {
        await vi.advanceTimersByTimeAsync(ms);
      });
    };
    render(<ConsoleApp />);
    await pass(0);
    const starting = screen.getByText('Game starting');
    // Shown, not read out: it changes while the game runs.
    expect(starting.closest('[role],[aria-live]')).toBeNull();
    const shows = async (state: ConsoleRun['state'], runningMs: number, text: string) => {
      run = { state, runningMs };
      await pass(POLL_MS);
      expect(screen.getByText(text)).toBeVisible();
    };
    // Whole minutes: 42 minutes 59 seconds is still 42 minutes.
    await shows('running', 42 * 60_000 + 59_000, 'Game running for 42 minutes');
    await shows('running', 65 * 60_000, 'Game running for 1 hour 5 minutes');
    await shows('running', 30_000, 'Game running for less than a minute');
    await shows('stopping', 30_000, 'The game is saving the world and closing');
    // A time that is not known or cannot be true is left out.
    await shows('running', 2 * 60_000, 'Game running for 2 minutes');
    run = { state: 'running' };
    await pass(POLL_MS);
    expect(screen.getByText('Game running')).toBeVisible();
    for (const junk of [-5, Number.NaN, Number.POSITIVE_INFINITY, 1e300]) {
      await shows('running', 2 * 60_000, 'Game running for 2 minutes');
      await shows('running', junk, 'Game running');
    }

    // It is not a journal line: Copy leaves it out and Clear keeps it.
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await pass(0);
    expect(screen.getByRole('button', { name: 'Copied' })).toBeVisible();
    const copied = String((writeText.mock.calls as unknown as string[][])[0]?.[0]);
    expect(copied.split('\n')).toHaveLength(entries.length);
    expect(copied).not.toMatch(/Game (running|starting)/);
    fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    expect(screen.getByText('Game running')).toBeVisible();

    run = undefined;
    await pass(POLL_MS);
    expect(screen.queryByText(/^Game (running|starting)/)).toBeNull();
    await shows('running', 60_000, 'Game running for 1 minute');
    // Without an answer the window cannot know that the game still runs.
    answers = false;
    await pass(POLL_MS);
    expect(screen.getByRole('alert')).toHaveTextContent('isn’t responding');
    expect(screen.queryByText(/^Game (running|starting)/)).toBeNull();
  });

  it('draws only the lines near the view out of 10,000 and copies them all', async () => {
    const many: ConsoleEntry[] = Array.from({ length: 10_000 }, (_, i) => ({
      seq: i + 1,
      at,
      source: 'game',
      level: 'info',
      text: `line ${String(i + 1)}`,
    }));
    mockIPC((cmd, args) => {
      if (cmd !== 'read_console') return null;
      const after = (args as { after: number }).after;
      const page = many.filter((e) => e.seq > after).slice(0, 2_000);
      return { entries: page, lastSeq: page.at(-1)?.seq ?? after, missed: 0 };
    });
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    render(<ConsoleApp />);
    await screen.findByText('10,000 of 10,000 lines');
    const log = screen.getByRole('log', { name: 'Launcher and game output' });
    const rows = log.querySelectorAll('[data-seq]').length;
    expect(rows).toBeGreaterThan(0);
    expect(rows).toBeLessThan(200);
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalled();
    });
    expect(
      String((writeText.mock.calls as unknown as string[][])[0]?.[0]).split('\n'),
    ).toHaveLength(10_000);
  });

  it('keeps the newest line in view when the status line changes', async () => {
    // Changed by the test while the window polls.
    const core: { run?: ConsoleRun } = {};
    mockIPC((cmd, args) => {
      if (cmd !== 'read_console') return null;
      const page = firstPage((args as { after: number }).after, 0);
      return core.run === undefined ? page : { ...page, run: core.run };
    });
    render(<ConsoleApp />);
    const log = await screen.findByRole('log', { name: 'Launcher and game output' });
    await within(log).findByText('Launcher 0.1.0 started');
    // A taller status line makes the log shorter without a new line in it.
    const pinned = vi.fn();
    Object.defineProperty(log, 'scrollHeight', { configurable: true, get: () => 900 });
    Object.defineProperty(log, 'scrollTop', { configurable: true, get: () => 0, set: pinned });
    core.run = { state: 'running', runningMs: 60_000 };
    await screen.findByText('Game running for 1 minute');
    await waitFor(() => {
      expect(pinned).toHaveBeenCalledWith(900);
    });
  });

  it('wraps lines and keeps itself on top as chosen, and remembers both', async () => {
    mockWindows('console');
    const onTop: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'plugin:window|set_always_on_top') {
        onTop.push((args as { value: boolean }).value);
        return null;
      }
      if (cmd !== 'read_console') return null;
      return firstPage((args as { after: number }).after, 0);
    });
    const { unmount } = render(<ConsoleApp />);
    const log = await screen.findByRole('log', { name: 'Launcher and game output' });
    const wrap = screen.getByRole('checkbox', { name: 'Wrap lines' });
    const top = screen.getByRole('checkbox', { name: 'Keep on top' });
    expect(wrap).toBeChecked();
    expect(top).not.toBeChecked();
    expect(log).not.toHaveAttribute('data-wrap');
    fireEvent.click(wrap);
    expect(log).toHaveAttribute('data-wrap', 'off');
    fireEvent.click(top);
    await waitFor(() => {
      expect(onTop.at(-1)).toBe(true);
    });
    unmount();
    // The next console window opens as it was left.
    render(<ConsoleApp />);
    expect(screen.getByRole('checkbox', { name: 'Wrap lines' })).not.toBeChecked();
    expect(screen.getByRole('checkbox', { name: 'Keep on top' })).toBeChecked();
    // Junk in the storage is the default.
    window.localStorage.setItem(WRAP_STORAGE_KEY, 'junk');
    unmount();
  });

  it('stops the game with a save, and asks only when it does not close', async () => {
    const core: { run?: ConsoleRun | undefined; answer: StopAnswer } = {
      run: { state: 'running', runningMs: 60_000 },
      answer: 'saving',
    };
    const asked: unknown[] = [];
    let reads = 0;
    mockIPC((cmd, args) => {
      if (cmd === 'console_stop_game') {
        asked.push(args);
        return core.answer;
      }
      if (cmd !== 'read_console') return null;
      reads += 1;
      const page = firstPage((args as { after: number }).after, 0);
      return core.run === undefined ? page : { ...page, run: core.run };
    });
    render(<ConsoleApp />);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop game' }));
    // Only the choice goes: the core finds the player's game itself.
    await waitFor(() => {
      expect(asked).toEqual([{ how: 'save' }]);
    });
    expect(screen.queryByRole('button', { name: 'Stop game' })).toBeNull();
    core.run = { state: 'stopping', runningMs: 61_000 };
    expect(await screen.findByText('The game is saving the world and closing')).toBeVisible();
    expect(screen.queryByRole('alertdialog')).toBeNull();
    // Quiet too long: the question, with Wait.
    core.run = { state: 'stopping', runningMs: 81_000, stopOverdue: true };
    const question = await screen.findByRole('alertdialog', { name: 'Stop game' });
    expect(question).toHaveTextContent('hasn’t closed after 20 seconds');
    fireEvent.click(within(question).getByRole('button', { name: 'Keep waiting' }));
    await waitFor(() => {
      expect(asked.at(-1)).toEqual({ how: 'wait' });
    });
    expect(screen.queryByRole('alertdialog')).toBeNull();
    core.run = { state: 'stopping', runningMs: 82_000 };
    const seen = reads;
    await waitFor(() => {
      expect(reads).toBeGreaterThan(seen + 1);
    });
    core.run = { state: 'stopping', runningMs: 102_000, stopOverdue: true };
    fireEvent.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', {
        name: 'Stop without saving',
      }),
    );
    await waitFor(() => {
      expect(asked.at(-1)).toEqual({ how: 'now' });
    });
    core.run = undefined;
    await waitFor(() => {
      expect(screen.queryByText(/closing/)).toBeNull();
    });
  });

  it('asks first when the game cannot close with a save, and never for a crash search', async () => {
    const core: { run?: ConsoleRun } = { run: { state: 'running', runningMs: 60_000 } };
    const asked: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'console_stop_game') {
        asked.push(args);
        return (args as { how: string }).how === 'save' ? 'ask' : 'stopped';
      }
      if (cmd !== 'read_console') return null;
      const page = firstPage((args as { after: number }).after, 0);
      return core.run === undefined ? page : { ...page, run: core.run };
    });
    render(<ConsoleApp />);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop game' }));
    const question = await screen.findByRole('alertdialog', { name: 'Stop game' });
    expect(question).toHaveTextContent('not saved in the current world will be lost');
    fireEvent.click(within(question).getByRole('button', { name: 'Keep playing' }));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Stop game' }));
    fireEvent.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', {
        name: 'Stop without saving',
      }),
    );
    await waitFor(() => {
      expect(asked).toEqual([{ how: 'save' }, { how: 'save' }, { how: 'now' }]);
    });
    // A crash search's run is not the player's game.
    core.run = { state: 'running', runningMs: 5_000, probe: true };
    await screen.findByText('Game running for less than a minute');
    expect(screen.queryByRole('button', { name: 'Stop game' })).toBeNull();
  });

  it('says when the core does not answer', async () => {
    mockIPC(() => {
      throw new Error('gone');
    });
    render(<ConsoleApp />);
    expect(await screen.findByRole('alert')).toHaveTextContent('isn’t responding');
  });

  it('is a screen with back on a phone, its options behind two icons', async () => {
    mockIPC((cmd, args) => {
      if (cmd !== 'read_console') return null;
      return firstPage((args as { after: number }).after, 0);
    });
    const back = vi.fn();
    render(<ConsoleApp onBack={back} />);
    expect(await screen.findByText('Launcher 0.1.0 started')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(back).toHaveBeenCalledOnce();
    // No window to keep on top; the level and the switches open from the sliders.
    expect(screen.queryByRole('checkbox', { name: 'Keep on top' })).toBeNull();
    expect(screen.queryByRole('combobox', { name: 'Show levels' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'What to show' }));
    expect(screen.getByRole('checkbox', { name: 'Wrap lines' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'More' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Clear' }));
    expect(screen.queryByText('Launcher 0.1.0 started')).not.toBeInTheDocument();
  });
});
