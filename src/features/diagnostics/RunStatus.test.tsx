import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { RunSummary, StopAnswer } from '../../lib/contracts';
import { RunStatus } from './RunStatus';

const base: RunSummary = {
  runId: 'run-1',
  kind: 'lifecycle_test',
  instanceId: null,
  state: 'running',
  startedAt: '2026-10-16T12:00:00Z',
  endedAt: null,
  exitCode: null,
  durationMs: null,
  drainTimedOut: false,
  outputTail: [],
  outputLinesDropped: 0,
  loggingDegraded: false,
  error: null,
  signal: null,
  diagnosis: null,
  server: null,
};

describe('RunStatus', () => {
  it('renders nothing without runs', () => {
    const { container } = render(<RunStatus current={null} last={null} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('offers Stop for the running process', () => {
    const onStop = vi.fn(() => Promise.resolve());
    render(<RunStatus current={base} last={null} onStop={onStop} />);
    expect(screen.getByRole('region', { name: /Running: Test child process/ })).toHaveTextContent(
      'Running',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
    expect(onStop).toHaveBeenCalledWith('run-1', 'now');
  });

  it('asks a game to close with a save first', async () => {
    const onStop = vi.fn(() => Promise.resolve<StopAnswer>('saving'));
    const game: RunSummary = { ...base, kind: 'game' };
    const { rerender } = render(<RunStatus current={game} last={null} onStop={onStop} />);
    fireEvent.click(screen.getByRole('button', { name: 'Stop game' }));
    expect(onStop).toHaveBeenCalledWith('run-1', 'save');
    expect(screen.queryByRole('alertdialog')).toBeNull();
    rerender(<RunStatus current={{ ...game, state: 'stopping' }} last={null} onStop={onStop} />);
    expect(screen.getByText('Saving the world and closing')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Stop game' })).toBeNull();
    // Quiet too long: stop without saving, or wait.
    rerender(
      <RunStatus
        current={{ ...game, state: 'stopping', stopOverdue: true }}
        last={null}
        onStop={onStop}
      />,
    );
    const question = screen.getByRole('alertdialog', { name: 'Stop game' });
    expect(question).toHaveTextContent('hasn’t closed after 20 seconds');
    await waitFor(() => {
      expect(question).toHaveFocus();
    });
    fireEvent.click(screen.getByRole('button', { name: 'Keep waiting' }));
    expect(onStop).toHaveBeenLastCalledWith('run-1', 'wait');
    fireEvent.click(screen.getByRole('button', { name: 'Stop without saving' }));
    expect(onStop).toHaveBeenLastCalledWith('run-1', 'now');
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('asks before stopping a game that cannot close with a save', async () => {
    const onStop = vi.fn(() => Promise.resolve<StopAnswer>('ask'));
    render(<RunStatus current={{ ...base, kind: 'game' }} last={null} onStop={onStop} />);
    fireEvent.click(screen.getByRole('button', { name: 'Stop game' }));
    expect(onStop).toHaveBeenCalledWith('run-1', 'save');
    expect(await screen.findByText(/Stopping closes Minecraft right away, and/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Keep playing' }));
    expect(onStop).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: 'Stop game' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Stop without saving' }));
    expect(onStop).toHaveBeenLastCalledWith('run-1', 'now');
  });

  it('asks in place and gives the focus back to Stop game', async () => {
    const onStop = vi.fn(() => Promise.resolve<StopAnswer>('ask'));
    render(
      <RunStatus
        current={{ ...base, kind: 'game', instanceId: 'i-1' }}
        last={null}
        names={new Map([['i-1', 'Survival']])}
        onStop={onStop}
      />,
    );
    const region = screen.getByRole('region', { name: /Running: Minecraft/ });
    expect(region).toHaveTextContent('Minecraft, “\u2068Survival\u2069”');
    const stop = screen.getByRole('button', { name: 'Stop game' });
    stop.focus();
    fireEvent.click(stop);
    const question = await screen.findByRole('alertdialog', { name: 'Stop game' });
    await waitFor(() => {
      expect(question).toHaveFocus();
    });
    fireEvent.keyDown(question, { key: 'Escape' });
    expect(onStop).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('button', { name: 'Stop game' })).toHaveFocus();
  });

  it('does not offer Stop again while the game stops and hands the focus on', async () => {
    const onStop = vi.fn(() => Promise.resolve<StopAnswer>('ask'));
    const game: RunSummary = { ...base, kind: 'game' };
    const { rerender } = render(<RunStatus current={game} last={null} onStop={onStop} />);
    const stop = screen.getByRole('button', { name: 'Stop game' });
    stop.focus();
    fireEvent.click(stop);
    const yes = await screen.findByRole('button', { name: 'Stop without saving' });
    yes.focus();
    fireEvent.click(yes);
    expect(onStop).toHaveBeenLastCalledWith('run-1', 'now');
    // The question and Stop are gone: the focus goes to what the run is now.
    expect(screen.queryByRole('button', { name: 'Stop game' })).toBeNull();
    const facts = screen.getByText('State').closest('[tabindex]');
    await waitFor(() => {
      expect(facts).toHaveFocus();
    });
    rerender(<RunStatus current={{ ...game, state: 'stopping' }} last={null} onStop={onStop} />);
    expect(facts).toHaveFocus();
    expect(screen.queryByRole('button', { name: 'Stop game' })).toBeNull();
    rerender(
      <RunStatus
        current={null}
        last={{ ...game, state: 'stopped', durationMs: 5000 }}
        onStop={onStop}
      />,
    );
    expect(screen.getByRole('heading', { name: 'Last run' })).toBeVisible();
    await waitFor(() => {
      expect(screen.getByText('Stopped by you').closest('[tabindex]')).toHaveFocus();
    });
  });

  it('offers Stop again when the stop failed', async () => {
    const onStop = vi.fn(() => Promise.reject(new Error('refused')));
    render(<RunStatus current={base} last={null} onStop={onStop} />);
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
    expect(screen.queryByRole('button', { name: 'Stop' })).toBeNull();
    expect(await screen.findByRole('button', { name: 'Stop' })).toBeVisible();
  });

  it('keeps the output folded unless asked to show it', () => {
    const last: RunSummary = { ...base, state: 'exited', durationMs: 61_400, outputTail: ['x'] };
    const { rerender } = render(<RunStatus current={null} last={last} />);
    expect(screen.getByText('1 min 1 s')).toBeVisible();
    expect(screen.getByText('x').closest('details')).not.toBeNull();
    rerender(<RunStatus current={null} last={last} level={3} output="shown" />);
    expect(screen.getByRole('heading', { level: 3, name: 'Last run' })).toBeVisible();
    expect(screen.getByRole('region', { name: 'Last output lines' })).toHaveTextContent('x');
  });

  it('labels a run that failed before starting', () => {
    render(<RunStatus current={null} last={{ ...base, kind: 'game', state: 'failed' }} />);
    expect(screen.getByText('Not started')).toBeVisible();
  });

  it('shows a game ended by Stop as stopped, not as an error', () => {
    render(<RunStatus current={null} last={{ ...base, kind: 'game', state: 'stopped' }} />);
    expect(screen.getByText('Stopped by you')).toBeVisible();
    expect(screen.queryByText('Exited with an error')).toBeNull();
  });

  it('offers to report a game stopped with a snapshot of its threads as frozen', async () => {
    mockIPC((cmd) => {
      if (cmd === 'preview_crash_report') {
        return {
          id: 'p-1',
          source: 'game',
          kind: 'game_hang',
          signature: 'game_hang:a.b',
          game: null,
          files: [{ name: 'output.log', text: 'Full thread dump', optional: false }],
          removed: { chatLines: 0, names: 0, addresses: 0, worlds: 0, ids: 0 },
        };
      }
      return null;
    });
    const stopped: RunSummary = { ...base, kind: 'game', state: 'stopped', instanceId: 'i-1' };
    const { rerender } = render(<RunStatus current={null} last={stopped} />);
    expect(screen.queryByRole('button', { name: 'Report a freeze' })).toBeNull();
    rerender(<RunStatus current={null} last={{ ...stopped, threadSnapshot: true }} />);
    expect(screen.getByText(/If it froze, send us a report/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Report a freeze' }));
    fireEvent.click(await screen.findByText('Files to send'));
    expect(screen.getByText('output.log')).toBeVisible();
    clearMocks();
  });

  it('reports degraded logging', () => {
    render(<RunStatus current={null} last={{ ...base, state: 'exited', loggingDegraded: true }} />);
    expect(screen.getByText(/Couldn’t save the output log to disk/)).toBeVisible();
  });

  it('shows a crash result with exit code, drain notice and output tail', () => {
    const last: RunSummary = {
      ...base,
      state: 'failed',
      exitCode: 3,
      durationMs: 4200,
      drainTimedOut: true,
      outputTail: ['tick 1', 'test child: simulated crash'],
      outputLinesDropped: 12,
    };
    render(<RunStatus current={null} last={last} />);
    const region = screen.getByRole('region', { name: /Last run/ });
    expect(region).toHaveTextContent('Exited with an error');
    expect(region).toHaveTextContent('3');
    expect(region).toHaveTextContent('4.2 s');
    expect(region).toHaveTextContent(
      'The launcher stopped collecting output 2 seconds after the game closed',
    );
    expect(region).toHaveTextContent('12 earlier lines not shown.');
    expect(region).toHaveTextContent('simulated crash');
  });

  it('names the cause of a diagnosed crash and the signal', () => {
    const last: RunSummary = {
      ...base,
      kind: 'game',
      state: 'failed',
      durationMs: 1000,
      signal: 9,
      error: {
        code: 'GAME_EXITED_WITH_ERROR',
        message: 'The game closed with an error.',
        retryable: false,
        diagnosticId: 'd-1',
      },
      diagnosis: {
        kind: 'killed',
        details: { signal: '9' },
        evidence: [],
        suspects: [],
        report: null,
        actions: ['memory_settings'],
        notes: [],
      },
    };
    render(<RunStatus current={null} last={last} />);
    const region = screen.getByRole('region', { name: /Last run/ });
    expect(region).toHaveTextContent('The game stopped: The game was force-closed.');
    expect(region).toHaveTextContent('SIG 9');
    expect(region).not.toHaveTextContent('The game closed with an error.');
  });

  it('folds log4j XML into console-style lines with severity levels', () => {
    const last: RunSummary = {
      ...base,
      state: 'exited',
      durationMs: 5000,
      outputTail: [
        '</log4j:Event>',
        '<log4j:Event logger="net.minecraft.client.renderer.texture.TextureAtlas" timestamp="1796337619432" level="INFO" thread="Render thread">',
        '  <log4j:Message><![CDATA[Created: 1024x512x0 minecraft:textures/atlas/gui.png-atlas]]></log4j:Message>',
        '</log4j:Event>',
        '[Render thread/WARN] net.minecraft.Sound: muted',
        '[Render thread/ERROR] net.minecraft.Main: failed',
      ],
    };
    render(<RunStatus current={null} last={last} level={3} output="shown" />);
    const region = screen.getByRole('region', { name: 'Last output lines' });
    expect(region.textContent).not.toContain('<log4j:');
    expect(region.textContent).not.toContain('</log4j:Event>');
    const rows = Array.from(region.querySelectorAll('[data-level]'));
    expect(rows.map((el) => [el.getAttribute('data-level'), el.textContent])).toEqual([
      [
        'info',
        '[Render thread/INFO] net.minecraft.client.renderer.texture.TextureAtlas: Created: 1024x512x0 minecraft:textures/atlas/gui.png-atlas',
      ],
      ['warn', '[Render thread/WARN] net.minecraft.Sound: muted'],
      ['error', '[Render thread/ERROR] net.minecraft.Main: failed'],
    ]);
  });
});
