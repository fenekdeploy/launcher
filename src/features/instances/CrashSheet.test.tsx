import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { CrashDiagnosis, RunSummary } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { openReview } from '../reviews/openReview';
import { showChat } from '../friends/showChat';
import { CrashSheet } from './CrashSheet';

const diagnosis: CrashDiagnosis = {
  kind: 'out_of_memory',
  details: { memory: '3072' },
  evidence: [],
  suspects: [],
  report: null,
  actions: ['memory_settings', 'open_crash_reports'],
  notes: [],
};

const run: RunSummary & { diagnosis: CrashDiagnosis } = {
  runId: 'run-1',
  kind: 'game',
  instanceId: 'i-1',
  state: 'failed',
  startedAt: '2026-12-05T06:00:00Z',
  endedAt: '2026-12-05T06:10:00Z',
  exitCode: 1,
  durationMs: 600_000,
  drainTimedOut: false,
  outputTail: [],
  outputLinesDropped: 0,
  loggingDegraded: false,
  error: null,
  signal: null,
  diagnosis,
  server: null,
};

function show(onClose = vi.fn(), onEditSettings = vi.fn(), offer: unknown = null) {
  const onSearch = vi.fn();
  mockIPC((cmd) => (cmd === 'bisect_offer' ? offer : null));
  render(
    <CrashSheet
      instance={instanceFixture({ id: 'i-1', displayName: 'Survival', versionId: '1.21.4' })}
      run={run}
      busy={false}
      onEditSettings={onEditSettings}
      onOpenBackups={() => undefined}
      onPlay={() => undefined}
      onSearch={onSearch}
      onClose={onClose}
    />,
  );
  return { onClose, onEditSettings, onSearch };
}

describe('CrashSheet', () => {
  it('is the crash card itself: the cause as its title, the fixes right there', () => {
    const { onEditSettings } = show();
    const window = screen.getByRole('dialog', { name: 'The game ran out of memory' });
    expect(within(window).getByText('Survival · Minecraft 1.21.4')).toBeVisible();
    // No card in the card: the window holds no titled section of its own.
    expect(within(window).queryByRole('region')).toBeNull();
    expect(within(window).queryByText('Why the game stopped')).toBeNull();
    fireEvent.click(within(window).getByRole('button', { name: 'Memory settings' }));
    expect(onEditSettings).toHaveBeenCalledOnce();
    // Nothing waits in a "⋯": the report stands in words under the buttons.
    expect(within(window).queryByRole('button', { name: 'Installation actions' })).toBeNull();
    expect(within(window).getByRole('button', { name: 'Send a report' })).toBeVisible();
    expect(within(window).getByRole('button', { name: 'Details' })).toBeVisible();
  });

  it('gives way to a review’s form', () => {
    const { onClose } = show();
    act(() => {
      openReview({ kind: 'bug' });
    });
    expect(onClose).toHaveBeenCalled();
  });

  it('gives way to the search it starts', async () => {
    const { onSearch } = show(vi.fn(), vi.fn(), { mods: 14, runs: 6, minutes: 3 });
    fireEvent.click(await screen.findByRole('button', { name: 'Find the culprit' }));
    fireEvent.click(screen.getByRole('button', { name: 'Start the search' }));
    await waitFor(() => {
      expect(onSearch).toHaveBeenCalledOnce();
    });
  });

  it('gives way when Fenek’s chat opens', () => {
    const { onClose } = show();
    act(() => {
      showChat('fenek');
    });
    expect(onClose).toHaveBeenCalled();
  });

  it.each([
    ['looks' as const, /already turned off the waving cape/],
    ['all' as const, /already taken Fenek Skins out/],
  ])('owns up to a crash of our skins mod, already eased: %s', (skinsEased, said) => {
    const onPlay = vi.fn();
    mockIPC(() => null);
    render(
      <CrashSheet
        instance={instanceFixture({ id: 'i-1', displayName: 'Survival', versionId: '1.21.1' })}
        run={{
          ...run,
          diagnosis: {
            ...diagnosis,
            kind: 'game_crash',
            details: {},
            actions: ['disable_mod', 'open_crash_reports'],
            fix: { disable: 'fenekskins.jar' },
            ours: true,
            skinsEased,
          },
        }}
        busy={false}
        onEditSettings={() => undefined}
        onOpenBackups={() => undefined}
        onPlay={onPlay}
        onSearch={() => undefined}
        onClose={() => undefined}
      />,
    );
    const window = screen.getByRole('dialog', { name: 'Our mod Fenek Skins failed' });
    expect(within(window).getByText(said)).toBeVisible();
    // Turning our mod off is never the way out offered.
    expect(within(window).queryByRole('button', { name: /^Turn off/ })).toBeNull();
    expect(within(window).getByRole('button', { name: 'Send a report' })).toBeVisible();
    fireEvent.click(within(window).getByRole('button', { name: 'Play again' }));
    expect(onPlay).toHaveBeenCalledWith('i-1');
  });
});
