import { renderHook, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { useCloset } from './useProfile';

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
