import { ErrorLine } from '../../components/ErrorLine';
import { LoadingGrid } from '../../components/Loading';
import {
  Fragment,
  type RefObject,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { Button } from '../../components/Button';
import { Segmented } from '../../components/Segmented';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { LoadFailed } from '../../components/LoadFailed';
import { Notice } from '../../components/Notice';
import a11y from '../../components/a11y.module.css';
import forms from '../../components/forms.module.css';
import { Switch } from '../../components/Switch';
import type {
  InstanceSummary,
  ModsCollection,
  ModsHit,
  ModsKind,
  ModsSearchPage,
  ModsSearchQuery,
  ModsSort,
  PackFit,
  SiteLink,
  NetworkStatus,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { siteLinkOf } from '../../lib/siteLinks';
import { numberLocale, strings } from '../../lib/strings';
import { daysAgo } from '../../lib/time';
import { withoutPart, type UnderstoodPart } from '../../lib/understood';
import { useReturns } from '../../lib/useReturns';
import { BackToTop } from './BackToTop';
import { CatalogTile, TileSkeletons } from './CatalogTile';
import { GameVersionInput } from './GameVersionInput';
import { onPhone } from '../instances/onPhone';
import { CategoryPanel } from './CategoryPanel';
import { CollectionsStrip } from './CollectionsStrip';
import { categoryCountsRead, collectionTitle, readLately } from './collections';
import { MAX_CATEGORIES, categoryName, categoryOf } from './catalogCategories';
import {
  type Committed,
  type Filters,
  type Mark,
  readMark,
  recall,
  remember,
  searchKey,
  writeMark,
} from './catalogMemory';
import { installable, loaderOf, loadersFor, validGame } from './helpers';
import styles from './Catalog.module.css';
import { pageScrollTop, scrollPageTo } from '../../lib/pageScroll';

const PAGE = 20;
const FITS: readonly PackFit[] = ['light', 'heavy', 'computer'];
/** Packs of one fit a phone reads at a time, as its list scrolls. */
const FIT_PAGE = 12;
/** After how many projects a phone's list shows the collections. */
const AMONG = 6;
/** The list stops here; a narrower search shows the rest. */
const MAX_HITS = 500;
/** The list follows the words this long after the last letter typed. */
const TYPING_MS = 400;
/** How far below the screen the next page is asked for. */
const AHEAD = '600px';
const SORTS: ModsSort[] = ['relevance', 'downloads', 'trending', 'updated', 'new', 'title'];
/** Category counts the launcher reads at most. */
const MAX_COUNTS = 200;
/** The catalog's "Popular this week" stops at this many (`POPULAR` in services/mods/src/api.rs). */
const POPULAR_WEEK = 20;

/** The page of the list on screen and the search it answers. */
interface Shown extends ModsSearchPage {
  for: Committed;
  /** A later page brought nothing new (the catalog's order moved): the list ends here. */
  ended: boolean;
}

/** Where a collection's own size stops the list; its other filters bound the rest. */
function capOf(collection: ModsCollection | null): number | null {
  return collection?.preset === true && collection.id === 'popular-week' ? POPULAR_WEEK : null;
}

/** A collection that is only an order of the catalog, such as the week's popular. */
function onlyOrder(collection: ModsCollection): boolean {
  const { sort, since, source, collection: key } = collection.query;
  return sort !== null && since === null && source === null && key === null;
}

/** The order once the words change: how well projects fit while there are words, and by
 * popularity without any. An order the player picked stays. */
function sortFor(before: Committed, text: string, collection: ModsCollection | null): ModsSort {
  const had = before.text.trim() !== '';
  const has = text.trim() !== '';
  if (has && !had && before.sort === 'downloads') return 'relevance';
  // A collection's own order is `relevance` too.
  if (had && !has && before.sort === 'relevance' && collection === null) return 'downloads';
  return before.sort;
}

/** Nothing narrows the list but its game version, loader and order. */
function browsed(c: Committed): boolean {
  return c.text.trim() === '' && c.categories.length === 0 && c.collection === null;
}

/** A phone looking through the modpacks sees the ones that suit it, the rest one switch
 * away. A search or a category lists them all, each with its label. */
function fitted(kind: ModsKind, c: Committed): boolean {
  return kind === 'modpack' && onPhone() && browsed(c);
}

/** The search for one page of the list. */
function queryOf(kind: ModsKind, c: Committed, offset: number): ModsSearchQuery {
  const text = c.text.trim();
  const game = c.game.trim();
  const query: ModsSearchQuery = {
    text,
    kind,
    game: game === '' ? null : game,
    loader: c.loader === '' ? null : c.loader,
    category: null,
    sort: text === '' && c.sort === 'relevance' ? null : c.sort,
    offset,
    limit: PAGE,
  };
  if (c.categories.length > 0) query.categories = c.categories;
  const from = c.collection?.query;
  if (from !== undefined) {
    if (from.source !== null) query.source = from.source;
    if (from.since !== null) query.since = from.since;
    if (from.collection !== null) query.collection = from.collection;
  }
  return query;
}

/** The counts of the kind's categories the catalog sent, if they are sound. */
function countsOf(kind: ModsKind, list: unknown): Map<string, number> | null {
  if (!Array.isArray(list)) return null;
  const counts = new Map<string, number>();
  for (const item of list.slice(0, MAX_COUNTS) as unknown[]) {
    if (typeof item !== 'object' || item === null) continue;
    const { id, count } = item as Record<string, unknown>;
    if (typeof id !== 'string' || categoryOf(kind, id) === null) continue;
    if (typeof count !== 'number' || !Number.isSafeInteger(count) || count < 0) continue;
    counts.set(id, count);
  }
  return counts;
}

/** Projects without the ones already in the list (pages can shift as the catalog grows). */
function merged(before: ModsHit[], found: ModsHit[]): ModsHit[] {
  const seen = new Set(before.map((hit) => hit.id));
  return [...before, ...found.filter((hit) => !seen.has(hit.id))];
}

interface Props {
  network: NetworkStatus;
  kind: ModsKind;
  instance: InstanceSummary | null;
  onOpen: (projectId: string) => void;
  /** A page of the website pasted into the search: open that project. */
  onSiteLink: (link: SiteLink) => void;
  onAddToCatalog: (text: string) => void;
  /** Adds a project's best version to the installation, or opens its page. */
  onQuickAdd: (hit: ModsHit) => Promise<void>;
  /** The words in the search box, for "Add to the catalog" at the top. */
  draftTextRef: RefObject<string>;
  /** The tab that labels the list. */
  tabId: string;
}

/**
 * The catalog of one kind (variant 1 "tiles"): filters, the catalog's
 * collections, tiles that load as the page scrolls, and the categories in the column
 * at the inline end. With an installation chosen, the filters start at its game
 * version and loader. The place is kept for the rest of the run.
 */
export function SearchSection({
  network,
  kind,
  instance,
  onOpen,
  onSiteLink,
  onAddToCatalog,
  onQuickAdd,
  draftTextRef,
  tabId,
}: Props) {
  const t = strings.mods;
  const c = t.catalog;
  const loaders = loadersFor(kind);
  const placeKey = `${kind}:${instance?.id ?? ''}`;
  const [place] = useState(() => recall(placeKey));
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [draft, setDraft] = useState<Filters>(
    () =>
      place?.draft ?? {
        text: '',
        game: instance?.versionId ?? '',
        loader: loaderOf(kind, instance),
        sort: 'downloads',
      },
  );
  const [committed, setCommitted] = useState<Committed>(
    () => place?.committed ?? { ...draft, categories: [], collection: null, fit: 'light' },
  );
  const [page, setPage] = useState<Shown | null>(() =>
    place?.page == null ? null : { ...place.page, for: place.committed, ended: false },
  );
  const [error, setError] = useState<string | null>(null);
  // A page after the first that did not come: the list stays, with a retry.
  const [moreFailed, setMoreFailed] = useState(false);
  // A new search's first page, or the next page of the list.
  const [pending, setPending] = useState<'first' | 'more' | null>(
    place?.page == null ? 'first' : null,
  );
  const loading = pending !== null;
  const [counts, setCounts] = useState<{ key: string; counts: Map<string, number> } | null>(null);
  const [baseTotal, setBaseTotal] = useState<{ key: string; total: number } | null>(null);
  const [mark] = useState<(Mark & { when: string }) | null>(() => {
    // Not when the place brings its list back: that list is this run's.
    const found = place?.page == null ? readMark() : null;
    return found === null ? null : { ...found, when: daysAgo(found.at) };
  });
  const [adding, setAdding] = useState<string | null>(null);
  const [badGame, setBadGame] = useState(false);
  // Answers to older searches are dropped.
  const generation = useRef(0);
  const end = useRef<HTMLDivElement>(null);
  const tiles = useRef<HTMLUListElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const searchBox = useRef<HTMLInputElement>(null);
  const searchId = useId();
  const gameId = useId();
  const gameErrorId = useId();
  const loaderLabel = useId();
  const filtersId = useId();
  const sortId = useId();
  const headingId = useId();

  const fits =
    instance !== null &&
    committed.game.trim() === instance.versionId &&
    committed.loader === loaderOf(kind, instance);
  // Counts and the total without categories belong to the search minus its categories.
  const baseKey = searchKey(kind, { ...committed, categories: [] });

  const fetchPage = useCallback(
    (next: Committed, offset: number) => {
      const current = ++generation.current;
      void ipc
        .modsSearch(
          fitted(kind, next)
            ? {
                ...queryOf(kind, next, offset),
                fit: next.fit,
                limit: FIT_PAGE,
              }
            : queryOf(kind, next, offset),
        )
        .then((found) => {
          if (current !== generation.current) return;
          const total = Math.min(found.total, capOf(next.collection) ?? found.total);
          setError(null);
          setPage((before) => {
            if (offset === 0 || before === null) {
              return {
                total,
                hits: found.hits.slice(0, total),
                understood: found.understood ?? null,
                for: next,
                ended: false,
              };
            }
            const hits = merged(before.hits, found.hits).slice(0, total);
            return {
              ...before,
              total,
              hits,
              for: next,
              ended: hits.length === before.hits.length,
            };
          });
          // What suits the phone is a part of the kind, not its total.
          if (next.categories.length === 0 && offset === 0 && !fitted(kind, next)) {
            setBaseTotal({ key: searchKey(kind, next), total });
          }
        })
        .catch((e: unknown) => {
          if (current !== generation.current) return;
          if (offset === 0) {
            // The list on screen answers another search: only the error stays.
            setError(describeIpcError(e));
            setPage(null);
          } else {
            setMoreFailed(true);
          }
        })
        .finally(() => {
          if (current === generation.current) setPending(null);
        });
    },
    [kind],
  );

  // The first search, unless the place came back with its list.
  useEffect(() => {
    if (place?.page == null) fetchPage(committed, 0);
    // Only on open; later searches start from the controls.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fetchPage]);

  // How many projects each category holds, for the search without its categories.
  useEffect(() => {
    if (!validGame(committed.game.trim())) return;
    if (readLately(categoryCountsRead.get(baseKey)?.at)) return;
    let live = true;
    ipc
      .modsCategories({ ...queryOf(kind, committed, 0), categories: [], limit: null })
      .then((list) => {
        const found = countsOf(kind, list);
        if (found !== null) categoryCountsRead.set(baseKey, { counts: found, at: Date.now() });
        if (live && found !== null) setCounts({ key: baseKey, counts: found });
      })
      .catch(() => {
        // The list shows without counts.
      });
    return () => {
      live = false;
    };
    // The counts depend on the search minus its categories, which `baseKey` names.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [baseKey]);

  const search = (next: Committed) => {
    setPending('first');
    setError(null);
    setMoreFailed(false);
    fetchPage(next, 0);
  };

  const commit = (patch: Partial<Committed>) => {
    const next: Committed = { ...committed, ...draft, ...patch };
    if (patch.sort === undefined) next.sort = sortFor(committed, next.text, next.collection);
    if (!validGame(next.game.trim())) {
      setBadGame(true);
      return;
    }
    setBadGame(false);
    setCommitted(next);
    setDraft({ text: next.text, game: next.game, loader: next.loader, sort: next.sort });
    search(next);
  };

  // The list follows the words as they are typed. A half-written game version waits for
  // the button, and letters still being composed for their end.
  const [composing, setComposing] = useState(false);
  useEffect(() => {
    if (composing || draft.text.trim() === committed.text.trim()) return;
    if (draft.game !== committed.game) return;
    const timer = window.setTimeout(() => {
      commit({});
    }, TYPING_MS);
    return () => {
      window.clearTimeout(timer);
    };
    // `commit` is made anew on every render, from these.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [composing, draft, committed]);

  // The next page comes as the end of the list nears the screen.
  const more = page !== null && !page.ended && page.hits.length < Math.min(page.total, MAX_HITS);
  const loadMore = useCallback(() => {
    if (page === null || !more || pending !== null || error !== null) return;
    setPending('more');
    setMoreFailed(false);
    fetchPage(page.for, page.hits.length);
  }, [page, more, pending, error, fetchPage]);
  const forPhone = fitted(kind, committed);
  const watching = typeof IntersectionObserver !== 'undefined';
  useEffect(() => {
    const target = end.current;
    if (!watching || target === null || !more || loading || moreFailed) return;
    if (typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) loadMore();
      },
      { rootMargin: `0px 0px ${AHEAD} 0px` },
    );
    observer.observe(target);
    return () => {
      observer.disconnect();
    };
  }, [watching, more, loading, moreFailed, loadMore]);

  // Back where the player left: the same list, scrolled as it was.
  useLayoutEffect(() => {
    if (place !== null && place.scrollY > 0) scrollPageTo(place.scrollY);
  }, [place]);

  // Kept for the rest of the run. The list only with the search it answers: a search
  // still on its way or failed is asked again on return.
  const latest = useRef({ draft, committed, page, error });
  useLayoutEffect(() => {
    latest.current = { draft, committed, page, error };
  });
  useLayoutEffect(
    () => () => {
      const { draft: d, committed: now, page: p, error: failed } = latest.current;
      const answers =
        p !== null && failed === null && searchKey(kind, p.for) === searchKey(kind, now);
      remember(placeKey, {
        draft: d,
        committed: now,
        page: answers ? { total: p.total, hits: p.hits, understood: p.understood ?? null } : null,
        scrollY: answers ? pageScrollTop() : 0,
      });
    },
    [placeKey, kind],
  );

  // Asked here, not by the picture: offline it stands alone and online among the filters,
  // so it is a new one the moment the internet returns.
  const returns = useReturns(network);
  useEffect(() => {
    const { committed: now, page: p, error: failed } = latest.current;
    if (returns > 0 && failed !== null && p === null) search(now);
    // `search` is made anew on every render, from the refs and the kind.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [returns]);

  // How far down the list got, for later runs; written as it grows, since a run can
  // end with the catalog on screen.
  useEffect(() => {
    if (page === null || page.hits.length <= PAGE) return;
    writeMark({ search: searchKey(kind, page.for), count: page.hits.length, at: Date.now() });
  }, [page, kind]);

  // "Add to the catalog" at the top starts from this tab's words, and from none elsewhere.
  useLayoutEffect(() => {
    draftTextRef.current = draft.text;
    return () => {
      draftTextRef.current = '';
    };
  }, [draft.text, draftTextRef]);

  const change = (patch: Partial<Filters>) => {
    setDraft({ ...draft, ...patch });
  };

  const loaderName = (loader: string) =>
    (t.loaderNames as Record<string, string | undefined>)[loader] ?? loader;
  const game = committed.game.trim();
  const scope =
    game !== '' && committed.loader !== ''
      ? `${loaderName(committed.loader)} ${game}`
      : game !== ''
        ? game
        : committed.loader !== ''
          ? loaderName(committed.loader)
          : null;

  const toggleCategory = (id: string) => {
    const chosen = committed.categories.includes(id)
      ? committed.categories.filter((item) => item !== id)
      : [...committed.categories, id].slice(0, MAX_CATEGORIES);
    commit({ categories: chosen });
  };
  const pickCollection = (collection: ModsCollection) => {
    // Without an order of its own, a collection lists in its owner's order.
    commit({ collection, sort: collection.query.sort ?? 'relevance' });
    heading.current?.focus();
  };
  const sortBy = (sort: ModsSort) => {
    const chosen = committed.collection;
    // A collection that is only an order goes when another order is chosen.
    commit(
      chosen !== null && onlyOrder(chosen) && chosen.query.sort !== sort
        ? { sort, collection: null }
        : { sort },
    );
  };
  const reset = () => {
    commit({ categories: [], collection: null });
    heading.current?.focus();
  };
  const fitsToggle = (on: boolean) => {
    commit(
      on && instance !== null
        ? { game: instance.versionId, loader: loaderOf(kind, instance) }
        : { game: '', loader: '' },
    );
  };

  const browsing = browsed(committed);
  const fitHow = {
    light: t.packFit.fitHow,
    heavy: t.packFit.heavyHow,
    computer: t.packFit.computerHow,
  };
  const title = forPhone ? (
    t.packFit.tabs[committed.fit]
  ) : committed.collection !== null ? (
    <bdi>{collectionTitle(committed.collection)}</bdi>
  ) : committed.categories.length === 1 ? (
    categoryName(committed.categories[0] ?? '')
  ) : committed.categories.length > 1 ? (
    c.categoriesChosen({ count: committed.categories.length })
  ) : (
    c.allOf[kind]
  );
  // What the list on screen found, for the search it answers.
  const foundOf = (shown: Shown) => {
    const g = shown.for.game.trim();
    const l = shown.for.loader;
    return g !== '' && l !== ''
      ? c.foundForBoth({ count: shown.total, game: g, loader: loaderName(l) })
      : g !== ''
        ? c.foundForGame({ count: shown.total, game: g })
        : l !== ''
          ? c.foundForLoader({ count: shown.total, loader: loaderName(l) })
          : t.results({ count: shown.total });
  };
  // What the search on screen understood; the kind is the tab's own.
  const understood =
    page !== null && page.for.text === committed.text ? (page.understood ?? null) : null;
  const read = (understood?.parts ?? []).filter((part) => part.what !== 'kind');
  const partName = (part: UnderstoodPart) =>
    part.what === 'loader' ? loaderName(part.id) : part.text;
  const used = read.filter((part) => !part.out);
  const leftOut = read.filter((part) => part.out).map((part) => `⁨${partName(part)}⁩`);
  const searchNote =
    understood?.any === true
      ? c.anyWords
      : leftOut.length > 0
        ? c.leftOut({ words: leftOut.join(', ') })
        : null;
  const picked = committed.categories.length > 0 || committed.collection !== null;
  const status = pending === 'first' ? t.loading : page === null ? '' : foundOf(page);
  const number = (value: number) => value.toLocaleString(numberLocale());
  // Where an earlier run stopped, on the same search, past its first page.
  const resumeAt =
    mark !== null && mark.search === searchKey(kind, committed) && mark.count > 0
      ? mark.count
      : null;
  const canAdd = instance !== null && kind !== 'modpack';
  // A phone: the filters fold under one button beside the search.
  const phone = onPhone();
  const filterCount =
    committed.categories.length +
    (committed.game.trim() !== '' ? 1 : 0) +
    (committed.loader !== '' ? 1 : 0);

  const collections = browsing && (
    <CollectionsStrip
      kind={kind}
      game={game === '' ? null : game}
      loader={committed.loader === '' ? null : committed.loader}
      instance={instance}
      onPick={pickCollection}
    />
  );
  // The list's last project keeps the focus while a button that asks for more is gone.
  const pressMore = () => {
    const names = tiles.current?.querySelectorAll<HTMLElement>('h4 button');
    names?.[names.length - 1]?.focus({ preventScroll: true });
    loadMore();
  };

  const categoryPanel = (
    <CategoryPanel
      kind={kind}
      counts={
        counts?.key === baseKey ? counts.counts : (categoryCountsRead.get(baseKey)?.counts ?? null)
      }
      total={baseTotal?.key === baseKey ? baseTotal.total : null}
      selected={committed.categories}
      scope={scope}
      onToggle={toggleCategory}
      onAll={() => {
        commit({ categories: [] });
      }}
    />
  );
  const gameField = (
    <div className={[styles.field, styles.gameField].join(' ')}>
      <label htmlFor={gameId}>{t.gameVersion}</label>
      <GameVersionInput
        id={gameId}
        value={draft.game}
        own={instance?.versionId ?? null}
        invalid={badGame}
        describedBy={badGame ? gameErrorId : undefined}
        onChange={(game) => {
          change({ game });
        }}
        onPick={(game) => {
          commit({ game });
        }}
      />
    </div>
  );
  const loaderPills = loaders.length > 0 && (
    <div className={styles.pillGroup} role="group" aria-labelledby={loaderLabel}>
      <span id={loaderLabel} className={styles.pillLabel}>
        {t.loader}
      </span>
      <div className={styles.pills}>
        {['', ...loaders].map((loader) => (
          <button
            key={loader}
            type="button"
            className={styles.pill}
            aria-pressed={committed.loader === loader}
            onClick={() => {
              commit({ loader });
            }}
          >
            {loader === '' ? t.anyLoader : loaderName(loader)}
          </button>
        ))}
      </div>
    </div>
  );
  const sortField = (
    <div className={[styles.field, styles.sortField].join(' ')}>
      <label htmlFor={sortId}>{t.sort}</label>
      <select
        id={sortId}
        className={forms.select}
        value={committed.sort}
        onChange={(event) => {
          const sort = SORTS.find((item) => item === event.target.value);
          if (sort !== undefined) sortBy(sort);
        }}
      >
        {SORTS.map((sort) => (
          <option key={sort} value={sort}>
            {t.sorts[sort]}
          </option>
        ))}
      </select>
    </div>
  );
  const switches = (
    <>{instance !== null && <Switch label={c.fitsOnly} checked={fits} onChange={fitsToggle} />}</>
  );

  const again = () => {
    search(committed);
    // The error and its button go while the search runs.
    heading.current?.focus();
  };
  // Without internet there is nothing to search in either: the picture alone.
  if (error !== null && page === null && network === 'offline')
    return (
      <div
        role="tabpanel"
        aria-labelledby={tabId}
        className={[styles.panel, styles.alone].join(' ')}
      >
        <LoadFailed
          asksItself
          network={network}
          text={error}
          report={{ category: 'mods', subcategory: 'catalog' }}
          onRetry={again}
        />
      </div>
    );

  return (
    <>
      {/* First in the focus order, as it is drawn: beside the tabs, or under them. On a
          phone it is the first of the filters, in their box under the search. */}
      {!phone && categoryPanel}
      <div role="tabpanel" aria-labelledby={tabId} className={styles.panel}>
        {kind === 'modpack' && (
          <Notice tone="info" dismissKey="mods.modpacksHint">
            {t.modpackIsInstallation}
          </Notice>
        )}
        <form
          className={styles.filters}
          role="search"
          onSubmit={(event) => {
            event.preventDefault();
            commit({});
          }}
        >
          <div className={[styles.field, styles.searchField].join(' ')}>
            <label htmlFor={searchId}>{t.search}</label>
            <input
              ref={searchBox}
              id={searchId}
              type="search"
              className={forms.input}
              value={draft.text}
              maxLength={200}
              placeholder={phone ? t.search : t.searchPlaceholder}
              onCompositionStart={() => {
                setComposing(true);
              }}
              onCompositionEnd={() => {
                setComposing(false);
              }}
              onChange={(event) => {
                const link = siteLinkOf(event.target.value);
                if (link !== null) {
                  onSiteLink(link);
                  return;
                }
                change({ text: event.target.value });
              }}
            />
          </div>
          {!phone && gameField}
          <Button
            type="submit"
            disabled={pending === 'first' && page === null}
            aria-busy={pending === 'first' || undefined}
            aria-label={phone ? t.find : undefined}
          >
            {pending === 'first' ? <LoadingGrid /> : <Icon name="search" size={18} />}
            {!phone && t.find}
          </Button>
          {phone && (
            <Button
              className={styles.filterToggle}
              aria-label={t.filterToggle}
              title={t.filterToggle}
              aria-expanded={filtersOpen}
              aria-controls={filtersId}
              onClick={() => {
                setFiltersOpen(!filtersOpen);
              }}
            >
              <Icon name="sliders" size={18} />
              {filterCount > 0 && <span className={styles.filterCount}>{filterCount}</span>}
            </Button>
          )}
          {/* A phone: every filter in one box under the search, in the order of the
              computer's screen. */}
          {phone && filtersOpen && (
            <div id={filtersId} className={styles.filterBox}>
              <div className={styles.filterHead}>
                {t.filterToggle}
                <Button
                  aria-label={strings.dialogClose}
                  title={strings.dialogClose}
                  onClick={() => {
                    setFiltersOpen(false);
                  }}
                >
                  <Icon name="x" size={18} />
                </Button>
              </div>
              {categoryPanel}
              {gameField}
              {loaderPills}
              {sortField}
              {switches}
            </div>
          )}
          {badGame && (
            <ErrorLine id={gameErrorId} className={styles.fieldError}>
              {c.badGame}
            </ErrorLine>
          )}
        </form>
        {!phone && <div className={styles.filters}>{loaderPills}</div>}
        {!phone && switches}
        {(used.length > 0 || picked) && (
          <div className={styles.applied} role="group" aria-label={c.applied}>
            {used.map((part, index) => (
              <span key={`${String(index)} ${part.typed}`} className={styles.appliedChip}>
                <bdi>{partName(part)}</bdi>
                <button
                  type="button"
                  className={styles.chipRemove}
                  aria-label={c.remove({ name: partName(part) })}
                  title={c.remove({ name: partName(part) })}
                  onClick={() => {
                    commit({ text: withoutPart(committed.text, part.typed) });
                    // Focus in the field would open a phone's keyboard.
                    (phone ? heading : searchBox).current?.focus();
                  }}
                >
                  <Icon name="x" size={14} />
                </button>
              </span>
            ))}
            {committed.collection !== null && (
              <span className={styles.appliedChip}>
                <bdi>{collectionTitle(committed.collection)}</bdi>
                <button
                  type="button"
                  className={styles.chipRemove}
                  aria-label={c.remove({ name: collectionTitle(committed.collection) })}
                  title={c.remove({ name: collectionTitle(committed.collection) })}
                  onClick={() => {
                    commit({ collection: null });
                    heading.current?.focus();
                  }}
                >
                  <Icon name="x" size={14} />
                </button>
              </span>
            )}
            {committed.categories.map((id) => {
              const category = categoryOf(kind, id);
              const name = categoryName(id);
              return (
                <span key={id} className={styles.appliedChip}>
                  {category !== null && (
                    <Icon
                      name={category.icon}
                      size={14}
                      className={category.mirror === true ? styles.mirror : undefined}
                    />
                  )}
                  {name}
                  <button
                    type="button"
                    className={styles.chipRemove}
                    aria-label={c.remove({ name })}
                    title={c.remove({ name })}
                    onClick={() => {
                      toggleCategory(id);
                      heading.current?.focus();
                    }}
                  >
                    <Icon name="x" size={14} />
                  </button>
                </span>
              );
            })}
            {picked && (
              <button type="button" className={styles.linkButton} onClick={reset}>
                {c.reset}
              </button>
            )}
          </div>
        )}
        {searchNote !== null && <p className={styles.muted}>{searchNote}</p>}

        <section className={styles.block} aria-labelledby={headingId}>
          <div className={styles.blockHead}>
            <h3
              id={headingId}
              ref={heading}
              tabIndex={-1}
              className={forPhone ? a11y.visuallyHidden : styles.blockTitle}
            >
              {title}
            </h3>
            {forPhone && (
              <span className={styles.fitTabs}>
                <Segmented
                  compact
                  label={t.packFit.forPhone}
                  options={FITS.map((value) => ({ value, label: t.packFit.tabs[value] }))}
                  value={committed.fit}
                  onChange={(value) => {
                    commit({ fit: value });
                  }}
                />
                <HelpTip label={t.packFit.tabs[committed.fit]}>{fitHow[committed.fit]}</HelpTip>
              </span>
            )}
            {pending === 'first' && <LoadingGrid className={styles.headGrid} />}
            <span className={forPhone ? a11y.visuallyHidden : styles.muted} role="status">
              {status}
            </span>
            {!phone && sortField}
          </div>
          {error !== null && page === null && (
            <LoadFailed
              asksItself
              network={network}
              text={error}
              report={{ category: 'mods', subcategory: 'catalog' }}
              onRetry={again}
            />
          )}
          {error !== null && page !== null && (
            <Notice
              tone="danger"
              actions={
                <Button size="small" onClick={again}>
                  {c.tryAgain}
                </Button>
              }
            >
              {error}
            </Notice>
          )}
          {page === null && pending === 'first' && (
            <ul className={styles.tiles} aria-hidden="true">
              <TileSkeletons count={6} />
            </ul>
          )}
          {page !== null && page.hits.length > 0 && (
            <ul ref={tiles} className={styles.tiles} aria-busy={pending === 'first' || undefined}>
              {page.hits.map((hit, index) => (
                <Fragment key={hit.id}>
                  {index === resumeAt && mark !== null && (
                    <li className={styles.resume}>
                      <span className={[styles.chip, styles.chipSuccess].join(' ')}>
                        <Icon name="pin" size={14} />
                        {c.resume({ when: mark.when })}
                      </span>
                    </li>
                  )}
                  <li>
                    <CatalogTile
                      hit={hit}
                      busy={adding === hit.id}
                      onAdd={
                        canAdd && installable(hit.kind)
                          ? () => {
                              setAdding(hit.id);
                              void onQuickAdd(hit).finally(() => {
                                setAdding(null);
                              });
                            }
                          : undefined
                      }
                      onOpen={() => {
                        onOpen(hit.id);
                      }}
                    />
                  </li>
                  {browsing && index === Math.min(AMONG, page.hits.length) - 1 && (
                    <li className={styles.among}>{collections}</li>
                  )}
                </Fragment>
              ))}
              {pending === 'more' && <TileSkeletons count={3} />}
            </ul>
          )}
          {page !== null && page.hits.length === 0 && !loading && error === null && (
            <div className={styles.empty}>
              <p className={styles.emptyTitle}>{forPhone ? t.packFit.none : t.nothing}</p>
              {!forPhone && <p className={styles.muted}>{c.nothingHint}</p>}
              <div className={styles.emptyActions}>
                {!browsing && <Button onClick={reset}>{c.reset}</Button>}
                {fits && (
                  <Button
                    onClick={() => {
                      fitsToggle(false);
                      // This block goes while the wider search runs.
                      heading.current?.focus();
                    }}
                  >
                    {c.showAll}
                  </Button>
                )}
              </div>
              {!forPhone && (
                <>
                  <p className={styles.muted}>{t.notInCatalog}</p>
                  <Button
                    variant="primary"
                    onClick={() => {
                      onAddToCatalog(committed.text.trim());
                    }}
                  >
                    {c.askCatalog}
                  </Button>
                </>
              )}
            </div>
          )}
          {page !== null && page.hits.length > 0 && (
            <div className={styles.loadRow} aria-live="polite">
              {pending === 'more' ? (
                <>
                  <LoadingGrid />
                  {c.loadingMore({
                    shown: number(page.hits.length),
                    total: number(page.total),
                  })}
                </>
              ) : moreFailed ? (
                <>
                  {c.loadFailed}
                  <Button onClick={pressMore}>{c.tryAgain}</Button>
                </>
              ) : more && !watching ? (
                <Button onClick={pressMore}>{t.more}</Button>
              ) : page.hits.length >= MAX_HITS && page.total > MAX_HITS ? (
                c.capped({ count: number(MAX_HITS) })
              ) : null}
            </div>
          )}
          <div ref={end} className={styles.sentinel} />
        </section>
        {page?.hits.length === 0 && collections}
        <BackToTop target={searchBox} />
      </div>
    </>
  );
}
