import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { ModsShare } from '../../lib/contracts';
import { forgetFriendsView } from '../friends/useFriends';
import { OpenCodeDialog } from './ShareCodeDialog';

const share: ModsShare = {
  code: 'K7QM-3XRP',
  version: '00000000-0000-4000-8000-000000000010',
  project: '00000000-0000-4000-8000-000000000001',
  title: 'Survival',
  created: 1_762_500_000,
  updated: 1_762_500_000,
};

type Answers = Record<string, (args: Record<string, unknown>) => unknown>;

function ipc(answers: Answers) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    const payload = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: payload });
    const answer = answers[cmd];
    if (answer === undefined) throw new Error(`unexpected ${cmd}`);
    return answer(payload);
  });
  return calls;
}

afterEach(() => {
  cleanup();
  forgetFriendsView();
});

describe('OpenCodeDialog', () => {
  it('finds a typed code and lists the account’s installations', async () => {
    const calls = ipc({
      mods_shares: () => [{ ...share, code: 'ABCD-EFGH', title: 'Creative' }],
      mods_shared: () => share,
    });
    render(<OpenCodeDialog onClose={() => undefined} onInstance={() => undefined} />);
    expect(await screen.findByText('Creative')).toBeTruthy();
    const find = screen.getByRole<HTMLButtonElement>('button', { name: 'Find' });
    const field = screen.getByLabelText('Code');
    fireEvent.change(field, { target: { value: 'K7QM-3XR0' } });
    expect(find.disabled).toBe(true);
    fireEvent.change(field, { target: { value: ' k7qm 3xrp ' } });
    fireEvent.click(find);
    expect(await screen.findByText(/This code is for Survival/)).toBeTruthy();
    expect(calls.find((c) => c.cmd === 'mods_shared')?.args).toEqual({ code: 'K7QM3XRP' });
  });

  it('looks up a code from a link at once, and installs only on a press', async () => {
    const calls = ipc({
      mods_shares: () => {
        throw new Error('signed out');
      },
      mods_shared: () => share,
    });
    render(
      <OpenCodeDialog
        initialCode="K7QM3XRP"
        onClose={() => undefined}
        onInstance={() => undefined}
      />,
    );
    expect(await screen.findByText(/This code is for Survival/)).toBeTruthy();
    expect(screen.getByText(/Sign in to your launcher account/)).toBeTruthy();
    await waitFor(() => {
      expect(calls.map((c) => c.cmd)).not.toContain('mods_enqueue_pack_install');
    });
  });

  it('ignores a link code that is not a code', async () => {
    const calls = ipc({ mods_shares: () => [] });
    render(
      <OpenCodeDialog
        initialCode="../etc"
        onClose={() => undefined}
        onInstance={() => undefined}
      />,
    );
    expect(await screen.findByText(/n’t shared any installations/)).toBeTruthy();
    expect(calls.map((c) => c.cmd)).not.toContain('mods_shared');
  });
});
