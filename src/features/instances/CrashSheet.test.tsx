import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { CrashDiagnosis, RunSummary } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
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

function show(onClose = vi.fn(), onEditSettings = vi.fn()) {
  mockIPC(() => null);
  render(
    <CrashSheet
      instance={instanceFixture({ id: 'i-1', displayName: 'Survival', versionId: '1.21.4' })}
      run={run}
      busy={false}
      onEditSettings={onEditSettings}
      onOpenBackups={() => undefined}
      onPlay={() => undefined}
      onClose={onClose}
    />,
  );
  return { onClose, onEditSettings };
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
    expect(within(window).getByRole('button', { name: 'Installation actions' })).toBeVisible();
  });

  it('gives way when Fenek’s chat opens', () => {
    const { onClose } = show();
    act(() => {
      showChat('fenek');
    });
    expect(onClose).toHaveBeenCalled();
  });
});
