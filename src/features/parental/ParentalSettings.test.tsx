import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { PARENTAL_OFF, type ParentalView } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { ParentalSettings } from './ParentalSettings';
import { minutesText, recoveryReady } from './time';

const t = strings.parental;

type Calls = { cmd: string; args: unknown }[];

function listen(answers: Record<string, unknown>): Calls {
  const calls: Calls = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    return answers[cmd];
  });
  return calls;
}

const locked: ParentalView = {
  ...PARENTAL_OFF,
  on: true,
  rules: {
    weekdayMinutes: 120,
    weekendMinutes: 180,
    bedtime: null,
    safeChat: true,
    playersMods: 'friends',
  },
  todayMinutes: 80,
};

function payload(calls: Calls, cmd: string): unknown {
  const call = calls.find((c) => c.cmd === cmd);
  return (call?.args as { request: { payload: unknown } } | undefined)?.request.payload;
}

describe('ParentalSettings', () => {
  it('sets the first PIN typed twice and shows the recovery code once', async () => {
    const calls = listen({ parental_set_pin: { code: 'K7QM-4TZP-9WXR-2HDF' } });
    render(<ParentalSettings view={PARENTAL_OFF} familyLink={() => undefined} />);
    fireEvent.click(screen.getByRole('button', { name: t.setPin }));
    fireEvent.change(screen.getByLabelText(t.pinNew), { target: { value: '48a26' } });
    fireEvent.change(screen.getByLabelText(t.pinAgain), { target: { value: '4826' } });
    fireEvent.click(screen.getByRole('button', { name: t.next }));
    // Letters never reach the field: 4826 both times.
    await waitFor(() => {
      expect(payload(calls, 'parental_set_pin')).toEqual({ proof: '', pin: '4826' });
    });
    expect(await screen.findByText('K7QM-4TZP-9WXR-2HDF')).toBeTruthy();
  });

  it('refuses two different PINs before asking the core', () => {
    const calls = listen({});
    render(<ParentalSettings view={PARENTAL_OFF} familyLink={() => undefined} />);
    fireEvent.click(screen.getByRole('button', { name: t.setPin }));
    fireEvent.change(screen.getByLabelText(t.pinNew), { target: { value: '4826' } });
    fireEvent.change(screen.getByLabelText(t.pinAgain), { target: { value: '4827' } });
    fireEvent.click(screen.getByRole('button', { name: t.next }));
    expect(screen.getByText(t.mismatch)).toBeTruthy();
    expect(calls.some((c) => c.cmd === 'parental_set_pin')).toBe(false);
  });

  it('shows what applies today while locked and counts down wrong PINs', async () => {
    listen({ parental_unlock: { ok: false, triesLeft: 3, view: locked } });
    render(<ParentalSettings view={locked} familyLink={() => undefined} />);
    // Weekdays allow 2 h, the weekend 3 h.
    const weekend = [0, 6].includes(new Date().getDay());
    const limit = minutesText(weekend ? 180 : 120);
    expect(screen.getByText(t.todayOf({ used: minutesText(80), limit }))).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: t.change }));
    fireEvent.change(screen.getByLabelText(t.pin), { target: { value: '0000' } });
    fireEvent.click(screen.getByRole('button', { name: t.done }));
    expect(await screen.findByText(t.wrong({ left: 3 }))).toBeTruthy();
  });

  it('sets a new PIN with the recovery code when the PIN is forgotten', async () => {
    const calls = listen({ parental_set_pin: { code: 'AAAA-CCCC-DDDD-EEEE' } });
    render(<ParentalSettings view={locked} familyLink={() => undefined} />);
    fireEvent.click(screen.getByRole('button', { name: t.change }));
    fireEvent.click(screen.getByRole('button', { name: t.forgot }));
    fireEvent.change(screen.getByRole('textbox', { name: t.recoveryEnter }), {
      target: { value: 'k7qm-4tzp-9wxr-2hdf' },
    });
    fireEvent.click(screen.getByRole('button', { name: t.next }));
    fireEvent.change(screen.getByLabelText(t.pinNew), { target: { value: '1111' } });
    fireEvent.change(screen.getByLabelText(t.pinAgain), { target: { value: '1111' } });
    fireEvent.click(screen.getByRole('button', { name: t.next }));
    await waitFor(() => {
      expect(payload(calls, 'parental_set_pin')).toEqual({
        proof: 'K7QM-4TZP-9WXR-2HDF',
        pin: '1111',
      });
    });
  });

  it('starts the new PIN empty after a wrong PIN and a recovery code', async () => {
    listen({ parental_unlock: { ok: false, triesLeft: 3, view: locked } });
    render(<ParentalSettings view={locked} familyLink={() => undefined} />);
    fireEvent.click(screen.getByRole('button', { name: t.change }));
    fireEvent.change(screen.getByLabelText(t.pin), { target: { value: '0000' } });
    fireEvent.click(screen.getByRole('button', { name: t.done }));
    expect(await screen.findByText(t.wrong({ left: 3 }))).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: t.forgot }));
    fireEvent.change(screen.getByRole('textbox', { name: t.recoveryEnter }), {
      target: { value: 'k7qm-4tzp-9wxr-2hdf' },
    });
    fireEvent.click(screen.getByRole('button', { name: t.next }));
    expect(screen.getByLabelText<HTMLInputElement>(t.pinNew).value).toBe('');
    expect(screen.getByLabelText<HTMLInputElement>(t.pinAgain).value).toBe('');
  });

  it('turns the control off from the open rules', async () => {
    const open = { ...locked, unlockedUntil: new Date(Date.now() + 600_000).toISOString() };
    const calls = listen({ parental_off: { ok: true, triesLeft: 5, view: PARENTAL_OFF } });
    render(<ParentalSettings view={open} familyLink={() => undefined} />);
    fireEvent.click(screen.getByRole('button', { name: t.turnOff }));
    await waitFor(() => {
      expect(payload(calls, 'parental_off')).toEqual({ pin: '' });
    });
  });
});

describe('recoveryReady', () => {
  it('wants all sixteen letters and digits', () => {
    expect(recoveryReady('K7QM-4TZP-9WXR-2HDF')).toBe(true);
    expect(recoveryReady('K7QM 4TZP 9WXR 2HDF')).toBe(true);
    expect(recoveryReady('K7QM-4TZP-9WXR')).toBe(false);
    expect(recoveryReady('')).toBe(false);
  });
});
