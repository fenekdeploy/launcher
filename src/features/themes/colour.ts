/** Colour arithmetic for themes: mixing, contrast and readable shades. */

/** `#rrggbb` as its three channels, 0–255. */
function channels(hex: string): [number, number, number] {
  return [
    parseInt(hex.slice(1, 3), 16),
    parseInt(hex.slice(3, 5), 16),
    parseInt(hex.slice(5, 7), 16),
  ];
}

function hexOf(rgb: readonly number[]): string {
  return `#${rgb
    .map((v) =>
      Math.round(Math.max(0, Math.min(255, v)))
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`;
}

/** `a` moved toward `b` by `t` (0 is `a`, 1 is `b`). */
export function mix(a: string, b: string, t: number): string {
  const x = channels(a);
  const y = channels(b);
  return hexOf(x.map((v, i) => v + ((y[i] ?? v) - v) * t));
}

/** Relative luminance (WCAG 2). */
function luminance(hex: string): number {
  const [r, g, b] = channels(hex).map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** The contrast ratio of two colours, 1 to 21. */
export function contrast(a: string, b: string): number {
  const x = luminance(a);
  const y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** The least contrast of a colour against several grounds. */
export function worst(colour: string, grounds: readonly string[]): number {
  return Math.min(...grounds.map((ground) => contrast(colour, ground)));
}

/**
 * `colour` moved toward `toward` (black or white) in small steps until it stands at
 * least `need`:1 against every ground; the colour itself when it already does.
 */
export function readable(
  colour: string,
  grounds: readonly string[],
  need: number,
  toward: string,
): string {
  let shade = colour;
  for (let step = 1; step <= 40 && worst(shade, grounds) < need; step += 1) {
    shade = mix(colour, toward, step / 40);
  }
  return shade;
}

/** White or near-black lettering, whichever reads better on a colour. */
export function letteringOn(colour: string): string {
  return contrast(colour, '#ffffff') >= contrast(colour, '#101010') ? '#ffffff' : '#101010';
}

/** `#rrggbb` as `rgb(r g b / alpha%)`. */
export function withAlpha(hex: string, percent: number): string {
  const [r, g, b] = channels(hex);
  return `rgb(${String(r)} ${String(g)} ${String(b)} / ${String(percent)}%)`;
}
