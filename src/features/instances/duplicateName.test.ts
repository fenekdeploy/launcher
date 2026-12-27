import { describe, expect, it } from 'vitest';
import { dateForName, fitName } from './duplicateName';

describe('fitName', () => {
  it('cuts the name, keeps the added words, and never splits a character', () => {
    const name = `${'a'.repeat(62)}🦊🦊`;
    const fitted = fitName(`${name} (copy)`, name);
    expect(Array.from(fitted)).toHaveLength(64);
    expect(fitted.endsWith(' (copy)')).toBe(true);
    // No lone half of a character is left anywhere.
    expect(fitted).not.toMatch(
      /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/,
    );
  });

  it('keeps a short name whole and takes a bound of its own', () => {
    expect(fitName('World (copy)', 'World', 64)).toBe('World (copy)');
    expect(fitName(`${'w'.repeat(60)} (copy)`, 'w'.repeat(60), 64)).toBe(
      `${'w'.repeat(57)} (copy)`,
    );
  });
});

describe('dateForName', () => {
  it('holds no direction mark, in a right-to-left language too', () => {
    const at = Date.UTC(2026, 11, 24, 12);
    for (const locale of ['ar', 'ar-u-nu-latn', 'he', 'en', 'ru']) {
      expect(dateForName(at, locale)).not.toMatch(/[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/);
      expect(dateForName(at, locale)).not.toBe('');
    }
  });
});
