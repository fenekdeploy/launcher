import { afterEach, describe, expect, it, vi } from 'vitest';
import { PAGE_SCROLL_ID, onPageScroll, pageScrollTop, scrollPageTo } from './pageScroll';

describe('page scroll', () => {
  afterEach(() => {
    document.body.replaceChildren();
    vi.unstubAllGlobals();
  });

  it('scrolls the page box above the launch bar when there is one', () => {
    const box = document.createElement('div');
    box.id = PAGE_SCROLL_ID;
    document.body.append(box);
    const windowTo = vi.fn();
    vi.stubGlobal('scrollTo', windowTo);
    const heard = vi.fn();
    const stop = onPageScroll(heard);

    scrollPageTo(240);
    expect(box.scrollTop).toBe(240);
    expect(pageScrollTop()).toBe(240);
    box.dispatchEvent(new Event('scroll'));
    expect(heard).toHaveBeenCalledTimes(1);
    stop();
    box.dispatchEvent(new Event('scroll'));
    expect(heard).toHaveBeenCalledTimes(1);
    expect(windowTo).not.toHaveBeenCalled();
  });

  it('scrolls the window when a screen is drawn alone', () => {
    const windowTo = vi.fn();
    vi.stubGlobal('scrollTo', windowTo);
    scrollPageTo(0, true);
    expect(windowTo).toHaveBeenCalledWith({ top: 0, behavior: 'smooth' });
  });
});
