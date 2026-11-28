import { useId, useLayoutEffect, useRef, useState } from 'react';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { strings } from '../../lib/strings';
import type { InstallIconKey } from './icons/art';
import { iconName, installIconKeys } from './icons/installIcon';
import styles from './IconPicks.module.css';

/** The pictures offered at once after the launcher's own; every other is a press away. */
const PICKS: readonly InstallIconKey[] = [
  'crafting_table',
  'pickaxe',
  'diamond',
  'chest',
  'creeper',
  'sword',
  'tnt',
  'ender_pearl',
];

/** The row's pictures in order: the chosen few first, then every other. */
function everyPick(): InstallIconKey[] {
  return [...PICKS, ...installIconKeys().filter((key) => !PICKS.includes(key))];
}

interface IconPicksProps {
  /** The picture the launcher picks itself, first in the row. */
  auto: InstallIconKey;
  /** A pixel picture chosen; null keeps the launcher's own; undefined is neither (a
   * picture of the player's own). */
  value: InstallIconKey | null | undefined;
  onChange: (key: InstallIconKey | null) => void;
  /** Pictures in the row after the launcher's own at least; more come while the row
   * has room for them on its line. */
  count?: number;
  /** The ground the pictures are shown on; null leaves each its own. */
  ground?: string | null;
}

/**
 * A new installation's picture: the launcher's own first, a row of pixel
 * pictures as radio buttons, and every picture in a dialog. One chosen there takes
 * the row's last place.
 */
export function IconPicks({
  auto,
  value,
  onChange,
  count = PICKS.length,
  ground = null,
}: IconPicksProps) {
  const t = strings.instances.start;
  const labelId = useId();
  const [all, setAll] = useState(false);
  // How many squares fit on the row's line, measured: a wide window shows more pictures,
  // a narrow one the first `count`.
  const box = useRef<HTMLDivElement>(null);
  const [fits, setFits] = useState(0);
  useLayoutEffect(() => {
    const row = box.current;
    if (row === null || typeof ResizeObserver === 'undefined') return;
    const measure = () => {
      const square = row.firstElementChild;
      const width = square instanceof HTMLElement ? square.offsetWidth : 0;
      if (width === 0) return;
      const gap = parseFloat(getComputedStyle(row).columnGap) || 0;
      setFits(Math.floor((row.clientWidth + gap) / (width + gap)));
    };
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(row);
    return () => {
      watch.disconnect();
    };
  }, []);
  // The launcher's own and "All" take two squares of the line.
  const offered = everyPick().slice(0, Math.max(count, fits - 2));
  const row = value == null || offered.includes(value) ? offered : [...offered.slice(0, -1), value];
  return (
    <>
      <div role="radiogroup" aria-labelledby={labelId} className={styles.pictures}>
        <span id={labelId} className={styles.label}>
          {t.picture}
        </span>
        <div ref={box} className={styles.picks}>
          <button
            type="button"
            role="radio"
            aria-checked={value === null}
            className={styles.pick}
            title={t.pictureAuto({ name: iconName(auto) })}
            aria-label={t.pictureAuto({ name: iconName(auto) })}
            onClick={() => {
              onChange(null);
            }}
          >
            <InstanceTile id="new" size={32} look={{ kind: 'art', key: auto, ground }} />
          </button>
          {row.map((key) => (
            <button
              key={key}
              type="button"
              role="radio"
              aria-checked={value === key}
              className={styles.pick}
              title={iconName(key)}
              aria-label={iconName(key)}
              onClick={() => {
                onChange(key);
              }}
            >
              <InstanceTile id="new" size={32} look={{ kind: 'art', key, ground }} />
            </button>
          ))}
          <button
            type="button"
            className={[styles.pick, styles.all].join(' ')}
            title={t.pictureAll}
            aria-label={t.pictureAll}
            aria-haspopup="dialog"
            onClick={() => {
              setAll(true);
            }}
          >
            <Icon name="grid" size={20} />
          </button>
        </div>
      </div>
      {all && (
        <Dialog
          title={t.pictureAllTitle}
          onClose={() => {
            setAll(false);
          }}
        >
          <div className={styles.allPicks}>
            {installIconKeys().map((key) => (
              <button
                key={key}
                type="button"
                className={styles.pick}
                title={iconName(key)}
                aria-label={iconName(key)}
                aria-pressed={value === key}
                onClick={() => {
                  onChange(key);
                  setAll(false);
                }}
              >
                <InstanceTile id="new" size={40} look={{ kind: 'art', key, ground }} />
              </button>
            ))}
          </div>
        </Dialog>
      )}
    </>
  );
}
