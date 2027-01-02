import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { TouchFound } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { appStore } from '../../lib/store';
import { TouchShareCard } from './TouchShareCard';

const found: TouchFound = {
  layout: { version: 2, keys: [{ key: 45, x: 0.5, y: 0.5 }] },
  scheme: 'joystick',
  preset: null,
  keys: 1,
};

/** The change the core can still undo, by its number. */
let undoable: number | null = null;

function core(read: TouchFound | null) {
  const calls: [string, unknown][] = [];
  undoable = null;
  mockIPC((cmd, args) => {
    calls.push([cmd, args]);
    if (cmd === 'read_touch_code') return read;
    if (cmd === 'put_touch_layout') {
      undoable = 1;
      return { undo: undoable };
    }
    if (cmd === 'touch_layout') {
      return { state: 'own', preset: null, scheme: null, layout: found.layout, undo: undoable };
    }
    if (cmd === 'get_app_snapshot') {
      return {
        ...snapshotFixture(),
        instances: [
          instanceFixture({
            id: 'old',
            displayName: 'Old',
            health: 'ready',
            lastPlayedAt: '2026-01-01T00:00:00Z',
          }),
          instanceFixture({
            id: 'new',
            displayName: 'New',
            health: 'ready',
            lastPlayedAt: '2026-05-01T00:00:00Z',
          }),
        ],
      };
    }
    return null;
  });
  appStore.refresh();
  return calls;
}
const card = (mine: boolean) => <TouchShareCard code="LT2.abcdefgh" from="Kira" mine={mine} />;

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('TouchShareCard', () => {
  it('shows the layout on a computer and says where it can be used', async () => {
    core(found);
    render(card(false));
    expect(await screen.findByText('1 custom button')).toBeTruthy();
    expect(screen.getByText(/Layout from .?Kira/)).toBeTruthy();
    expect(screen.getByText('You can use it on your phone.')).toBeTruthy();
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('is one’s own without anything to press', async () => {
    core(found);
    render(card(true));
    expect(await screen.findByText('1 custom button')).toBeTruthy();
    expect(screen.getByText('You shared a layout')).toBeTruthy();
    expect(screen.queryByText('You can use it on your phone.')).toBeNull();
  });

  it('says so when the code is damaged', async () => {
    core(null);
    render(card(false));
    expect(await screen.findByText('Damaged layout')).toBeTruthy();
    expect(screen.getByText(/send it again/)).toBeTruthy();
  });

  it('puts it in the installation played last on a phone', async () => {
    vi.stubGlobal('navigator', { userAgent: 'Android' });
    const calls = core(found);
    render(card(false));
    fireEvent.click(await screen.findByRole('button', { name: 'Take a look' }));
    const use = await screen.findByRole<HTMLButtonElement>('button', { name: 'Use this layout' });
    await waitFor(() => {
      expect(use.disabled).toBe(false);
    });
    expect(await screen.findByText('New')).toBeTruthy();
    fireEvent.click(use);
    expect(await screen.findByText('Layout applied')).toBeTruthy();
    expect(calls.find(([cmd]) => cmd === 'put_touch_layout')?.[1]).toMatchObject({
      request: { payload: { instanceId: 'new' } },
    });
  });

  it('takes "Undo" away once the layout can’t be put back', async () => {
    vi.stubGlobal('navigator', { userAgent: 'Android' });
    const calls = core(found);
    const reads = () => calls.filter(([cmd]) => cmd === 'touch_layout').length;
    render(card(false));
    fireEvent.click(await screen.findByRole('button', { name: 'Take a look' }));
    const use = await screen.findByRole<HTMLButtonElement>('button', { name: 'Use this layout' });
    await waitFor(() => {
      expect(use.disabled).toBe(false);
    });
    fireEvent.click(use);
    expect(await screen.findByText('Layout applied')).toBeTruthy();
    // Read while it still holds: "Undo" stays.
    await waitFor(() => {
      expect(reads()).toBeGreaterThan(0);
    });
    expect(screen.getByRole('button', { name: 'Undo' })).toBeTruthy();
    // The game's own editor wrote the layout, and the game closed.
    undoable = null;
    appStore.refresh();
    await waitFor(() => {
      expect(screen.queryByText('Layout applied')).toBeNull();
    });
    expect(screen.getByRole('button', { name: 'Take a look' })).toBeTruthy();
  });
});
