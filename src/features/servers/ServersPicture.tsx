import { strings } from '../../lib/strings';
import styles from '../worlds/PixelArt.module.css';
import { pixelRects } from '../worlds/pixelArt';

/* The picture, one character per pixel: 60 × 36 (5:3), like the Worlds picture, in the
   same `--art-*` colours (tokens.css): by day in the light theme, by night in the dark. */
const ROWS = [
  '............................................................',
  '...*...............................................ss.......',
  '...........................*......................ssss......',
  '.....cccc.........................................ssss......',
  '...cccccccc.*.....tmmmm..................tvvvv.....ss.......',
  '..................tmmmm...........*......tvvvv..............',
  '..................tmm....................tvv................',
  '..................t......................t....*.............',
  '..................t...........*..........t..................',
  '.......*..........t......................t...............*..',
  '...............r.r.r.r................r.r.r.r.....ccc.......',
  '...............rrrrrrr................rrrrrrr...............',
  '...............rRrrrRr................rrRrrrR...............',
  '..llll.........rrrrrrr................rrrrrrr...............',
  '.llllll........rrnnnrr................rrnnnrr...............',
  'lllLllll.......rrnnnrR................rrnnnrr...............',
  'llllllLl.......rrrrrrr.r.r.r.r.r.r.r.rrrrrrrr...............',
  'llLlllll.bbbbb.rrrrrrrrrrrrrrrrrrrrrrrrrrrrrr....BBBBB......',
  '.llllll..baaab.rrrRrrrRrrCCCCCCCCCCrrrRrrrRrr....BAAAB.A....',
  '..lLll...aeaea.rrrrrrrrrrCxxxxxxxxCrrrrrrrrrr....AeAeAA.....',
  '..htth...aaaaa.rrrrrrrrrrCxXxxxXxxCrrrrrrrrrrh...AAAAAu.....',
  'hhhtthhhhamamahRrrrRrrrRrCxxXxXxxxCRrrrRrrrRrhh..uuuuu......',
  'hhhtthhhhmmmmmhrrrrrrrrrrCxxxxxxXxCrrrrrrrrrrhhh.uuuuu......',
  'hhhtthhhhmmmmmhrrrrrrrrrrCxxxXxxxxCrrrrrrrrrrhhhhuuuuu....hh',
  'hhhtthhhhjjjjjhrRrrrRrrrRCxxxxXxxxCrRrrrRrrrRhhhhJJJJJhhhhhh',
  'hhhtthhhhjjjjjhrrrrrrrrrrCxXxxxxXxCrrrrrrrrrrhhhhJJJJJhhhhhh',
  'hhhtthhhhjjhjjhrrrrrrrrrrCxxxxxxxxCrrrrrrrrrrhhhhJJhJJhhhhhh',
  'ggggggggggggggggggggggggggqqqqqqqqgggggggggggggggggggggggggg',
  'ggggggggqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqgggggggg',
  'GGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGG',
  'ddddddddddddddddddddddddddddddddddddrddddddddddddddddddddddd',
  'dddrrdddddddddddddddddCddddddddddddddddddddddddddddddddrrddd',
  'ddddddddddddddddddddddddddddddddddddddddrrdddddddddddddddddd',
  'ddddddddddddddrrdddddddddddddddddddddddddddddddddddddddddddd',
  'ddddddddddddddddddddddddddddddrrddddddddddddddddCddddddddddd',
  'dddddddddCdddddddddddddddddddddddddddddddddddddddddddddddddd',
];

const palette = {
  '.': 'sky',
  '*': 'star',
  s: 'sun',
  c: 'cloud',
  h: 'hill',
  g: 'grass',
  G: 'soil',
  d: 'dirt',
  r: 'stone',
  R: 'stoneDark',
  C: 'coal',
  x: 'portal',
  X: 'portalLight',
  q: 'path',
  t: 'trunk',
  l: 'leaves',
  L: 'leavesLight',
  n: 'window',
  e: 'eye',
  a: 'skin1',
  b: 'hair1',
  m: 'shirt1',
  j: 'pants1',
  A: 'skin2',
  B: 'hair2',
  u: 'shirt2',
  J: 'pants2',
  v: 'shirt3',
};

const rects = pixelRects(ROWS, palette);

/**
 * The picture of a Servers screen with no server to show: a castle with flags and a
 * portal in its wall, one player walking up the path to it and another waving by it.
 * No text, so it needs no mirroring. It fills its container's width.
 */
export function ServersPicture({ className }: { className?: string | undefined }) {
  return (
    <svg
      className={[styles.art, className].filter(Boolean).join(' ')}
      viewBox="0 0 60 36"
      shapeRendering="crispEdges"
      role="img"
      aria-label={strings.servers.picture}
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
