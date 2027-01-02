import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { strings } from '../../lib/strings';
import { LauncherAccountId } from './accountId';
import { ConfirmEmail } from './ConfirmEmail';

const c = strings.confirmEmail;
const a = strings.accounts;
const ADDRESS = { email: 'steve@exmaple.test', bounced: false, full: false, late: false };

function setup(answers: Record<string, unknown> = {}, props: { whole?: boolean } = {}) {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    const given = cmd in answers ? answers[cmd] : cmd === 'launcher_account_email' ? ADDRESS : null;
    // The core rejects with the problem word alone.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (given instanceof Error) throw given.message;
    return given;
  });
  const onConfirmed = vi.fn();
  render(<ConfirmEmail onConfirmed={onConfirmed} {...props} />);
  return { calls, onConfirmed };
}

const button = (name: string) => screen.getByRole('button', { name });

describe('ConfirmEmail', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('shows the address and changes it in place', async () => {
    setup({ launcher_account_set_email: null }, { whole: true });
    expect(await screen.findByText(ADDRESS.email)).toBeVisible();
    expect(screen.getByRole('heading', { name: c.title })).toBeVisible();
    fireEvent.click(button(c.change));
    fireEvent.change(screen.getByLabelText(a.launcherEmailNew), {
      target: { value: 'steve@example.test' },
    });
    fireEvent.click(button(a.launcherEmailSave));
    expect(await screen.findByText(c.changed)).toBeVisible();
    expect(screen.getByText('steve@example.test')).toBeVisible();
    expect(button(c.sent)).toHaveAttribute('aria-disabled', 'true');
  });

  it('puts what a press gave in place of the hint', async () => {
    const { onConfirmed } = setup({ launcher_account_recheck: false });
    expect(screen.getByRole('status')).toHaveTextContent(c.how);
    fireEvent.click(button(a.launcherCheck));
    expect(button(a.launcherChecking)).toHaveAttribute('aria-disabled', 'true');
    await waitFor(() => {
      expect(screen.getByRole('status')).toHaveTextContent(c.notYet);
    });
    expect(screen.queryByText(c.how)).toBeNull();
    expect(onConfirmed).not.toHaveBeenCalled();
  });

  it('goes on once the email is confirmed, and says when the check failed', async () => {
    const answers: Record<string, unknown> = { launcher_account_recheck: new Error('network') };
    const { onConfirmed } = setup(answers);
    fireEvent.click(button(a.launcherCheck));
    expect(await screen.findByText(a.launcherProblems.network)).toBeVisible();
    answers.launcher_account_recheck = true;
    fireEvent.click(button(a.launcherCheck));
    await waitFor(() => {
      expect(onConfirmed).toHaveBeenCalledTimes(1);
    });
  });

  it('sends the letter again once a minute', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const { calls } = setup();
    const asked = () => calls.filter((cmd) => cmd.endsWith('resend_confirmation')).length;
    fireEvent.click(button(c.again));
    fireEvent.click(button(c.sending));
    // The answer comes without a timer.
    await act(async () => {
      for (let n = 0; n < 10; n += 1) await Promise.resolve();
    });
    expect(screen.getByText(c.resent)).toBeVisible();
    fireEvent.click(button(c.sent));
    expect(asked()).toBe(1);
    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    fireEvent.click(button(c.again));
    expect(asked()).toBe(2);
  });

  it('asks to fix an address whose letter came back, also when it does meanwhile', async () => {
    setup({ launcher_account_resend_confirmation: 'email_no_mail' });
    await screen.findByText(ADDRESS.email);
    fireEvent.click(button(c.again));
    expect(await screen.findByText(c.bounced)).toBeVisible();
    expect(screen.queryByRole('button', { name: a.launcherCheck })).toBeNull();
    fireEvent.click(button(a.launcherFixEmail));
    expect(screen.getByRole('dialog', { name: a.launcherFixEmailTitle })).toBeVisible();
  });

  it('says that letters are slow, and offers no other one', async () => {
    setup({
      launcher_account_email: { ...ADDRESS, late: true },
      launcher_account_recheck: false,
    });
    expect(await screen.findByText(c.late)).toBeVisible();
    expect(screen.queryByRole('button', { name: c.again })).toBeNull();
    fireEvent.click(button(a.launcherCheck));
    expect(await screen.findByText(c.notYetLate)).toBeVisible();
  });

  it('puts the address right when a letter came back and the address could not be read', async () => {
    setup({
      launcher_account_email: new Error('network'),
      launcher_account_resend_confirmation: 'email_no_mail',
    });
    fireEvent.click(button(c.again));
    expect(await screen.findByText(c.bounced)).toBeVisible();
    expect(button(a.launcherFixEmail)).toBeVisible();
    expect(screen.queryByRole('button', { name: c.again })).toBeNull();
  });

  it('forgets one account’s address once another signs in', async () => {
    let read: unknown = { ...ADDRESS, bounced: true };
    mockIPC((cmd) => (cmd === 'launcher_account_email' ? read : null));
    const shown = (id: string) => (
      <LauncherAccountId value={id}>
        <ConfirmEmail />
      </LauncherAccountId>
    );
    const { rerender } = render(shown('a'));
    expect(await screen.findByText(ADDRESS.email)).toBeVisible();
    read = null;
    rerender(shown('b'));
    expect(screen.queryByText(ADDRESS.email)).toBeNull();
    expect(await screen.findByText(c.how)).toBeVisible();
  });

  it('says the mailbox is full', async () => {
    setup({ launcher_account_email: { ...ADDRESS, full: true } });
    expect(await screen.findByText(c.full)).toBeVisible();
    expect(button(c.again)).toBeVisible();
  });
});
