import world from '../../assets/touch-world.webp';
import type { TouchItem } from '../../lib/contracts';
import { TOUCH_RUNS, touchStrips, type TouchGlyphName } from '../gallery/touchRuns';
import { SCREEN } from './touchPlace';
import styles from './TouchCard.module.css';

/** The colours of the game's touch controls (`GameUi.kt`): the same in both themes, as the
 * game is. */
const LOOK = {
  face: '#43584b',
  light: '#b8c7b6',
  edge: '#0b120e',
  text: '#e6efe9',
  base: '#16211b',
  accent: '#3dd68c',
  flat: '#9db3a6',
  ground: '#0f1713',
  hotbar: '#4c6155',
} as const;

/** The outline of a control: a square without its corners. */
function cut(x: number, y: number, w: number, h: number, corner: number): string {
  const [r, b] = [x + w, y + h];
  const n = (value: number) => value.toFixed(2);
  return (
    `M${n(x + corner)} ${n(y)}H${n(r - corner)}L${n(r)} ${n(y + corner)}V${n(b - corner)}` +
    `L${n(r - corner)} ${n(b)}H${n(x + corner)}L${n(x)} ${n(b - corner)}V${n(y + corner)}Z`
  );
}

function Icon({ name, x, y, size }: { name: string; x: number; y: number; size: number }) {
  if (!(name in TOUCH_RUNS)) return null;
  const cell = size / 32;
  return (
    <g fill={LOOK.text}>
      {touchStrips(name as TouchGlyphName).map((strip) => (
        <rect
          key={`${String(strip.x)}-${String(strip.y)}`}
          x={x + (strip.x - 8) * cell}
          y={y + (strip.y - 8) * cell}
          width={strip.w * cell}
          height={cell * 1.04}
        />
      ))}
    </g>
  );
}

function Control({ item, flat, w, h }: { item: TouchItem; flat: boolean; w: number; h: number }) {
  const box = { x: item.x * w, y: item.y * h, w: item.w * w, h: item.h * h };
  const middle = { x: box.x + box.w / 2, y: box.y + box.h / 2 };
  if (item.kind === 'cross') {
    const arm = flat ? 28 : 10;
    const { x, y } = middle;
    return (
      <path
        d={`M${String(x)} ${String(y - arm)}v${String(2 * arm)}M${String(x - arm)} ${String(y)}h${String(2 * arm)}`}
        stroke={LOOK.text}
        strokeWidth={flat ? 9 : 2}
      />
    );
  }
  if (flat) {
    return item.kind === 'base' ? (
      <rect {...rect(box)} rx={8} fill="none" stroke={LOOK.flat} strokeWidth={9} />
    ) : (
      <rect {...rect(box)} rx={6} fill={LOOK.flat} opacity={item.seen} />
    );
  }
  const scale = Math.min(box.w, box.h) / 50;
  if (item.kind === 'base') {
    return (
      <g opacity={item.seen}>
        <path
          d={cut(box.x, box.y, box.w, box.h, 5)}
          fill={LOOK.base}
          fillOpacity={0.3}
          stroke={LOOK.edge}
          strokeWidth={2}
        />
        <path
          d={`M${String(middle.x - 12)} ${String(box.y + 3)}h24`}
          stroke={LOOK.accent}
          strokeWidth={2}
        />
      </g>
    );
  }
  const inset = 2.5 * scale;
  const word = item.word ?? '';
  return (
    <g opacity={item.seen * 0.9}>
      <path
        d={cut(box.x + 1, box.y + 1, box.w - 2, box.h - 2, 4 * scale)}
        fill={LOOK.face}
        stroke={LOOK.edge}
        strokeWidth={2}
      />
      <rect
        x={box.x + inset}
        y={box.y + 1}
        width={box.w - 2 * inset}
        height={3 * scale}
        fill={LOOK.light}
      />
      <rect
        x={box.x + inset}
        y={box.y + box.h - 1 - 4 * scale}
        width={box.w - 2 * inset}
        height={4 * scale}
        fill={LOOK.edge}
      />
      {item.icon !== undefined && (
        <Icon name={item.icon} x={middle.x} y={middle.y} size={Math.min(box.w, box.h)} />
      )}
      {word !== '' && (
        <text
          x={middle.x}
          y={middle.y}
          dominantBaseline="central"
          textAnchor="middle"
          fontWeight={700}
          fontSize={Math.min(15 * scale, ((box.w - 8 * scale) / word.length) * 1.7)}
          fill={LOOK.text}
        >
          {word}
        </text>
      )}
    </g>
  );
}

const rect = (box: { x: number; y: number; w: number; h: number }) => ({
  x: box.x,
  y: box.y,
  width: box.w,
  height: box.h,
});

/** A picture of a layout: its controls over the game, or as flat shapes on a small tile. */
export function TouchPicture({
  items,
  width = SCREEN.width,
  height = SCREEN.height,
  flat = false,
}: {
  /** null while the phone places them. */
  items: readonly TouchItem[] | null;
  width?: number;
  height?: number;
  flat?: boolean;
}) {
  // The controls keep their size against the screen's height on every phone.
  const h = SCREEN.height;
  const w = (width / height) * h;
  return (
    <svg
      className={flat ? styles.preview : styles.picture}
      viewBox={`0 0 ${String(w)} ${String(h)}`}
      aria-hidden="true"
      focusable="false"
      // The screen is the same for every language: the hands decide where buttons are.
      direction="ltr"
    >
      {flat ? (
        <>
          <rect width={w} height={h} fill={LOOK.ground} />
          <path
            d={`M${String(w / 2 - 159)} ${String(h - 34)}h318v34h-318z`}
            fill="none"
            stroke={LOOK.hotbar}
            strokeWidth={7}
          />
        </>
      ) : (
        <image href={world} width={w} height={h} preserveAspectRatio="xMidYMax slice" />
      )}
      {items?.map((item, i) => (
        // The controls have no names of their own; a picture is drawn whole each time.
        <Control key={i} item={item} flat={flat} w={w} h={h} />
      ))}
    </svg>
  );
}
