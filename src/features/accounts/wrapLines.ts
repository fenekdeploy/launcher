/**
 * Lines of `text` no wider than `width` by `measure`: broken at spaces, and a word wider
 * than a line (or a script written without spaces) broken between its characters.
 */
export function wrapLines(
  measure: (text: string) => number,
  text: string,
  width: number,
): string[] {
  const lines: string[] = [];
  let line = '';
  const graphemes = (word: string) =>
    Array.from(
      new Intl.Segmenter(undefined, { granularity: 'grapheme' }).segment(word),
      (s) => s.segment,
    );
  for (const word of text.split(/\s+/).filter((w) => w !== '')) {
    const next = line === '' ? word : `${line} ${word}`;
    if (measure(next) <= width) {
      line = next;
      continue;
    }
    if (line !== '') lines.push(line);
    line = '';
    if (measure(word) <= width) {
      line = word;
      continue;
    }
    for (const piece of graphemes(word)) {
      if (line !== '' && measure(line + piece) > width) {
        lines.push(line);
        line = piece;
      } else {
        line += piece;
      }
    }
  }
  if (line !== '') lines.push(line);
  return lines;
}
