import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { snapshotFixture } from '../../test/fixtures';
import { LanguageSettings } from './LanguageSettings';

describe('LanguageSettings', () => {
  it('lists the languages in their own names, the chosen one first, and picks one', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      return null;
    });
    const settings = { ...snapshotFixture().settings, language: 'ru' };
    render(<LanguageSettings settings={settings} />);
    const group = screen.getByRole('radiogroup', { name: 'Interface language' });
    const cards = within(group).getAllByRole('radio');
    expect(cards[0]).toHaveAccessibleName(/^Русский/);
    expect(cards[0]).toHaveAttribute('aria-checked', 'true');
    // The other names show how the current language calls them.
    expect(within(group).getByRole('radio', { name: /^العربية\s*Arabic/ })).toBeVisible();
    fireEvent.click(within(group).getByRole('radio', { name: /^English/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { language: 'en' } },
      });
    });
  });

  it('finds a language by any of its names and says when none matches', () => {
    mockIPC(() => null);
    render(<LanguageSettings settings={snapshotFixture().settings} />);
    const search = screen.getByRole('searchbox', { name: 'Search languages' });
    fireEvent.change(search, { target: { value: 'arabic' } });
    expect(screen.getAllByRole('radio').map((r) => r.textContent)).toEqual([
      expect.stringMatching(/^العربية/),
    ]);
    fireEvent.change(search, { target: { value: 'Русс' } });
    expect(screen.getAllByRole('radio')).toHaveLength(1);
    fireEvent.change(search, { target: { value: '<script>' } });
    expect(screen.queryAllByRole('radio')).toHaveLength(0);
    expect(screen.getByText('No language matches “<script>”.')).toBeVisible();
  });
});
