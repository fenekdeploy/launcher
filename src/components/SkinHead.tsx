import { useCallback, useEffect, useState } from 'react';
import { cutHead, cutHeads, keepCutHead } from './cutHeads';
import styles from './SkinHead.module.css';

/** The face of plainSkin() (features/skins/textures.ts) with its hat layer, row by row, for
 * a player whose skin is not known: our fennec from the app icon, never
 * the game's default skins. */
const DEFAULT_FACE = [
  'GLPOOPLG',
  'GPPPOPPG',
  'PPPPPPPP',
  'PEWPPEWP',
  'PEEPPEEP',
  'CCCCCCCC',
  'CCCMMCCC',
  'CCCCCCCC',
];

const FACE_COLORS: Record<string, string> = {
  P: '#f3c49a',
  O: '#e6a877',
  C: '#fdefd8',
  E: '#023633',
  W: '#ffffff',
  M: '#c0504a',
  G: '#4f8550',
  L: '#a7c382',
};

interface SkinHeadProps {
  /** The skin as a data: URL (a 64×64 skin, an HD one, or a vertical strip of frames), or null. */
  texture: string | null;
  /** A head the core already cut (`skinsHeads`, `skinsMicrosoftHeads`): a square PNG as a
   * data: URL, drawn in place of one cut from `texture`. */
  head?: string | null;
  /** Pixels on screen; the head is square. */
  size?: number;
  className?: string | undefined;
}

/** The default face as SVG squares: no canvas until a real skin is known. */
function DefaultHead({ size, className }: { size: number; className: string }) {
  return (
    <svg
      className={className}
      viewBox="0 0 8 8"
      width={size}
      height={size}
      shapeRendering="crispEdges"
      aria-hidden="true"
      focusable="false"
    >
      {DEFAULT_FACE.flatMap((row, y) =>
        Array.from({ length: row.length }, (_, x) => row.charAt(x)).map((code, x) => (
          <rect
            key={`${String(x)}-${String(y)}`}
            x={x}
            y={y}
            width={1}
            height={1}
            fill={FACE_COLORS[code]}
          />
        )),
      )}
    </svg>
  );
}

/** The head cut from `texture`: a data: URL, null when it has none, undefined while it is
 * being cut. One cut before is drawn at once. */
function useCutHead(texture: string | null): string | null | undefined {
  const [, setDone] = useState(0);
  const known = texture === null ? null : cutHeads.get(texture);
  useEffect(() => {
    if (texture === null || cutHeads.has(texture)) return;
    let live = true;
    void cutHead(texture).then((head) => {
      keepCutHead(texture, head);
      if (live) setDone((n) => n + 1);
    });
    return () => {
      live = false;
    };
  }, [texture]);
  return known;
}

/**
 * The front of a player's head from their skin, the hat layer over the face, the
 * way Minecraft draws it: the avatar of a player everywhere in the launcher.
 */
export function SkinHead({ texture, head = null, size = 32, className }: SkinHeadProps) {
  // The picture that would not load or has no head in it: the default face stands in.
  const own = useCutHead(head === null && isPng(texture) ? texture : null);
  const shown = head ?? (own === undefined ? null : own);
  const [failed, setFailed] = useState<string | null>(null);
  const fail = useCallback(() => {
    setFailed(shown);
  }, [shown]);
  const classes = [styles.head, className].filter(Boolean).join(' ');
  if (shown === null || shown === failed || !isPng(shown)) {
    return <DefaultHead size={size} className={classes} />;
  }
  return (
    <img
      className={classes}
      src={shown}
      width={size}
      height={size}
      alt=""
      aria-hidden="true"
      draggable={false}
      onError={fail}
    />
  );
}

function isPng(url: string | null): url is string {
  return url !== null && url.startsWith('data:image/png;base64,');
}
