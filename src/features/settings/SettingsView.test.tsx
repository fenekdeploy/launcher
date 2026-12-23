import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { useState } from 'react';
import { describe, expect, it } from 'vitest';
import type { AppSnapshot } from '../../lib/contracts';
import type { SettingsSection } from '../../lib/strings';
import { snapshotFixture } from '../../test/fixtures';
import { LeaveDialog } from '../../app/LeaveDialog';
import { SettingsView } from './SettingsView';

function backend() {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'get_data_location') {
      return {
        mode: 'default',
        path: '/home/test/.local/share/launcher',
        defaultPath: '/home/test/.local/share/launcher',
        portablePath: null,
        pendingPath: null,
        pendingReused: false,
        defaultForJava: false,
      };
    }
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    if (cmd === 'set_app_settings') return snapshotFixture().settings;
    if (cmd === 'settings_defaults') return snapshotFixture().settings;
    return null;
  });
  return calls;
}

function Shown({
  snapshot,
  start = 'general',
}: {
  snapshot: AppSnapshot;
  start?: SettingsSection;
}) {
  const [section, setSection] = useState<SettingsSection>(start);
  return (
    <>
      <SettingsView snapshot={snapshot} section={section} onSection={setSection} />
      <LeaveDialog />
    </>
  );
}

describe('SettingsView', () => {
  it('heads the screen and shows the general panels in the board order', async () => {
    backend();
    render(<Shown snapshot={snapshotFixture()} />);
    expect(screen.getByRole('heading', { level: 2, name: 'Settings' })).toBeVisible();
    const general = screen.getByRole('tabpanel', { name: 'General' });
    expect(
      within(general)
        .getAllByRole('heading', { level: 3 })
        .map((heading) => heading.textContent),
    ).toEqual(['Where launcher data is stored', 'Gamepad in the launcher', 'Updates']);
    // While a game runs: unload and come back, stay open, close the launcher.
    const during = within(general).getByRole('group', { name: 'While a game is running' });
    expect(
      within(during)
        .getAllByRole('radio')
        .map((radio) => radio.getAttribute('value')),
    ).toEqual(['unload_and_return', 'keep_open', 'close_launcher']);
    expect(await within(general).findByText('/home/test/.local/share/launcher')).toBeVisible();
  });

  it('chooses what closing the window does and the start with the system', async () => {
    const calls = backend();
    render(<Shown snapshot={snapshotFixture()} />);
    const close = screen.getByRole('group', { name: 'When you close the window' });
    // Not chosen yet: the first close asks.
    expect(
      within(close)
        .getAllByRole('radio')
        .every((r) => !(r as HTMLInputElement).checked),
    ).toBe(true);
    fireEvent.click(within(close).getByRole('radio', { name: /^Keep the launcher in the tray/ }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'set_app_settings').at(-1)?.args).toMatchObject({
        request: { payload: { closeWindow: 'tray' } },
      });
    });
    fireEvent.click(screen.getByRole('checkbox', { name: 'Start with the system in the tray' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'set_app_settings').at(-1)?.args).toMatchObject({
        request: { payload: { startWithSystem: true } },
      });
    });
  });

  it('without a tray icon offers neither the tray nor the start with the system', () => {
    backend();
    const base = snapshotFixture();
    render(<Shown snapshot={{ ...base, settings: { ...base.settings, tray: false } }} />);
    expect(screen.queryByRole('group', { name: 'When you close the window' })).toBeNull();
    expect(screen.queryByRole('checkbox', { name: /Start with computer/ })).toBeNull();
    expect(
      screen.getByRole('checkbox', {
        name: 'Ask first if my world is open to friends',
      }),
    ).toBeChecked();
  });

  it('chooses the theme from the segmented control', async () => {
    const calls = backend();
    render(<Shown snapshot={snapshotFixture()} />);
    const theme = screen.getByRole('radiogroup', { name: 'Theme' });
    fireEvent.click(within(theme).getByRole('radio', { name: 'Dark' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { theme: 'dark' } },
      });
    });
  });

  it('names the colours in use and opens Themes', () => {
    backend();
    const opened: string[] = [];
    const base = snapshotFixture();
    const snapshot = {
      ...base,
      settings: {
        ...base.settings,
        appearance: { ...base.settings.appearance, palette: 'almaz' },
      },
    };
    render(
      <SettingsView
        snapshot={snapshot}
        section="general"
        onSection={() => undefined}
        onOpenThemes={() => {
          opened.push('themes');
        }}
      />,
    );
    expect(screen.getByText('Colours: Diamond.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Open Themes' }));
    expect(opened).toEqual(['themes']);
  });

  it('moves along the sections with the arrows and opens one on a press', () => {
    backend();
    render(<Shown snapshot={snapshotFixture()} />);
    const tab = (name: string) => screen.getByRole('tab', { name });
    // One tab stop: the open section.
    expect(screen.getAllByRole('tab').filter((item) => item.tabIndex === 0)).toEqual([
      tab('General'),
    ]);
    tab('General').focus();
    fireEvent.keyDown(tab('General'), { key: 'ArrowDown' });
    expect(tab('Language')).toHaveFocus();
    // The arrows only move: nothing opens (and loads) on the way.
    expect(tab('General')).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(tab('Language'), { key: 'End' });
    expect(tab('Reset')).toHaveFocus();
    fireEvent.keyDown(tab('Reset'), { key: 'ArrowDown' });
    expect(tab('General')).toHaveFocus();
    fireEvent.keyDown(tab('General'), { key: 'ArrowUp' });
    expect(tab('Reset')).toHaveFocus();
    fireEvent.keyDown(tab('Reset'), { key: 'Home' });
    expect(tab('General')).toHaveFocus();
    fireEvent.keyDown(tab('General'), { key: 'ArrowRight' });
    expect(tab('Language')).toHaveFocus();
    fireEvent.keyDown(tab('Language'), { key: 'ArrowLeft' });
    expect(tab('General')).toHaveFocus();
    // Right to left, the arrows follow the reading direction.
    tab('General').style.direction = 'rtl';
    fireEvent.keyDown(tab('General'), { key: 'ArrowLeft' });
    expect(tab('Language')).toHaveFocus();
    tab('Language').style.direction = 'rtl';
    fireEvent.keyDown(tab('Language'), { key: 'ArrowRight' });
    expect(tab('General')).toHaveFocus();
    expect(tab('General')).toHaveAttribute('aria-selected', 'true');
    fireEvent.click(tab('Language'));
    expect(tab('Language')).toHaveAttribute('aria-selected', 'true');
    expect(tab('Language').tabIndex).toBe(0);
    expect(screen.getByRole('tabpanel', { name: 'Language' })).toBeVisible();
  });

  it('keeps the general choices in place while a change is saved', async () => {
    let answer: (value: unknown) => void = () => undefined;
    const saves: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'set_app_settings') {
        saves.push(args);
        return new Promise((done) => {
          answer = done;
        });
      }
      if (cmd === 'get_data_location') return new Promise(() => undefined);
      return null;
    });
    render(<Shown snapshot={snapshotFixture()} />);
    const keepOpen = screen.getByRole('radio', { name: /Keep the launcher window open/ });
    keepOpen.focus();
    fireEvent.click(keepOpen);
    // Not disabled (a disabled control drops the focus); a second change waits.
    expect(keepOpen).toBeEnabled();
    expect(keepOpen).toHaveFocus();
    expect(screen.getByRole('group', { name: 'While a game is running' })).toHaveAttribute(
      'aria-busy',
      'true',
    );
    const during = screen.getByRole('group', { name: 'While a game is running' });
    fireEvent.click(within(during).getByRole('radio', { name: /^Close the launcher when/ }));
    fireEvent.click(
      within(screen.getByRole('radiogroup', { name: 'Theme' })).getByRole('radio', {
        name: 'Dark',
      }),
    );
    expect(saves).toHaveLength(1);
    answer(snapshotFixture().settings);
    await waitFor(() => {
      expect(screen.getByRole('group', { name: 'While a game is running' })).not.toHaveAttribute(
        'aria-busy',
      );
    });
  });

  it('puts a choice back to its default at once', async () => {
    const calls = backend();
    const base = snapshotFixture();
    render(<Shown snapshot={{ ...base, settings: { ...base.settings, theme: 'dark' } }} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Reset to Match system' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { theme: 'system' } },
      });
    });
    // Nothing differs from its default elsewhere in the section: no other arrow.
    expect(screen.getAllByRole('button', { name: /^Reset to/ })).toHaveLength(1);
  });

  it('asks before leaving a section with changes not saved', async () => {
    backend();
    render(<Shown snapshot={snapshotFixture()} start="defaults" />);
    fireEvent.change(screen.getByLabelText('Window width'), { target: { value: '1600' } });
    fireEvent.click(screen.getByRole('tab', { name: 'Network' }));
    expect(await screen.findByRole('dialog', { name: 'Save changes?' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Stay' }));
    expect(screen.getByLabelText('Window width')).toHaveValue(1600);
    fireEvent.click(screen.getByRole('tab', { name: 'Network' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Don’t save' }));
    expect(await screen.findByRole('switch', { name: 'Metered connection' })).toBeVisible();
    // Back again: what is saved shows.
    fireEvent.click(screen.getByRole('tab', { name: 'Installation defaults' }));
    expect(screen.getByLabelText('Window width')).toHaveValue(1280);
  });
});
