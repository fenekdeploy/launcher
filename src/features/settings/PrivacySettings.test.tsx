import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { SettingsView, StatsSent } from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { PrivacySettings } from './PrivacySettings';
import { StatsNotice } from './StatsNotice';

type Call = { cmd: string; args: Record<string, unknown> };

function mock(answers: Record<string, (args: Record<string, unknown>) => unknown>) {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    const answer = answers[cmd];
    return answer === undefined ? null : answer(given);
  });
  return calls;
}

function patches(calls: Call[]): unknown[] {
  return calls
    .filter((c) => c.cmd === 'set_app_settings')
    .map((c) => (c.args.request as { payload: unknown }).payload);
}

const base = snapshotFixture().settings;

const ping = {
  schema: 1,
  day: '2026-10-22',
  first: ['day'],
  cohort: '2026-W43',
  launcher: '1.4.0',
  os: 'windows',
  ui: 'ru',
};

const nothingSent: StatsSent = {
  ping: null,
  counts: null,
  next: null,
  waiting: 0,
  usage: null,
  newcomer: null,
  today: null,
};

describe('PrivacySettings', () => {
  it('turns relay-only worlds on, off by default, with what the relay sees in "?"', async () => {
    const calls = mock({ get_app_snapshot: () => snapshotFixture() });
    render(<PrivacySettings settings={base} />);
    expect(screen.getByRole('heading', { name: 'Worlds with friends' })).toBeVisible();
    const box = screen.getByRole('switch', { name: 'Only connect through the relay' });
    expect(box).not.toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Help: Only connect through the relay' }));
    expect(screen.getByRole('tooltip')).toHaveTextContent(/sees both computers' addresses/);
    fireEvent.click(box);
    await waitFor(() => {
      expect(patches(calls)).toContainEqual({ worldsRelayOnly: true });
    });
  });

  it('shows the game in Discord, and the name and server only when chosen', async () => {
    const calls = mock({ get_app_snapshot: () => snapshotFixture() });
    const { rerender } = render(<PrivacySettings settings={base} />);
    expect(screen.getByRole('heading', { name: 'Discord status' })).toBeVisible();
    const on = screen.getByRole('switch', { name: 'Show the game in Discord' });
    expect(on).toBeChecked();
    const name = screen.getByRole('switch', { name: 'Show the installation’s name' });
    const server = screen.getByRole('switch', { name: 'Show the server' });
    expect(name).not.toBeChecked();
    expect(server).not.toBeChecked();
    fireEvent.click(server);
    await waitFor(() => {
      expect(patches(calls)).toEqual([{ discordServer: true }]);
    });
    fireEvent.click(on);
    await waitFor(() => {
      expect(patches(calls)).toEqual([{ discordServer: true }, { discordPresence: false }]);
    });
    rerender(<PrivacySettings settings={{ ...base, discordPresence: false }} />);
    expect(screen.getByRole('switch', { name: 'Show the server' })).toBeDisabled();
    expect(screen.getByRole('switch', { name: 'Show your latest advancement' })).toBeDisabled();
  });

  it('shows the last advancement in Discord only when chosen', async () => {
    const calls = mock({});
    render(<PrivacySettings settings={base} />);
    const last = screen.getByRole('switch', { name: 'Show your latest advancement' });
    expect(last).not.toBeChecked();
    fireEvent.click(last);
    await waitFor(() => {
      expect(patches(calls)).toEqual([{ discordAdvancement: true }]);
    });
  });

  it('has no Discord section in a build without the Discord application', () => {
    mock({});
    render(<PrivacySettings settings={{ ...base, discordAvailable: false }} />);
    expect(screen.queryByRole('heading', { name: 'Discord status' })).toBeNull();
  });

  it('turns the statistics off and makes a new install ID', async () => {
    const calls = mock({ get_app_snapshot: () => snapshotFixture() });
    const { rerender } = render(<PrivacySettings settings={base} />);
    expect(screen.getByText('Appears with your first report')).toBeVisible();
    expect(screen.getByRole('heading', { name: 'Crash reports' })).toBeVisible();
    const toggle = screen.getByRole('switch', { name: /Anonymous statistics/ });
    // On unless the player turned it off.
    expect(toggle).toBeChecked();
    // Why it is counted is read with it, as its description.
    expect(toggle).toHaveAccessibleName('Anonymous statistics');
    expect(toggle).toHaveAccessibleDescription('Helps us find crashes and decide what to improve.');
    // What is counted, beside what is never taken, in short lines.
    const counted = screen.getByRole('heading', { name: 'We count' }).parentElement as HTMLElement;
    expect(within(counted).getAllByRole('listitem')).toHaveLength(7);
    const never = screen.getByRole('heading', { name: 'We never collect' })
      .parentElement as HTMLElement;
    expect(within(never).getByText('Your IP address (we only see the country)')).toBeVisible();
    expect(within(never).getByText('Your nick, account or any ID')).toBeVisible();
    expect(screen.getByText(/We only send daily totals\. Turning/)).toBeVisible();
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(patches(calls)).toEqual([{ stats: false, statsNoticeSeen: true }]);
    });
    rerender(
      <PrivacySettings
        settings={{ ...base, stats: false, installId: '9b2f1c3e-0000-4000-8000-000000000001' }}
      />,
    );
    expect(screen.getByRole('switch', { name: /Anonymous statistics/ })).not.toBeChecked();
    expect(screen.getByText('9b2f1c3e-0000-4000-8000-000000000001')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Make a new ID' }));
    await waitFor(() => {
      expect(patches(calls)[1]).toEqual({ newInstallId: true });
    });
  });

  it('keeps the switch and its focus while the change is saved', async () => {
    let answer: (value: unknown) => void = () => undefined;
    const calls = mock({
      set_app_settings: () =>
        new Promise((done) => {
          answer = done;
        }),
    });
    render(<PrivacySettings settings={base} />);
    const toggle = screen.getByRole('switch', { name: /Anonymous statistics/ });
    toggle.focus();
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-disabled', 'true');
    expect(toggle).toBeEnabled();
    expect(toggle).toHaveFocus();
    fireEvent.click(toggle);
    expect(patches(calls)).toEqual([{ stats: false, statsNoticeSeen: true }]);
    answer({ ...base, stats: false });
    await waitFor(() => {
      expect(toggle).not.toHaveAttribute('aria-disabled');
    });
  });

  it('shows what is sent word for word, as text', async () => {
    const sent: StatsSent = {
      ping: { ...ping, launcher: '<img src=x onerror=alert(1)>' },
      counts: { schema: 1, day: '2026-10-22', ads: { '7': { shown: 3 } } },
      next: null,
      waiting: 2,
      usage: {
        schema: 1,
        day: '2026-10-22',
        usage: { runs: { '1.21.4/fabric': { started: 2 } }, errors: { 'install/DISK_FULL': 1 } },
      },
      newcomer: { schema: 1, newcomer: { cohort: '2026-W43', steps: ['welcome', 'install'] } },
      today: { files: { origin: 120, mirror: 4 } },
    };
    const calls = mock({ stats_sent: () => sent });
    render(<PrivacySettings settings={base} />);
    const button = screen.getByRole('button', { name: 'What we send' });
    expect(button).toHaveAttribute('aria-expanded', 'false');
    expect(calls.some((c) => c.cmd === 'stats_sent')).toBe(false);
    fireEvent.click(button);
    expect(button).toHaveAttribute('aria-expanded', 'true');
    const daily = await screen.findByText('Last daily packet');
    const packet = within(daily.parentElement as HTMLElement).getByText(/"cohort": "2026-W43"/);
    expect(packet.tagName).toBe('PRE');
    expect(packet.textContent).toContain('"launcher": "<img src=x onerror=alert(1)>"');
    expect(document.querySelector('img[src="x"]')).toBeNull();
    expect(screen.getByText('Last ad counts')).toBeVisible();
    const usage = screen.getByText('Last launcher usage counts');
    expect(
      within(usage.parentElement as HTMLElement).getByText(/install\/DISK_FULL/),
    ).toBeVisible();
    const steps = screen.getByText('Last first-steps counts');
    expect(within(steps.parentElement as HTMLElement).getByText(/"welcome"/)).toBeVisible();
    const today = screen.getByText('Counted today, sending within an hour');
    expect(within(today.parentElement as HTMLElement).getByText(/"mirror": 4/)).toBeVisible();
    expect(screen.queryByText('Sending next')).toBeNull();
    expect(screen.getByText('2 packets are waiting to be sent.')).toBeVisible();
    fireEvent.click(button);
    expect(screen.queryByText('Last daily packet')).toBeNull();
  });

  it("shows today's count before it goes, and nothing once turned off", async () => {
    let on = true;
    const calls = mock({
      stats_sent: () => (on ? { ...nothingSent, next: ping } : nothingSent),
      set_app_settings: () => {
        on = false;
        return { ...base, stats: false };
      },
    });
    const { rerender } = render(<PrivacySettings settings={base} />);
    fireEvent.click(screen.getByRole('button', { name: 'What we send' }));
    expect(await screen.findByText('Sending next')).toBeVisible();
    expect(screen.queryByText('Nothing has been sent yet.')).toBeNull();
    fireEvent.click(screen.getByRole('switch', { name: /Anonymous statistics/ }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'stats_sent')).toHaveLength(2);
    });
    rerender(<PrivacySettings settings={{ ...base, stats: false }} />);
    expect(await screen.findByText('Statistics are off, so nothing is sent.')).toBeVisible();
    expect(screen.queryByText('Sending next')).toBeNull();
  });

  it('says when nothing has been sent yet, and when the list cannot be read', async () => {
    let fail = false;
    mock({
      stats_sent: () => {
        if (fail) {
          // The Rust core rejects with a plain error envelope, not an Error instance.
          // eslint-disable-next-line @typescript-eslint/only-throw-error
          throw {
            code: 'STORAGE_ERROR',
            message: 'The statistics could not be read.',
            retryable: false,
            diagnosticId: 'diag-1',
          };
        }
        return nothingSent;
      },
    });
    render(<PrivacySettings settings={base} />);
    const button = screen.getByRole('button', { name: 'What we send' });
    fireEvent.click(button);
    expect(await screen.findByText('Nothing has been sent yet.')).toBeVisible();
    fireEvent.click(button);
    fail = true;
    fireEvent.click(button);
    expect(await screen.findByText(/could not be read/)).toBeVisible();
  });
});

describe('StatsNotice', () => {
  const unseen: SettingsView = { ...base, stats: true, statsNoticeSeen: false };

  it('says what the statistics are until Got it, and is not shown again', async () => {
    const calls = mock({});
    const onSettings = vi.fn();
    const { rerender } = render(<StatsNotice settings={unseen} onSettings={onSettings} />);
    expect(
      screen.getByText(
        'The launcher sends anonymous statistics with no ID: versions, system, country, what’s launched and how it ends, installs, updates, tabs, mods, shared worlds and calls, the server catalog, skins, themes, the feed, launcher speed, error codes and ad impressions.',
      ),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    expect(screen.queryByRole('button', { name: 'Got it' })).toBeNull();
    await waitFor(() => {
      expect(patches(calls)).toEqual([{ statsNoticeSeen: true }]);
    });
    expect(onSettings).not.toHaveBeenCalled();
    rerender(
      <StatsNotice settings={{ ...unseen, statsNoticeSeen: true }} onSettings={onSettings} />,
    );
    expect(screen.queryByRole('button', { name: 'Got it' })).toBeNull();
  });

  it('opens the privacy settings', async () => {
    const calls = mock({});
    const onSettings = vi.fn();
    render(<StatsNotice settings={unseen} onSettings={onSettings} />);
    const button = screen.getByRole('button', { name: 'Privacy settings' });
    expect(button).toHaveTextContent('Settings');
    fireEvent.click(button);
    expect(onSettings).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('button', { name: 'Privacy settings' })).toBeNull();
    await waitFor(() => {
      expect(patches(calls)).toEqual([{ statsNoticeSeen: true }]);
    });
  });

  it('is not shown when read, turned off, or when nothing can be saved', () => {
    mock({});
    for (const settings of [
      { ...unseen, statsNoticeSeen: true },
      { ...unseen, stats: false },
      { ...unseen, writable: false },
    ]) {
      const { unmount } = render(<StatsNotice settings={settings} onSettings={() => undefined} />);
      expect(screen.queryByRole('button', { name: 'Got it' })).toBeNull();
      unmount();
    }
  });
});
