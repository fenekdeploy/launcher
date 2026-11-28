import { strings } from '../../lib/strings';
import styles from './PixelArt.module.css';
import { pixelRects } from './pixelArt';

/* The picture, one character per pixel: 60 × 36 (5:3). Each character names a colour
   in `palette`, which is a `--art-*` token (tokens.css): by day in the light theme,
   by night in the dark one. Edit it like text; `pixelRects` turns it into rectangles. */
const ROWS = [
  '............................................................',
  '...*..................cccc.*..................*.....ss......',
  '..................*.cccccccc.......................ssss.....',
  '......cccc...............................ccc......ssssss....',
  '....cccccccc.....................*.....cccccc.....ssssss....',
  '...........*.......................................ssss.....',
  '............................rrrr....................ss......',
  '.......................kkkk..rr..........................*..',
  '......llll............kkkkkk.rr.........*...................',
  '....llllllll.........kkkkkkkkrr.............................',
  '...lllllllLll.......kkkkkkkkkrr.............................',
  '...llLlllllll.*....kkkkkkkkkkkk.............................',
  '..llllllllllll....kkkkkkkkkkkkkk....*.......................',
  '..llllLlllllll...kkkkkkkkkkkkkkkk...........................',
  '..llllllllLlll..kkkkkkkkkkkkkkkkkk..bbbbb.......BBBBB..EEEEE',
  '...llllllllll..kkkkkkkkkkkkkkkkkkkk.baaab....c..BAAAB..EDDDE',
  '....llllllll....pppppppppppppppppp..aeaea.a.....AeAeA..DeDeD',
  '~~~~~~llll~~~~~~ppnPnppppppppnPnpp~~aaaaa~a~c~~~AAAAA~~DDDDD',
  '~~~~~~~tt~~~~~~~ppnPnppppppppnPnpp~~mmmmm~a~~~~~uuuuu~~vvvvv',
  'hhhhh~~tt~~~~hhhppnPnppffffppnPnpp~~mmmmmm~~o~~Auuuuu~Dvvvvv',
  'hhhhhhhtt~~hhhhhPPPPPPPffffPPPPPPP~~mmmmmhhooohhuuuuu~hvvvvv',
  'hhhhhhhtthhhhhhhpppppppffffppppppp~hmmmmmhhoOohhuuuuuhhvvvvv',
  'hhhhhhhtthhhhhhhpppppppffnfppppppphhjjjjjhooOoohJJJJJhhKKKKK',
  'gggggggttgggggggpppppppffffpppppppwwjjjjjWoOOOowJJJJJWWKKKKK',
  'gggggggttgggggggpppppppffffpppppppwwjjjjjwtttttWJJJJJwwKKKKK',
  'gggggggttgggggggpppppppffffpppppppwwjjjjjWWtttwwJJJJJwwKKKKK',
  'ggggggggggggggggggggggrrrrrrggggggggggggggggggqqqqqqqqqqqqqq',
  'ggggggggggggggggggggggggggggggggggggggggggggggggggqqqqqqqqqq',
  'GGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGGG',
  'ddddddrddddddddddddddddddddddddddddddddddddddddddddddddddddd',
  'dddddddddddddddddrrddddddddddddddddddddddddddrrddddddddddrrd',
  'ddrrdddddddddddddddddddddddddddrrddddddddddddddddddddddddddd',
  'ddddddddddddrrddddddddddddddddddddddddddddCdddddrddddddddddd',
  'ddddddddddddddddddddddddrrddddddddddddddddddddddddddrrdddddd',
  'dddddddddrrdddddddddCdddddddddddddddddrrdddddddddddddddddddd',
  'dddddddddddddddddddddCddddddrrdddddddddddddddddddddddddCdddd',
];

const palette = {
  '.': 'sky',
  '~': 'haze',
  '*': 'star',
  s: 'sun',
  c: 'cloud',
  h: 'hill',
  g: 'grass',
  G: 'soil',
  d: 'dirt',
  r: 'stone',
  C: 'coal',
  w: 'water',
  W: 'waterLight',
  q: 'path',
  t: 'trunk',
  l: 'leaves',
  L: 'leavesLight',
  p: 'plank',
  P: 'plankDark',
  k: 'roof',
  f: 'door',
  n: 'window',
  o: 'fire',
  O: 'fireCore',
  e: 'eye',
  a: 'skin1',
  b: 'hair1',
  m: 'shirt1',
  j: 'pants1',
  A: 'skin2',
  B: 'hair2',
  u: 'shirt2',
  J: 'pants2',
  D: 'skin3',
  E: 'hair3',
  v: 'shirt3',
  K: 'pants3',
};

const rects = pixelRects(ROWS, palette);

/**
 * The picture at the top of the Worlds screen (redesign): three players at a house
 * by a lake. The host waves at the door, a friend stands at the fire, a third walks in
 * along the path (a friend joining the world). No text, so it needs no mirroring.
 * It fills its container's width; the container clips its corners. With `cover` it
 * fills the container's box instead, cut to it from the middle.
 */
export function WorldsHero({
  className,
  cover = false,
}: {
  className?: string | undefined;
  cover?: boolean;
}) {
  return (
    <svg
      className={[styles.art, className].filter(Boolean).join(' ')}
      viewBox="0 0 60 36"
      preserveAspectRatio={cover ? 'xMidYMid slice' : undefined}
      shapeRendering="crispEdges"
      role="img"
      aria-label={strings.worlds.heroAlt}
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
