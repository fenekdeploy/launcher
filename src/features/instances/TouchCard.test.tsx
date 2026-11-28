import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { TouchLayoutView } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { TouchCard } from './TouchCard';

function phone(view: TouchLayoutView, after: TouchLayoutView = view) {
  const calls: [string, unknown][] = [];
  mockIPC((cmd, args) => {
    calls.push([cmd, args]);
    if (cmd === 'touch_layout') return view;
    if (cmd === 'set_touch_layout') return after;
    return null;
  });
  return calls;
}

const own: TouchLayoutView = { state: 'own', preset: null, scheme: 'crosshair' };
const fight: TouchLayoutView = { state: 'preset', preset: 'fight', scheme: 'crosshair' };

describe('TouchCard', () => {
  it('puts a ready layout in at once when the installation has none', async () => {
    const calls = phone({ state: 'none', preset: null, scheme: null }, fight);
    render(<TouchCard instance={instanceFixture({ id: 'i-1' })} />);
    expect(await screen.findByText(/This installation doesn’t have its own layout/)).toBeTruthy();
    expect(screen.getAllByRole('radio')).toHaveLength(7);
    fireEvent.click(screen.getByRole('radio', { name: /Fights/ }));
    expect(await screen.findByText(/Preset layout “.?Fights.?”\. This takes effect/)).toBeTruthy();
    const set = calls.find(([cmd]) => cmd === 'set_touch_layout');
    expect(set?.[1]).toMatchObject({
      request: { payload: { instanceId: 'i-1', preset: 'fight' } },
    });
    expect(screen.getByRole<HTMLInputElement>('radio', { name: /Fights/ }).checked).toBe(true);
  });

  it('asks before a ready layout replaces the player’s own', async () => {
    const calls = phone(own, fight);
    render(<TouchCard instance={instanceFixture({ id: 'i-1' })} />);
    expect(
      await screen.findByText(
        /Custom layout for this installation, edited in the game: .?Joystick and crosshair/,
      ),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('radio', { name: /Fights/ }));
    expect(screen.getByText(/Replace this installation’s custom layout/)).toBeTruthy();
    expect(calls.some(([cmd]) => cmd === 'set_touch_layout')).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Replace' }));
    await waitFor(() => {
      expect(calls.some(([cmd]) => cmd === 'set_touch_layout')).toBe(true);
    });
  });

  it('takes the installation’s own layout away only after asking', async () => {
    const calls = phone(own, { state: 'none', preset: null, scheme: null });
    render(<TouchCard instance={instanceFixture({ id: 'i-1' })} />);
    fireEvent.click(
      await screen.findByRole('button', { name: 'Remove this installation’s layout' }),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Remove' }));
    expect(await screen.findByText(/This installation doesn’t have its own layout/)).toBeTruthy();
    const set = calls.find(([cmd]) => cmd === 'set_touch_layout');
    expect(set?.[1]).toMatchObject({ request: { payload: { preset: null } } });
  });

  it('changes nothing while the game plays', async () => {
    const calls = phone(fight);
    render(<TouchCard instance={instanceFixture({ id: 'i-1', busy: true })} />);
    expect(screen.getByText(/You can’t change the layout while the/)).toBeTruthy();
    for (const radio of screen.getAllByRole('radio')) {
      expect((radio as HTMLInputElement).disabled).toBe(true);
    }
    await new Promise((r) => setTimeout(r, 0));
    expect(calls.some(([cmd]) => cmd === 'touch_layout')).toBe(false);
  });

  it('opens the help in the launcher’s language and says when a file is broken', async () => {
    const calls = phone({ state: 'broken', preset: null, scheme: null });
    render(<TouchCard instance={instanceFixture({ id: 'i-1' })} />);
    expect(await screen.findByText(/Can’t read the layout file, so the game will/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'How to use' }));
    await waitFor(() => {
      expect(calls.some(([cmd]) => cmd === 'open_touch_help')).toBe(true);
    });
  });
});
