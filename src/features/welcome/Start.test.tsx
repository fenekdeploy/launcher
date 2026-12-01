import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type {
  AppSnapshot,
  MutationRequest,
  Onboarding,
  OnboardingTask,
  SettingsPatch,
} from '../../lib/contracts';
import { markStep, noteOnboarding, welcomeOpen } from '../../lib/onboarding';
import { instanceFixture, playerAccountFixture, snapshotFixture } from '../../test/fixtures';
import { ScreenHint } from './ScreenHint';
import { StartChecklist } from './StartChecklist';

function core() {
  const sent: SettingsPatch[] = [];
  mockIPC((cmd, args) => {
    if (cmd === 'set_app_settings') {
      sent.push((args as { request: MutationRequest<SettingsPatch> }).request.payload);
      return snapshotFixture().settings;
    }
    return null;
  });
  return sent;
}

function onboarding(next: Partial<Onboarding> = {}): Onboarding {
  return { welcomeDone: true, checklist: true, done: [], hintsSeen: [], ...next };
}

function snapshotWith(done: OnboardingTask[], extra: Partial<AppSnapshot> = {}): AppSnapshot {
  const snapshot = snapshotFixture({ account: playerAccountFixture(), ...extra });
  return { ...snapshot, settings: { ...snapshot.settings, onboarding: onboarding({ done }) } };
}

describe('Where to start', () => {
  it('lists the six first things, the done ones marked, each leading to its screen', () => {
    core();
    const go = vi.fn();
    render(
      <StartChecklist
        snapshot={snapshotWith(['theme'], { instances: [instanceFixture({ health: 'ready' })] })}
        onGo={go}
      />,
    );
    const list = screen.getByRole('region', { name: 'Where to start' });
    expect(within(list).getByText('3 of 6')).toBeTruthy();
    // One line; a press on it opens every step.
    fireEvent.click(within(list).getByRole('button', { expanded: false }));
    expect(within(list).getByText('You’re playing as ⁨Tester⁩')).toBeTruthy();
    fireEvent.click(within(list).getByRole('button', { name: 'Try on' }));
    expect(go).toHaveBeenCalledWith('skin');
    expect(within(list).queryByRole('button', { name: 'Choose a theme' })).toBeNull();
  });

  it('shows the download of the first installation as it goes', () => {
    core();
    const instance = instanceFixture({ displayName: 'Minecraft 26.3', health: 'not_installed' });
    const snapshot = snapshotFixture({
      account: playerAccountFixture(),
      instances: [instance],
      activeOperation: { kind: 'install', instanceId: instance.id, operationId: 'op-1' },
      operationProgress: {
        sessionEpoch: 'epoch-1',
        operationId: 'op-1',
        instanceId: instance.id,
        kind: 'install',
        sequence: 1,
        revision: 1,
        phase: 'downloading',
        downloadedBytes: 50,
        totalDownloadBytes: 100,
        verifiedFiles: 0,
        totalFiles: 10,
        bytesPerSecond: null,
        currentFiles: [],
        approval: null,
        timestamp: '2026-10-28T00:00:00Z',
      },
    });
    render(
      <StartChecklist
        snapshot={{ ...snapshot, settings: { ...snapshot.settings, onboarding: onboarding() } }}
        onGo={vi.fn()}
      />,
    );
    expect(screen.getByRole('progressbar', { name: /Downloading/ })).toBeTruthy();
    expect(screen.getByText(/Downloading .?Minecraft 26\.3/i)).toBeTruthy();
  });

  it('folds into a strip with one left, and is put away for good', async () => {
    const sent = core();
    const go = vi.fn();
    render(
      <StartChecklist
        snapshot={snapshotWith(['mod', 'skin', 'theme'], {
          instances: [instanceFixture({ health: 'ready' })],
        })}
        onGo={go}
      />,
    );
    const strip = screen.getByRole('region', { name: 'Where to start' });
    expect(within(strip).queryByRole('list')).toBeNull();
    fireEvent.click(within(strip).getByRole('button', { name: 'Open Worlds' }));
    expect(go).toHaveBeenCalledWith('world');
    fireEvent.click(within(strip).getByRole('button', { name: 'Hide' }));
    await waitFor(() => {
      expect(sent).toContainEqual({ onboarding: { checklist: false } });
    });
  });
});

describe('Screen hints', () => {
  it('shows once after the welcome and is gone for good with Got it', async () => {
    const sent = core();
    const { rerender } = render(<ScreenHint screen="mods" onboarding={onboarding()} />);
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    await waitFor(() => {
      expect(sent).toContainEqual({ onboarding: { hintSeen: 'mods' } });
    });
    rerender(<ScreenHint screen="mods" onboarding={onboarding({ hintsSeen: ['mods'] })} />);
    expect(screen.queryByRole('button', { name: 'Got it' })).toBeNull();
  });

  it('is not shown to someone who never went through the welcome', () => {
    core();
    render(<ScreenHint screen="skins" onboarding={onboarding({ welcomeDone: false })} />);
    expect(screen.queryByRole('button', { name: 'Got it' })).toBeNull();
  });
});

describe('First start state', () => {
  it('opens the welcome only for a launcher nobody plays in yet', () => {
    const fresh = snapshotWith([]);
    const first = {
      ...fresh,
      account: snapshotFixture().account,
      settings: { ...fresh.settings, onboarding: onboarding({ welcomeDone: false }) },
    };
    expect(welcomeOpen(first)).toBe(true);
    expect(
      welcomeOpen({ ...first, account: playerAccountFixture(), instances: [instanceFixture()] }),
    ).toBe(false);
    expect(
      welcomeOpen({
        ...first,
        settings: { ...first.settings, onboarding: onboarding({ welcomeDone: true }) },
      }),
    ).toBe(false);
  });

  it('marks a step only while the list is shown, and only once', async () => {
    const sent = core();
    noteOnboarding(onboarding({ checklist: false }));
    markStep('mod');
    noteOnboarding(onboarding());
    markStep('mod');
    markStep('mod');
    await waitFor(() => {
      expect(sent).toEqual([{ onboarding: { done: 'mod' } }]);
    });
    noteOnboarding(null);
  });
});
