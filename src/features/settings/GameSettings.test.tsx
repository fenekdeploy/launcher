import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { GameLanguageField, GameSettings } from './GameSettings';

const survival = instanceFixture({ id: '11111111-1111-4111-8111-111111111111' });
const modded = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Modded',
});
const own = instanceFixture({
  id: '33333333-3333-4333-8333-333333333333',
  displayName: 'Own',
  ownGameSettings: true,
});

function record() {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'set_app_settings') return snapshotFixture().settings;
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  return calls;
}

describe('GameSettings', () => {
  it('shares every group by default and turns one off', async () => {
    const calls = record();
    const settings = snapshotFixture().settings;
    render(<GameSettings settings={settings} instances={[survival, modded]} />);
    const toggle = screen.getByRole('switch', { name: 'Shared game settings' });
    expect(toggle).toBeChecked();
    for (const name of ['Controls', 'Sound', 'Language and chat', 'Interface', 'Servers'])
      expect(screen.getByRole('checkbox', { name })).toBeChecked();
    expect(
      screen.getByText('Will be copied from the first installation you play'),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('checkbox', { name: 'Servers' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { gameSettings: { servers: false } } },
      });
    });
  });

  it('takes the settings from another installation, never one with its own', async () => {
    const calls = record();
    const base = snapshotFixture().settings;
    const settings = { ...base, gameSettings: { ...base.gameSettings, from: survival.id } };
    render(<GameSettings settings={settings} instances={[survival, modded, own]} />);
    expect(screen.getByText('Copied from “Survival”')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Change' }));
    const pick = screen.getByRole('combobox', { name: 'Copy settings from this installation' });
    expect([...pick.querySelectorAll('option')].map((o) => o.textContent)).toEqual(['Modded']);
    fireEvent.click(screen.getByRole('button', { name: 'Use' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { gameSettings: { from: modded.id } } },
      });
    });
  });

  it('hides the groups while it is off', () => {
    record();
    const base = snapshotFixture().settings;
    const settings = { ...base, gameSettings: { ...base.gameSettings, on: false } };
    render(<GameSettings settings={settings} instances={[survival]} />);
    expect(screen.getByRole('switch', { name: 'Shared game settings' })).not.toBeChecked();
    expect(screen.queryByRole('checkbox', { name: 'Controls' })).toBeNull();
  });

  it('follows the launcher language until another is picked', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'game_languages')
        return {
          languages: [
            { code: 'en_us', name: 'English', region: 'United States' },
            { code: 'uk_ua', name: 'Українська', region: 'Україна' },
          ],
          launcher: 'en_us',
        };
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      return null;
    });
    render(<GameLanguageField settings={snapshotFixture().settings} />);
    const pick = screen.getByRole('combobox', { name: 'Game language' });
    await waitFor(() => {
      expect(screen.getByRole('option', { name: 'Same as the launcher: English' })).toBeVisible();
    });
    expect(pick).toHaveValue('');
    fireEvent.change(pick, { target: { value: 'uk_ua' } });
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { gameSettings: { lang: 'uk_ua' } } },
      });
    });
  });
});
