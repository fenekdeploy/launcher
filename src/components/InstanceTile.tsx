import { useIconSource } from '../features/instances/icons/iconSources';
import {
  artOf,
  artLayers,
  autoKey,
  lookOf,
  type IconLook,
} from '../features/instances/icons/installIcon';
import styles from './InstanceTile.module.css';

/** The sizes a tile is drawn at: list rows (32, 40), the chosen installation (56) and
 * the big screen's tiles (96). */
export type InstanceTileSize = 32 | 40 | 56 | 96;

const sizes: Record<InstanceTileSize, string | undefined> = {
  32: styles.small,
  40: styles.medium,
  56: styles.large,
  96: styles.huge,
};

interface InstanceTileProps {
  /** The installation's id; its picture comes from the installations' pictures. */
  id: string;
  size?: InstanceTileSize;
  /** A picture to show instead of the installation's own, as the picker previews it. */
  look?: IconLook | undefined;
  className?: string | undefined;
}

/** A pixel picture drawn crisp on its grid (32 × 32), one path a colour. */
export function ArtPicture({ look }: { look: Extract<IconLook, { kind: 'art' }> }) {
  const art = artOf(look.key);
  const width = art.rows[0]?.length ?? 32;
  return (
    <svg
      className={styles.art}
      viewBox={`0 0 ${String(width)} ${String(art.rows.length)}`}
      shapeRendering="crispEdges"
      aria-hidden="true"
      focusable="false"
    >
      {artLayers(art).map((layer) => (
        <path key={layer.fill} d={layer.d} fill={layer.fill} />
      ))}
    </svg>
  );
}

/**
 * The picture standing for an installation: its own picture, a chosen pixel
 * picture on its ground, a modpack's catalog icon, or one the launcher picks from
 * its version and loader. Decorative: the name says it.
 */
export function InstanceTile({ id, size = 40, look, className }: InstanceTileProps) {
  const source = useIconSource(id);
  const shown: IconLook =
    look ??
    (source !== null
      ? lookOf(source)
      : { kind: 'art', key: autoKey({ id, versionId: '', loader: null }), ground: null });
  const classes = [styles.tile, sizes[size], className].filter(Boolean).join(' ');
  if (shown.kind === 'image') {
    return (
      <span className={classes} aria-hidden="true">
        <img className={styles.image} src={shown.src} alt="" draggable={false} />
      </span>
    );
  }
  return (
    <span
      className={classes}
      style={shown.ground !== null ? { background: shown.ground } : undefined}
      aria-hidden="true"
    >
      <ArtPicture look={shown} />
    </span>
  );
}
