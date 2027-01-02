import { mockIPC } from '@tauri-apps/api/mocks';
import { renderHook, waitFor } from '@testing-library/react';
import { useLayoutEffect } from 'react';
import { expect, it } from 'vitest';
import { useRoomActions } from './useRoomActions';

// A press can come between a row's first paint and React's passive effects.
it('keeps the answer to a press made as soon as the room shows', async () => {
  mockIPC((cmd) => {
    if (cmd === 'worlds_prepared') return false;
    throw Object.assign(new Error('short'), {
      code: 'INSUFFICIENT_MEMORY',
      retryable: false,
      diagnosticId: 'd',
      params: { physicalMib: 6144, neededMib: 7168 },
      template: 'x',
    });
  });
  const { result } = renderHook(() => {
    const actions = useRoomActions({
      roomId: 'room',
      room: null,
      local: null,
      onLocal: () => undefined,
    });
    useLayoutEffect(() => {
      actions.play();
      // Once, as the room shows.
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    return actions;
  });
  await waitFor(() => {
    expect(result.current.short).toEqual({ have: 6144, need: 7168 });
  });
  expect(result.current.busy).toBe(false);
});
