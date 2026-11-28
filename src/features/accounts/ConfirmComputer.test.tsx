import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { LauncherAccountView } from '../../lib/contracts';
import { ConfirmComputer } from './ConfirmComputer';

const signedIn: LauncherAccountView = {
  id: 'acc-1',
  nick: 'Steve_2',
  emailVerified: true,
  signingIn: false,
  needsSignIn: false,
  problem: null,
  phoneOperationId: null,
};

function setup(answers: Record<string, unknown>, account = signedIn) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd in answers) {
      const answer = answers[cmd];
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      if (answer instanceof Error) throw answer.message;
      return answer;
    }
    return null;
  });
  let closed = 0;
  render(
    <ConfirmComputer
      code="BCDF-GH26"
      account={account}
      onClose={() => {
        closed += 1;
      }}
    />,
  );
  return { calls, closed: () => closed };
}

const asking = {
  device: 'Windows (x86_64) <b>',
  askedAt: '2026-11-13T06:31:00Z',
  country: 'DE',
  here: 'DE',
  otherCountry: false,
};

describe('ConfirmComputer (stage 6)', () => {
  it('names the computer as text and signs it in only on a press', async () => {
    const { calls } = setup({ launcher_account_computer_look: asking });
    const dialog = await screen.findByRole('dialog', { name: 'Sign in on a computer?' });
    expect(await screen.findByText(/Computer name: .Windows \(x86_64\) <b>\u2069/)).toBeVisible();
    expect(dialog.querySelector('b')).toBeNull();
    expect(screen.getByText('Request from: DE · You’re in: DE')).toBeVisible();
    expect(screen.getByText(/Only confirm if this QR code is on your screen right/)).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'launcher_account_computer_decide')).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    expect(await screen.findByText('Done. The computer will sign in now.')).toBeVisible();
    expect(
      calls.filter((c) => c.cmd === 'launcher_account_computer_decide').map((c) => c.args),
    ).toEqual([{ code: 'BCDF-GH26', approve: true, anyway: false }]);
  });

  it('refuses with «Not me»', async () => {
    const { calls } = setup({ launcher_account_computer_look: asking });
    fireEvent.click(await screen.findByRole('button', { name: 'Not me' }));
    expect(await screen.findByText('Denied. The computer won’t get access.')).toBeVisible();
    expect(
      calls.filter((c) => c.cmd === 'launcher_account_computer_decide').map((c) => c.args),
    ).toEqual([{ code: 'BCDF-GH26', approve: false, anyway: false }]);
  });

  it('from another country puts «Not me» first and asks to sign in anyway', async () => {
    const { calls } = setup({
      launcher_account_computer_look: { ...asking, country: 'XX', otherCountry: true },
    });
    expect(await screen.findByText('Request from: unknown · You’re in: DE')).toBeVisible();
    expect(screen.getByText(/This request came from a different country/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Sign in' })).toBeNull();
    const buttons = screen.getAllByRole('button').map((b) => b.textContent);
    expect(buttons.indexOf('Not me')).toBeLessThan(buttons.indexOf('Sign in anyway'));
    fireEvent.click(screen.getByRole('button', { name: 'Sign in anyway' }));
    expect(await screen.findByText('Done. The computer will sign in now.')).toBeVisible();
    expect(
      calls.filter((c) => c.cmd === 'launcher_account_computer_decide').map((c) => c.args),
    ).toEqual([{ code: 'BCDF-GH26', approve: true, anyway: true }]);
  });

  it('says when the code is gone, and asks to sign in first when signed out', async () => {
    setup({ launcher_account_computer_look: new Error('code_expired') });
    expect(await screen.findByText('This code has expired. Get a new one.')).toBeVisible();
  });

  it('asks to sign in here first and asks nothing of the server', async () => {
    const { calls } = setup({}, { ...signedIn, id: null, nick: null });
    expect(
      await screen.findByText(/First sign in to your launcher account on this phone/),
    ).toBeVisible();
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd.startsWith('launcher_account_computer'))).toHaveLength(0);
    });
  });
});
