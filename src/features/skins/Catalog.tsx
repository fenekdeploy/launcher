import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import { Segmented } from '../../components/Segmented';
import forms from '../../components/forms.module.css';
import {
  CATALOG_CATEGORIES,
  type CatalogCategory,
  type CatalogEntry,
  type SkinKind,
  type SkinsProblem,
} from '../../lib/contracts';
import { ipc, skinsProblem } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { CATALOG_QUERY_CHARS, catalogAuthor, catalogPageOf, catalogSearch } from './catalogEntries';
import { SentList } from './SentList';
import styles from './Skins.module.css';
import { useTextures } from './useTextures';
import { Picture } from './WardrobeCard';

/** How long typing rests before the search is sent, in ms. */
const SEARCH_REST_MS = 300;

interface Props {
  /** The entry tried on now, if it is one of the catalog's. */
  tried: string | null;
  /** Tries an entry on: its picture as a `data:` URL, once it came. */
  onTry: (entry: CatalogEntry, src: string | undefined) => void;
  /** Signed in: what the account sent can be looked at and taken back. */
  mine?: boolean;
}

interface Found {
  entries: CatalogEntry[];
  total: number;
  more: boolean;
}

/**
 * The catalog in the Skins tab (variant A): a search, skins or capes, the
 * styles, and the shown entries newest first, 48 at a time. A card tries its entry
 * on; wearing and keeping are the wardrobe's.
 */
export function Catalog({ tried, onTry, mine = false }: Props) {
  const s = strings.accounts.skins;
  const c = s.catalog;
  const [kind, setKind] = useState<SkinKind>('skin');
  const [category, setCategory] = useState<CatalogCategory | null>(null);
  const [typed, setTyped] = useState('');
  const [search, setSearch] = useState('');
  const [found, setFound] = useState<Found | null>(null);
  const [page, setPage] = useState(0);
  const [attempt, setAttempt] = useState(0);
  /** What is asked now; the page shows "loading" until its answer came. */
  const asked = JSON.stringify([kind, category, search, attempt, page]);
  const [answered, setAnswered] = useState<string | null>(null);
  const [failed, setFailed] = useState<{ asked: string; problem: SkinsProblem } | null>(null);
  const loading = answered !== asked;
  const problem = failed?.asked === asked ? failed.problem : null;
  const searchId = useId();
  const styleId = useId();
  const [showMine, setShowMine] = useState(false);

  useEffect(() => {
    const timer = setTimeout(() => {
      // A new search starts at the first page.
      setSearch(catalogSearch(typed));
      setPage(0);
    }, SEARCH_REST_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [typed]);

  // An imported one comes titled in the interface's language.
  const lang = language();
  // What was found stays on the page until the new answer comes.
  useEffect(() => {
    let live = true;
    ipc
      .skinsCatalog({ kind, category, query: search, page, lang })
      .then((answer: unknown) => {
        if (!live) return;
        const read = catalogPageOf(answer, kind);
        if (read === null) {
          setFailed({ asked, problem: 'server' });
          return;
        }
        setFound((old) => ({
          // A page can repeat an entry the list moved under it (new ones on top).
          entries:
            page === 0 || old === null
              ? read.entries
              : [
                  ...old.entries,
                  ...read.entries.filter((e) => !old.entries.some((o) => o.id === e.id)),
                ],
          total: read.total,
          more: read.more,
        }));
      })
      .catch((e: unknown) => {
        if (live) setFailed({ asked, problem: skinsProblem(e) });
      })
      .finally(() => {
        if (live) setAnswered(asked);
      });
    return () => {
      live = false;
    };
  }, [asked, kind, category, search, page, lang]);

  const entries = found?.entries ?? [];
  const urls = useTextures(entries.map((e) => e.texture.hash));

  if (showMine) {
    return (
      <SentList
        onBack={() => {
          setShowMine(false);
        }}
      />
    );
  }

  return (
    <div className={styles.catalog}>
      <div className={styles.catalogTools}>
        <label className={styles.catalogSearch} htmlFor={searchId}>
          <Icon name="search" size={18} />
          <input
            id={searchId}
            type="search"
            className={forms.input}
            value={typed}
            maxLength={CATALOG_QUERY_CHARS}
            dir="auto"
            placeholder={c.searchPlaceholder}
            aria-label={c.search}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => {
              setTyped(event.target.value.slice(0, CATALOG_QUERY_CHARS * 2));
            }}
          />
        </label>
        <Segmented
          label={c.kindLabel}
          options={[
            { value: 'skin', label: s.wardrobe.tabs.skin },
            { value: 'cape', label: s.wardrobe.tabs.cape },
          ]}
          value={kind}
          onChange={(next) => {
            setKind(next);
            setPage(0);
          }}
        />
        {mine && (
          <Button
            size="small"
            onClick={() => {
              setShowMine(true);
            }}
          >
            <Icon name="send" size={16} />
            {c.mine.open}
          </Button>
        )}
      </div>
      <div className={styles.sort} role="group" aria-labelledby={styleId}>
        <span id={styleId} className={styles.visuallyHidden}>
          {c.styleLabel}
        </span>
        <div className={styles.chips}>
          {[null, ...CATALOG_CATEGORIES].map((item) => (
            <button
              key={item ?? 'all'}
              type="button"
              className={styles.chip}
              aria-pressed={category === item}
              onClick={() => {
                setCategory(item);
                setPage(0);
              }}
            >
              {item === null ? c.all : c.categories[item]}
            </button>
          ))}
        </div>
      </div>

      {problem !== null && (
        <Notice
          tone="warning"
          actions={
            <Button
              size="small"
              onClick={() => {
                setAttempt((n) => n + 1);
              }}
            >
              {c.retry}
            </Button>
          }
        >
          {s.problems[problem]}
        </Notice>
      )}

      {found !== null && (
        <p className={styles.hint} role="status">
          {found.entries.length === 0 && !loading ? c.empty : c.found({ count: found.total })}
        </p>
      )}

      <ul className={[styles.grid, styles.catalogGrid].join(' ')} aria-label={c.label}>
        {entries.map((entry) => {
          const name = entry.title;
          const author = catalogAuthor(entry);
          const src = urls.get(entry.texture.hash);
          const chosen = tried === entry.id;
          return (
            <li key={entry.id} className={styles.card} data-trying={chosen || undefined}>
              <button
                type="button"
                className={styles.cardTry}
                aria-pressed={chosen}
                aria-label={s.wardrobe.tryOn({ name })}
                onClick={() => {
                  onTry(entry, src);
                }}
              >
                <span
                  className={[styles.cardPicture, styles.catalogPicture].join(' ')}
                  aria-hidden="true"
                >
                  <Picture kind={entry.kind} texture={entry.texture} src={src} />
                </span>
                <span className={styles.catalogText}>
                  <span className={styles.cardNameText} dir="auto">
                    {name}
                  </span>
                  {author !== null && (
                    <span className={styles.catalogAuthor} dir="auto">
                      {author}
                    </span>
                  )}
                </span>
              </button>
              {chosen && <span className={styles.wornTag}>{s.wardrobe.tryingTag}</span>}
            </li>
          );
        })}
      </ul>

      {loading && <Loading label={c.loading} />}
      {!loading && problem === null && found?.more === true && (
        <Button
          onClick={() => {
            setPage((n) => n + 1);
          }}
        >
          {c.more}
        </Button>
      )}
    </div>
  );
}
