import { type ReactNode, type Ref, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { LabelTag, MoreTag } from '../../components/LabelTag';
import { StatusBadge, type StatusTone } from '../../components/StatusBadge';
import forms from '../../components/forms.module.css';
import type { InstanceLabel, InstanceSummary } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { healthTone } from './healthTone';
import {
  FIND_THRESHOLD,
  INSTANCE_SORTS,
  type InstanceSort,
  orderInstances,
  QUERY_MAX_LENGTH,
} from './instanceOrder';
import styles from './Instances.module.css';
import { isCollapsed, labelsOf, MAX_PER_INSTANCE, sections, withLabel, without } from './shelf';
import { gameLabel } from './loaderLabel';
import { playedShort } from '../parental/time';

interface InstanceListProps {
  instances: InstanceSummary[];
  /** Installations whose modpack has a newer version. */
  packNewer?: ReadonlySet<string> | undefined;
  selectedId: string | null;
  onSelect: (id: string) => void;
  /** Choosing is off (the settings cannot be saved); finding and ordering still work. */
  disabled: boolean;
  /** The heading that names the list. */
  labelledBy?: string | undefined;
  /** A new installation, offered as the list's last row. */
  onCreate?: (() => void) | undefined;
  /** The new installation row, for the focus to come back to it after the form. */
  createRef?: Ref<HTMLButtonElement> | undefined;
  /** What a row says under the name and at its end, in place of the game and its
   * state (Backups: the copies and the last one). */
  describe?:
    | ((instance: InstanceSummary) => { meta: ReactNode; tone: StatusTone; state: string })
    | undefined;
  /** The player's labels and folded groups; without them the list has neither. */
  shelf?: { instanceLabels: InstanceLabel[]; collapsedGroups: string[] } | undefined;
}

const t = strings.instances;
const ts = strings.instances.shelf;

/** A collator for group names, as the list orders installations' names. */
function groupOrder(): (a: string, b: string) => number {
  try {
    return new Intl.Collator(numberLocale(), { numeric: true, sensitivity: 'base' }).compare;
  } catch {
    return new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' }).compare;
  }
}

/**
 * The installations as rows; the chosen one is marked. A long list gets a search
 * field and an order to choose (concept A, "many installations").
 */
export function InstanceList({
  instances,
  packNewer,
  selectedId,
  onSelect,
  disabled,
  labelledBy,
  onCreate,
  createRef,
  describe,
  shelf,
}: InstanceListProps) {
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<InstanceSort>('recent');
  const [chosenLabel, setChosenLabel] = useState<string | null>(null);
  const [labelsOpen, setLabelsOpen] = useState(false);
  // Folded or opened here before the settings say so, by lower-case name.
  const [folding, setFolding] = useState<Record<string, boolean>>({});
  const chipsId = useId();
  const sectionId = useId();
  if (instances.length === 0) {
    return <p className={styles.empty}>{t.empty}</p>;
  }
  const known = shelf?.instanceLabels ?? [];
  // Only labels some installation of this list carries are offered.
  const offered = known.filter((label) => instances.some((i) => i.labels.includes(label.id)));
  const label = offered.find((l) => l.id === chosenLabel) ?? null;
  const finding = instances.length > FIND_THRESHOLD;
  const ordered = finding
    ? orderInstances(instances, {
        query,
        sort,
        locale: numberLocale(),
        loaderName: (kind) => strings.loaders.names[kind],
      })
    : instances;
  const shown = withLabel(ordered, label?.id ?? null);
  const narrowed = label !== null || (finding && query.trim() !== '');
  const parts = sections(shown, groupOrder());
  const grouped = parts.length > 1 || (parts[0] !== undefined && parts[0].group !== '');
  const folded = (group: string) => {
    const mine = folding[group.toLowerCase()];
    return mine ?? isCollapsed(shelf?.collapsedGroups ?? [], group);
  };
  const fold = (group: string, collapsed: boolean) => {
    const key = group.toLowerCase();
    setFolding((now) => ({ ...now, [key]: collapsed }));
    ipc.setGroupCollapsed(group, collapsed).then(
      () => {
        setFolding((now) => without(now, key));
      },
      () => {
        // Not saved: it stays as the settings say.
        setFolding((now) => without(now, key));
      },
    );
  };

  const row = (instance: InstanceSummary) => {
    const selected = instance.id === selectedId;
    const told = describe?.(instance);
    const tags = labelsOf(instance, known);
    const extra = tags.length - MAX_PER_INSTANCE;
    return (
      <li key={instance.id}>
        <button
          type="button"
          className={styles.row}
          aria-current={selected ? 'true' : undefined}
          disabled={disabled}
          onClick={() => {
            onSelect(instance.id);
          }}
        >
          <InstanceTile id={instance.id} size={40} />
          <span className={styles.rowText}>
            <span className={styles.rowName}>{instance.displayName}</span>
            <span className={styles.rowMeta}>
              {told === undefined ? <bdi>{gameLabel(instance)}</bdi> : told.meta}
              {packNewer?.has(instance.id) === true && ` · ${t.packNewer}`}
              {told === undefined &&
                instance.playedMinutes > 0 &&
                ` · ${strings.parental.rowPlayed({ time: playedShort(instance.playedMinutes).replaceAll(' ', '\u00a0') })}`}
            </span>
            {tags.length > 0 && (
              <span className={styles.rowLabels}>
                {tags.slice(0, MAX_PER_INSTANCE).map((tag) => (
                  <LabelTag key={tag.id} name={tag.name} color={tag.color} />
                ))}
                {extra > 0 && <MoreTag count={extra} label={ts.more({ count: extra })} />}
              </span>
            )}
          </span>
          <StatusBadge
            className={styles.rowState}
            tone={told?.tone ?? healthTone[instance.health]}
            label={told?.state ?? (instance.busy ? t.busy : t.health[instance.health])}
          />
        </button>
      </li>
    );
  };

  const newRow = onCreate !== undefined && (
    <li>
      <button
        ref={createRef}
        type="button"
        className={[styles.row, styles.newRow].join(' ')}
        onClick={onCreate}
      >
        <span className={styles.newIcon} aria-hidden="true">
          <Icon name="plus" size={20} />
        </span>
        <span className={styles.rowText}>
          <span className={styles.rowName}>{t.create}</span>
          <span className={styles.rowMeta}>{t.newRowHint}</span>
        </span>
      </button>
    </li>
  );

  return (
    <div className={styles.listArea}>
      {(finding || offered.length > 0) && (
        <div className={styles.finder}>
          {finding && (
            <div className={styles.search}>
              <Icon name="search" size={18} className={styles.searchIcon} />
              <input
                type="search"
                className={[forms.input, styles.searchInput].join(' ')}
                aria-label={t.find}
                placeholder={t.find}
                value={query}
                maxLength={QUERY_MAX_LENGTH}
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => {
                  setQuery(event.target.value.slice(0, QUERY_MAX_LENGTH));
                }}
              />
            </div>
          )}
          <div className={styles.sorts}>
            {finding && (
              <div className={styles.sortGroup} role="group" aria-label={t.sortBy}>
                {INSTANCE_SORTS.map((option) => (
                  <button
                    key={option}
                    type="button"
                    className={styles.pill}
                    aria-pressed={sort === option}
                    onClick={() => {
                      setSort(option);
                    }}
                  >
                    {t.sorts[option]}
                  </button>
                ))}
              </div>
            )}
            {offered.length > 0 &&
              (label === null ? (
                <button
                  type="button"
                  className={styles.pill}
                  aria-expanded={labelsOpen}
                  aria-controls={chipsId}
                  onClick={() => {
                    setLabelsOpen((open) => !open);
                  }}
                >
                  <Icon name="filter" size={16} />
                  {ts.labels}
                </button>
              ) : (
                <button
                  type="button"
                  className={styles.pill}
                  aria-pressed="true"
                  aria-label={`${ts.clearLabel}: ${label.name}`}
                  onClick={() => {
                    setChosenLabel(null);
                  }}
                >
                  <Icon name="filter" size={16} />
                  <bdi dir="auto">{label.name}</bdi>
                  <Icon name="x" size={14} />
                </button>
              ))}
          </div>
          {offered.length > 0 && (labelsOpen || label !== null) && (
            <div id={chipsId} className={styles.chips} role="group" aria-label={ts.labelFilter}>
              {offered.map((option) => (
                <button
                  key={option.id}
                  type="button"
                  className={styles.chip}
                  aria-pressed={option.id === label?.id}
                  onClick={() => {
                    setChosenLabel(option.id === label?.id ? null : option.id);
                  }}
                >
                  <LabelTag name={option.name} color={option.color} />
                </button>
              ))}
            </div>
          )}
        </div>
      )}
      {shown.length === 0 ? (
        <div className={styles.nothing}>
          <p role="status">{t.nothingFound}</p>
          <Button
            variant="ghost"
            onClick={() => {
              setQuery('');
              setChosenLabel(null);
            }}
          >
            {t.clearSearch}
          </Button>
        </div>
      ) : grouped ? (
        <div
          className={[styles.list, styles.grouped].join(' ')}
          role="group"
          aria-labelledby={labelledBy}
        >
          {parts.map(({ group, items }, index) => {
            const name = group === '' ? ts.noGroup : group;
            // Found or filtered, and the group of the chosen or running one, stay open.
            const pinned = narrowed || items.some((i) => i.id === selectedId || i.busy);
            const closed = !pinned && folded(group);
            const listId = `${sectionId}-${String(index)}`;
            const last = index === parts.length - 1;
            return (
              <section key={group.toLowerCase()} className={styles.section}>
                <h4 className={styles.sectionHead}>
                  {pinned ? (
                    <span className={styles.sectionName}>
                      <Icon name="chev" size={16} className={styles.sectionChev} />
                      <bdi dir="auto">{name}</bdi>
                      <span className={styles.sectionCount}>{`· ${String(items.length)}`}</span>
                    </span>
                  ) : (
                    <button
                      type="button"
                      className={styles.sectionName}
                      aria-expanded={!closed}
                      aria-controls={listId}
                      onClick={() => {
                        fold(group, !closed);
                      }}
                    >
                      <Icon
                        name={closed ? 'chevr' : 'chev'}
                        size={16}
                        mirror={closed}
                        className={styles.sectionChev}
                      />
                      <bdi dir="auto">{name}</bdi>
                      <span className={styles.sectionCount}>{`· ${String(items.length)}`}</span>
                    </button>
                  )}
                </h4>
                <ul id={listId} className={styles.sectionList} hidden={closed} aria-label={name}>
                  {items.map(row)}
                  {last && !closed && newRow}
                </ul>
                {/* "Create installation" stays when the last group is folded. */}
                {last && closed && newRow !== false && (
                  <ul className={styles.sectionList}>{newRow}</ul>
                )}
              </section>
            );
          })}
        </div>
      ) : (
        <ul className={styles.list} aria-labelledby={labelledBy}>
          {shown.map(row)}
          {newRow}
        </ul>
      )}
    </div>
  );
}
