import { describe, expect, it } from 'vitest';
import type { OwnTheme } from '../../lib/contracts';
import { contrast } from './colour';
import { ACCENTS, contrastPairs, ownLook, PRESETS, themeTokens } from './palette';

function failing(tokens: Record<string, string>): string[] {
  return contrastPairs(tokens)
    .filter(([, a, b]) => contrast(a, b) < 4.5)
    .map(([name, a, b]) => `${name}: ${a} on ${b} = ${contrast(a, b).toFixed(2)}`);
}

describe('theme colours', () => {
  for (const preset of PRESETS) {
    for (const isDark of [false, true]) {
      for (const highContrast of [false, true]) {
        it(`${preset.name} ${isDark ? 'dark' : 'light'}${highContrast ? ' high contrast' : ''} reads at 4.5:1`, () => {
          const look = isDark ? preset.dark : preset.light;
          expect(failing(themeTokens(look, isDark, highContrast))).toEqual([]);
        });
      }
    }
  }

  it('keeps every own theme readable, whatever the accent, rail and ground', () => {
    const accents = [
      ...ACCENTS.map((a) => [a.light, a.dark] as const),
      ['#ffffff', '#000000'] as const,
      ['#ffff00', '#ffff00'] as const,
      ['#000000', '#ffffff'] as const,
      ['#808080', '#808080'] as const,
    ];
    const problems: string[] = [];
    for (const base of PRESETS) {
      for (const [accentLight, accentDark] of accents) {
        for (const rail of ['base', 'accent', 'graphite', 'ground'] as const) {
          for (const ground of ['base', 'neutral', 'warm', 'cold'] as const) {
            const theme: OwnTheme = {
              id: 't',
              name: 'T',
              base: base.name,
              accentLight,
              accentDark,
              rail,
              ground,
              corners: 'soft',
            };
            for (const isDark of [false, true]) {
              for (const line of failing(themeTokens(ownLook(theme, isDark), isDark))) {
                problems.push(
                  `${base.name} ${accentLight}/${accentDark} ${rail} ${ground} ${String(isDark)} ${line}`,
                );
              }
            }
          }
        }
      }
    }
    expect(problems.slice(0, 20)).toEqual([]);
  });

  it('only gives colours and alpha colours', () => {
    const tokens = themeTokens((PRESETS[3] as (typeof PRESETS)[number]).dark, true);
    for (const value of Object.values(tokens)) {
      expect(value).toMatch(/^(#[0-9a-f]{6}|rgb\(\d+ \d+ \d+ \/ \d+%\))$/);
    }
  });
});
