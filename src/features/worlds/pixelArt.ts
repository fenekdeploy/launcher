/** One horizontal run of pixels of the same colour, in grid units. */
export interface PixelRun {
  x: number;
  y: number;
  w: number;
  /** A CSS `var(--art-*)`, so the picture follows the theme. */
  fill: string;
}

/**
 * Turns a picture written as rows of characters into horizontal runs. Every row must
 * be as long as the first; every character must name a colour in `palette`, which
 * maps it to an `--art-*` token (tokens.css).
 */
export function pixelRects(rows: readonly string[], palette: Record<string, string>): PixelRun[] {
  const width = rows[0]?.length ?? 0;
  const runs: PixelRun[] = [];
  rows.forEach((row, y) => {
    if (row.length !== width)
      throw new Error(`pixel row ${String(y)} is ${String(row.length)} wide, not ${String(width)}`);
    let x = 0;
    while (x < width) {
      const c = row[x] as string;
      const name = palette[c];
      if (name === undefined)
        throw new Error(`pixel row ${String(y)} uses an unknown colour "${c}"`);
      let end = x + 1;
      while (end < width && row[end] === c) end += 1;
      runs.push({ x, y, w: end - x, fill: `var(--art-${name})` });
      x = end;
    }
  });
  return runs;
}
