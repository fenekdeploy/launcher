import { describe, expect, it } from 'vitest';
import { contrast } from '../themes/colour';
import { PRESETS, themeTokens } from '../themes/palette';
import { PAGE_TOKENS, hexOf, lookCode } from './pageLook';

// The launcher's own looks (src/styles/tokens.css), as the server knows them
// (services/oauth/src/look.rs).
const LIGHT = [
  '#f3f5f0',
  '#ffffff',
  '#eef2ec',
  '#d6ded8',
  '#b9c6bd',
  '#15231c',
  '#5b6b61',
  '#1e7a4c',
  '#176a41',
  '#ffffff',
  '#145a36',
  '#1e7a4c',
  '#fbe4e0',
  '#9a3b2e',
];
const DARK = [
  '#0f1713',
  '#16211b',
  '#121c17',
  '#263a2f',
  '#36503f',
  '#e6efe9',
  '#9db3a6',
  '#3dd68c',
  '#5be0a0',
  '#0e2a1e',
  '#8fd9b4',
  '#3dd68c',
  '#3a1f1c',
  '#f08a7a',
];

/** As the browser gives a computed colour back. */
function rgb(hex: string): string {
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
  return `rgb(${String(r)}, ${String(g)}, ${String(b)})`;
}

function reader(colours: string[]) {
  return (token: string) => rgb(colours[PAGE_TOKENS.indexOf(token as never)] ?? '#000000');
}

describe('pageLook', () => {
  it('makes the code the account pages read, light and dark', () => {
    expect(lookCode(reader(LIGHT))).toBe(
      'lf3f5f0ffffffeef2ecd6ded8b9c6bd15231c5b6b611e7a4c176a41ffffff145a361e7a4cfbe4e09a3b2e',
    );
    expect(lookCode(reader(DARK))).toBe(
      'd0f171316211b121c17263a2f36503fe6efe99db3a63dd68c5be0a00e2a1e8fd9b43dd68c3a1f1cf08a7a',
    );
  });

  it('sends nothing when a colour is not a plain one', () => {
    for (const odd of [
      '',
      'transparent',
      'rgba(1, 2, 3, 0.5)',
      'rgb(300, 0, 0)',
      'color(srgb 1 0 0)',
    ]) {
      expect(hexOf(odd)).toBeNull();
      expect(lookCode((token) => (token === 'focus' ? odd : 'rgb(1, 2, 3)'))).toBeUndefined();
    }
    expect(hexOf('rgba(1, 2, 3, 1)')).toBe('010203');
  });
});

// The pairs the server checks before it takes a look (services/oauth/src/look.rs):
// a ready theme that failed them would open the account pages in their own colours.
const SERVER_PAIRS: [string, string, number][] = [
  ['text', 'bg', 4.5],
  ['text', 'surface', 4.5],
  ['text', 'surface-sunken', 4.5],
  ['text-muted', 'bg', 4.5],
  ['text-muted', 'surface', 4.5],
  ['accent-contrast', 'accent', 4.5],
  ['accent-text', 'surface', 4.5],
  ['accent-text', 'bg', 4.5],
  ['danger-text', 'danger-bg', 4.5],
  ['focus', 'surface', 3],
];

describe('every ready theme reaches the account pages', () => {
  const base = (dark: boolean) =>
    Object.fromEntries(PAGE_TOKENS.map((t, i) => [`--color-${t}`, (dark ? DARK : LIGHT)[i]]));
  for (const ready of PRESETS) {
    for (const dark of [false, true]) {
      for (const high of [false, true]) {
        it(`${ready.name}, ${dark ? 'dark' : 'light'}${high ? ', high contrast' : ''}`, () => {
          const tokens = {
            ...base(dark),
            ...themeTokens(dark ? ready.dark : ready.light, dark, high),
          };
          const code = lookCode((t) => rgb(tokens[`--color-${t}`] ?? ''));
          expect(code?.startsWith(dark ? 'd' : 'l')).toBe(true);
          for (const [a, b, need] of SERVER_PAIRS) {
            const ratio = contrast(tokens[`--color-${a}`] ?? '', tokens[`--color-${b}`] ?? '');
            expect(ratio, `${a} / ${b}`).toBeGreaterThanOrEqual(need - 0.02);
          }
        });
      }
    }
  }
});
