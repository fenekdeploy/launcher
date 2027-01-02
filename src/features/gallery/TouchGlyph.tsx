import { touchStrips, type TouchGlyphName } from './touchRuns';

/** One of the game's touch button pictures, in the text's colour. */
export function TouchGlyph({ name, size = 20 }: { name: TouchGlyphName; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="currentColor"
      shapeRendering="crispEdges"
      aria-hidden="true"
    >
      {touchStrips(name).map(({ x, y, w }) => (
        <rect key={`${String(x)}-${String(y)}`} x={x} y={y} width={w} height={1} />
      ))}
    </svg>
  );
}
