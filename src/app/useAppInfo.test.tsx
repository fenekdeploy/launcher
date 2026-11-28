import { act, renderHook, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { useAppInfo } from './useAppInfo';

describe('useAppInfo', () => {
  it('deduplicates concurrent and sequential mounts and re-fetches on reload', async () => {
    let calls = 0;
    mockIPC((cmd) => {
      if (cmd !== 'get_app_info') return null;
      calls += 1;
      return {
        name: 'Fenek Launcher',
        version: '0.1.0',
        platform: 'linux',
        arch: 'x86_64',
        dataDir: '/tmp/fenek',
      };
    });

    const first = renderHook(() => useAppInfo());
    const second = renderHook(() => useAppInfo());

    await waitFor(() => {
      expect(first.result.current.state.status).toBe('ready');
      expect(second.result.current.state.status).toBe('ready');
    });
    expect(calls).toBe(1);

    const third = renderHook(() => useAppInfo());
    expect(third.result.current.state.status).toBe('ready');
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(calls).toBe(1);

    act(() => {
      first.result.current.reload();
    });
    await waitFor(() => {
      expect(calls).toBe(2);
    });
  });
});
