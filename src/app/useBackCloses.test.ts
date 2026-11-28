import { act, renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { useBackCloses } from './useBackCloses';

const back = () => {
  act(() => {
    window.dispatchEvent(new PopStateEvent('popstate'));
  });
};

describe('useBackCloses', () => {
  it('closes the last one opened on Back, and takes its step back when closed otherwise', () => {
    const steps = vi.spyOn(window.history, 'back').mockImplementation(() => {
      // The step the page took itself comes back as a popstate, as in a browser.
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    const closeScreen = vi.fn();
    const closeSheet = vi.fn();
    const screen = renderHook(
      ({ open }) => {
        useBackCloses(open, closeScreen);
      },
      { initialProps: { open: true } },
    );
    const sheet = renderHook(
      ({ open }) => {
        useBackCloses(open, closeSheet);
      },
      { initialProps: { open: true } },
    );
    back();
    expect(closeSheet).toHaveBeenCalledOnce();
    expect(closeScreen).not.toHaveBeenCalled();
    sheet.rerender({ open: false });
    // Closed by its arrow: its history entry goes, and nothing else closes with it.
    screen.rerender({ open: false });
    expect(steps).toHaveBeenCalledOnce();
    expect(closeScreen).not.toHaveBeenCalled();
    back();
    expect(closeScreen).not.toHaveBeenCalled();
    steps.mockRestore();
  });
});
