import { Loading } from '../../components/Loading';
import { useRef } from 'react';
import { onPhone } from '../../lib/phone';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import type { WorldsImportable } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { strings } from '../../lib/strings';
import { gameLabel } from '../instances/loaderLabel';
import { isolate } from '../mods/helpers';
import { WorldIconFallback } from './WorldIconFallback';
import styles from './Worlds.module.css';
import { pngDataUrl } from './pictures';
import { useSaveMap } from './useSaveMap';

interface Props {
  /** The installations' single-player worlds; null while they are read. */
  sources: WorldsImportable[] | null;
  error: string | null;
  onImport: (instanceId: string, save: string) => void;
}

/** A save's bytes, when the core could count them. */
function sizeOf(source: WorldsImportable, index: number): number | null {
  const sizes: unknown = source.sizes;
  const bytes: unknown = Array.isArray(sizes) ? sizes[index] : null;
  return typeof bytes === 'number' && Number.isFinite(bytes) && bytes >= 0 ? bytes : null;
}

/** The longest icon URL taken: a 256×256 PNG, written again by the core, is far less. */
const MAX_ICON = 400_000;

/** A save's icon from the core, only as the PNG data URL it makes. */
function iconOf(source: WorldsImportable, index: number): string | null {
  const icons: unknown = source.icons;
  return pngDataUrl(Array.isArray(icons) ? icons[index] : null, MAX_ICON);
}

/**
 * The single-player worlds of this computer's installations, each with Import: a copy
 * goes into worlds with friends, the original stays where it is (W9).
 */
export function SinglePlayerWorlds({ sources, error, onImport }: Props) {
  const t = strings.worlds.local;
  const saves =
    sources?.flatMap((source) =>
      source.saves.map((save, index) => ({
        source,
        save,
        size: sizeOf(source, index),
        icon: iconOf(source, index),
      })),
    ) ?? null;
  // Nothing to bring in: an empty block is not shown.
  if (error === null && saves?.length === 0) return null;
  return (
    <Panel title={t.title} level={3} help={t.hint}>
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {saves === null && error === null && <Loading label={strings.worlds.loading} />}
      {saves !== null && saves.length > 0 && (
        <ul className={styles.saveGrid}>
          {saves.map(({ source, save, size, icon }) => (
            <SaveTile
              key={`${source.instanceId}/${save}`}
              source={source}
              save={save}
              size={size}
              icon={icon}
              onImport={onImport}
            />
          ))}
        </ul>
      )}
    </Panel>
  );
}

/**
 * One save: its map from above once drawn (with its icon on it), else its icon; its
 * name, installation and size; Import.
 */
function SaveTile({
  source,
  save,
  size,
  icon,
  onImport,
}: {
  source: WorldsImportable;
  save: string;
  size: number | null;
  icon: string | null;
  onImport: (instanceId: string, save: string) => void;
}) {
  const t = strings.worlds.local;
  const tile = useRef<HTMLLIElement>(null);
  const map = useSaveMap({ kind: 'save', instanceId: source.instanceId, save }, tile);
  const facts = {
    installation: isolate(source.instanceName),
    game: gameLabel({ versionId: source.minecraft, loader: source.loader }),
  };
  return (
    <li ref={tile} className={styles.save}>
      <div className={styles.savePicture}>
        {typeof map === 'string' ? (
          <>
            <img
              className={styles.saveMap}
              src={map}
              alt={strings.worlds.map.alt({ name: isolate(save) })}
            />
            {icon !== null && (
              <img className={styles.saveBadge} src={icon} alt="" width={32} height={32} />
            )}
          </>
        ) : icon !== null ? (
          <img className={styles.saveIcon} src={icon} alt="" width={64} height={64} />
        ) : (
          <span className={styles.saveIcon} aria-hidden="true">
            <WorldIconFallback />
          </span>
        )}
      </div>
      <div className={styles.saveRow}>
        <span className={styles.saveText}>
          <span className={styles.rowName} dir="auto">
            {save}
          </span>
          <span className={styles.rowMeta}>
            {size === null ? t.meta(facts) : t.metaSize({ ...facts, size: formatBytes(size) })}
          </span>
        </span>
        <div className={styles.saveAction}>
          {!onPhone() && (
            <Button
              size="small"
              aria-label={t.importNamed({ name: isolate(save) })}
              onClick={() => {
                onImport(source.instanceId, save);
              }}
            >
              {strings.worlds.import.submit}
            </Button>
          )}
        </div>
      </div>
    </li>
  );
}
