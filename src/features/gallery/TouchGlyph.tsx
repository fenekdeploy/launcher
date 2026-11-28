import { TOUCH_RUNS, type TouchGlyphName } from './touchRuns';

/** One of the game's touch button pictures, in the text's colour. */
export function TouchGlyph({ name, size = 20 }: { name: TouchGlyphName; size?: number }) {
  const runs = TOUCH_RUNS[name];
  const rects = [];
  for (let i = 0; i + 2 < runs.length; i += 3) {
    const x = runs.charCodeAt(i) - 97;
    const y = runs.charCodeAt(i + 1) - 97;
    const w = runs.charCodeAt(i + 2) - 97;
    rects.push(<rect key={i} x={x} y={y} width={w} height={1} />);
  }
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="currentColor"
      shapeRendering="crispEdges"
      aria-hidden="true"
    >
      {rects}
    </svg>
  );
}
