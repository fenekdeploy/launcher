import { renderHook, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { useCloset, useProfileRooms } from './useProfile';

const SKIN = {
  hash: 'a'.repeat(64),
  slim: true,
  width: 64,
  height: 64,
  frames: 1,
  frameMs: [],
};

const WARDROBE = {
  worn: { skin: SKIN, cape: null },
  items: [],
  sets: [],
  limits: { skins: 30, capes: 10, sets: 20 },
};

describe('profile wardrobe', () => {
  it('shows the worn skin at once when Accounts is shown again, for that nick only', async () => {
    let answers = 0;
    mockIPC((cmd) => {
      if (cmd !== 'skins_wardrobe') return null;
      answers += 1;
      // The second look waits: what was read the first time shows meanwhile.
      return answers === 1 ? WARDROBE : new Promise(() => undefined);
    });
    const first = renderHook(() => useCloset('Steve_2'));
    expect(first.result.current).toBeNull();
    await waitFor(() => {
      expect(first.result.current?.worn.skin?.hash).toBe(SKIN.hash);
    });
    first.unmount();

    const again = renderHook(() => useCloset('Steve_2'));
    expect(again.result.current?.worn.skin?.slim).toBe(true);
    const other = renderHook(() => useCloset('Alex'));
    expect(other.result.current).toBeNull();
  });
});

describe('profile worlds', () => {
  it("never shows another account's rooms, even when the new account's read fails", async () => {
    const ROOM = { id: 'r1', name: 'Castle', hosting: true };
    let signedIn = 'a1';
    mockIPC((cmd) => {
      if (cmd !== 'worlds_rooms') return null;
      return signedIn === 'a1' ? [ROOM] : Promise.reject(new Error('offline'));
    });
    const first = renderHook(() => useProfileRooms('a1'));
    await waitFor(() => {
      expect(first.result.current?.[0]?.name).toBe('Castle');
    });
    first.unmount();

    signedIn = 'b2';
    const other = renderHook(() => useProfileRooms('b2'));
    expect(other.result.current).toBeNull();
    await new Promise((done) => setTimeout(done, 20));
    expect(other.result.current).toBeNull();
    // The first account's rooms come back at once when it returns.
    const again = renderHook(() => useProfileRooms('a1'));
    expect(again.result.current?.[0]?.name).toBe('Castle');
  });
});
