import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { useState } from 'react';
import { describe, expect, it } from 'vitest';
import type { Appearance, AppSnapshot, OwnTheme, SettingsPatch } from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { forgetUnsaved, leaveAnswers, leaveGuarded } from '../../lib/unsaved';
import { encodeTheme } from './code';
import { ThemesView } from './ThemesView';

const nether: OwnTheme = {
  id: 'my-nether',
  name: 'My Nether',
  base: 'nezer',
  accentLight: '#c0392b',
  accentDark: '#ff7a59',
  rail: 'base',
  ground: 'base',
  corners: 'soft',
};

/** The page over a core that keeps what it is sent, as the real one does. */
function setup(appearance: Partial<Appearance> = {}) {
  const patches: SettingsPatch[] = [];
  let snapshot: AppSnapshot = snapshotFixture();
  snapshot = {
    ...snapshot,
    settings: {
      ...snapshot.settings,
      appearance: { ...snapshot.settings.appearance, ...appearance },
    },
  };
  let show: (next: AppSnapshot) => void = () => undefined;
  mockIPC((cmd, args) => {
    if (cmd === 'set_app_settings') {
      const patch = (args as { request: { payload: SettingsPatch } }).request.payload;
      patches.push(patch);
      const settings = {
        ...snapshot.settings,
        ...(patch.theme === undefined ? {} : { theme: patch.theme }),
        appearance: { ...snapshot.settings.appearance, ...patch.appearance },
      };
      // Removing the theme in use goes back to its base, as the core does.
      const used = settings.appearance.palette;
      if (
        used.startsWith('own:') &&
        !settings.appearance.themes.some((t) => `own:${t.id}` === used)
      ) {
        settings.appearance.palette = 'nezer';
      }
      snapshot = { ...snapshot, settings };
      queueMicrotask(() => {
        show(snapshot);
      });
      return settings;
    }
    if (cmd === 'get_app_snapshot') return snapshot;
    return null;
  });
  function Page() {
    const [now, setNow] = useState(snapshot);
    show = setNow;
    return <ThemesView snapshot={now} />;
  }
  render(<Page />);
  return patches;
}

describe('ThemesView', () => {
  it('shows the ready themes and picks one', async () => {
    const patches = setup();
    const ready = within(screen.getByRole('region', { name: /^Ready/ }));
    const names = [
      'Greenery',
      'Diamond',
      'Amethyst',
      'Desert',
      'Nether',
      'The End',
      'Deep Dark',
      'Tundra',
    ];
    expect(within(ready.getByRole('list')).getAllByRole('button')).toEqual(
      names.map((name) => ready.getByRole('button', { name })),
    );
    expect(ready.getByRole('button', { name: 'Greenery' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(ready.getByRole('button', { name: 'Diamond' }));
    await waitFor(() => {
      expect(patches).toEqual([{ appearance: { palette: 'almaz' } }]);
    });
    await waitFor(() => {
      expect(ready.getByRole('button', { name: 'Diamond' })).toHaveAttribute(
        'aria-pressed',
        'true',
      );
    });
  });

  it('deletes an own theme and brings it back', async () => {
    const patches = setup({ themes: [nether], palette: 'own:my-nether' });
    fireEvent.click(screen.getByRole('button', { name: 'Theme “My Nether”: more' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    expect(await screen.findByText('Theme “My Nether” deleted.')).toBeVisible();
    expect(patches.at(-1)).toEqual({ appearance: { themes: [] } });
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    await waitFor(() => {
      expect(patches.at(-1)).toEqual({
        appearance: { themes: [nether], palette: 'own:my-nether' },
      });
    });
    expect(await screen.findByRole('button', { name: 'My Nether' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
  });

  it('adds a friend’s theme from its code, and only a sound one', async () => {
    const patches = setup();
    fireEvent.click(screen.getByRole('button', { name: 'Paste a theme code' }));
    const dialog = within(screen.getByRole('dialog', { name: 'Paste a theme code' }));
    const field = dialog.getByRole('textbox', { name: 'Theme code' });
    const add = dialog.getByRole('button', { name: 'Add to my themes' });
    expect(add).toBeDisabled();

    fireEvent.change(field, { target: { value: 'hello' } });
    expect(dialog.getByText(/This isn’t a theme code\./)).toBeVisible();
    expect(field).toHaveAttribute('aria-invalid', 'true');
    expect(add).toBeDisabled();

    fireEvent.change(field, { target: { value: 'theme7:abc' } });
    expect(dialog.getByText(/newer version of the launcher/)).toBeVisible();

    const shared = {
      name: '<b>Friend</b>',
      base: nether.base,
      accentLight: nether.accentLight,
      accentDark: nether.accentDark,
      rail: nether.rail,
      ground: nether.ground,
      corners: nether.corners,
    };
    fireEvent.change(field, { target: { value: encodeTheme(shared) } });
    // The name is text, never markup.
    expect(dialog.getByText('<b>Friend</b>')).toBeVisible();
    expect(dialog.getByText('Base: Nether')).toBeVisible();
    fireEvent.click(add);
    await waitFor(() => {
      expect(patches).toHaveLength(1);
    });
    const added = patches[0]?.appearance;
    expect(added?.themes).toHaveLength(1);
    const { id, ...kept } = added?.themes?.[0] ?? nether;
    expect(kept).toEqual(shared);
    expect(id).toMatch(/^[a-z0-9-]{1,40}$/);
    expect(added?.palette).toBe(`own:${added?.themes?.[0]?.id ?? ''}`);
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
  });

  it('asks before leaving the editor with changes', async () => {
    const patches = setup({ themes: [nether] });
    fireEvent.click(screen.getByRole('button', { name: 'Theme “My Nether”: more' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Edit' }));
    expect(screen.getByRole('heading', { name: 'Edit theme' })).toBeVisible();
    const name = screen.getByRole('textbox', { name: 'Name' });
    fireEvent.change(name, { target: { value: 'Hot' } });
    // The corners are the fourth number on the preview.
    fireEvent.click(screen.getByRole('button', { name: 'Change: Corners' }));
    fireEvent.click(screen.getByRole('radio', { name: 'Pixel' }));
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    const ask = within(screen.getByRole('dialog', { name: 'Save changes?' }));
    fireEvent.click(ask.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(patches).toEqual([
        {
          appearance: {
            themes: [{ ...nether, name: 'Hot', corners: 'pixel' }],
            palette: 'own:my-nether',
          },
        },
      ]);
    });
    expect(await screen.findByRole('heading', { name: 'Themes' })).toBeVisible();
  });

  it('asks before another screen takes the editor away, and saves on Save', async () => {
    const patches = setup({ themes: [nether] });
    fireEvent.click(screen.getByRole('button', { name: 'Theme “My Nether”: more' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Edit' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Name' }), { target: { value: 'Hot' } });
    let left = 0;
    // The sidebar's way out: the app's question, not the editor's own.
    act(() => {
      leaveGuarded(() => {
        left += 1;
      });
    });
    expect(left).toBe(0);
    await act(async () => {
      await leaveAnswers.save();
    });
    expect(left).toBe(1);
    expect(patches).toEqual([
      { appearance: { themes: [{ ...nether, name: 'Hot' }], palette: 'own:my-nether' } },
    ]);
    forgetUnsaved();
  });

  it('keeps a name within 32 characters and without hidden ones', () => {
    setup({ themes: [nether] });
    // The head's button; the dashed tile among my themes does the same.
    const [create] = screen.getAllByRole('button', { name: 'Create a theme' });
    if (create === undefined) throw new Error('no Create a theme');
    fireEvent.click(create);
    const name = screen.getByRole('textbox', { name: 'Name' });
    fireEvent.change(name, { target: { value: 'я'.repeat(40) } });
    expect(name).toHaveValue('я'.repeat(32));
    fireEvent.change(name, { target: { value: 'abc‮txt' } });
    expect(name).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    act(() => {
      fireEvent.change(name, { target: { value: '   ' } });
    });
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
  });

  it('picks the mode on its picture cards', async () => {
    const patches = setup();
    const modes = within(screen.getByRole('group', { name: 'Mode' }));
    expect(modes.getAllByRole('radio')).toHaveLength(3);
    fireEvent.click(modes.getByRole('radio', { name: /^Dark/ }));
    await waitFor(() => {
      expect(patches).toEqual([{ theme: 'dark' }]);
    });
    await waitFor(() => {
      expect(modes.getByRole('radio', { name: /^Dark/ })).toBeChecked();
    });
  });

  it('changes a part from its number on the preview, and puts it back', () => {
    setup({ themes: [nether] });
    fireEvent.click(screen.getByRole('button', { name: 'Theme “My Nether”: more' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Edit' }));
    expect(screen.queryByRole('region', { name: 'Changed' })).toBeNull();

    const spot = screen.getByRole('button', { name: 'Change: Accent' });
    fireEvent.click(spot);
    expect(spot).toHaveAttribute('aria-expanded', 'true');
    const panel = within(screen.getByRole('dialog', { name: 'Accent' }));
    // The panel takes the focus on the accent the theme has.
    expect(panel.getByRole('button', { name: 'Redstone' })).toHaveFocus();
    fireEvent.click(panel.getByRole('button', { name: 'Diamond' }));
    expect(panel.getByRole('button', { name: 'Diamond' })).toHaveAttribute('aria-pressed', 'true');

    const changed = within(screen.getByRole('region', { name: 'Changed' }));
    expect(changed.getByText('Diamond')).toBeVisible();
    fireEvent.click(changed.getByRole('button', { name: 'Restore: Accent' }));
    expect(panel.getByRole('button', { name: 'Redstone' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.queryByRole('region', { name: 'Changed' })).toBeNull();

    // Escape closes the panel and gives the focus back to its number.
    fireEvent.keyDown(panel.getByRole('button', { name: 'Redstone' }), { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: 'Accent' })).toBeNull();
    expect(spot).toHaveFocus();
    expect(spot).toHaveAttribute('aria-expanded', 'false');
  });

  it('changes what holds for every theme', async () => {
    const patches = setup();
    fireEvent.click(screen.getByRole('radio', { name: 'Larger' }));
    // A change waits for the one being saved.
    await waitFor(() => {
      expect(screen.getByRole('radio', { name: 'Larger' })).toBeChecked();
    });
    fireEvent.click(screen.getByRole('switch', { name: /Snow in winter/ }));
    await waitFor(() => {
      expect(patches).toEqual([
        { appearance: { textSize: 'large' } },
        { appearance: { snow: false } },
      ]);
    });
  });
});
