import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { accountFixture } from '../../test/fixtures';
import { NickWindow } from './NickWindow';
import { setNickShown } from './nickOpen';

const fresh = {
  profileId: null,
  current: null,
  changeAllowed: true,
  nextChange: null,
  earlier: [],
};

function answer() {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    return cmd === 'nick_view' ? fresh : null;
  });
  return calls;
}

afterEach(() => {
  act(() => {
    setNickShown(undefined);
  });
});

describe('NickWindow', () => {
  it('opens by itself once a sign-in needs a nick, and not again after "Later"', async () => {
    answer();
    const { rerender } = render(<NickWindow account={accountFixture()} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    rerender(<NickWindow account={accountFixture({ nickSetup: 'nick' })} />);
    expect(await screen.findByRole('dialog', { name: 'Choose a nick' })).toBeVisible();
    fireEvent.click(await screen.findByRole('button', { name: 'Later' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    rerender(<NickWindow account={accountFixture({ nickSetup: 'nick' })} />);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('checks an account waiting for its Xbox profile again when the window is back', async () => {
    const calls = answer();
    render(<NickWindow account={accountFixture({ nickSetup: 'xbox' })} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.focus(window);
    await waitFor(() => {
      expect(calls.filter((c) => c === 'nick_recheck')).toHaveLength(1);
    });
    // Not again at once: the launcher asks at most every ten seconds.
    fireEvent.focus(window);
    expect(calls.filter((c) => c === 'nick_recheck')).toHaveLength(1);
  });

  it('checks an account without a nick again when it opens and when the window is back', async () => {
    const calls = answer();
    const now = vi.spyOn(Date, 'now').mockReturnValue(1_000_000);
    const { rerender } = render(<NickWindow account={accountFixture()} />);
    rerender(<NickWindow account={accountFixture({ nickSetup: 'nick' })} />);
    await waitFor(() => {
      expect(calls.filter((c) => c === 'nick_recheck')).toHaveLength(1);
    });
    // The nick may be made on minecraft.net meanwhile.
    now.mockReturnValue(1_011_000);
    fireEvent.focus(window);
    await waitFor(() => {
      expect(calls.filter((c) => c === 'nick_recheck')).toHaveLength(2);
    });
    now.mockRestore();
  });
});
