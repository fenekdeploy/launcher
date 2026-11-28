import { afterEach, describe, expect, it, vi } from 'vitest';
import { gameCover, setGameCoverDrawer } from './gameCover';

const androidAgent = 'Mozilla/5.0 (Linux; Android 15; moto g23) AppleWebKit/537.36';

afterEach(() => {
  setGameCoverDrawer(null);
  vi.unstubAllGlobals();
});

describe('gameCover', () => {
  it('draws nothing off a phone', async () => {
    const draw = vi.fn(() => Promise.resolve('png'));
    setGameCoverDrawer(draw);
    expect(await gameCover('a')).toBeNull();
    expect(draw).not.toHaveBeenCalled();
  });

  it('draws on a phone, and a failed drawing is no cover', async () => {
    vi.stubGlobal('navigator', { userAgent: androidAgent });
    expect(await gameCover('a')).toBeNull();
    setGameCoverDrawer((id) => Promise.resolve(`png-${id}`));
    expect(await gameCover('a')).toBe('png-a');
    setGameCoverDrawer(() => Promise.reject(new Error('no canvas')));
    expect(await gameCover('a')).toBeNull();
  });
});
