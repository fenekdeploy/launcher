// 3D cosmetics: the catalog's cards to try on, and the stage with the tried items
// on. The wardrobe shows them before the account too; only a signed-in one wears them,
// through the account (decorData.ts has the rest).
import { useEffect, useId, useMemo, useState } from 'react';
import a11y from '../../components/a11y.module.css';
import { PickList } from '../../components/PickList';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Segmented } from '../../components/Segmented';
import type { DecorCatalog, DecorItem, Trophy } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { numberLocale, strings } from '../../lib/strings';
import {
  DECOR_FILTERS,
  DECOR_GROUP,
  type DecorFilter,
  decorName,
  decorOpen,
  toggleDecor,
  useStageDecor,
} from './decorData';
import { type Outfit, SkinStage, type SkinStageProps } from './SkinStage';
import {
  type TrophyEntry,
  type TrophyLooks,
  toggleTrophy,
  useStageTrophies,
} from '../achievements/trophies';
import { useTrophyPicture } from '../achievements/rewards';
import styles from './Skins.module.css';

const previews = new Map<string, Promise<string>>();

function usePreview(hash: string): string | null {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    let asked = previews.get(hash);
    if (asked === undefined) {
      asked = ipc.skinsDecorPreview(hash);
      previews.set(hash, asked);
      asked.catch(() => previews.delete(hash));
    }
    asked
      .then((url) => {
        if (live) setSrc(url);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [hash]);
  return src;
}

function DecorCard({
  item,
  tried,
  locked,
  onTry,
}: {
  item: DecorItem;
  tried: boolean;
  locked: boolean;
  onTry: () => void;
}) {
  const d = strings.accounts.skins.decor;
  const src = usePreview(item.preview);
  const name = decorName(item.id);
  const lock = item.unlock === 'special' ? d.special : d.reward;
  return (
    <li className={styles.card} data-trying={tried || undefined}>
      <button
        type="button"
        className={styles.cardTry}
        aria-pressed={tried}
        aria-label={strings.accounts.skins.tryOn.tryOn({ name })}
        onClick={onTry}
      >
        <span className={[styles.cardPicture, styles.decorPicture].join(' ')} aria-hidden="true">
          {src !== null && (
            <img src={src} alt="" className={styles.decorImage} data-locked={locked || undefined} />
          )}
        </span>
        <span className={styles.cardName}>
          <span className={styles.cardNameText} dir="auto">
            {name}
          </span>
        </span>
        <span className={[styles.hint, styles.decorLine].join(' ')}>
          {item.texture.frames > 1 && (
            <span className={styles.decorIcon} title={strings.accounts.skins.create.animation}>
              <Icon name="animated" size={14} />
            </span>
          )}
          {locked ? (
            <>
              <Icon name={item.unlock === 'special' ? 'verified' : 'star'} size={14} />
              {lock}
            </>
          ) : (
            d.free
          )}
        </span>
      </button>
      {(tried || locked) && (
        <span className={tried ? styles.wornTag : styles.fitTag}>{tried ? d.trying : lock}</span>
      )}
    </li>
  );
}

/** A trophy's card: its item pushed out, the achievement's name, a key while closed. */
function TrophyCard({
  entry,
  icons,
  tried,
  onTry,
}: {
  entry: TrophyEntry;
  icons: Readonly<Record<string, string>>;
  tried: boolean;
  onTry: () => void;
}) {
  const d = strings.accounts.skins.decor;
  const src = useTrophyPicture(entry.item, icons);
  const name = entry.name ?? strings.achievements.rewards.trophy;
  return (
    <li className={styles.card} data-trying={tried || undefined}>
      <button
        type="button"
        className={styles.cardTry}
        aria-pressed={tried}
        aria-label={strings.accounts.skins.tryOn.tryOn({ name })}
        onClick={onTry}
      >
        <span className={[styles.cardPicture, styles.decorPicture].join(' ')} aria-hidden="true">
          {src !== null && (
            <img
              src={src}
              alt=""
              className={styles.decorImage}
              data-locked={!entry.held || undefined}
            />
          )}
        </span>
        <span className={styles.cardName}>
          <span className={styles.cardNameText} dir="auto">
            {name}
          </span>
        </span>
        <span className={[styles.hint, styles.decorLine].join(' ')}>
          <Icon name="star" size={14} />
          {d.filters.trophies}
        </span>
      </button>
      {(tried || !entry.held) && (
        <span className={tried ? styles.wornTag : styles.fitTag}>
          {tried ? d.trying : d.reward}
        </span>
      )}
    </li>
  );
}

/** The trophies a picker shows: every one, the icons by item, and those tried on. */
export interface TrophyPick {
  entries: readonly TrophyEntry[];
  looks: TrophyLooks;
  tried: readonly Trophy[];
  onTry: (trophies: Trophy[]) => void;
}

interface PickerProps {
  catalog: DecorCatalog;
  tried: readonly string[];
  /** The reward and special items opened for the account; null before it signs in. */
  open: readonly string[] | null;
  onTry: (ids: string[]) => void;
  /** The trophies; null while they come, left out where none are worn. */
  trophies?: TrophyPick | null;
}

/** The cards of the catalog, by where an item goes; and the trophies. */
export function DecorPicker({ catalog, tried, open, onTry, trophies }: PickerProps) {
  const d = strings.accounts.skins.decor;
  const [filter, setFilter] = useState<DecorFilter>('all');
  const opened = open ?? [];
  const shown = catalog.items.filter(
    (i) => filter === 'all' || (filter !== 'trophies' && DECOR_GROUP[i.slot] === filter),
  );
  const unlocked =
    filter === 'trophies'
      ? (trophies?.entries.filter((t) => t.held).length ?? 0)
      : catalog.items.filter((i) => decorOpen(i, opened)).length;
  const all = filter === 'trophies' ? (trophies?.entries.length ?? 0) : catalog.items.length;
  const groups = useMemo(() => new Set(catalog.items.map((i) => DECOR_GROUP[i.slot])), [catalog]);
  const labelId = useId();
  // A phone has no room for them in a row: they fold into a list.
  const filters = DECOR_FILTERS.filter(
    (f) => f === 'all' || (f === 'trophies' ? trophies !== undefined : groups.has(f)),
  ).map((f) => ({ value: f, label: d.filters[f] }));
  const unlockedHelp = useMemo(
    () => (
      <span className={styles.decorHelp}>
        <span>{d.unlockedHelp}</span>
        <span className={styles.decorLegend}>
          <span className={styles.decorLegendItem}>
            <Icon name="animated" size={14} />
            {strings.accounts.skins.create.animation}
          </span>
          <span className={styles.decorLegendItem}>
            <Icon name="star" size={14} />
            {d.reward}
          </span>
          <span className={styles.decorLegendItem}>
            <Icon name="verified" size={14} />
            {d.special}
          </span>
        </span>
      </span>
    ),
    [d],
  );
  return (
    <>
      <div className={styles.fitBar}>
        {onPhone() ? (
          <>
            <span id={labelId} className={a11y.visuallyHidden}>
              {d.filtersLabel}
            </span>
            <PickList
              labelledBy={labelId}
              value={filter}
              options={filters.map((f) => ({ ...f, text: f.label }))}
              onChange={(v) => {
                setFilter(v as DecorFilter);
              }}
            />
          </>
        ) : (
          <Segmented
            compact
            label={d.filtersLabel}
            options={filters}
            value={filter}
            onChange={setFilter}
          />
        )}
        <span className={styles.hint}>
          {d.unlocked({
            open: unlocked.toLocaleString(numberLocale()),
            all: all.toLocaleString(numberLocale()),
          })}{' '}
          <HelpTip label={d.tab}>{unlockedHelp}</HelpTip>
        </span>
      </div>
      {filter === 'trophies' && trophies !== undefined && trophies !== null && (
        <ul className={styles.grid}>
          {trophies.entries.map((entry) => (
            <TrophyCard
              key={entry.of}
              entry={entry}
              icons={trophies.looks.icons}
              tried={trophies.tried.some((t) => t.of === entry.of)}
              onTry={() => {
                trophies.onTry(toggleTrophy(trophies.tried, entry, catalog));
              }}
            />
          ))}
        </ul>
      )}
      <ul className={styles.grid}>
        {shown.map((item) => (
          <DecorCard
            key={item.id}
            item={item}
            tried={tried.includes(item.id)}
            locked={!decorOpen(item, opened)}
            onTry={() => {
              onTry(toggleDecor(tried, item, catalog));
            }}
          />
        ))}
      </ul>
    </>
  );
}

interface DecorStageProps extends Omit<SkinStageProps, 'decor' | 'wornDecor'> {
  catalog: DecorCatalog | null;
  /** The items shown on the character, and those worn now. */
  shownIds: readonly string[];
  wornIds: readonly string[];
  /** The trophies shown and worn, and what the core drew of their items. */
  shownTrophies: readonly Trophy[];
  wornTrophies: readonly Trophy[];
  looks: TrophyLooks;
}

/** The stage with the cosmetics on: those shown on the character, coloured for the
 * skin it shows, and those worn on the "before" figure; the trophies with them. */
export function DecorStage({
  catalog,
  shownIds,
  wornIds,
  shownTrophies,
  wornTrophies,
  looks,
  ...stage
}: DecorStageProps) {
  const skinOf = (outfit: Outfit | null) => outfit?.skin?.src ?? null;
  const slimOf = (outfit: Outfit | null) => outfit?.skin?.slim ?? false;
  // As the stage shows it: a trial without a skin shows the plain figure, not the worn skin.
  const shownOutfit = stage.trial ?? stage.worn;
  const items = useStageDecor(catalog, shownIds, skinOf(shownOutfit), slimOf(shownOutfit));
  const wornItems = useStageDecor(catalog, wornIds, skinOf(stage.worn), slimOf(stage.worn));
  const trophies = useStageTrophies(shownTrophies, looks);
  const wornOnes = useStageTrophies(wornTrophies, looks);
  const decor = useMemo(() => [...items, ...trophies], [items, trophies]);
  const wornDecor = useMemo(() => [...wornItems, ...wornOnes], [wornItems, wornOnes]);
  return <SkinStage {...stage} decor={decor} wornDecor={wornDecor} />;
}
