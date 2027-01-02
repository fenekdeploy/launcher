import { strings } from '../../lib/strings';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { NickProblem, NickView } from '../../lib/contracts';
import { NickDialog } from './NickDialog';

const fresh: NickView = {
  profileId: null,
  current: null,
  changeAllowed: true,
  nextChange: null,
  earlier: [],
};

type Args = Record<string, unknown> & { name?: string };

function setup(answers: Record<string, unknown>, profileId: string | null = null) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    if (!(cmd in answers)) return null;
    const answer = answers[cmd];
    const value = typeof answer === 'function' ? (answer as (a: Args) => unknown)(given) : answer;
    // The core rejects with the problem word alone.
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    if (value instanceof Error) throw value.message;
    return value;
  });
  let closed = 0;
  render(
    <NickDialog
      profileId={profileId}
      onClose={() => {
        closed += 1;
      }}
    />,
  );
  return { calls, closed: () => closed };
}

const field = () => screen.getByLabelText('Nick in Minecraft');
const make = () => screen.getByRole('button', { name: 'Create' });

describe('NickDialog', () => {
  it('asks Minecraft once typing rests and makes only a free nick', async () => {
    const { calls, closed } = setup({
      nick_view: fresh,
      nick_check: ({ name }: Args) => ({ name, status: 'available', personal: false }),
      nick_create: { ...fresh, profileId: 'p1', current: 'SwiftFox' },
    });
    await screen.findByRole('dialog', { name: 'Choose a nick' });
    await screen.findByLabelText('Nick in Minecraft');
    expect(make()).toBeDisabled();
    fireEvent.change(field(), { target: { value: 'SwiftFox' } });
    expect(await screen.findByText('Available', {}, { timeout: 2000 })).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'nick_check')).toHaveLength(1);
    expect(make()).toBeEnabled();
    fireEvent.click(make());
    fireEvent.click(make());
    await waitFor(() => {
      expect(closed()).toBe(1);
    });
    const made = calls.filter((c) => c.cmd === 'nick_create');
    expect(made).toHaveLength(1);
    expect(made[0]?.args).toEqual({ name: 'SwiftFox', suggested: false });
  });

  it('keeps other alphabets, spaces and markup out of the field and does not ask for a short nick', async () => {
    const { calls } = setup({ nick_view: fresh });
    await screen.findByLabelText('Nick in Minecraft');
    fireEvent.change(field(), { target: { value: 'Ник <b>a b' } });
    expect(field()).toHaveValue('bab');
    fireEvent.change(field(), { target: { value: 'ab' } });
    expect(screen.getByText('3–16 characters: English letters, numbers and _')).toBeVisible();
    await act(() => new Promise((done) => setTimeout(done, 700)));
    expect(calls.filter((c) => c.cmd === 'nick_check')).toHaveLength(0);
    fireEvent.change(field(), { target: { value: 'a'.repeat(40) } });
    expect(field()).toHaveValue('a'.repeat(16));
  });

  it('greys "Create" for a taken nick and hints softly at a real name', async () => {
    setup({
      nick_view: fresh,
      nick_check: ({ name }: Args) => ({
        name,
        status: name === 'Steve' ? 'taken' : 'available',
        personal: name === 'Masha2014',
      }),
    });
    await screen.findByLabelText('Nick in Minecraft');
    fireEvent.change(field(), { target: { value: 'Steve' } });
    expect(await screen.findByText('Already taken', {}, { timeout: 2000 })).toBeVisible();
    expect(make()).toBeDisabled();
    fireEvent.change(field(), { target: { value: 'Masha2014' } });
    expect(await screen.findByText('Available', {}, { timeout: 2000 })).toBeVisible();
    expect(screen.getByText('Don’t use your real name or age')).toBeVisible();
    expect(make()).toBeEnabled();
  });

  it('puts a suggested nick in the field and sends it as suggested', async () => {
    const { calls } = setup({
      nick_view: fresh,
      nick_suggest: ['SwiftFox', 'MossyOtter_12', 'Comet42'],
      nick_create: { ...fresh, profileId: 'p1', current: 'Comet42' },
    });
    await screen.findByLabelText('Nick in Minecraft');
    fireEvent.click(screen.getByRole('button', { name: 'Suggest' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Comet42' }));
    expect(field()).toHaveValue('Comet42');
    expect(screen.getByText('Available')).toBeVisible();
    fireEvent.click(make());
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'nick_create')).toHaveLength(1);
    });
    expect(calls.find((c) => c.cmd === 'nick_create')?.args).toEqual({
      name: 'Comet42',
      suggested: true,
    });
    expect(calls.filter((c) => c.cmd === 'nick_check')).toHaveLength(0);
  });

  it('says when a nick was taken meanwhile and waits for another', async () => {
    setup({
      nick_view: fresh,
      nick_check: ({ name }: Args) => ({ name, status: 'available', personal: false }),
      nick_create: new Error('taken'),
    });
    await screen.findByLabelText('Nick in Minecraft');
    fireEvent.change(field(), { target: { value: 'SwiftFox' } });
    await screen.findByText('Available', {}, { timeout: 2000 });
    fireEvent.click(make());
    expect(
      await screen.findByText('Someone just took this nick. Choose another one.'),
    ).toBeVisible();
    expect(screen.getByText('Already taken')).toBeVisible();
    expect(make()).toBeDisabled();
  });

  it('changes a saved nick and offers the earlier ones', async () => {
    const { calls } = setup(
      {
        nick_view: {
          profileId: 'p1',
          current: 'OldFox',
          changeAllowed: true,
          nextChange: null,
          earlier: ['FirstFox'],
        },
        nick_check: ({ name }: Args) => ({ name, status: 'available', personal: false }),
        nick_change: { ...fresh, profileId: 'p1', current: 'FirstFox' },
      },
      'p1',
    );
    await screen.findByRole('dialog', { name: 'Change nick' });
    await screen.findByText('Current: OldFox');
    expect(screen.getByText('Current: OldFox')).toBeVisible();
    expect(screen.getByText('Friends and servers will see the new nick.')).toBeVisible();
    fireEvent.change(field(), { target: { value: 'oldfox' } });
    expect(screen.getByText('That’s already your nick')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'FirstFox' }));
    await screen.findByText('Available', {}, { timeout: 2000 });
    fireEvent.click(screen.getByRole('button', { name: 'Change' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'nick_change')?.args).toEqual({
        profileId: 'p1',
        name: 'FirstFox',
        suggested: false,
      });
    });
  });

  it('shows the date of the next change and no field while a change is not allowed', async () => {
    setup(
      {
        nick_view: {
          profileId: 'p1',
          current: 'OldFox',
          changeAllowed: false,
          nextChange: '2026-12-10T10:00:00Z',
          earlier: ['FirstFox'],
        },
      },
      'p1',
    );
    await screen.findByText(/You can change it again on/);
    expect(screen.queryByLabelText('Nick in Minecraft')).toBeNull();
    expect(screen.getByText(/FirstFox/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Close' })).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Change' })).toBeNull();
  });

  it('says what went wrong when Minecraft cannot be reached, and tries again', async () => {
    let tries = 0;
    setup({
      nick_view: () => {
        tries += 1;
        return tries === 1 ? new Error('network') : fresh;
      },
    });
    expect(
      await screen.findByText(
        'Can’t reach Minecraft services. Check your connection and try again.',
      ),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByLabelText('Nick in Minecraft')).toBeVisible();
  });
});

describe('every refusal of a nick', () => {
  it('says each in its own words', async () => {
    let refusal: NickProblem = 'network';
    setup({
      nick_view: fresh,
      nick_check: ({ name }: Args) => ({ name, status: 'available', personal: false }),
      nick_create: () => new Error(refusal),
    });
    const words = strings.accounts.nick.problems;
    await screen.findByLabelText('Nick in Minecraft');
    let n = 0;
    for (const problem of [
      'no_account',
      'sign_in',
      'network',
      'rate_limited',
      'too_soon',
      'refused',
      'server',
      'not_allowed',
    ] as const) {
      refusal = problem;
      n += 1;
      fireEvent.change(field(), { target: { value: `SwiftFox${String(n)}` } });
      await waitFor(
        () => {
          expect(make()).toBeEnabled();
        },
        { timeout: 3000 },
      );
      fireEvent.click(make());
      expect((await screen.findAllByText(words[problem]))[0]).toBeVisible();
    }
  }, 20_000);
});
