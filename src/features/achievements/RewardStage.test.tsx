import { act, fireEvent, render, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Stage3D, StageFocus } from '../skins/stage3d';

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
  const setFocus = vi.fn();
  const setSolo = vi.fn();
  const hover = vi.fn();
  const reset = vi.fn();
  const dispose = vi.fn();
  const setSize = vi.fn();
  const stage = {
    setSize,
    setZoom,
    set,
    setView,
    setFocus,
    setSolo,
    hover,
    reset,
    dispose,
  } as unknown as Stage3D;
  return { stage, setSize, setZoom, set, setView, setFocus, setSolo, hover, reset, dispose };
}

afterEach(() => {
  createStage.mockReset();
});

describe('RewardStage lifecycle', () => {
  it('keeps one stage through a resize, so no new WebGL context is taken', async () => {
    mockIPC((cmd) => (cmd === 'skins_mine' ? { skin: null, cape: null, uploads: null } : null));
    const first = fakeStage();
    createStage.mockResolvedValueOnce(first.stage);

    const { rerender, unmount } = render(
      <RewardStage catalog={null} items={[]} width={200} height={260} waving={false} />,
    );

    await waitFor(() => {
      expect(first.set).toHaveBeenCalledTimes(1);
    });

    rerender(<RewardStage catalog={null} items={[]} width={240} height={300} waving={true} />);

    await waitFor(() => {
      expect(first.setSize).toHaveBeenLastCalledWith(240, 300);
    });
    expect(first.dispose).not.toHaveBeenCalled();
    expect(createStage).toHaveBeenCalledTimes(1);

    unmount();
    expect(first.dispose).toHaveBeenCalledTimes(1);
  });

  it('forwards focus, solo, onStage, hover, and double-click reset to Stage3D', async () => {
    mockIPC((cmd) => (cmd === 'skins_mine' ? { skin: null, cape: null, uploads: null } : null));
    const mock = fakeStage();
    const onStage = vi.fn();
    const focus: StageFocus = { target: [0, 13.5, 0], distance: 26, yaw: 0.35, pitch: 0.12 };
    createStage.mockResolvedValueOnce(mock.stage);

    const { container, rerender, unmount } = render(
      <RewardStage
        catalog={null}
        items={[]}
        width={300}
        height={280}
        waving={false}
        focus={focus}
        solo={false}
        onStage={onStage}
      />,
    );

    await waitFor(() => {
      expect(mock.setFocus).toHaveBeenCalledWith(focus);
      expect(mock.setSolo).toHaveBeenCalledWith(false);
    });
    expect(onStage).toHaveBeenCalledWith(mock.stage);

    rerender(
      <RewardStage
        catalog={null}
        items={[]}
        width={300}
        height={280}
        waving={false}
        focus={focus}
        solo={true}
        onStage={onStage}
      />,
    );
    await waitFor(() => {
      expect(mock.setSolo).toHaveBeenCalledWith(true);
    });

    const canvas = container.querySelector('canvas');
    if (canvas === null) throw new Error('no canvas');
    fireEvent.pointerEnter(canvas);
    expect(mock.hover).toHaveBeenCalledWith(true);
    fireEvent.pointerLeave(canvas);
    expect(mock.hover).toHaveBeenCalledWith(false);
    fireEvent.doubleClick(canvas);
    expect(mock.reset).toHaveBeenCalledTimes(1);

    unmount();
    expect(onStage).toHaveBeenCalledWith(null);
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
