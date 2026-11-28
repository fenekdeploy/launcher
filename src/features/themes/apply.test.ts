import { afterEach, describe, expect, it } from 'vitest';
import {
  APPEARANCE_STORAGE_KEY,
  showAppearance,
  type Shown,
  storeAppearance,
  storedAppearance,
  tokensOf,
} from './apply';

const plain: Shown = {
  palette: 'verstak',
  own: null,
  textSize: 'normal',
  density: 'normal',
  highContrast: false,
  motion: true,
};

afterEach(() => {
  showAppearance(null);
  window.localStorage.clear();
});

describe('showing a theme', () => {
  it('leaves "Greenery" to tokens.css', () => {
    expect(tokensOf(plain, false)).toEqual({});
    expect(tokensOf(plain, true)).toEqual({});
    // An unknown palette is "Greenery" too.
    expect(tokensOf({ ...plain, palette: 'url(x)' }, false)).toEqual({});
  });

  it('sets a theme’s tokens on the root and takes them off again', () => {
    const root = document.documentElement;
    showAppearance({ ...plain, palette: 'nezer', textSize: 'large', motion: false });
    expect(root.style.getPropertyValue('--color-rail')).toBe('#3d1414');
    expect(root.style.fontSize).toBe('106.25%');
    expect(root.dataset.motion).toBe('off');
    showAppearance({ ...plain, density: 'compact' });
    expect(root.style.getPropertyValue('--color-rail')).toBe('');
    expect(root.style.getPropertyValue('--control-height')).toBe('2rem');
    expect(root.style.fontSize).toBe('');
    expect(root.dataset.motion).toBeUndefined();
  });

  it('keeps a copy for the first paint and reads junk as nothing', () => {
    const own = {
      id: 'mine',
      name: 'Mine',
      base: 'end' as const,
      accentLight: '#5f4fa0',
      accentDark: '#e8e29a',
      rail: 'graphite' as const,
      ground: 'cold' as const,
      corners: 'pixel' as const,
    };
    storeAppearance({ ...plain, palette: 'own:mine', own, highContrast: true });
    expect(storedAppearance()).toEqual({ ...plain, palette: 'own:mine', own, highContrast: true });

    for (const junk of [
      'not json',
      'null',
      '[]',
      JSON.stringify({ palette: 'own:x', id: 'x', code: 'theme1:!!!' }),
      JSON.stringify({ palette: 'own:x', id: '../x', code: 'theme1:e30' }),
      'x'.repeat(5000),
    ]) {
      window.localStorage.setItem(APPEARANCE_STORAGE_KEY, junk);
      const read = storedAppearance();
      expect(read === null || (read.palette === 'verstak' && read.own === null)).toBe(true);
    }
  });
});
