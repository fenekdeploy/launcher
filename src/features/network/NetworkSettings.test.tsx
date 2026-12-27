import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { SettingsView, TrafficSummary } from '../../lib/contracts';
import { SaveGroup } from '../../components/SaveGroup';
import { snapshotFixture } from '../../test/fixtures';
import { NetworkSettings } from './NetworkSettings';

const MIB = 1024 * 1024;
const traffic: TrafficSummary = {
  month: '2026-10',
  thisMonth: { game: 600 * MIB, java: 50 * MIB, loaders: 10 * MIB, metadata: 2 * MIB, mods: 0 },
  earlier: [{ month: '2026-09', bytes: 2048 * MIB }],
};

function setup(settings: Partial<SettingsView> = {}) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'get_traffic') return traffic;
    if (cmd === 'reset_traffic')
      return {
        ...traffic,
        thisMonth: { game: 0, java: 0, loaders: 0, metadata: 0, mods: 0 },
        earlier: [],
      };
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    if (cmd === 'settings_defaults') return snapshotFixture().settings;
    return null;
  });
  const base = snapshotFixture();
  // The limits save with the section's bar.
  render(
    <SaveGroup>
      <NetworkSettings snapshot={{ ...base, settings: { ...base.settings, ...settings } }} />
    </SaveGroup>,
  );
  return calls;
}

const named = (cmd: string, calls: { cmd: string; args: unknown }[]) =>
  calls.filter((c) => c.cmd === cmd);

describe('NetworkSettings', () => {
  it('shows this month against the limit, by source, and earlier months', async () => {
    setup({ metered: true, monthlyLimitMib: 1024 });
    expect(await screen.findByText('662.0 MiB of 1.0 GiB downloaded this month')).toBeVisible();
    expect(screen.getByRole('progressbar', { name: 'Data this month' })).toHaveAttribute(
      'max',
      String(1024 * MIB),
    );
    const row = (name: string) => screen.getByText(name).closest('li') as HTMLElement;
    expect(row('Game files and Java from Mojang')).toHaveTextContent('600.0 MiB');
    expect(row('Java from Adoptium')).toHaveTextContent('50.0 MiB');
    // The sources in the board's order; each bar is its share of the month, for the eye
    // only (the size says it).
    const sources = within(row('Mod loaders').parentElement as HTMLElement).getAllByRole(
      'listitem',
    );
    expect(sources.map((item) => item.firstChild?.textContent)).toEqual([
      'Game files and Java from Mojang',
      'Java from Adoptium',
      'Mod loaders',
      'Version lists',
      'Mod catalog',
    ]);
    const share = row('Game files and Java from Mojang').querySelector('progress');
    expect(share).toHaveAttribute('value', String(600 * MIB));
    expect(share).toHaveAttribute('max', String(662 * MIB));
    // Earlier months wait behind a press.
    const earlier = screen.getByRole('button', { name: 'Earlier months' });
    expect(earlier).toHaveAttribute('aria-expanded', 'false');
    expect(screen.getByText('September 2026')).not.toBeVisible();
    fireEvent.click(earlier);
    expect(earlier).toHaveAttribute('aria-expanded', 'true');
    expect(row('September 2026')).toHaveTextContent('2.0 GiB');
    expect(row('September 2026')).toBeVisible();
  });

  it('marks a month past its limit', async () => {
    setup({ metered: true, monthlyLimitMib: 512 });
    expect(await screen.findByText('662.0 MiB of 512.0 MiB downloaded this month')).toBeVisible();
    const bar = screen.getByRole('progressbar', { name: 'Data this month' });
    expect(bar).toHaveAttribute('value', String(512 * MIB));
    expect(bar.className).toMatch(/over/);
  });

  it('switches metered mode and saves the warning size and limit', async () => {
    const calls = setup();
    const toggle = screen.getByRole('switch', { name: 'Metered connection' });
    // The hint describes the switch; it is not part of its name.
    expect(toggle).toHaveAccessibleDescription(/Ask before big downloads/);
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(named('set_app_settings', calls)[0]?.args).toMatchObject({
        request: { payload: { metered: true } },
      });
    });
    fireEvent.change(screen.getByLabelText(/^Ask before downloads larger than/), {
      target: { value: '0' },
    });
    fireEvent.change(screen.getByLabelText(/^Monthly limit/), { target: { value: '2048' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(named('set_app_settings', calls)[1]?.args).toMatchObject({
        request: { payload: { meteredWarnMib: 0, monthlyLimitMib: 2048 } },
      });
    });
    expect(await screen.findByText('662.0 MiB downloaded this month')).toBeVisible();
    expect(screen.queryByRole('progressbar')).toBeNull();
  });

  it('resets the count after confirmation', async () => {
    const calls = setup();
    const reset = await screen.findByRole('button', { name: 'Reset counter' });
    reset.focus();
    fireEvent.click(reset);
    expect(screen.getByText('Reset all data counted so far?')).toBeVisible();
    // The question takes the focus; Cancel gives it back to the button.
    expect(screen.getByRole('alertdialog', { name: 'Reset counter' })).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.getByRole('button', { name: 'Reset counter' })).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'Reset counter' }));
    expect(named('reset_traffic', calls)).toHaveLength(0);
    fireEvent.click(screen.getAllByRole('button', { name: 'Reset counter' })[0] as HTMLElement);
    await waitFor(() => {
      expect(named('reset_traffic', calls)).toHaveLength(1);
    });
  });

  it('sends only the limit changed, and puts the warning size back', async () => {
    const calls = setup({ meteredWarnMib: 700 });
    const warn = screen.getByLabelText(/^Ask before downloads larger than/);
    expect(warn).toHaveValue(700);
    fireEvent.change(screen.getByLabelText(/^Monthly limit/), { target: { value: '2048' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(named('set_app_settings', calls)[0]?.args).toMatchObject({
        request: { payload: { monthlyLimitMib: 2048 } },
      });
    });
    const sent = named('set_app_settings', calls)[0]?.args as { request: { payload: object } };
    expect(sent.request.payload).not.toHaveProperty('meteredWarnMib');
    const defaults = String(snapshotFixture().settings.meteredWarnMib);
    fireEvent.click(await screen.findByRole('button', { name: `Reset to ${defaults}` }));
    expect(warn).toHaveValue(Number(defaults));
    expect(warn).toHaveFocus();
    expect(screen.getByText('Unsaved changes')).toBeVisible();
  });

  it('says a broken number under the fields and never sends it', async () => {
    const calls = setup();
    const warn = screen.getByLabelText(/^Ask before downloads larger than/);
    const problem = 'Enter a whole number of 0 or more, such as 500.';
    fireEvent.change(warn, { target: { value: '1.5' } });
    expect(screen.getByText(problem)).toBeVisible();
    expect(warn).toHaveAttribute('aria-invalid', 'true');
    expect(warn).toHaveAccessibleDescription(new RegExp(problem));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    // Emptied to type another number: nothing is said until Save.
    fireEvent.change(warn, { target: { value: '' } });
    expect(screen.queryByText(problem)).toBeNull();
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Save' })).not.toHaveAttribute('aria-disabled');
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(problem)).toBeVisible();
    expect(named('set_app_settings', calls)).toHaveLength(0);
    fireEvent.change(warn, { target: { value: '300' } });
    expect(screen.queryByText(problem)).toBeNull();
  });

  it('saves an emptied monthly limit as no limit', async () => {
    const calls = setup({ monthlyLimitMib: 500 });
    fireEvent.change(screen.getByLabelText(/^Monthly limit/), { target: { value: '' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(named('set_app_settings', calls)[0]?.args).toMatchObject({
        request: { payload: { monthlyLimitMib: 0 } },
      });
    });
  });
});
