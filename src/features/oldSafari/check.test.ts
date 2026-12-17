import { afterEach, describe, expect, it } from 'vitest';
import { openAnyway, openedAnyway, safariTooOld } from './check';

const MAC =
  'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)';
const WINDOWS = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0';

describe('an old Safari', () => {
  afterEach(() => {
    localStorage.clear();
  });

  it('is a Mac whose WebKit lacks any of what the screens need', () => {
    const all = () => true;
    expect(safariTooOld(MAC, all)).toBe(false);
    // Safari 15: no color-mix, no container queries.
    const safari15 = (property: string, value?: string) =>
      !(property === 'container-type' || (value ?? '').startsWith('color-mix'));
    expect(safariTooOld(MAC, safari15)).toBe(true);
    // A WebKit that throws on a question it does not know counts as lacking it.
    expect(
      safariTooOld(MAC, (property) => {
        if (property.startsWith('selector(')) throw new SyntaxError('bad');
        return true;
      }),
    ).toBe(true);
    expect(safariTooOld(MAC, undefined)).toBe(true);
  });

  it('never asks on another system', () => {
    expect(safariTooOld(WINDOWS, () => false)).toBe(false);
  });

  it('remembers "Open anyway"', () => {
    expect(openedAnyway()).toBe(false);
    openAnyway();
    expect(openedAnyway()).toBe(true);
  });
});
