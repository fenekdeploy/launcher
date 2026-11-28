import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { snapshotFixture } from '../../test/fixtures';
import { MoveCard } from './MoveCard';

function setup(hintsSeen: ('mods' | 'skins' | 'phone_move')[] = []) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    if (cmd === 'mods_import_places')
      return [
        { key: 0, launcher: 'prism', count: 2 },
        { key: 1_000_000, launcher: 'zalith', count: 0 },
      ];
    return snapshotFixture();
  });
  const base = snapshotFixture();
  const snapshot = snapshotFixture({
    settings: { ...base.settings, onboarding: { ...base.settings.onboarding, hintsSeen } },
  });
  const onGo = vi.fn();
  render(<MoveCard snapshot={snapshot} onGo={onGo} />);
  return { calls, onGo };
}

describe('MoveCard', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('offers a move from the phone launcher found, and goes away for good when closed', async () => {
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android 14');
    const { calls, onGo } = setup();
    expect(await screen.findByText(/Import your modpacks from .*Zalith Launcher/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Import' }));
    expect(onGo).toHaveBeenCalledWith({ key: 1_000_000, launcher: 'zalith', count: 0 });
    fireEvent.click(screen.getByRole('button', { name: 'Hide' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { onboarding: { hintSeen: 'phone_move' } } },
      });
    });
  });

  it('stays away on a computer and once hidden', () => {
    const { calls } = setup();
    expect(screen.queryByText(/Import your modpacks from/)).toBeNull();
    expect(calls.some((c) => c.cmd === 'mods_import_places')).toBe(false);
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Android 14');
    const hidden = setup(['phone_move']);
    expect(hidden.calls.some((c) => c.cmd === 'mods_import_places')).toBe(false);
  });
});
