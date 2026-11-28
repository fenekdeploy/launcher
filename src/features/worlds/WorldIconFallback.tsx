import styles from './PixelArt.module.css';
import { pixelRects } from './pixelArt';

/* A grass block seen from the side, 16 × 16: grass, its ragged edge, dirt with stones. */
const ROWS = [
  'gggggggggggggggg',
  'gggggggggggggggg',
  'gggLgggggggLgggg',
  'ggggggggGggggggg',
  'gGggggGGgggGGggg',
  'GGGgGGGGGGGGGGGG',
  'GGGGGGGGGGGGGGGG',
  'dddddddddddddddd',
  'dddrrddddddddddd',
  'ddddddddddddrrdd',
  'dddddddddddddddd',
  'drddddddddCddddd',
  'ddddddrrdddddddd',
  'dddddddddddddddd',
  'ddddddddddddddrd',
  'ddCddddddddddddd',
];

const palette = { g: 'grass', L: 'leavesLight', G: 'soil', d: 'dirt', r: 'stone', C: 'coal' };

const rects = pixelRects(ROWS, palette);

/**
 * The icon of a single-player save that has no icon.png of its own: a grass block in
 * the picture's colours, so it fits beside WorldsHero in both themes. Decorative; the
 * save's name is the text next to it.
 */
export function WorldIconFallback({ className }: { className?: string | undefined }) {
  return (
    <svg
      className={[styles.icon, className].filter(Boolean).join(' ')}
      viewBox="0 0 16 16"
      shapeRendering="crispEdges"
      aria-hidden="true"
      focusable="false"
    >
      {rects.map((r) => (
        <rect
          key={`${String(r.x)},${String(r.y)}`}
          x={r.x}
          y={r.y}
          width={r.w}
          height={1}
          fill={r.fill}
        />
      ))}
    </svg>
  );
}
