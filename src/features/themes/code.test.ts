import { describe, expect, it } from 'vitest';
import { CODE_MAX, decodeTheme, encodeTheme, type SharedTheme } from './code';

const NEZER =
  'theme1:eyJ2IjoxLCJuIjoi0JzQvtC5INCd0LXQt9C10YAiLCJiIjoibmV6ZXIiLCJhIjpbIiNjMDM5MmIiLCIjZmY3YTU5Il0sInIiOiJiYXNlIiwiZyI6ImJhc2UiLCJjIjoic29mdCJ9';

function code(data: unknown): string {
  const json = typeof data === 'string' && data.startsWith('{') ? data : JSON.stringify(data);
  const bytes = new TextEncoder().encode(json);
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return `theme1:${btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')}`;
}

const GOOD = {
  v: 1,
  n: 'Мой',
  b: 'nezer',
  a: ['#c0392b', '#ff7a59'],
  r: 'base',
  g: 'base',
  c: 'soft',
};

describe('theme codes', () => {
  it('reads a friend’s code', () => {
    expect(decodeTheme(`  ${NEZER}\n`)).toEqual({
      theme: {
        name: 'Мой Незер',
        base: 'nezer',
        accentLight: '#c0392b',
        accentDark: '#ff7a59',
        rail: 'base',
        ground: 'base',
        corners: 'soft',
      },
    });
  });

  it('reads back what it writes', () => {
    const theme: SharedTheme = {
      name: 'Закат в пустыне',
      base: 'pustynya',
      accentLight: '#C2602B',
      accentDark: '#ff9f43',
      rail: 'accent',
      ground: 'warm',
      corners: 'sharp',
    };
    const written = encodeTheme(theme);
    expect(written).toMatch(/^theme1:[A-Za-z0-9_-]+$/);
    expect(written.length).toBeLessThanOrEqual(CODE_MAX);
    expect(decodeTheme(written)).toEqual({ theme: { ...theme, accentLight: '#c2602b' } });
    // The longest name in the widest letters still fits.
    const long = encodeTheme({ ...theme, name: '𝔸'.repeat(32) });
    expect(long.length).toBeLessThanOrEqual(CODE_MAX);
    expect(decodeTheme(long)).toHaveProperty('theme');
  });

  it('tells what is wrong with a code', () => {
    expect(decodeTheme('hello')).toEqual({ problem: 'notCode' });
    expect(decodeTheme('')).toEqual({ problem: 'notCode' });
    expect(decodeTheme('theme0:abc')).toEqual({ problem: 'notCode' });
    expect(decodeTheme('theme01:abc')).toEqual({ problem: 'notCode' });
    expect(decodeTheme('theme2:abc')).toEqual({ problem: 'newer' });
    expect(decodeTheme(NEZER.slice(0, 60))).toEqual({ problem: 'broken' });
    expect(decodeTheme('theme1:!!!')).toEqual({ problem: 'broken' });
    expect(decodeTheme('theme1:')).toEqual({ problem: 'broken' });
    expect(decodeTheme(`theme1:${'A'.repeat(CODE_MAX)}`)).toEqual({ problem: 'tooLong' });
    // Bytes that are not UTF-8.
    expect(decodeTheme(`theme1:${btoa('\xff\xfe{}')}`)).toEqual({ problem: 'broken' });
  });

  it('refuses junk and injection', () => {
    const junk: unknown[] = [
      null,
      [],
      'theme',
      42,
      { ...GOOD, v: 2 },
      { ...GOOD, v: '1' },
      { ...GOOD, extra: 1 },
      `${JSON.stringify(GOOD).slice(0, -1)},"__proto__":{"polluted":true}}`,
      JSON.stringify(GOOD).replace('"v":1', '"constructor":1'),
      Object.fromEntries(Object.entries(GOOD).filter(([key]) => key !== 'c')),
      { ...GOOD, n: '' },
      { ...GOOD, n: '   ' },
      { ...GOOD, n: 'я'.repeat(33) },
      { ...GOOD, n: 'a\u0000b' },
      { ...GOOD, n: 'abc‮txt' },
      { ...GOOD, n: 7 },
      { ...GOOD, b: 'toString' },
      { ...GOOD, b: '__proto__' },
      { ...GOOD, b: 'Nezer' },
      { ...GOOD, a: ['#c0392b'] },
      { ...GOOD, a: ['#c0392b', '#ff7a59', '#000000'] },
      { ...GOOD, a: ['red', '#ff7a59'] },
      { ...GOOD, a: ['#c0392b;background:url(x)', '#ff7a59'] },
      { ...GOOD, a: ['#c0392', '#ff7a59'] },
      { ...GOOD, a: [0xc0392b, '#ff7a59'] },
      { ...GOOD, a: { 0: '#c0392b', 1: '#ff7a59', length: 2 } },
      { ...GOOD, r: 'image' },
      { ...GOOD, g: '' },
      { ...GOOD, c: 'round' },
    ];
    for (const data of junk) {
      expect(decodeTheme(code(data)), JSON.stringify(data)).toEqual({ problem: 'junk' });
    }
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    // HTML in the name is only text: the page never puts it in markup.
    expect(decodeTheme(code({ ...GOOD, n: '<img src=x>' }))).toHaveProperty(
      'theme.name',
      '<img src=x>',
    );
  });
});
