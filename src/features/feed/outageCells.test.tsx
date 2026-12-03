import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppSnapshot, Outage } from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { forgetHidden } from './hiddenOutages';
import { forgetSeenDown, useOutageCells } from './outageCells';

const since = (minutes: number) =>
  new Date(Math.floor((Date.now() - minutes * 60_000) / 1000) * 1000)
    .toISOString()
    .replace('.000Z', 'Z');

const microsoft: Outage = { service: 'microsoft', since: since(30) };
const files: Outage = { service: 'files', since: since(10) };

function backend(answers: unknown[]) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  let next = 0;
  mockIPC((cmd, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args });
    if (cmd === 'feed_outages') {
      const answer = answers[Math.min(next, answers.length - 1)];
      next += 1;
      return answer;
    }
    return null;
  });
  return calls;
}

function snapshotWith(alerts = true, signInFailed = false): AppSnapshot {
  const base = snapshotFixture();
  return {
    ...base,
    account: {
      ...base.account,
      loginError: signInFailed
        ? { code: 'NETWORK_ERROR', message: 'x', retryable: true, diagnosticId: 'd' }
        : null,
    },
    settings: { ...base.settings, feed: { ...base.settings.feed, alerts } },
  };
}

function Harness({
  snapshot,
  onOpenAccounts,
}: {
  snapshot: AppSnapshot;
  onOpenAccounts: () => void;
}) {
  return <div role="list">{useOutageCells(snapshot, 0, 0, { onOpenAccounts })}</div>;
}

function show(snapshot: AppSnapshot = snapshotWith()) {
  const onOpenAccounts = vi.fn();
  const view = render(<Harness snapshot={snapshot} onOpenAccounts={onOpenAccounts} />);
  return { onOpenAccounts, ...view };
}

describe('outage cards in the feed', () => {
  afterEach(() => {
    forgetHidden();
    forgetSeenDown();
  });

  it('says Microsoft sign-in is down, and that it works again after a check', async () => {
    const calls = backend([[microsoft], []]);
    const { onOpenAccounts } = show(snapshotWith(true, true));
    const card = await screen.findByRole('article', {
      name: 'Microsoft sign-in is down. It’s not you',
    });
    expect(
      within(card).getByText(/^You can’t sign in or change your skin for now\. · since /),
    ).toBeVisible();
    fireEvent.click(within(card).getByRole('button', { name: 'Check again' }));
    const back = await screen.findByRole('article', { name: 'Working again: Microsoft sign-in' });
    expect(screen.queryByRole('article', { name: /is down/ })).toBeNull();
    expect(calls.filter((c) => c.cmd === 'feed_outages').map((c) => c.args)).toEqual([
      { refresh: false },
      { refresh: true },
    ]);
    fireEvent.click(within(back).getByRole('button', { name: 'Sign in' }));
    expect(onOpenAccounts).toHaveBeenCalled();
  });

  it('lists several services in one card', async () => {
    backend([[microsoft, files]]);
    show();
    const card = await screen.findByRole('article', {
      name: 'Several services are down right now',
    });
    const rows = within(card).getAllByRole('listitem');
    expect(rows.map((row) => row.textContent.split(' · ')[0])).toEqual([
      'Microsoft sign-in',
      'Game files',
    ]);
  });

  it('shows Fenek account and updates/mirror outages and their recovery', async () => {
    const oauth: Outage = { service: 'oauth', since: since(15) };
    const updates: Outage = { service: 'updates', since: since(5) };
    backend([[oauth], [updates], []]);
    show();
    const oauthCard = await screen.findByRole('article', {
      name: 'Fenek account sign-in is down. It’s us, not you',
    });
    expect(
      within(oauthCard).getByText(
        /^You can’t sign in to your Fenek account right now\. Installed games still launch\. · since /,
      ),
    ).toBeVisible();
    fireEvent.click(within(oauthCard).getByRole('button', { name: 'Check again' }));
    const updatesCard = await screen.findByRole('article', {
      name: 'Launcher updates and download mirror are down. It’s us, not you',
    });
    expect(updatesCard).toBeVisible();
    expect(
      await screen.findByRole('article', { name: 'Working again: Fenek account' }),
    ).toBeVisible();
    fireEvent.click(within(updatesCard).getByRole('button', { name: 'Check again' }));
    expect(
      await screen.findByRole('article', {
        name: 'Working again: Fenek account, Updates and mirror',
      }),
    ).toBeVisible();
  });

  it('hides an outage until it ends, not the next one', async () => {
    backend([[files]]);
    const first = show();
    const card = await screen.findByRole('article', {
      name: 'Mojang’s game file servers aren’t responding',
    });
    fireEvent.click(within(card).getByRole('button', { name: /More:/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Hide' }));
    await waitFor(() => {
      expect(screen.queryByRole('article')).toBeNull();
    });
    first.unmount();

    backend([[files]]);
    const again = show();
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(screen.queryByRole('article')).toBeNull();
    again.unmount();

    backend([[{ service: 'files', since: since(1) }]]);
    show();
    expect(
      await screen.findByRole('article', { name: 'Mojang’s game file servers aren’t responding' }),
    ).toBeVisible();
  });

  it('says once, on the next look, that a service came back', async () => {
    backend([[microsoft]]);
    const first = show();
    await screen.findByRole('article', { name: 'Microsoft sign-in is down. It’s not you' });
    first.unmount();

    backend([[]]);
    const next = show();
    const back = await screen.findByRole('article', { name: 'Working again: Microsoft sign-in' });
    // The sign-in did not fail here: nothing to sign in again to.
    expect(within(back).queryByRole('button', { name: 'Sign in' })).toBeNull();
    next.unmount();

    backend([[]]);
    show();
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(screen.queryByRole('article')).toBeNull();
  });

  it('asks nothing when off, and shows nothing for junk', async () => {
    const calls = backend([[microsoft]]);
    const off = show(snapshotWith(false));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(calls).toEqual([]);
    expect(screen.queryByRole('article')).toBeNull();
    off.unmount();

    backend([
      [{ service: 'printer', since: since(5) }, 'skins', { service: 'mods', since: 'soon' }, null],
    ]);
    show();
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(screen.queryByRole('article')).toBeNull();
  });
});
