import { act, renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { useBackCloses, usePhoneBack } from './useBackCloses';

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

  it('closes higher priority layers before lower ones regardless of mount order', () => {
    const steps = vi.spyOn(window.history, 'back').mockImplementation(() => {
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    const order: string[] = [];
    const overlay = renderHook(
      ({ open }) => {
        useBackCloses(
          open,
          () => {
            order.push('overlay');
          },
          'overlay',
        );
      },
      { initialProps: { open: true } },
    );
    const view = renderHook(
      ({ open }) => {
        useBackCloses(
          open,
          () => {
            order.push('view');
          },
          'view',
        );
      },
      { initialProps: { open: true } },
    );
    const subscreen = renderHook(
      ({ open }) => {
        useBackCloses(
          open,
          () => {
            order.push('subscreen');
          },
          'subscreen',
        );
      },
      { initialProps: { open: true } },
    );
    const popup = renderHook(
      ({ open }) => {
        useBackCloses(
          open,
          () => {
            order.push('popup');
          },
          'popup',
        );
      },
      { initialProps: { open: true } },
    );

    back();
    popup.rerender({ open: false });
    back();
    overlay.rerender({ open: false });
    back();
    subscreen.rerender({ open: false });
    back();
    view.rerender({ open: false });

    expect(order).toEqual(['popup', 'overlay', 'subscreen', 'view']);
    expect(steps).not.toHaveBeenCalled();
    steps.mockRestore();
  });

  it('leaves no orphan history entries when a lower layer unmounts first', () => {
    const push = vi.spyOn(window.history, 'pushState');
    const steps = vi.spyOn(window.history, 'back').mockImplementation(() => {
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    const closeLower = vi.fn();
    const closeUpper = vi.fn();
    const lower = renderHook(
      ({ open }) => {
        useBackCloses(open, closeLower, 'subscreen');
      },
      { initialProps: { open: true } },
    );
    const upper = renderHook(
      ({ open }) => {
        useBackCloses(open, closeUpper, 'overlay');
      },
      { initialProps: { open: true } },
    );
    // Single sentinel pushed once for both layers.
    expect(push).toHaveBeenCalledTimes(1);
    lower.rerender({ open: false });
    expect(steps).not.toHaveBeenCalled();
    upper.rerender({ open: false });
    expect(steps).toHaveBeenCalledTimes(1);
    back();
    expect(closeLower).not.toHaveBeenCalled();
    expect(closeUpper).not.toHaveBeenCalled();
    push.mockRestore();
    steps.mockRestore();
  });

  it('re-pushes the sentinel when an unclosable handler returns false', () => {
    const push = vi.spyOn(window.history, 'pushState');
    const steps = vi.spyOn(window.history, 'back').mockImplementation(() => {
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    let blocked = true;
    const attempts = vi.fn(() => {
      if (blocked) return false;
      return undefined;
    });
    const dialog = renderHook(
      ({ open }) => {
        useBackCloses(open, attempts, 'overlay');
      },
      { initialProps: { open: true } },
    );
    expect(push).toHaveBeenCalledTimes(1);
    back();
    expect(attempts).toHaveBeenCalledTimes(1);
    // Blocked Back restored the sentinel so the next Back is still caught.
    expect(push).toHaveBeenCalledTimes(2);
    blocked = false;
    back();
    expect(attempts).toHaveBeenCalledTimes(2);
    dialog.rerender({ open: false });
    expect(steps).not.toHaveBeenCalled();
    push.mockRestore();
    steps.mockRestore();
  });

  it('handles reopening while a programmatic history.back() popstate is still in flight', () => {
    const push = vi.spyOn(window.history, 'pushState');
    let pendingPop = 0;
    const steps = vi.spyOn(window.history, 'back').mockImplementation(() => {
      pendingPop += 1;
    });
    const close = vi.fn();
    const hook = renderHook(
      ({ open }) => {
        useBackCloses(open, close, 'overlay');
      },
      { initialProps: { open: true } },
    );
    expect(push).toHaveBeenCalledTimes(1);
    hook.rerender({ open: false });
    expect(steps).toHaveBeenCalledTimes(1);
    // Reopen before the async popstate from history.back() arrives.
    hook.rerender({ open: true });
    expect(pendingPop).toBe(1);
    back();
    // That popstate belonged to our own history.back(), not user Back: close was not called,
    // and the sentinel was restored for the reopened entry.
    expect(close).not.toHaveBeenCalled();
    expect(push).toHaveBeenCalledTimes(2);
    back();
    expect(close).toHaveBeenCalledTimes(1);
    hook.rerender({ open: false });
    push.mockRestore();
    steps.mockRestore();
  });

  it('usePhoneBack only registers on Android user agents', () => {
    const push = vi.spyOn(window.history, 'pushState');
    const close = vi.fn();
    const desktop = renderHook(() => {
      usePhoneBack(true, close, 'overlay');
    });
    expect(push).not.toHaveBeenCalled();
    back();
    expect(close).not.toHaveBeenCalled();
    desktop.unmount();

    const agent = vi.spyOn(window.navigator, 'userAgent', 'get');
    agent.mockReturnValue('Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36');
    const phone = renderHook(
      ({ open }) => {
        usePhoneBack(open, close, 'overlay');
      },
      { initialProps: { open: true } },
    );
    expect(push).toHaveBeenCalledTimes(1);
    back();
    expect(close).toHaveBeenCalledTimes(1);
    phone.rerender({ open: false });
    agent.mockRestore();
    push.mockRestore();
  });
});
