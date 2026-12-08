import { act, render, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Stage3D } from '../skins/stage3d';

const createStage = vi.fn<() => Promise<Stage3D>>();

vi.mock('../skins/stage3d', () => ({
  webglAvailable: () => true,
  Stage3D: {
    create: (...args: unknown[]) => createStage(...(args as [])),
  },
}));

import { RewardStage } from './RewardMoment';

function fakeStage() {
  const setZoom = vi.fn();
  const set = vi.fn();
  const setView = vi.fn();
  const dispose = vi.fn();
  const stage = { setZoom, set, setView, dispose } as unknown as Stage3D;
  return { stage, setZoom, set, setView, dispose };
}

afterEach(() => {
  createStage.mockReset();
});

describe('RewardStage lifecycle', () => {
  it('disposes and clears the previous stage on resize so later updates never touch it', async () => {
    mockIPC((cmd) => (cmd === 'skins_mine' ? { skin: null, cape: null, uploads: null } : null));
    const first = fakeStage();
    let resolveSecond!: (s: Stage3D) => void;
    const secondPromise = new Promise<Stage3D>((resolve) => {
      resolveSecond = resolve;
    });
    createStage.mockResolvedValueOnce(first.stage).mockReturnValueOnce(secondPromise);

    const { rerender, unmount } = render(
      <RewardStage catalog={null} items={[]} width={200} height={260} waving={false} />,
    );

    await waitFor(() => {
      expect(first.set).toHaveBeenCalledTimes(1);
    });
    first.set.mockClear();
    first.setZoom.mockClear();
    first.setView.mockClear();

    // Resizing disposes the first stage and starts creating the replacement.
    rerender(<RewardStage catalog={null} items={[]} width={240} height={300} waving={true} />);

    expect(first.dispose).toHaveBeenCalledTimes(1);
    expect(first.set).not.toHaveBeenCalled();
    expect(first.setZoom).not.toHaveBeenCalled();
    expect(first.setView).not.toHaveBeenCalled();

    const second = fakeStage();
    await act(async () => {
      resolveSecond(second.stage);
      await secondPromise;
    });

    await waitFor(() => {
      expect(second.set).toHaveBeenCalledTimes(1);
    });
    expect(first.set).not.toHaveBeenCalled();

    unmount();
    expect(second.dispose).toHaveBeenCalledTimes(1);
  });

  it('handles Stage3D.create rejection without an unhandled rejection', async () => {
    mockIPC((cmd) => (cmd === 'skins_mine' ? { skin: null, cape: null, uploads: null } : null));
    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown) => {
      unhandled.push(reason);
    };
    process.on('unhandledRejection', onUnhandled);
    createStage.mockRejectedValueOnce(new Error('webgl context lost'));

    try {
      render(<RewardStage catalog={null} items={[]} width={200} height={260} waving={false} />);
      await act(async () => {
        await new Promise((r) => setTimeout(r, 10));
      });
      expect(createStage).toHaveBeenCalledTimes(1);
      expect(unhandled).toEqual([]);
    } finally {
      process.off('unhandledRejection', onUnhandled);
    }
  });
});
