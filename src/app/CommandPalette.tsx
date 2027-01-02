import {
  Fragment,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type RefObject,
} from 'react';
import { createPortal } from 'react-dom';
import { Button } from '../components/Button';
import { Icon } from '../components/Icon';
import { InstanceTile } from '../components/InstanceTile';
import type {
  AppSnapshot,
  ContentItem,
  InstanceSummary,
  MemoryPolicy,
  ModsHit,
} from '../lib/contracts';
import { describeIpcError, ipc } from '../lib/ipc';
import { enqueueContent, whenContentOver } from '../features/downloads/contentJobs';
import { markStep } from '../lib/onboarding';
import { siteLinkOf } from '../lib/siteLinks';
import { strings } from '../lib/strings';
import { type MainAction, mainActionOf } from '../features/instances/mainAction';
import { heapLabel } from '../features/instances/settings/heapLabel';
import { installKind } from '../features/mods/helpers';
import { bestVersion } from '../features/mods/versions';
import { onPhone } from '../features/instances/onPhone';
import styles from './CommandPalette.module.css';
import {
  CAPS,
  CATALOG_MIN_QUERY,
  MAX_QUERY,
  type PaletteEntry,
  type PaletteQuick,
  type PaletteTarget,
  type Range,
  type Ranked,
  catalogEntries,
  highlightParts,
  holdsMods,
  installationEntries,
  installationOrder,
  installedModEntries,
  isEmptyQuery,
  matchText,
  memoryEntry,
  normalizeQuery,
  pageEntries,
  newVersionEntry,
  rankEntries,
  recentEntries,
  releaseShaped,
  siteLinkEntry,
} from './palette';
import { otherLayout } from './keyboardLayout';
import { recentQueries, rememberQuery } from './recentQueries';
import { knownReleases } from '../features/mods/gameVersions';
import { HEAP_STEP, scaleEnd } from '../features/instances/settings/heapScale';

/** A phone: adding a mod is a plus, as on the catalog's cards. */
const phone = onPhone();

/** The catalog is asked this long after the last key, not on every key. */
const CATALOG_DELAY_MS = 250;

/** Installations whose mods folders are read at the same time. */
const CONTENT_READERS = 3;

/** A row found without matching its text: nothing to highlight. */
const NO_MATCH = { rank: 0, label: [], detail: [] };

/** Installations shown before anything is typed: the chosen one, then the last played. */
const RECENT_INSTALLATIONS = 4;

/** What App carries out; a past query the palette searches again itself. */
type ChosenTarget = Exclude<PaletteTarget, { kind: 'query' }>;

/** How long the memory scale rests before what it shows is saved, in ms. */
const HEAP_SAVE_MS = 400;

/** Where a row's in-place action stands: under way, done, or what stopped it. */
type QuickState = { kind: 'working' } | { kind: 'done' } | { kind: 'said'; text: string };

/** How soon after an IME composition ends a key still belongs to it, in ms. */
const COMPOSITION_ENTER_MS = 300;

interface CommandPaletteProps {
  snapshot: AppSnapshot | null;
  /** Command (⌘) instead of Ctrl in the key hints and for the main action. */
  macos: boolean;
  onClose: () => void;
  /**
   * Carries out a chosen row; `main` is Ctrl+Enter (⌘ Enter) on an installation:
   * its main action rather than opening it.
   */
  onChoose: (target: ChosenTarget, main: boolean) => void;
}

interface Group {
  key: string;
  heading: string;
  rows: Ranked[];
  /** A line under the rows: the catalog is offline or still searching. */
  note: string | null;
}

/**
 * The keys for what the chosen row does, as quiet text beside it: modifiers by name and
 * Enter as the arrow printed on the key, never boxed key caps. Left to right in every
 * language, the arrow turned as on that language's keyboards. Not read out: the row's
 * name already says what it does.
 */
function Shortcut({ keys }: { keys: readonly string[] }) {
  return (
    <span className={styles.shortcut} dir="ltr" aria-hidden="true">
      {keys.map((key) =>
        key === 'Enter' ? (
          <Icon key={key} name="enter" size={16} mirror className={styles.enter} />
        ) : (
          <span key={key}>{key}</span>
        ),
      )}
    </span>
  );
}

/** `text` with its matched parts in `<mark>`, built from nodes (never HTML). */
function Marked({ text, ranges }: { text: string; ranges: readonly Range[] }) {
  if (ranges.length === 0) return text;
  return highlightParts(text, ranges).map((part, index) =>
    part.mark ? <mark key={index}>{part.text}</mark> : <Fragment key={index}>{part.text}</Fragment>,
  );
}

function Lead({ entry }: { entry: PaletteEntry }) {
  const lead = entry.lead;
  if (lead.kind === 'tile') return <InstanceTile id={lead.id} size={32} />;
  if (lead.kind === 'icon') {
    return (
      <span className={styles.square} aria-hidden="true">
        <Icon name={lead.icon} size={18} />
      </span>
    );
  }
  if (lead.url !== null) {
    return (
      <img
        className={styles.picture}
        src={lead.url}
        alt=""
        loading="lazy"
        draggable={false}
        referrerPolicy="no-referrer"
      />
    );
  }
  return (
    <span className={styles.letter} aria-hidden="true">
      {lead.letter === '' ? <Icon name="mods" size={18} /> : lead.letter}
    </span>
  );
}

/** A press that keeps focus in the field and never reaches the row (which would open it). */
function keepFocus(event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
}

/**
 * What a row does in place, at its end: a mod's switch, the button that adds a catalog
 * mod to the chosen installation, the memory scale. The row is the control for the
 * keys and for a screen reader (Ctrl+Enter, its name says the state); the switch and
 * the button are for the pointer, the scale takes the arrows once Ctrl+Enter gives it
 * the focus.
 */
function QuickControl({
  id,
  labelledBy,
  quick,
  state,
  enabled,
  installTo,
  heap,
  auto,
  policy,
  memoryRef,
  onRun,
  onHeap,
  onBack,
}: {
  id: string;
  labelledBy: string;
  quick: PaletteQuick;
  state: QuickState | undefined;
  enabled: boolean;
  installTo: InstanceSummary | null;
  heap: number;
  /** The launcher chooses the memory before each launch: the scale shows its last pick. */
  auto: boolean;
  policy: MemoryPolicy | null;
  memoryRef: RefObject<HTMLInputElement | null>;
  onRun: () => void;
  onHeap: (mib: number) => void;
  onBack: () => void;
}) {
  const t = strings.palette;
  const working = state?.kind === 'working';
  if (quick.kind === 'toggle') {
    return (
      <>
        <span id={id} className={styles.visuallyHidden}>
          {enabled ? t.on : t.off}
        </span>
        <span
          className={styles.toggle}
          data-on={enabled || undefined}
          aria-hidden="true"
          aria-busy={working || undefined}
          onMouseDown={keepFocus}
          onClick={(event) => {
            event.stopPropagation();
            onRun();
          }}
        />
      </>
    );
  }
  if (quick.kind === 'install') {
    if (state?.kind === 'working' || state?.kind === 'done') {
      return (
        <span id={id} className={[styles.action, styles.status].join(' ')}>
          {state.kind === 'working' ? t.adding : t.added}
        </span>
      );
    }
    return (
      <Button
        id={id}
        size="small"
        variant="secondary"
        className={[styles.quickButton, phone && styles.quickSquare].filter(Boolean).join(' ')}
        tabIndex={-1}
        aria-hidden="true"
        onMouseDown={keepFocus}
        onClick={(event) => {
          event.stopPropagation();
          onRun();
        }}
      >
        <Icon name="plus" size={phone ? 18 : 16} />
        <bdi className={phone ? styles.visuallyHidden : undefined}>
          {t.installInto({ name: installTo?.displayName ?? '' })}
        </bdi>
      </Button>
    );
  }
  if (policy === null) return null;
  const min = policy.minHeapMib;
  const max = Math.max(policy.maxHeapMib, min);
  const end = scaleEnd(min, max);
  const shown = Math.min(Math.max(heap, min), max);
  const back = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== 'Enter' && event.key !== 'Escape' && event.key !== 'Tab') return;
    // The palette stays open: the keys go back to the field.
    event.preventDefault();
    event.stopPropagation();
    onBack();
  };
  return (
    <>
      <input
        ref={memoryRef}
        type="range"
        className={styles.range}
        min={min}
        max={end}
        step={HEAP_STEP}
        value={shown === max ? end : shown}
        tabIndex={-1}
        aria-labelledby={labelledBy}
        aria-valuetext={auto ? t.memoryAuto : heapLabel(shown)}
        onMouseDown={(event) => {
          // The scale is dragged: the row neither opens nor keeps it from the pointer.
          event.stopPropagation();
        }}
        onClick={(event) => {
          event.stopPropagation();
        }}
        onKeyDown={back}
        onChange={(event) => {
          const mib = Number(event.target.value);
          if (Number.isFinite(mib)) onHeap(Math.min(mib, max));
        }}
      />
      <span id={id} className={[styles.action, styles.value].join(' ')}>
        {auto ? t.memoryAuto : heapLabel(shown)}
      </span>
    </>
  );
}

/**
 * The command palette ("Find · Ctrl K"): one field that finds installations,
 * their mods, the catalog's mods, screens, settings and actions. Focus stays in the
 * field; the arrows move through the rows (aria-activedescendant), Enter opens one,
 * Ctrl+Enter (⌘ Enter) runs an installation's main action, Escape closes.
 */
export function CommandPalette({ snapshot, macos, onClose, onChoose }: CommandPaletteProps) {
  const t = strings.palette;
  const baseId = useId();
  const listId = `${baseId}-list`;
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  // When the last IME composition ended. WebKit sends the Enter that ends one just
  // after compositionend, without isComposing: an Enter (or arrow, or Escape) that
  // soon, before a key is released, belongs to the composition. A candidate picked
  // with the mouse releases no key, so the mark also lapses after a moment.
  const composedAt = useRef<number | null>(null);
  const [raw, setRaw] = useState('');
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const query = normalizeQuery(raw);
  const empty = isEmptyQuery(query);
  const offline = snapshot?.network === 'offline';
  const mod = macos ? '⌘' : 'Ctrl';

  // Focus goes into the field, and back where it was when the palette closes; to
  // the screen when that is gone.
  useEffect(() => {
    const opener = document.activeElement;
    inputRef.current?.focus();
    return () => {
      if (!(opener instanceof HTMLElement) || opener === document.body) return;
      if (opener.isConnected) opener.focus();
      else document.querySelector<HTMLElement>('main')?.focus();
    };
  }, []);

  // Installed mods: the mods folders of installations with a mod loader, read once
  // per opening, a few at a time, the chosen installation first. Errors leave one out.
  const [modded] = useState<InstanceSummary[]>(() =>
    snapshot === null ? [] : installationOrder(snapshot).filter(holdsMods),
  );
  const [content, setContent] = useState<ReadonlyMap<string, readonly ContentItem[]>>(
    () => new Map(),
  );
  // After the palette closed this changes nothing: its state is gone.
  const readMods = async (instanceId: string) => {
    try {
      const view = await ipc.modsContent(instanceId);
      const mods = view.items.filter((item) => item.folder === 'mods');
      setContent((previous) => new Map(previous).set(instanceId, mods));
    } catch {
      // An installation that cannot be read is left out of the results (or as it was).
    }
  };
  const readModsOnce = useRef(readMods);
  useEffect(() => {
    let alive = true;
    const waiting = modded.map((instance) => instance.id);
    const reader = async () => {
      for (let id = waiting.shift(); id !== undefined && alive; id = waiting.shift()) {
        await readModsOnce.current(id);
      }
    };
    for (let i = 0; i < CONTENT_READERS; i += 1) void reader();
    return () => {
      alive = false;
    };
  }, [modded]);

  // The installations, with their main actions.
  const instances = snapshot === null ? [] : installationOrder(snapshot);
  const mainActions = new Map<string, MainAction>();
  if (snapshot !== null) {
    for (const instance of instances) {
      mainActions.set(instance.id, mainActionOf(instance, snapshot));
    }
  }
  const installationList = installationEntries(instances, (instance) => {
    const main = mainActions.get(instance.id);
    if (main === undefined || main.kind === 'none') return t.open;
    return main.kind === 'running' ? strings.activity.launch : main.label;
  });
  // Built once per folder read, never again for the arrows or the pointer: there can
  // be thousands of installed mods.
  const installedEntries = useMemo(() => installedModEntries(modded, content), [modded, content]);
  const pageList = useMemo(() => pageEntries(snapshot?.settings), [snapshot?.settings]);

  // The chosen installation: where a catalog mod goes, whose memory is on the scale.
  const chosen =
    snapshot === null
      ? undefined
      : snapshot.instances.find((instance) => instance.id === snapshot.settings.selectedInstanceId);
  const installTo = chosen !== undefined && holdsMods(chosen) ? chosen : null;
  const policy = snapshot?.memory.policy ?? null;
  const memoryRow = chosen !== undefined && policy !== null ? memoryEntry(chosen) : null;

  // What the launcher itself holds for a text: installations, installed mods, pages.
  const local = (text: string) => ({
    installations: rankEntries(
      installationList,
      text,
      isEmptyQuery(text) ? RECENT_INSTALLATIONS : CAPS.installations,
    ),
    installed: isEmptyQuery(text) ? [] : rankEntries(installedEntries, text, CAPS.installedMods),
    pages: rankEntries(
      memoryRow === null || isEmptyQuery(text) ? pageList : [memoryRow, ...pageList],
      text,
      CAPS.pages,
    ),
  });
  const found = (rows: ReturnType<typeof local>) =>
    rows.installations.length + rows.installed.length + rows.pages.length;

  // Typed with the other keyboard layout on ("sodium" in the other layout): when the text finds nothing
  // here and the same keys in the other layout do, those are searched instead; the
  // catalog is asked for them when it finds nothing for the text either. "Search for
  // what I typed" turns this off until the text changes.
  const [asTyped, setAsTyped] = useState(false);
  const swapped = asTyped || empty ? null : otherLayout(query);
  const typedRows = local(query);
  const swappedRows =
    swapped !== null && found(typedRows) === 0 ? local(normalizeQuery(swapped)) : null;
  const localSwap = swappedRows !== null && found(swappedRows) > 0;
  const rows = localSwap ? swappedRows : typedRows;

  // A release of the game typed ("26.3"): a new installation of it, and the catalog's
  // mods for it. Whether the release exists is asked from the version list once.
  const shaped = releaseShaped(query);
  const [releases, setReleases] = useState<readonly string[]>([]);
  useEffect(() => {
    if (shaped === null) return;
    let alive = true;
    void knownReleases().then((list) => {
      if (alive) setReleases(list);
    });
    return () => {
      alive = false;
    };
  }, [shaped]);
  const version = shaped !== null && releases.includes(shaped) ? shaped : null;

  // The catalog: asked after a pause in typing, from two characters on, never
  // offline; an answer to an older query is dropped. The text is never logged.
  // A page of the website pasted in opens that project instead.
  const pasted = siteLinkOf(query);
  const catalogText =
    pasted === null &&
    snapshot !== null &&
    !offline &&
    !empty &&
    Array.from(query).length >= CATALOG_MIN_QUERY
      ? localSwap && swapped !== null
        ? normalizeQuery(swapped)
        : query
      : null;
  // Asked for the other layout too when the text finds nothing at all.
  const catalogOther =
    catalogText === query && swapped !== null && swappedRows !== null && !localSwap
      ? normalizeQuery(swapped)
      : null;
  const [catalog, setCatalog] = useState<{
    key: string;
    hits: ModsHit[];
    /** The text the hits were found by: the other layout's when the typed one found none. */
    by: string;
  } | null>(null);
  const catalogKey = `${catalogText ?? ''}\u0000${catalogOther ?? ''}\u0000${version ?? ''}`;
  const generation = useRef(0);
  useEffect(() => {
    generation.current += 1;
    const asked = generation.current;
    if (catalogText === null) return;
    const search = (text: string) =>
      ipc
        .modsSearch({
          // A release: the mods most downloaded for it, whatever their names.
          text: version === null ? text : '',
          kind: 'mod',
          game: version,
          loader: null,
          category: null,
          sort: version === null ? null : 'downloads',
          offset: 0,
          limit: CAPS.catalogMods,
        })
        .then((page) => page.hits.slice(0, CAPS.catalogMods));
    const timer = window.setTimeout(() => {
      void (async () => {
        let hits: ModsHit[] = [];
        let by = catalogText;
        try {
          hits = await search(catalogText);
          if (hits.length === 0 && catalogOther !== null && version === null) {
            const other = await search(catalogOther);
            if (other.length > 0) {
              hits = other;
              by = catalogOther;
            }
          }
        } catch {
          // Unreachable or refused: no catalog rows.
        }
        if (generation.current === asked) setCatalog({ key: catalogKey, hits, by });
      })();
    }, CATALOG_DELAY_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [catalogText, catalogOther, catalogKey, version]);
  const answer = catalogText !== null && catalog?.key === catalogKey ? catalog : null;
  const hits = answer === null ? null : answer.hits;
  // What is shown instead of the typed text, said above the rows.
  const shown = localSwap && swapped !== null ? normalizeQuery(swapped) : (answer?.by ?? query);
  const fixed = shown !== query ? shown : null;

  // The rows: installations, mods (installed, then the catalog), pages and actions.
  const installationRows =
    version === null
      ? rows.installations
      : [...rows.installations, { entry: newVersionEntry(version), match: NO_MATCH }];
  // Before anything is typed: recent installations and past queries, not the rail's
  // screens again; those only when there is nothing recent to show.
  const [recent] = useState(recentQueries);
  const recentRows: Ranked[] = empty
    ? recentEntries(recent).map((entry) => ({ entry, match: NO_MATCH }))
    : [];
  const installedRows = rows.installed;
  const shownProjects = new Set(
    installedRows.flatMap(({ entry }) =>
      entry.target.kind === 'installedMod' && entry.target.projectId !== null
        ? [entry.target.projectId]
        : [],
    ),
  );
  const catalogRows: Ranked[] =
    hits === null
      ? []
      : catalogEntries(hits, shownProjects)
          .slice(0, CAPS.catalogMods)
          .map((entry) => {
            const match = matchText(entry.label, shown);
            return {
              entry,
              match: { rank: 0, label: match === null ? [] : [match.range], detail: [] },
            };
          });
  const pageRows =
    empty && (installationRows.length > 0 || recentRows.length > 0) ? [] : rows.pages;
  const modsNote = empty
    ? null
    : offline && Array.from(query).length >= CATALOG_MIN_QUERY
      ? t.offline
      : catalogText !== null && hits === null
        ? t.searching
        : null;
  const groups: Group[] = [
    {
      key: 'installations',
      heading: empty ? t.recent : strings.instances.title,
      rows: installationRows,
      note: null,
    },
    {
      key: 'mods',
      heading: version === null ? strings.mods.title : t.modsFor({ version }),
      rows: [
        ...(pasted === null
          ? []
          : [{ entry: siteLinkEntry(pasted), match: { rank: 0, label: [], detail: [] } }]),
        ...installedRows,
        ...catalogRows,
      ],
      note: modsNote,
    },
    { key: 'pages', heading: t.pages, rows: pageRows, note: null },
    { key: 'recent', heading: t.searched, rows: recentRows, note: null },
  ].filter((group) => group.rows.length > 0 || group.note !== null);
  const options = groups.flatMap((group) => group.rows);
  // Where each group's rows start in the one list the arrows move through.
  const starts: number[] = [];
  let total = 0;
  for (const group of groups) {
    starts.push(total);
    total += group.rows.length;
  }
  const active = options.find((row) => row.entry.key === activeKey) ?? options[0];
  const activeIndex = active === undefined ? -1 : options.indexOf(active);
  const optionId = (index: number) => `${baseId}-option-${String(index)}`;
  const activeId = activeIndex === -1 ? undefined : optionId(activeIndex);

  // The active row stays in view (jsdom has no scrolling).
  useEffect(() => {
    const row = listRef.current?.querySelector<HTMLElement>('[aria-selected="true"]');
    if (row !== null && row !== undefined && typeof row.scrollIntoView === 'function') {
      row.scrollIntoView({ block: 'nearest' });
    }
  }, [activeId]);

  // In-place actions (variant A): a mod turned on or off, a catalog mod added to the
  // chosen installation, the memory on a scale. Each row's state is its own; the last
  // thing said is read out.
  const [quickStates, setQuickStates] = useState<ReadonlyMap<string, QuickState>>(() => new Map());
  const [said, setSaid] = useState<string | null>(null);
  const setQuick = (key: string, state: QuickState | null) => {
    setQuickStates((previous) => {
      const next = new Map(previous);
      if (state === null) next.delete(key);
      else next.set(key, state);
      return next;
    });
    if (state?.kind === 'said') setSaid(state.text);
  };
  // A mod turned on or off, until its folder is read again: by the path it had.
  const [flipped, setFlipped] = useState<ReadonlyMap<string, { path: string; enabled: boolean }>>(
    () => new Map(),
  );
  const enabledOf = (key: string, quick: Extract<PaletteQuick, { kind: 'toggle' }>) => {
    const flip = flipped.get(key);
    return flip !== undefined && flip.path === quick.path ? flip.enabled : quick.enabled;
  };
  // The memory the scale shows, by installation, before and after it is saved.
  const [heaps, setHeaps] = useState<ReadonlyMap<string, number>>(() => new Map());
  const heapTimer = useRef<number | null>(null);
  const memoryRef = useRef<HTMLInputElement>(null);

  const toggleMod = async (key: string, quick: Extract<PaletteQuick, { kind: 'toggle' }>) => {
    if (quickStates.get(key)?.kind === 'working') return;
    const on = enabledOf(key, quick);
    setQuick(key, { kind: 'working' });
    try {
      // Mods that need it stop it: their list is on the Mods screen.
      if (on) {
        const needs = await ipc.modsNeededBy(quick.instanceId, quick.path);
        if (needs.neededBy.length > 0) {
          setQuick(key, { kind: 'said', text: t.neededBy({ names: needs.neededBy.join(', ') }) });
          return;
        }
        // Its blocks in a world: the question is on the Mods screen.
        const worlds = needs.worlds ?? [];
        if (worlds.length > 0) {
          setQuick(key, { kind: 'said', text: t.blocksIn({ worlds: worlds.join(', ') }) });
          return;
        }
        if (needs.worldsUnchecked === true) {
          setQuick(key, { kind: 'said', text: t.worldsUnchecked });
          return;
        }
      }
      await ipc.modsSetEnabled(quick.instanceId, quick.path, !on);
      setFlipped((previous) => new Map(previous).set(key, { path: quick.path, enabled: !on }));
      setQuick(key, null);
      setSaid(on ? t.off : t.on);
      void readMods(quick.instanceId);
    } catch (error) {
      setQuick(key, { kind: 'said', text: describeIpcError(error) });
    }
  };

  /**
   * The newest version of the mod made for the chosen installation, added when nothing
   * stands in the way. Otherwise (no such version, something missing or in the way, a
   * download to ask about) its page opens, which says why.
   */
  const installMod = async (
    entry: PaletteEntry,
    quick: Extract<PaletteQuick, { kind: 'install' }>,
  ) => {
    const key = entry.key;
    const state = quickStates.get(key)?.kind;
    if (installTo === null || state === 'working' || state === 'done') return;
    const instance = installTo;
    setQuick(key, { kind: 'working' });
    try {
      const versions = await ipc.modsVersions(quick.projectId, null, null);
      const version = bestVersion(
        'mod',
        Array.isArray(versions) ? versions : [],
        instance,
        false,
        true,
      );
      const payload = {
        instanceId: instance.id,
        version: version?.id ?? '',
        world: null,
        replaces: null,
      };
      const plan =
        version === undefined || installKind('mod', version) !== 'mod'
          ? null
          : await ipc.modsPlan(payload);
      const ready =
        plan !== null &&
        plan.missing.length === 0 &&
        plan.conflicts.length === 0 &&
        plan.misfit === null &&
        plan.approval === null &&
        plan.instead === null;
      if (!ready) {
        setQuick(key, null);
        choose(entry, false);
        return;
      }
      // The content queue puts it in; "Downloads" shows it on the way.
      const job = await enqueueContent(instance.id, entry.label, {
        kind: 'mods',
        version: payload.version,
      });
      const last = await whenContentOver(job);
      if (last?.state !== 'done') {
        setQuick(key, last?.error ? { kind: 'said', text: describeIpcError(last.error) } : null);
        return;
      }
      markStep('mod');
      setQuick(key, { kind: 'done' });
      setSaid(t.added);
      void readMods(instance.id);
    } catch (error) {
      setQuick(key, { kind: 'said', text: describeIpcError(error) });
    }
  };

  /** Saves the memory the scale shows once it rests; a save after closing still lands. */
  const setHeap = (instance: InstanceSummary, mib: number) => {
    setHeaps((previous) => new Map(previous).set(instance.id, mib));
    if (heapTimer.current !== null) window.clearTimeout(heapTimer.current);
    const key = `memory:${instance.id}`;
    heapTimer.current = window.setTimeout(() => {
      heapTimer.current = null;
      ipc
        .updateInstanceSettings({
          instanceId: instance.id,
          maxHeapMib: mib,
          // A number set by hand is the one the game gets: the automatic choice stops.
          memoryAuto: false,
          resolution: instance.resolution,
        })
        .then(() => {
          setQuick(key, null);
        })
        .catch((error: unknown) => {
          setQuick(key, { kind: 'said', text: describeIpcError(error) });
        });
    }, HEAP_SAVE_MS);
  };

  const runQuick = (entry: PaletteEntry) => {
    const quick = entry.quick;
    if (quick === undefined) return;
    if (quick.kind === 'toggle') void toggleMod(entry.key, quick);
    else if (quick.kind === 'install') void installMod(entry, quick);
    // The scale takes the arrows; Enter, Escape or Tab give them back to the field.
    else memoryRef.current?.focus();
  };

  const choose = (entry: PaletteEntry, main: boolean) => {
    const target = entry.target;
    if (target.kind === 'query') {
      setRaw(target.text);
      setActiveKey(null);
      return;
    }
    // Ctrl+Enter on a row with an action of its own: that action, in place.
    if (
      main &&
      entry.quick !== undefined &&
      (entry.quick.kind !== 'install' || installTo !== null)
    ) {
      runQuick(entry);
      return;
    }
    if (!empty) rememberQuery(shown);
    onChoose(target, main && target.kind === 'installation');
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    const composing =
      event.nativeEvent.isComposing ||
      (composedAt.current !== null && event.timeStamp - composedAt.current < COMPOSITION_ENTER_MS);
    switch (event.key) {
      case 'ArrowDown':
      case 'ArrowUp': {
        if (composing) return;
        event.preventDefault();
        if (options.length === 0) return;
        const step = event.key === 'ArrowDown' ? 1 : -1;
        const next = options[(activeIndex + step + options.length) % options.length];
        if (next !== undefined) setActiveKey(next.entry.key);
        return;
      }
      case 'Enter': {
        if (composing) {
          composedAt.current = null;
          return;
        }
        event.preventDefault();
        if (active !== undefined) choose(active.entry, macos ? event.metaKey : event.ctrlKey);
        return;
      }
      case 'Escape':
        // Escape listeners of the screen behind (dialogs, the gallery) never see it.
        event.stopPropagation();
        // An IME uses Escape to drop what is being composed.
        if (composing) return;
        event.preventDefault();
        onClose();
        return;
      case 'Tab':
        // The field is the only stop: focus stays in the palette.
        event.preventDefault();
        return;
      default:
        return;
    }
  };

  const count = t.results({ count: options.length });

  return createPortal(
    <div
      className={styles.backdrop}
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return;
        // The browser would move focus to what lies under the pointer once the
        // palette is gone, over the focus it gave back.
        event.preventDefault();
        onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t.title}
        className={styles.dialog}
        onMouseDown={(event) => {
          // A press on a heading, a hint or the space between rows keeps focus in the
          // field, where the keys work.
          if (event.target !== inputRef.current) event.preventDefault();
        }}
      >
        <div className={styles.field}>
          <Icon name="search" size={20} className={styles.searchIcon} />
          <input
            ref={inputRef}
            className={styles.input}
            type="text"
            role="combobox"
            aria-label={t.title}
            aria-expanded={options.length > 0}
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={activeId}
            autoComplete="off"
            spellCheck={false}
            maxLength={MAX_QUERY}
            dir="auto"
            placeholder={t.placeholder}
            value={raw}
            onChange={(event) => {
              setRaw(event.target.value);
              setActiveKey(null);
              setAsTyped(false);
            }}
            onKeyDown={onKeyDown}
            onKeyUp={() => {
              composedAt.current = null;
            }}
            onCompositionEnd={(event) => {
              composedAt.current = event.timeStamp;
            }}
          />
        </div>

        {fixed !== null && (
          <div className={styles.fixed}>
            <Icon name="letters" size={18} />
            <span className={styles.fixedText}>{t.layoutFixed({ text: fixed })}</span>
            <button
              type="button"
              className={styles.asTyped}
              onClick={() => {
                setAsTyped(true);
                setActiveKey(null);
              }}
            >
              {t.searchAsTyped({ text: query })}
            </button>
          </div>
        )}

        <div className={styles.results}>
          <div ref={listRef} role="listbox" id={listId} aria-label={t.listLabel}>
            {groups.map((group, groupIndex) => {
              const headingId = `${baseId}-${group.key}`;
              return (
                <div
                  key={group.key}
                  role="group"
                  aria-labelledby={headingId}
                  className={styles.group}
                >
                  <div role="presentation" id={headingId} className={styles.heading}>
                    {group.heading}
                  </div>
                  {group.rows.map(({ entry, match }, rowIndex) => {
                    const index = (starts[groupIndex] ?? 0) + rowIndex;
                    const isActive = index === activeIndex;
                    const main =
                      entry.target.kind === 'installation'
                        ? mainActions.get(entry.target.instanceId)
                        : undefined;
                    const quick =
                      entry.quick?.kind === 'install' && installTo === null
                        ? undefined
                        : entry.quick;
                    const state = quickStates.get(entry.key);
                    // A state rather than an action: shown on every row.
                    const status =
                      (main !== undefined && (main.kind === 'running' || main.kind === 'busy')) ||
                      quick?.kind === 'toggle' ||
                      quick?.kind === 'memory' ||
                      state?.kind === 'working' ||
                      state?.kind === 'done';
                    const id = optionId(index);
                    return (
                      <div
                        key={entry.key}
                        id={id}
                        role="option"
                        aria-selected={isActive}
                        // Name, detail and action, read with pauses between them.
                        aria-labelledby={`${id}-name ${id}-detail ${id}-action`}
                        className={styles.option}
                        onMouseDown={(event) => {
                          // Focus stays in the field.
                          event.preventDefault();
                        }}
                        onMouseMove={() => {
                          if (!isActive) setActiveKey(entry.key);
                        }}
                        onClick={(event) => {
                          choose(entry, macos ? event.metaKey : event.ctrlKey);
                        }}
                      >
                        <Lead entry={entry} />
                        <span className={styles.text}>
                          <span className={styles.name} id={`${id}-name`}>
                            <bdi>
                              <Marked text={entry.label} ranges={match.label} />
                            </bdi>
                          </span>
                          {state?.kind === 'said' ? (
                            <span
                              className={[styles.detail, styles.said].join(' ')}
                              id={`${id}-detail`}
                            >
                              {state.text}
                            </span>
                          ) : (
                            <span className={styles.detail} id={`${id}-detail`}>
                              <Marked text={entry.detail} ranges={match.detail} />
                            </span>
                          )}
                        </span>
                        {/* What choosing the row does, shown on the chosen row only (a
                            state, such as the game running or a mod on, on every row);
                            read out on each. */}
                        <span
                          className={[styles.end, !isActive && !status && styles.quiet]
                            .filter(Boolean)
                            .join(' ')}
                        >
                          {quick === undefined ? (
                            <span
                              id={`${id}-action`}
                              className={[styles.action, status && styles.status]
                                .filter(Boolean)
                                .join(' ')}
                            >
                              {entry.action}
                            </span>
                          ) : (
                            <QuickControl
                              id={`${id}-action`}
                              labelledBy={`${id}-name ${id}-detail`}
                              quick={quick}
                              state={state}
                              enabled={
                                quick.kind === 'toggle' ? enabledOf(entry.key, quick) : false
                              }
                              installTo={installTo}
                              heap={
                                quick.kind === 'memory' && chosen !== undefined
                                  ? (heaps.get(chosen.id) ?? chosen.maxHeapMib)
                                  : 0
                              }
                              auto={
                                quick.kind === 'memory' &&
                                chosen !== undefined &&
                                chosen.memoryAuto &&
                                !heaps.has(chosen.id)
                              }
                              policy={policy}
                              memoryRef={memoryRef}
                              onRun={() => {
                                runQuick(entry);
                              }}
                              onHeap={(mib) => {
                                if (chosen !== undefined) setHeap(chosen, mib);
                              }}
                              onBack={() => {
                                inputRef.current?.focus();
                              }}
                            />
                          )}
                          {/* The key for it: an installation's main action and a row's
                              own action are Ctrl+Enter (Enter opens it), the rest Enter. */}
                          {isActive && main === undefined && quick === undefined && (
                            <Shortcut keys={['Enter']} />
                          )}
                          {isActive &&
                            (main?.enabled === true ||
                              (quick !== undefined &&
                                state?.kind !== 'working' &&
                                state?.kind !== 'done')) && <Shortcut keys={[mod, 'Enter']} />}
                        </span>
                      </div>
                    );
                  })}
                  {group.note !== null && (
                    <div role="presentation" className={styles.note}>
                      {group.note}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
          {options.length === 0 && modsNote !== t.searching && (
            <p className={styles.empty}>{t.nothing}</p>
          )}
        </div>

        <p role="status" className={styles.visuallyHidden}>
          {[count, fixed === null ? null : t.layoutFixed({ text: fixed }), modsNote, said]
            .filter((part) => part !== null)
            .join('. ')}
        </p>
      </div>
    </div>,
    document.body,
  );
}
