import { useId, useMemo, useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Icon } from '../../components/Icon';
import forms from '../../components/forms.module.css';
import type { ModsPackItem } from '../../lib/contracts';
import { isolate, strings } from '../../lib/strings';
import { ProjectIcon } from './CatalogTile';
import styles from './Mods.module.css';
import { libraries, neededBy, type PackPick, tick, ticked, untick } from './packPick';

const KINDS = ['mod', 'resourcepack', 'shader'] as const;

/** A file's name as the player knows it: the catalog's title, else its file name. */
const named = (item: ModsPackItem) => item.title ?? item.name;

/**
 * "Pack mods": the pack's mods, resource packs and shaders with a tick each,
 * the libraries folded. Unticking what a ticked file needs asks under its row first.
 */
export function PackPicker({
  pick,
  onChange,
  onDone,
}: {
  pick: PackPick;
  onChange: (pick: PackPick) => void;
  onDone: () => void;
}) {
  const t = strings.mods.pack.pick;
  const searchId = useId();
  const [query, setQuery] = useState('');
  const [openLibraries, setOpenLibraries] = useState(false);
  // The row whose untick waits for an answer, with what needs it.
  const [asking, setAsking] = useState<{ path: string; needing: ModsPackItem[] } | null>(null);
  const libs = useMemo(() => libraries(pick.items), [pick.items]);
  const words = query.trim().toLocaleLowerCase();
  const shown = (item: ModsPackItem) =>
    words === '' ||
    named(item).toLocaleLowerCase().includes(words) ||
    item.name.toLocaleLowerCase().includes(words);

  const toggle = (item: ModsPackItem, on: boolean) => {
    if (on) {
      onChange(tick(pick, item.path));
      return;
    }
    const needing = neededBy(pick, item.path);
    if (needing.length === 0) onChange(untick(pick, item.path, false));
    else setAsking({ path: item.path, needing });
  };

  const row = (item: ModsPackItem) => {
    const title = named(item);
    const question = asking?.path === item.path ? asking : null;
    return (
      <li key={item.path} className={styles.item}>
        <input
          type="checkbox"
          className={styles.pickTick}
          checked={!pick.off.has(item.path)}
          aria-label={title}
          onChange={(event) => {
            toggle(item, event.target.checked);
          }}
        />
        <ProjectIcon
          hit={{ icon: item.icon, title, slug: item.name }}
          className={styles.pickIcon}
        />
        <span className={styles.pickName}>
          <bdi>{title}</bdi>
        </span>
        {question !== null && (
          <div className={styles.itemWide}>
            <Confirm
              label={title}
              text={
                question.needing.length === 1
                  ? t.neededByOne({ name: isolate(named(question.needing[0] as ModsPackItem)) })
                  : t.neededBy({
                      name: isolate(named(question.needing[0] as ModsPackItem)),
                      count: question.needing.length - 1,
                    })
              }
              action={t.untickAll}
              actionVariant="primary"
              cancel={t.keep}
              pending={false}
              onYes={() => {
                setAsking(null);
                onChange(untick(pick, question.path, true));
              }}
              onNo={() => {
                setAsking(null);
              }}
            />
          </div>
        )}
      </li>
    );
  };

  return (
    <div className={styles.pick}>
      <label htmlFor={searchId} className={styles.pickSearch}>
        <Icon name="search" size={16} />
        <input
          id={searchId}
          type="search"
          className={forms.input}
          placeholder={t.search}
          aria-label={t.search}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
        />
      </label>
      <div className={styles.pickList}>
        {KINDS.map((kind) => {
          const all = pick.items.filter((i) => i.kind === kind);
          if (all.length === 0) return null;
          const plain = all.filter((i) => !libs.has(i.path) && shown(i));
          const folded = all.filter((i) => libs.has(i.path) && shown(i));
          // A search opens the libraries: what it finds is shown.
          const libsOpen = openLibraries || words !== '';
          if (plain.length === 0 && folded.length === 0) return null;
          return (
            <section key={kind} aria-label={strings.mods.sections[kind]}>
              <h3 className={styles.pickHeading}>
                {strings.mods.sections[kind]}{' '}
                <span className={styles.itemVersion}>{all.length}</span>
              </h3>
              <ul className={styles.pickItems}>{plain.map(row)}</ul>
              {folded.length > 0 && (
                <>
                  <button
                    type="button"
                    className={styles.pickFold}
                    aria-expanded={libsOpen}
                    onClick={() => {
                      setOpenLibraries((o) => !o);
                    }}
                  >
                    <span>
                      {t.libraries} <span className={styles.itemVersion}>{folded.length}</span>
                    </span>
                    <Icon name="down" size={16} turns />
                  </button>
                  {libsOpen && <ul className={styles.pickItems}>{folded.map(row)}</ul>}
                </>
              )}
            </section>
          );
        })}
      </div>
      <div className={forms.actions}>
        <span className={[styles.muted, styles.pickCount].join(' ')} role="status">
          {t.count({ on: ticked(pick), total: pick.items.length })}
        </span>
        <Button variant="primary" onClick={onDone}>
          {t.done}
        </Button>
      </div>
    </div>
  );
}
