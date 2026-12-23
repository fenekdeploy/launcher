import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { SafetyPrompt } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { LaunchSafetyCheck } from './LaunchSafetyCheck';
import { ModSafetyDialog } from './ModSafetyDialog';

const INSTANCE_ID = '11111111-1111-4111-8111-111111111111';

function promptOf(overrides: Partial<SafetyPrompt>): SafetyPrompt {
  return {
    token: 'tok-1',
    instanceId: INSTANCE_ID,
    level: 'unverified',
    sandboxOffered: true,
    offlineSandboxOffered: true,
    files: [
      {
        name: 'custom-mod.jar',
        bytes: 284_000,
        sha1: 'a'.repeat(40),
        level: 'unverified',
        findings: [],
        inCatalog: false,
        hasProgram: false,
      },
    ],
    ...overrides,
  };
}

describe('ModSafetyDialog', () => {
  it('offers sandbox as primary action for unverified local mods on desktop', async () => {
    const onResolve = vi.fn();
    render(
      <ModSafetyDialog mode="add" prompt={promptOf({})} onResolve={onResolve} onClose={vi.fn()} />,
    );

    expect(screen.getByRole('dialog', { name: 'Mod not from the catalog' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Turn on sandbox and add' }));
    await waitFor(() => {
      expect(onResolve).toHaveBeenCalledWith('enableSandbox');
    });
  });

  it('lists structural findings and keeps Cancel primary on StructuralRisk', async () => {
    const onResolve = vi.fn();
    render(
      <ModSafetyDialog
        mode="add"
        prompt={promptOf({
          level: 'structuralRisk',
          files: [
            {
              name: 'shady-mod.jar',
              bytes: 1_400_000,
              sha1: 'b'.repeat(40),
              level: 'structuralRisk',
              findings: [
                { kind: 'disguisedExecutable', entry: 'assets/icon.png' },
                { kind: 'embeddedProgram', entry: 'META-INF/setup.ps1' },
                { kind: 'nativeLibrary', entry: 'natives/helper.dll' },
              ],
              inCatalog: false,
              hasProgram: true,
            },
          ],
        })}
        onResolve={onResolve}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByRole('dialog', { name: 'Suspicious file' })).toBeInTheDocument();
    expect(
      screen.getByText('Hidden program disguised as another file (assets/icon.png)'),
    ).toBeInTheDocument();
    expect(screen.getByText('Built-in program or script (META-INF/setup.ps1)')).toBeInTheDocument();
    expect(screen.getByText('Native system library (natives/helper.dll)')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Add in offline sandbox' }));
    await waitFor(() => {
      expect(onResolve).toHaveBeenCalledWith('enableOfflineSandbox');
    });
  });

  it('shows no bypass actions for Blocked harmful files', () => {
    const onClose = vi.fn();
    render(
      <ModSafetyDialog
        mode="add"
        prompt={promptOf({
          token: '',
          level: 'blocked',
          files: [
            {
              name: 'evil-mod.jar',
              bytes: 500_000,
              sha1: 'c'.repeat(40),
              level: 'blocked',
              findings: [],
              inCatalog: false,
              hasProgram: false,
            },
          ],
        })}
        onResolve={vi.fn()}
        onClose={onClose}
      />,
    );

    expect(screen.getByRole('dialog', { name: 'File blocked' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /add anyway/i })).toBeNull();
    expect(screen.queryByRole('button', { name: /sandbox/i })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('offers to start anyway beside the sandbox before a launch', async () => {
    const onResolve = vi.fn();
    const onClose = vi.fn();
    render(
      <ModSafetyDialog
        mode="prelaunch"
        prompt={promptOf({ level: 'structuralRisk' })}
        onResolve={onResolve}
        onClose={onClose}
      />,
    );

    expect(screen.getByRole('button', { name: /offline sandbox/i })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Don’t start' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /start anyway/i }));
    await waitFor(() => {
      expect(onResolve).toHaveBeenCalledWith('allowAsIs');
    });
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('intercepts launch via LaunchSafetyCheck and removes flagged file before starting', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    const sha1 = 'd'.repeat(40);
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mods_safety_before_launch') {
        return promptOf({
          token: '',
          level: 'structuralRisk',
          files: [
            {
              name: 'dropped-manual.jar',
              bytes: 900_000,
              sha1,
              level: 'structuralRisk',
              findings: [{ kind: 'embeddedProgram', entry: 'bin/updater.exe' }],
              inCatalog: false,
              hasProgram: true,
            },
          ],
        });
      }
      if (cmd === 'mods_safety_resolve_prelaunch') return null;
      if (cmd === 'mods_check') return [];
      if (cmd === 'launch_game') {
        return {
          runId: 'run-1',
          instanceId: INSTANCE_ID,
          startedAt: '2026-12-14T16:00:00Z',
        };
      }
      return null;
    });

    render(<LaunchSafetyCheck />);

    const launchPromise = ipc.launchGame(INSTANCE_ID, 'req-1');

    expect(
      await screen.findByRole('dialog', { name: 'Suspicious file in mods folder' }),
    ).toBeInTheDocument();
    expect(screen.getByText('Built-in program or script (bin/updater.exe)')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Remove file and play' }));

    const run = await launchPromise;
    expect(run?.runId).toBe('run-1');
    expect(calls.find((c) => c.cmd === 'mods_safety_resolve_prelaunch')?.args).toEqual({
      instanceId: INSTANCE_ID,
      action: 'removeAndPlay',
      sha1s: [sha1],
    });
  });

  it('hides sandbox/allow buttons when pre-launch detects a Blocked harmful file', async () => {
    const sha1 = 'e'.repeat(40);
    mockIPC((cmd) => {
      if (cmd === 'mods_safety_before_launch') {
        return promptOf({
          token: '',
          level: 'blocked',
          files: [
            {
              name: 'harmful.jar',
              bytes: 400_000,
              sha1,
              level: 'blocked',
              findings: [],
              inCatalog: false,
              hasProgram: false,
            },
          ],
        });
      }
      return null;
    });

    render(<LaunchSafetyCheck />);
    const launchPromise = ipc.launchGame(INSTANCE_ID, 'req-2');

    expect(
      await screen.findByRole('dialog', { name: 'Harmful file in mods folder' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /offline sandbox/i })).toBeNull();
    expect(screen.queryByRole('button', { name: /start anyway/i })).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Don’t start' }));
    expect(await launchPromise).toBeNull();
  });
});
