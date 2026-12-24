import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConsoleEntry, ConsolePage, ConsoleRun, StopAnswer } from '../../lib/contracts';
import { THEME_STORAGE_KEY } from '../../lib/theme';
import { ConsoleApp, ON_TOP_STORAGE_KEY, VIEW_STORAGE_KEY, WRAP_STORAGE_KEY } from './ConsoleApp';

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

/** Picks from the ⋯ menu. */
function choose(name: string, role: 'menuitem' | 'menuitemcheckbox' = 'menuitem') {
  fireEvent.click(screen.getByRole('button', { name: 'More' }));
  fireEvent.click(screen.getByRole(role, { name }));
}

/** Picks whose lines show. */
function showFrom(value: 'all' | 'launcher' | 'game') {
  fireEvent.change(screen.getByRole('combobox', { name: 'Show lines from' }), {
    target: { value },
  });
}

afterEach(() => {
  window.localStorage.removeItem(VIEW_STORAGE_KEY);
  vi.useRealTimers();
  window.localStorage.removeItem(THEME_STORAGE_KEY);
  window.localStorage.removeItem(WRAP_STORAGE_KEY);
  window.localStorage.removeItem(ON_TOP_STORAGE_KEY);
  delete document.documentElement.dataset.theme;
});

describe('ConsoleApp, all lines', () => {
  beforeEach(() => {
    window.localStorage.setItem(VIEW_STORAGE_KEY, 'lines');
  });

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

    showFrom('game');
    expect(screen.queryByText('Launcher 0.1.0 started')).not.toBeInTheDocument();
    expect(screen.getByText('2 of 3 lines')).toBeVisible();

    choose('Errors only', 'menuitemcheckbox');
    expect(screen.queryByText('[main/WARN]: Low memory')).not.toBeInTheDocument();
    expect(screen.getByText('[Render thread/ERROR]: crash')).toBeVisible();

    showFrom('all');
    // A second press shows every level again.
    choose('Errors only', 'menuitemcheckbox');
    expect(screen.getByText('3 lines')).toBeVisible();
    fireEvent.change(screen.getByRole('searchbox', { name: 'Find in lines' }), {
      target: { value: 'memory' },
    });
    expect(screen.getByText('1 of 3 lines')).toBeVisible();

    choose('Clear');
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
    const first = (await within(log).findByText('Launcher 0.1.0 started')).closest('[data-seq]');
    expect(first).not.toBeNull();
    expect(within(first as HTMLElement).getByText('Launcher')).toBeVisible();
    // The dropped count grows with each read: it is shown, not read out every time.
    const dropped = screen.getByText(/older lines were dropped/);
    expect(dropped.closest('[role]')).toBeNull();

    showFrom('game');
    choose('Copy');
    expect(await screen.findByText('Copied')).toBeVisible();
    // By the second on the screen, with the milliseconds in the copy.
    const time = `${within(log).getAllByText(/^\d\d:\d\d:\d\d$/)[0]?.textContent ?? ''}.000`;
    expect(writeText).toHaveBeenCalledWith(
      `${time} GAME [main/WARN]: Low memory\n${time} GAME [Render thread/ERROR]: crash`,
    );
  });

  it('opens a fold by a press or for a match inside, and goes from error to error', async () => {
    const game = (seq: number, text: string, level: ConsoleEntry['level'] = 'info') =>
      ({ seq, at, source: 'game', level, text }) satisfies ConsoleEntry;
    const page: ConsoleEntry[] = [
      game(1, '[main/ERROR]: first', 'error'),
      game(2, '\tat a.B.c(B.java:1)\n\tat a.B.d(B.java:2)\n\tat a.B.e(B.java:3)'),
      game(3, '\tat deep.Inside.run(X.java:1)'),
      game(4, 'tick', 'warn'),
      game(5, 'tick', 'warn'),
      game(6, '[main/ERROR]: second', 'error'),
    ];
    mockIPC((cmd, args) => {
      if (cmd !== 'read_console') return null;
      const first = (args as { after: number }).after === 0;
      return { entries: first ? page : [], lastSeq: 6, missed: 0 } satisfies ConsolePage;
    });
    render(<ConsoleApp />);
    const stack = await screen.findByRole('button', { name: '4 more lines' });
    expect(screen.getByRole('button', { name: '× 2' })).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText(/deep\.Inside/)).toBeNull();
    fireEvent.click(stack);
    expect(screen.getByText(/deep\.Inside/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Collapse' }));
    expect(screen.queryByText(/deep\.Inside/)).toBeNull();

    // The newest first by "previous", then round again.
    const here = () => document.querySelector('[aria-current="true"]')?.textContent ?? '';
    expect(screen.getByText('2 errors')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Previous error' }));
    expect(here()).toContain('second');
    fireEvent.click(screen.getByRole('button', { name: 'Previous error' }));
    expect(here()).toContain('first');
    fireEvent.click(screen.getByRole('button', { name: 'Previous error' }));
    expect(here()).toContain('second');
    fireEvent.click(screen.getByRole('button', { name: 'Next error' }));
    expect(here()).toContain('first');

    showFrom('all');
    fireEvent.change(screen.getByRole('searchbox', { name: 'Find in lines' }), {
      target: { value: 'x.java:1' },
    });
    expect(screen.getByText('3 of 6 lines')).toBeVisible();
    // It was closed by a press above, which stands.
    expect(screen.queryByText(/deep\.Inside/)).toBeNull();
  });

  it('stays at an error near the end while the game goes on writing', async () => {
    const game = (seq: number, level: ConsoleEntry['level'] = 'info') =>
      ({ seq, at, source: 'game', level, text: `line ${String(seq)}` }) satisfies ConsoleEntry;
    const core = { entries: [game(1), game(2, 'error'), game(3)] };
    mockIPC((cmd, args) => {
      if (cmd !== 'read_console') return null;
      const { after } = args as { after: number };
      const entries = core.entries.filter((entry) => entry.seq > after);
      return { entries, lastSeq: core.entries.length, missed: 0 } satisfies ConsolePage;
    });
    render(<ConsoleApp />);
    const log = await screen.findByRole('log', { name: 'Launcher and game output' });
    await within(log).findByText('line 3');
    // A log 1000 high in a view of 200, as a browser keeps its scroll.
    let height = 1000;
    let top = 700;
    Object.defineProperties(log, {
      scrollHeight: { configurable: true, get: () => height },
      clientHeight: { configurable: true, get: () => 200 },
      scrollTop: {
        configurable: true,
        get: () => top,
        set: (to: number) => {
          top = Math.max(0, Math.min(to, height - 200));
        },
      },
    });
    fireEvent.scroll(log);
    const error = within(log).getByText('line 2').closest<HTMLElement>('[data-seq]');
    if (error === null) throw new Error('no row');
    // Its place in the view moves as the view does.
    error.getBoundingClientRect = () => new DOMRect(0, 900 - top, 100, 20);
    fireEvent.click(screen.getByRole('button', { name: 'Previous error' }));
    expect(top).toBe(800);
    fireEvent.scroll(log);
    height = 2000;
    core.entries.push(game(4));
    await within(log).findByText('line 4');
    expect(top).toBe(800);
    // The player's own scroll to the end follows the newest line again.
    top = 1800;
    fireEvent.scroll(log);
    height = 3000;
    core.entries.push(game(5));
    await within(log).findByText('line 5');
    // The view follows a moment after the line is drawn.
    await waitFor(() => {
      expect(top).toBe(2800);
    });
  });

  it('bounds the filter text', async () => {
    mockIPC((cmd, args) =>
      cmd === 'read_console' ? firstPage((args as { after: number }).after, 0) : null,
    );
    render(<ConsoleApp />);
    const search = await screen.findByRole('searchbox', { name: 'Find in lines' });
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
    await screen.findByText('10,000 lines');
    const log = screen.getByRole('log', { name: 'Launcher and game output' });
    const rows = log.querySelectorAll('[data-seq]').length;
    expect(rows).toBeGreaterThan(0);
    expect(rows).toBeLessThan(200);
    choose('Copy');
    await waitFor(() => {
      expect(writeText).toHaveBeenCalled();
    });
    expect(
      String((writeText.mock.calls as unknown as string[][])[0]?.[0]).split('\n'),
    ).toHaveLength(10_000);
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
    const top = screen.getByRole('checkbox', { name: 'Keep on top' });
    expect(top).not.toBeChecked();
    expect(log).not.toHaveAttribute('data-wrap');
    choose('Wrap lines', 'menuitemcheckbox');
    expect(log).toHaveAttribute('data-wrap', 'off');
    fireEvent.click(top);
    await waitFor(() => {
      expect(onTop.at(-1)).toBe(true);
    });
    unmount();
    // The next console window opens as it was left.
    render(<ConsoleApp />);
    expect(await screen.findByRole('log')).toHaveAttribute('data-wrap', 'off');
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
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Stop game' })).toBeNull();
    });
  });

  it('shows a line once when the view is left and opened again during a read', async () => {
    const answers: (() => void)[] = [];
    mockIPC((cmd, args) => {
      if (cmd !== 'read_console') return null;
      const page = firstPage((args as { after: number }).after, 0);
      return new Promise<ConsolePage>((resolve) => {
        answers.push(() => {
          resolve(page);
        });
      });
    });
    render(<ConsoleApp />);
    await waitFor(() => {
      expect(answers).toHaveLength(1);
    });
    fireEvent.click(screen.getByRole('radio', { name: 'Steps' }));
    fireEvent.click(screen.getByRole('radio', { name: 'All lines' }));
    await waitFor(() => {
      expect(answers).toHaveLength(2);
    });
    for (const answer of answers) answer();
    await screen.findByText('Launcher 0.1.0 started');
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.getAllByText('Launcher 0.1.0 started')).toHaveLength(1);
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
    // No window to keep on top; the source and the level open from the sliders.
    expect(screen.queryByRole('checkbox', { name: 'Keep on top' })).toBeNull();
    expect(screen.queryByRole('combobox', { name: 'Show levels' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'What to show' }));
    expect(screen.getByRole('combobox', { name: 'Show levels' })).toBeVisible();
    expect(screen.getByRole('combobox', { name: 'Show lines from' })).toBeVisible();
    choose('Clear');
    expect(screen.queryByText('Launcher 0.1.0 started')).not.toBeInTheDocument();
  });
});
