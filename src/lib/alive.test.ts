import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ALIVE_EVERY_MS, startAliveSignal } from './alive';

describe('the window says it is alive', () => {
  afterEach(() => {
    vi.useRealTimers();
    clearMocks();
  });

  it('says so at once, every few seconds and when its page is shown or hidden', async () => {
    vi.useFakeTimers();
    const said: unknown[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'window_alive') said.push((args as { visible: boolean }).visible);
      return null;
    });
    const stop = startAliveSignal();
    await vi.advanceTimersByTimeAsync(0);
    expect(said).toEqual([true]);
    await vi.advanceTimersByTimeAsync(ALIVE_EVERY_MS * 2);
    expect(said).toHaveLength(3);
    Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true });
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.advanceTimersByTimeAsync(0);
    expect(said.at(-1)).toBe(false);
    stop();
    await vi.advanceTimersByTimeAsync(ALIVE_EVERY_MS * 3);
    expect(said).toHaveLength(4);
    Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true });
  });

  it('never throws when the core is not there', async () => {
    mockIPC(() => {
      throw new Error('no core');
    });
    const stop = startAliveSignal();
    await Promise.resolve();
    stop();
  });
});
