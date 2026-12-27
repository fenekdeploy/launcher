import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { AccountSafetyView } from '../../lib/contracts';
import { accountProblem } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { AccountSafetyDialog, RecoveryWatch } from './AccountSafety';

const t = strings.accountSafety;
const empty: AccountSafetyView = {
  hasPassword: true,
  adultEmail: null,
  codeMade: null,
  devices: [],
  recovery: null,
  totp: { enabled: false, added: null, backupCodesLeft: 0 },
  passkeys: [],
  social: [],
};
const here = {
  id: 'dev-here',
  name: 'Windows (x86_64)',
  kind: 'computer' as const,
  lastUsed: '2026-11-20T10:00:00Z',
  current: true,
};
const phone = {
  id: 'dev-phone',
  name: 'Honor 200',
  kind: 'phone' as const,
  lastUsed: '2026-11-21T10:00:00Z',
  current: false,
};
const account = {
  id: 'acc',
  nick: 'Steve',
  emailVerified: true,
  signingIn: false,
  needsSignIn: false,
  problem: null,
  phoneOperationId: null,
};

function setup(answer: (cmd: string, args: Record<string, unknown>) => unknown) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    const value = answer(cmd, given);
    // The core rejects with the problem word alone.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (value instanceof Error) throw value.message;
    return value;
  });
  render(<AccountSafetyDialog nick="Steve" onClose={() => {}} />);
  return calls;
}

describe('AccountSafetyDialog', () => {
  it('asks for the password before a code and says when it is wrong', async () => {
    const calls = setup((cmd, args) => {
      if (cmd === 'account_safety') return empty;
      if (cmd === 'account_safety_new_code')
        return args.password === 'right one' ? 'ABCD-EFGH-JKLM-NPQR' : new Error('wrong_password');
      return null;
    });
    fireEvent.click(await screen.findByRole('button', { name: t.codeGet }));
    expect(calls.some((c) => c.cmd === 'account_safety_new_code')).toBe(false);
    const password = screen.getByLabelText(t.password);
    fireEvent.change(password, { target: { value: 'wrong one' } });
    fireEvent.submit(password.closest('form') as HTMLFormElement);
    expect(await screen.findByText(strings.accounts.launcherProblems.wrong_password)).toBeTruthy();
    fireEvent.change(password, { target: { value: 'right one' } });
    fireEvent.submit(password.closest('form') as HTMLFormElement);
    expect(await screen.findByText('ABCD-EFGH-JKLM-NPQR')).toBeTruthy();
    expect(
      calls.filter((c) => c.cmd === 'account_safety_new_code').map((c) => c.args.password),
    ).toEqual(['wrong one', 'right one']);
  });

  it('asks for one code however many times the form is sent', async () => {
    let answer: (code: string) => void = () => {};
    const calls = setup((cmd) => {
      if (cmd === 'account_safety') return empty;
      if (cmd === 'account_safety_new_code')
        return new Promise<string>((done) => {
          answer = done;
        });
      return null;
    });
    fireEvent.click(await screen.findByRole('button', { name: t.codeGet }));
    const password = screen.getByLabelText(t.password);
    fireEvent.change(password, { target: { value: 'right one' } });
    const form = password.closest('form') as HTMLFormElement;
    fireEvent.submit(form);
    fireEvent.submit(form);
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'account_safety_new_code')).toHaveLength(1);
    });
    expect(screen.getByRole<HTMLButtonElement>('button', { name: t.codeGet }).disabled).toBe(true);
    fireEvent.submit(form);
    answer('ABCD-EFGH-JKLM-NPQR');
    expect(await screen.findByText('ABCD-EFGH-JKLM-NPQR')).toBeTruthy();
    expect(calls.filter((c) => c.cmd === 'account_safety_new_code')).toHaveLength(1);
  });

  it('shows the shared confirm block when the email is not confirmed', async () => {
    const calls = setup((cmd) => {
      if (cmd === 'account_safety_new_code') return new Error('email_not_confirmed');
      if (cmd === 'launcher_account_recheck') return true;
      return empty;
    });
    fireEvent.click(await screen.findByRole('button', { name: t.codeGet }));
    fireEvent.change(screen.getByLabelText(t.password), { target: { value: 'right one' } });
    fireEvent.click(screen.getByRole('button', { name: t.codeGet }));
    expect(await screen.findByText(strings.confirmEmail.text)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: strings.accounts.launcherCheck }));
    await waitFor(() => {
      expect(screen.queryByText(strings.confirmEmail.text)).toBeNull();
    });
    expect(calls.some((c) => c.cmd === 'launcher_account_recheck')).toBe(true);
  });

  it('sends the grown-up’s address with the password', async () => {
    const calls = setup((cmd) =>
      cmd === 'account_safety_adult_email'
        ? { ...empty, adultEmail: { masked: 'm***@example.org', confirmed: false, leaves: null } }
        : empty,
    );
    const adultRow = (await screen.findByText(t.adult)).closest('li');
    if (adultRow === null) throw new Error('missing adult row');
    fireEvent.click(within(adultRow).getByRole('button', { name: t.adultAdd }));
    fireEvent.change(screen.getByLabelText(t.adultField), { target: { value: 'mum@example.org' } });
    fireEvent.change(screen.getByLabelText(t.password), { target: { value: 'secret pass' } });
    fireEvent.click(screen.getByRole('button', { name: t.adultSend }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'account_safety_adult_email')?.args).toEqual({
        email: 'mum@example.org',
        password: 'secret pass',
      });
    });
  });

  it('lists the devices and forgets another one, never this one', async () => {
    const calls = setup((cmd) =>
      cmd === 'account_safety_forget_device'
        ? { ...empty, devices: [here] }
        : { ...empty, devices: [here, phone] },
    );
    expect(await screen.findByText('Honor 200')).toBeTruthy();
    expect(screen.getByText(t.thisDevice)).toBeTruthy();
    // Only the other device has a menu.
    expect(screen.queryByRole('button', { name: t.more({ name: here.name }) })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: t.more({ name: 'Honor 200' }) }));
    fireEvent.click(await screen.findByRole('menuitem', { name: new RegExp(t.forget) }));
    await waitFor(() => {
      expect(screen.queryByText('Honor 200')).toBeNull();
    });
    expect(calls.find((c) => c.cmd === 'account_safety_forget_device')?.args).toEqual({
      id: 'dev-phone',
    });
  });
});

describe('RecoveryWatch', () => {
  it('asks "Is this you?" when a recovery waits, and stops it', async () => {
    const calls: { cmd: string; args: Record<string, unknown> }[] = [];
    const recovery = { id: 'rec-1', country: 'DE', device: 'Linux', ends: '2026-12-01T10:00:00Z' };
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
      return cmd === 'account_safety_stop_recovery' ? empty : { ...empty, recovery };
    });
    render(<RecoveryWatch account={account} />);
    expect(await screen.findByText(t.askTitle)).toBeTruthy();
    expect(screen.getByText('Linux')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: t.askStop }));
    expect(await screen.findByText(t.askStopped)).toBeTruthy();
    expect(calls.find((c) => c.cmd === 'account_safety_stop_recovery')?.args).toEqual({
      id: 'rec-1',
    });
  });

  it('asks nothing when signed out or nothing waits', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return empty;
    });
    const { rerender } = render(<RecoveryWatch account={{ ...account, id: null, nick: null }} />);
    expect(calls).toEqual([]);
    rerender(<RecoveryWatch account={account} />);
    await waitFor(() => {
      expect(calls).toEqual(['account_safety']);
    });
    expect(screen.queryByText(t.askTitle)).toBeNull();
  });
});

describe('account safety fixes', () => {
  it('takes back why a read failed once a later one works, and keeps why a change did', async () => {
    let offline = true;
    setup((cmd) => {
      if (cmd === 'account_safety') return offline ? new Error('no_network') : empty;
      if (cmd === 'account_safety_new_code') return new Error('wrong_password');
      return null;
    });
    const notice = strings.accounts.launcherProblems[accountProblem('no_network')];
    expect(await screen.findByText(notice)).toBeTruthy();
    offline = false;
    fireEvent.focus(window);
    fireEvent.click(await screen.findByRole('button', { name: t.codeGet }));
    expect(screen.queryByText(notice)).toBeNull();
    const password = screen.getByLabelText(t.password);
    fireEvent.change(password, { target: { value: 'wrong one' } });
    fireEvent.submit(password.closest('form') as HTMLFormElement);
    const wrong = await screen.findByText(strings.accounts.launcherProblems.wrong_password);
    fireEvent.focus(window);
    await act(async () => {
      await Promise.resolve();
    });
    expect(wrong).toBeInTheDocument();
  });

  it('asks the password before removing the grown-up, then removes them', async () => {
    const adult = { masked: 'm***@example.org', confirmed: true, leaves: null };
    const calls = setup((cmd) =>
      cmd === 'account_safety_remove_adult' ? empty : { ...empty, adultEmail: adult },
    );
    fireEvent.click(await screen.findByRole('button', { name: t.more({ name: t.adult }) }));
    fireEvent.click(await screen.findByRole('menuitem', { name: new RegExp(t.adultRemove) }));
    const password = await screen.findByLabelText(t.password);
    fireEvent.change(password, { target: { value: 'secret pass' } });
    fireEvent.submit(password.closest('form') as HTMLFormElement);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'account_safety_remove_adult')?.args).toEqual({
        password: 'secret pass',
      });
    });
  });

  it('never shows one account’s waiting recovery to the next account', async () => {
    const recovery = { id: 'rec-1', country: 'DE', device: 'Linux', ends: '2026-12-01T10:00:00Z' };
    let answer: (value: AccountSafetyView) => void = () => {};
    let first = true;
    mockIPC(() => {
      if (first) {
        first = false;
        return { ...empty, recovery };
      }
      // The next account's check is still on its way.
      return new Promise<AccountSafetyView>((resolve) => {
        answer = resolve;
      });
    });
    const { rerender } = render(<RecoveryWatch account={account} />);
    expect(await screen.findByText(t.askTitle)).toBeTruthy();
    rerender(<RecoveryWatch account={{ ...account, id: 'acc-2', nick: 'Alex' }} />);
    await waitFor(() => {
      expect(screen.queryByText(t.askTitle)).toBeNull();
    });
    answer(empty);
  });

  it('breaks a line written without spaces between its characters', async () => {
    const { wrapLines } = await import('./wrapLines');
    const measure = (text: string) => Array.from(text).length;
    expect(wrapLines(measure, 'one two three', 7)).toEqual(['one two', 'three']);
    const lines = wrapLines(measure, 'abcdefghijklmnop', 5);
    expect(lines).toEqual(['abcde', 'fghij', 'klmno', 'p']);
    expect(lines.every((line) => measure(line) <= 5)).toBe(true);
  });
});
