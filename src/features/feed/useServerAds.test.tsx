import { renderHook, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { ServerAd } from '../../lib/contracts';
import { forgetServerAds, prefetchServerAds, useServerAdsState } from './useServerAds';

describe('server ads asked ahead', () => {
  it('opens a screen with the ads asked for before it, asking only once ahead', async () => {
    const ad = { id: 'ad-1', endsAt: Date.now() / 1000 + 3600 } as ServerAd;
    let asked = 0;
    mockIPC((cmd) => {
      if (cmd !== 'feed_server_ads') return null;
      asked += 1;
      return { ads: [ad], stale: false };
    });
    prefetchServerAds('worlds');
    prefetchServerAds('worlds');
    await waitFor(() => {
      expect(asked).toBe(1);
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    const { result, rerender } = renderHook(
      ({ refreshes }) => useServerAdsState('worlds', 2, refreshes),
      { initialProps: { refreshes: 0 } },
    );
    // At once, before any second call: reuses the fresh prefetched answer without asking again.
    expect(result.current).toEqual({ ads: [ad], state: 'ready' });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(asked).toBe(1);
    // An explicit refresh asks the service again.
    rerender({ refreshes: 1 });
    await waitFor(() => {
      expect(asked).toBe(2);
    });
  });

  it('asks itself when the prefetch it joined failed, instead of loading forever', async () => {
    forgetServerAds();
    const ad = { id: 'ad-2', endsAt: Date.now() / 1000 + 3600 } as ServerAd;
    let asked = 0;
    let fail: (() => void) | undefined;
    mockIPC((cmd) => {
      if (cmd !== 'feed_server_ads') return null;
      asked += 1;
      if (asked === 1) {
        return new Promise((_, reject) => {
          fail = () => {
            reject(new Error('offline'));
          };
        });
      }
      return { ads: [ad], stale: false };
    });
    prefetchServerAds('servers');
    await waitFor(() => {
      expect(fail).toBeDefined();
    });
    // The screen opens while the prefetch is still awaited, then the prefetch fails.
    const { result } = renderHook(() => useServerAdsState('servers', 2));
    expect(result.current.state).toBe('loading');
    fail?.();
    await waitFor(() => {
      expect(result.current).toEqual({ ads: [ad], state: 'ready' });
    });
    expect(asked).toBe(2);
  });
});
