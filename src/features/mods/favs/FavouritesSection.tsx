import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from 'react';
import { Button } from '../../../components/Button';
import { HelpTip } from '../../../components/HelpTip';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { MoreMenu, type MenuItem } from '../../../app/MoreMenu';
import type {
  FavCard,
  FavFolder,
  FavReady,
  FavWait,
  InstanceSummary,
  ModsKind,
} from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { isolate, numberLocale, strings } from '../../../lib/strings';
import { sameWait, targetOf, targetOfWait, waitFor, waitsHere } from './target';
import { ProjectIcon } from '../CatalogTile';
import { DeleteFolderDialog, FolderDialog } from './FolderDialog';
import { FavInstallDialog } from './FavInstallDialog';
import { FavShareDialog } from './FavShareDialog';
import { ModrinthDialog } from './ModrinthDialog';
import { NewFromFolderDialog } from './NewFromFolderDialog';
import { useReady } from './waits';
import { friendName, saveCopy, useShared } from './friends';
import { changeFavs, rememberFolder, useFavs } from './store';
import { showToast } from './ui';
import { MAX_ITEMS } from './SaveDialog';
import { shownShareCode } from '../../../lib/siteLinks';
import styles from './Favs.module.css';

/** What «All favourites» is, beside the folders' ids. */
const ALL = 'all';
/** A friend's folder among the chosen: this before its code. */
const FRIEND = 'friend:';
/** "Waiting for a version" (stage 4), beside the folders' ids. */
const WAITING = 'waiting';
/** Versions waited for at most (the catalog's bound). */
const MAX_WAITS = 100;
/** Versions put in at once. */
const MAX_INSTALL = 100;
/** The kinds in the filter, in the catalog's order. */
const KINDS: ModsKind[] = ['mod', 'resourcepack', 'shader', 'datapack', 'modpack', 'world'];
/** Kinds that go into an installation from here; data packs and worlds need a world. */
const PUT_IN: ReadonlySet<string> = new Set(['mod', 'resourcepack', 'shader']);

/** Where a card stands for the installation. */
type Standing = 'fits' | 'installed' | 'none' | 'other';

function standingOf(card: FavCard): Standing {
  if (!PUT_IN.has(card.kind)) return 'other';
  if (card.installed) return 'installed';
  return card.fit === null ? 'none' : 'fits';
}

const EMPTY: ReadonlyMap<string, FavCard> = new Map();

/** The cards of the projects, asked once for all of them and the installation. */
function useCards(projects: string[], instanceId: string | null, revision: number) {
  const key = `${instanceId ?? ''}|${String(revision)}|${[...projects].sort().join(',')}`;
  const [answer, setAnswer] = useState<{
    key: string;
    cards: Map<string, FavCard>;
    gone: Set<string>;
  } | null>(null);
  const [error, setError] = useState<{ key: string; text: string } | null>(null);
  const [retry, setRetry] = useState(0);
  useEffect(() => {
    if (projects.length === 0) return;
    let live = true;
    ipc
      .modsFavCards(projects, instanceId)
      .then((found) => {
        if (!live) return;
        setError(null);
        setAnswer({
          key,
          cards: new Map(found.cards.map((c) => [c.id, c])),
          gone: new Set(found.gone),
        });
      })
      .catch((e: unknown) => {
        if (live) setError({ key, text: describeIpcError(e) });
      });
    return () => {
      live = false;
    };
    // `key` names the projects and the installation.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, retry]);
  if (projects.length === 0) {
    return {
      cards: EMPTY,
      gone: new Set<string>(),
      fresh: true,
      error: null,
      retry: () => undefined,
    };
  }
  return {
    // An older answer stays on screen while a newer one comes: rows do not blink.
    cards: answer?.cards ?? null,
    gone: answer?.gone ?? new Set<string>(),
    fresh: answer?.key === key,
    error: error?.key === key ? error.text : null,
    retry: () => {
      setRetry((n) => n + 1);
    },
  };
}

interface Props {
  /** A folder to show first (one just followed or saved from a code). */
  initialFolder?: string | null | undefined;
  instance: InstanceSummary | null;
  onOpen: (project: string) => void;
  /** Install on one row: the usual add dialog with the fitting version. */
  onAdd: (card: FavCard) => void;
  /** Bumped after an install, to read what is installed again. */
  revision: number;
  onInstalled: () => void;
  /** Opens the "Share" screen for an installation. */
  onShare: (instance: InstanceSummary) => void;
}

/**
 * Favourites: the player's folders beside the list of the chosen one, what of
 * it fits the installation chosen above, and "Install the fitting ones".
 */
export function FavouritesSection({
  initialFolder = null,
  instance,
  onOpen,
  onAdd,
  revision,
  onInstalled,
  onShare,
}: Props) {
  const t = strings.mods.favs;
  const favs = useFavs();
  const headingId = useId();
  const searchId = useId();
  const [picked, setChosen] = useState<string>(initialFolder ?? ALL);
  const [sharing, setSharing] = useState<FavFolder | null>(null);
  const [friendTries, setFriendTries] = useState(0);
  const [kind, setKind] = useState<ModsKind | null>(null);
  const [text, setText] = useState('');
  const [foldersOpen, setFoldersOpen] = useState(false);
  const [editing, setEditing] = useState<FavFolder | 'new' | null>(null);
  const [deleting, setDeleting] = useState<FavFolder | null>(null);
  const [installing, setInstalling] = useState(false);
  const [importing, setImporting] = useState(false);
  const [making, setMaking] = useState<'installation' | 'pack' | null>(null);
  const [drag, setDrag] = useState<{ id: string; over: number } | null>(null);
  const [readyTries, setReadyTries] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const stopDrag = useRef<(() => void) | null>(null);
  // Waits ended here because their project went in, so each is sent once.
  const ended = useRef(new Set<string>());
  useEffect(() => () => stopDrag.current?.(), []);

  const folder = favs.folders.find((f) => f.id === picked) ?? null;
  const friendCode =
    picked.startsWith(FRIEND) && favs.follows.includes(picked.slice(FRIEND.length))
      ? picked.slice(FRIEND.length)
      : null;
  const friend = useShared(friendCode, friendTries);
  const friendFolder = friend.state === 'ready' ? friend.folder : null;
  // A folder removed elsewhere, or a friend's no longer followed: back to everything.
  const chosen = folder === null && friendCode === null && picked !== WAITING ? ALL : picked;
  const waitingShown = chosen === WAITING;
  const sharedCode = folder === null ? null : favs.codes.find((c) => c.folder === folder.id);

  const everything = useMemo(() => {
    const seen = new Set<string>();
    return favs.folders.flatMap((f) => f.projects).filter((p) => !seen.has(p) && seen.add(p));
  }, [favs.folders]);
  const waitIds = useMemo(() => [...new Set(favs.waits.map((w) => w.project))], [favs.waits]);
  const ownIds = useMemo(() => [...new Set([...everything, ...waitIds])], [everything, waitIds]);
  const own = useCards(ownIds, instance?.id ?? null, revision);
  const readyAnswer = useReady(waitingShown, readyTries);
  const ready: FavReady[] = readyAnswer.state === 'ready' ? readyAnswer.ready : [];
  const readyOf = (wait: FavWait) => ready.find((r) => sameWait(r, wait));
  const theirs = useCards(friendFolder?.projects ?? [], instance?.id ?? null, revision);
  const { cards, gone, fresh, error: loadError, retry } = friendCode === null ? own : theirs;
  const shownIds =
    friendCode !== null
      ? (friendFolder?.projects ?? [])
      : waitingShown
        ? waitIds
        : folder === null
          ? everything
          : folder.projects;
  const notes = friendCode !== null ? (friendFolder?.notes ?? {}) : favs.notes;
  const shown = shownIds.map((id) => cards?.get(id)).filter((c): c is FavCard => c !== undefined);
  const goneHere = shownIds.filter((id) => gone.has(id));

  const counts = new Map<ModsKind, number>();
  for (const card of shown) counts.set(card.kind, (counts.get(card.kind) ?? 0) + 1);
  const needle = text.trim().toLocaleLowerCase();
  const listed = shown.filter(
    (card) =>
      (kind === null || card.kind === kind) &&
      (needle === '' ||
        card.title.toLocaleLowerCase().includes(needle) ||
        (card.author ?? '').toLocaleLowerCase().includes(needle) ||
        (notes[card.id] ?? '').toLocaleLowerCase().includes(needle)),
  );
  const standing = shown.map(standingOf);
  const fitting = shown
    .filter((card, i) => standing[i] === 'fits' && PUT_IN.has(card.kind))
    .slice(0, MAX_INSTALL);
  const there = standing.filter((s) => s === 'installed').length;
  const none = standing.filter((s) => s === 'none').length;

  // A wait ends by itself once its project is in an installation it was waited for.
  useEffect(() => {
    if (instance === null || cards === null || !fresh || friendCode !== null) return;
    const done = favs.waits.filter(
      (w) =>
        waitsHere(w, instance) &&
        cards.get(w.project)?.installed === true &&
        !ended.current.has(`${w.project}|${w.game}|${w.loader}`),
    );
    if (done.length === 0) return;
    for (const w of done) ended.current.add(`${w.project}|${w.game}|${w.loader}`);
    void changeFavs(done.map((w) => ({ op: 'unwait' as const, ...w }))).catch(() => undefined);
  }, [instance, cards, fresh, friendCode, favs.waits]);

  const change = (ops: Parameters<typeof changeFavs>[0]) => {
    setError(null);
    changeFavs(ops).catch((e: unknown) => {
      setError(describeIpcError(e));
    });
  };

  // A folder of one's own, shown whole, takes a new order.
  const orderable = folder !== null && friendCode === null && kind === null && needle === '';
  const reorder = (id: string, before: string | null) => {
    if (folder === null || id === before) return;
    const rest = folder.projects.filter((p) => p !== id);
    const at = before === null ? rest.length : rest.indexOf(before);
    if (at < 0) return;
    const projects = [...rest.slice(0, at), id, ...rest.slice(at)];
    if (projects.every((p, i) => p === folder.projects[i])) return;
    change([{ op: 'order', folder: folder.id, projects }]);
  };
  const moveTo = (id: string, to: number) => {
    if (folder === null) return;
    const shownOrder = listed.map((c) => c.id);
    const from = shownOrder.indexOf(id);
    if (from < 0 || to < 0 || to >= shownOrder.length || to === from) return;
    const targetId = shownOrder[to];
    if (targetId === undefined) return;
    const next = [...folder.projects];
    const fromAll = next.indexOf(id);
    const toAll = next.indexOf(targetId);
    if (fromAll < 0 || toAll < 0 || fromAll === toAll) return;
    const [movedCard] = next.splice(fromAll, 1);
    if (movedCard === undefined) return;
    next.splice(toAll, 0, movedCard);
    change([{ op: 'order', folder: folder.id, projects: next }]);
  };
  const dropAt = (clientY: number): number | null => {
    let closest: number | null = null;
    let best = Number.POSITIVE_INFINITY;
    listed.forEach((one, index) => {
      const box = rows.current.get(one.id)?.getBoundingClientRect();
      if (box === undefined) return;
      if (clientY >= box.top && clientY <= box.bottom) {
        closest = index;
        best = 0;
        return;
      }
      const dist = Math.abs(clientY - (box.top + box.height / 2));
      if (dist < best) {
        best = dist;
        closest = index;
      }
    });
    return closest;
  };
  const dragOf = (id: string, index: number): RowDrag | undefined => {
    if (drag === null) return undefined;
    if (id === drag.id) return 'moving';
    const from = listed.findIndex((one) => one.id === drag.id);
    if (from < 0 || index !== drag.over) return undefined;
    return index < from ? 'before' : 'after';
  };
  const startDrag = (id: string, index: number, event: PointerEvent<HTMLSpanElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    stopDrag.current?.();
    const target = event.currentTarget;
    const pointerId = event.pointerId;
    if (typeof target.setPointerCapture === 'function') {
      try {
        target.setPointerCapture(pointerId);
      } catch {
        // Synthetic pointer events in tests may not carry an active pointer id.
      }
    }
    setDrag({ id, over: index });
    const onMove = (movedEvent: globalThis.PointerEvent) => {
      if (movedEvent.pointerId !== pointerId) return;
      const over = dropAt(movedEvent.clientY);
      if (over !== null) setDrag({ id, over });
    };
    const cleanup = () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onEnd);
      window.removeEventListener('pointercancel', onEnd);
      if (
        typeof target.hasPointerCapture === 'function' &&
        typeof target.releasePointerCapture === 'function' &&
        target.hasPointerCapture(pointerId)
      ) {
        target.releasePointerCapture(pointerId);
      }
      stopDrag.current = null;
      setDrag(null);
    };
    const onEnd = (ended: globalThis.PointerEvent) => {
      if (ended.pointerId !== pointerId) return;
      cleanup();
      if (ended.type !== 'pointerup') return;
      const over = dropAt(ended.clientY);
      if (over !== null) moveTo(id, over);
    };
    stopDrag.current = cleanup;
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onEnd);
    window.addEventListener('pointercancel', onEnd);
  };
  const neighbour = (id: string, by: -1 | 1): string | null | undefined => {
    const shownOrder = listed.map((c) => c.id);
    const at = shownOrder.indexOf(id);
    if (at < 0) return undefined;
    if (by === -1) return at === 0 ? undefined : shownOrder[at - 1];
    if (at >= shownOrder.length - 1) return undefined;
    return at + 2 < shownOrder.length ? (shownOrder[at + 2] ?? null) : null;
  };

  // Alt and an arrow (View and up or down on a gamepad) move the focused row; the row
  // keeps the focus when the list is drawn again in its new order.
  const moved = useRef<HTMLElement | null>(null);
  const order = folder?.projects.join('\n');
  useEffect(() => {
    const element = moved.current;
    moved.current = null;
    if (element?.isConnected === true && document.activeElement !== element)
      element.focus({ focusVisible: true });
  }, [order]);
  const onMoveKey = (event: KeyboardEvent<HTMLUListElement>) => {
    if (!event.altKey || (event.key !== 'ArrowUp' && event.key !== 'ArrowDown')) return;
    const id = (event.target as Element).closest<HTMLElement>('li[data-card]')?.dataset.card;
    if (id === undefined) return;
    event.preventDefault();
    const before = neighbour(id, event.key === 'ArrowUp' ? -1 : 1);
    if (before === undefined) return;
    moved.current = event.target as HTMLElement;
    reorder(id, before);
  };

  const choose = (id: string) => {
    setChosen(id);
    setKind(null);
    setFoldersOpen(false);
    window.requestAnimationFrame(() => heading.current?.focus());
  };

  const waitedFor = (card: FavCard): boolean =>
    instance !== null && favs.waits.some((w) => sameWait(w, waitFor(card.id, instance)));
  const toggleWait = (card: FavCard) => {
    if (instance === null) return;
    const wait = waitFor(card.id, instance);
    if (waitedFor(card)) {
      change([{ op: 'unwait', ...wait }]);
      return;
    }
    if (favs.waits.length >= MAX_WAITS) {
      setError(t.waitsFull);
      return;
    }
    ended.current.delete(`${wait.project}|${wait.game}|${wait.loader}`);
    setError(null);
    // Said only once the wait is kept.
    changeFavs([{ op: 'wait', ...wait }]).then(
      () => {
        showToast(
          t.waitStarted({
            name: isolate(card.title || card.slug),
            target: isolate(targetOfWait(wait)),
          }),
        );
      },
      (e: unknown) => {
        setError(describeIpcError(e));
      },
    );
  };

  const readyCount = favs.waits.filter((w) => readyOf(w) !== undefined).length;
  const summary = waitingShown
    ? readyAnswer.state === 'ready'
      ? t.waitSummary({ ready: readyCount, count: favs.waits.length })
      : readyAnswer.state === 'loading'
        ? t.waitChecking
        : ''
    : instance === null
      ? t.chooseInstallation
      : [
          fitting.length > 0 && t.summaryFit({ count: fitting.length, name: instance.displayName }),
          there > 0 && t.summaryThere({ count: there }),
          none > 0 && t.summaryNone({ count: none, target: targetOf(instance) }),
        ]
          .filter(Boolean)
          .join(', ');

  const friendMenu: MenuItem[] =
    friendCode === null
      ? []
      : [
          ...(friendFolder === null
            ? []
            : [
                {
                  kind: 'item' as const,
                  key: 'pack',
                  label: t.makePack,
                  onSelect: () => {
                    setMaking('pack');
                  },
                },
                {
                  kind: 'item' as const,
                  key: 'copy',
                  label: t.saveCopy,
                  onSelect: () => {
                    if (favs.folders.length >= 50) {
                      setError(t.foldersFull);
                      return;
                    }
                    setError(null);
                    saveCopy(friendFolder)
                      .then((id) => {
                        rememberFolder(id);
                        showToast(t.copySaved({ name: friendFolder.name }));
                        choose(id);
                      })
                      .catch((e: unknown) => {
                        setError(describeIpcError(e));
                      });
                  },
                },
                { kind: 'separator' as const, key: 'sep' },
              ]),
          {
            kind: 'item',
            key: 'unfollow',
            label: t.unfollow,
            danger: true,
            onSelect: () => {
              change([{ op: 'unfollow', code: friendCode }]);
              choose(ALL);
            },
          },
        ];

  const folderMenu: MenuItem[] =
    friendCode !== null
      ? friendMenu
      : folder === null
        ? []
        : [
            {
              kind: 'item',
              key: 'rename',
              label: t.rename,
              onSelect: () => {
                setEditing(folder);
              },
            },
            ...(shown.length > 0
              ? [
                  {
                    kind: 'item' as const,
                    key: 'pack',
                    label: t.makePack,
                    onSelect: () => {
                      setMaking('pack');
                    },
                  },
                ]
              : []),
            { kind: 'separator', key: 'sep' },
            {
              kind: 'item',
              key: 'delete',
              label: t.deleteFolder,
              danger: true,
              onSelect: () => {
                setDeleting(folder);
              },
            },
          ];

  const rowMenu = (card: FavCard): MenuItem[] => {
    const others = favs.folders.filter((f) => f.id !== folder?.id);
    if (friendCode !== null) {
      return [
        {
          kind: 'item',
          key: 'open',
          label: t.open,
          onSelect: () => {
            onOpen(card.id);
          },
        },
        ...favs.folders
          .filter((f) => !f.projects.includes(card.id))
          .map((f): MenuItem => ({
            kind: 'item',
            key: `copy-${f.id}`,
            label: t.copyTo({ name: f.name }),
            onSelect: () => {
              change([{ op: 'add', folder: f.id, project: card.id }]);
            },
          })),
      ];
    }
    const entries: MenuItem[] = [
      {
        kind: 'item',
        key: 'open',
        label: t.open,
        onSelect: () => {
          onOpen(card.id);
        },
      },
    ];
    if (orderable) {
      const up = neighbour(card.id, -1);
      const down = neighbour(card.id, 1);
      if (up !== undefined)
        entries.push({
          kind: 'item',
          key: 'up',
          label: t.moveUp,
          onSelect: () => {
            reorder(card.id, up);
          },
        });
      if (down !== undefined)
        entries.push({
          kind: 'item',
          key: 'down',
          label: t.moveDown,
          onSelect: () => {
            reorder(card.id, down);
          },
        });
    }
    if (folder !== null) {
      for (const other of others) {
        // A full folder takes nothing more, so it is not offered.
        if (other.projects.includes(card.id) || other.projects.length >= MAX_ITEMS) continue;
        entries.push({
          kind: 'item',
          key: `move-${other.id}`,
          label: t.moveTo({ name: other.name }),
          onSelect: () => {
            change([
              { op: 'add', folder: other.id, project: card.id },
              { op: 'remove', folder: folder.id, project: card.id },
            ]);
          },
        });
        entries.push({
          kind: 'item',
          key: `copy-${other.id}`,
          label: t.copyTo({ name: other.name }),
          onSelect: () => {
            change([{ op: 'add', folder: other.id, project: card.id }]);
          },
        });
      }
    }
    entries.push({ kind: 'separator', key: 'sep' });
    entries.push({
      kind: 'item',
      key: 'remove',
      label: folder === null ? t.removeFromAll : t.removeFromFolder,
      danger: true,
      onSelect: () => {
        const from = folder === null ? favs.folders : [folder];
        change(
          from
            .filter((f) => f.projects.includes(card.id))
            .map((f) => ({ op: 'remove' as const, folder: f.id, project: card.id })),
        );
      },
    });
    return entries;
  };

  const folderButton = (
    id: string,
    name: string,
    count: number | null,
    icon: 'bookmark' | 'folder' | 'users' | 'bell',
    shared = false,
  ) => (
    <li key={id}>
      <button
        type="button"
        className={styles.folderButton}
        aria-current={chosen === id ? 'true' : undefined}
        onClick={() => {
          choose(id);
        }}
      >
        <Icon name={icon} size={18} />
        <span className={styles.folderName} dir="auto">
          {name}
        </span>
        {shared && (
          <span className={styles.sharedMark} title={t.sharedMark}>
            <Icon name="share" size={14} />
            <span className={styles.visuallyHidden}>{t.sharedMark}</span>
          </span>
        )}
        {count !== null && (
          <span className={styles.count}>
            <span aria-hidden="true">{count.toLocaleString(numberLocale())}</span>
            <span className={styles.visuallyHidden}>{t.inFolder({ count })}</span>
          </span>
        )}
      </button>
    </li>
  );

  const friendTitle =
    friendCode === null
      ? null
      : (friendFolder?.name ?? friendName(friendCode) ?? shownShareCode(friendCode));
  const title = friendTitle ?? folder?.name ?? (waitingShown ? t.waitingFolder : t.all);
  const about = friendFolder?.about ?? folder?.about ?? '';

  return (
    <div className={styles.place}>
      <div className={styles.layout}>
        <div className={styles.main}>
          <button
            type="button"
            className={styles.foldersToggle}
            aria-expanded={foldersOpen}
            onClick={() => {
              setFoldersOpen((open) => !open);
            }}
          >
            <Icon name="folder" size={18} />
            {t.foldersToggle({ name: title })}
            <Icon name="down" size={16} />
          </button>

          <header className={styles.head}>
            <h3 id={headingId} ref={heading} tabIndex={-1} className={styles.title} dir="auto">
              {title} <HelpTip label={title}>{t.helpTip}</HelpTip>
            </h3>
            {friendCode !== null && <p className={styles.fromFriend}>{t.fromFriend}</p>}
            {about !== '' && (
              <p className={styles.about} dir="auto">
                {about}
              </p>
            )}
            {!(waitingShown || (instance === null && folder === null && friendCode === null)) && (
              <div className={styles.headActions}>
                {instance !== null && (
                  <Button
                    variant="primary"
                    aria-disabled={fitting.length === 0 || !fresh}
                    onClick={() => {
                      if (fitting.length > 0 && fresh) setInstalling(true);
                    }}
                  >
                    <Icon name="downloads" size={18} />
                    {t.installFitting({ count: fitting.length })}
                  </Button>
                )}
                {(folder !== null || friendFolder !== null) && shown.length > 0 && (
                  <Button
                    onClick={() => {
                      setMaking('installation');
                    }}
                  >
                    <Icon name="plus" size={18} />
                    {t.newInstallation}
                  </Button>
                )}
                {folder !== null && (
                  <Button
                    onClick={() => {
                      setSharing(folder);
                    }}
                  >
                    <Icon name="share" size={18} />
                    {t.share}
                    {sharedCode != null && (
                      <span className={styles.codeChip} dir="ltr">
                        {shownShareCode(sharedCode.code)}
                      </span>
                    )}
                  </Button>
                )}
                {(folder !== null || friendCode !== null) && (
                  <MoreMenu
                    label={t.folderMenu({ name: title })}
                    ariaLabel={t.folderMenu({ name: title })}
                    icon={<Icon name="more" size={18} />}
                    caret={false}
                    current={false}
                    buttonClassName={styles.menuButton}
                    entries={folderMenu}
                  />
                )}
              </div>
            )}
            {(shown.length > 0 || (waitingShown && favs.waits.length > 0)) && summary !== '' && (
              <p className={styles.summary}>{summary}</p>
            )}
          </header>

          {error !== null && <Notice tone="danger">{error}</Notice>}
          {readyAnswer.state === 'failed' && (
            <Notice
              tone="warning"
              error={readyAnswer.error}
              actions={
                <Button
                  size="small"
                  onClick={() => {
                    setReadyTries((n) => n + 1);
                  }}
                >
                  {t.tryAgain}
                </Button>
              }
            >
              {readyAnswer.error}
            </Notice>
          )}
          {friend.state === 'failed' && (
            <Notice
              tone="warning"
              error={friend.error}
              actions={
                <>
                  <Button
                    size="small"
                    onClick={() => {
                      setFriendTries((n) => n + 1);
                    }}
                  >
                    {t.tryAgain}
                  </Button>
                  {friendCode !== null && (
                    <Button
                      size="small"
                      onClick={() => {
                        change([{ op: 'unfollow', code: friendCode }]);
                        choose(ALL);
                      }}
                    >
                      {t.unfollow}
                    </Button>
                  )}
                </>
              }
            >
              {friend.error}
            </Notice>
          )}

          {shown.length > 0 && !waitingShown && (
            <div className={styles.tools}>
              <div className={styles.kinds} role="group" aria-label={t.kinds}>
                <button
                  type="button"
                  className={styles.kind}
                  aria-pressed={kind === null}
                  onClick={() => {
                    setKind(null);
                  }}
                >
                  {t.kindAll}
                  <span className={styles.count}>
                    {shown.length.toLocaleString(numberLocale())}
                  </span>
                </button>
                {KINDS.filter((k) => (counts.get(k) ?? 0) > 0).map((k) => (
                  <button
                    key={k}
                    type="button"
                    className={styles.kind}
                    aria-pressed={kind === k}
                    onClick={() => {
                      setKind(k);
                    }}
                  >
                    {strings.mods.sections[k]}
                    <span className={styles.count}>
                      {(counts.get(k) ?? 0).toLocaleString(numberLocale())}
                    </span>
                  </button>
                ))}
              </div>
              <div className={styles.search}>
                <Icon name="search" size={18} />
                <label className={styles.visuallyHidden} htmlFor={searchId}>
                  {t.searchIn}
                </label>
                <input
                  id={searchId}
                  type="search"
                  className={styles.searchInput}
                  placeholder={t.searchIn}
                  value={text}
                  maxLength={100}
                  onChange={(event) => {
                    setText(event.target.value);
                  }}
                />
              </div>
            </div>
          )}

          {loadError !== null && (
            <Notice
              tone="danger"
              actions={
                <Button size="small" onClick={retry}>
                  {t.tryAgain}
                </Button>
              }
            >
              {loadError}
            </Notice>
          )}

          {goneHere.length > 0 && friendCode === null && (
            <Notice
              tone="warning"
              actions={
                <Button
                  size="small"
                  onClick={() => {
                    // A project gone from the catalog is no longer waited for either.
                    const from = waitingShown ? [] : folder === null ? favs.folders : [folder];
                    change([
                      ...from.flatMap((f) =>
                        f.projects
                          .filter((p) => gone.has(p))
                          .map((p) => ({ op: 'remove' as const, folder: f.id, project: p })),
                      ),
                      ...favs.waits
                        .filter((w) => gone.has(w.project))
                        .map((w) => ({ op: 'unwait' as const, ...w })),
                    ]);
                  }}
                >
                  {t.removeGone}
                </Button>
              }
            >
              {t.gone({ count: goneHere.length })}
            </Notice>
          )}

          {waitingShown ? (
            favs.waits.length === 0 ? (
              <p className={styles.empty}>{t.waitEmpty}</p>
            ) : cards === null ? (
              loadError === null && <p className={styles.empty}>{strings.mods.loading}</p>
            ) : shown.length === 0 ? null : (
              <ul className={styles.rows} aria-labelledby={headingId}>
                {favs.waits.map((wait) => {
                  const card = cards.get(wait.project);
                  if (card === undefined) return null;
                  return (
                    <WaitRow
                      key={`${wait.project}|${wait.game}|${wait.loader}`}
                      card={card}
                      wait={wait}
                      ready={readyOf(wait)}
                      instance={instance}
                      onOpen={() => {
                        onOpen(card.id);
                      }}
                      onAdd={() => {
                        onAdd(card);
                      }}
                      onStop={() => {
                        change([{ op: 'unwait', ...wait }]);
                      }}
                    />
                  );
                })}
              </ul>
            )
          ) : friendCode !== null && friend.state === 'loading' ? (
            <p className={styles.empty}>{t.friendLoading}</p>
          ) : friendCode !== null && friend.state === 'failed' ? null : shownIds.length === 0 ? (
            <p className={styles.empty}>
              {folder === null && friendCode === null ? t.empty : t.emptyFolder}
            </p>
          ) : cards === null ? (
            loadError === null && <p className={styles.empty}>{strings.mods.loading}</p>
          ) : listed.length === 0 && needle !== '' ? (
            <p className={styles.empty}>{t.nothingFound({ text: text.trim() })}</p>
          ) : listed.length === 0 ? null : (
            <ul
              className={styles.rows}
              aria-labelledby={headingId}
              data-pad-move={(orderable && listed.length > 1) || undefined}
              onKeyDown={orderable && listed.length > 1 ? onMoveKey : undefined}
            >
              {listed.map((card, index) => (
                <Row
                  key={card.id}
                  rowRef={(element) => {
                    if (element === null) rows.current.delete(card.id);
                    else rows.current.set(card.id, element);
                  }}
                  card={card}
                  note={notes[card.id] ?? null}
                  instance={instance}
                  menu={rowMenu(card)}
                  waited={waitedFor(card)}
                  drag={
                    orderable && listed.length > 1
                      ? {
                          state: dragOf(card.id, index),
                          onGripDown: (event) => {
                            startDrag(card.id, index, event);
                          },
                        }
                      : null
                  }
                  onOpen={() => {
                    onOpen(card.id);
                  }}
                  onAdd={() => {
                    onAdd(card);
                  }}
                  onWait={() => {
                    toggleWait(card);
                  }}
                />
              ))}
            </ul>
          )}
        </div>

        <nav
          className={[styles.side, foldersOpen && styles.sideOpen].filter(Boolean).join(' ')}
          aria-label={t.folders}
        >
          <h3 className={styles.sideTitle}>{t.folders}</h3>
          <ul className={styles.folders}>
            {folderButton(ALL, t.all, everything.length, 'bookmark')}
            {favs.folders.map((f) =>
              folderButton(
                f.id,
                f.name,
                f.projects.length,
                'folder',
                favs.codes.some((c) => c.folder === f.id),
              ),
            )}
            {(favs.waits.length > 0 || waitingShown) &&
              folderButton(WAITING, t.waitingFolder, favs.waits.length, 'bell')}
          </ul>
          {favs.follows.length > 0 && (
            <>
              <h4 className={styles.sideSubtitle}>{t.fromFriends}</h4>
              <ul className={styles.folders}>
                {favs.follows.map((code) =>
                  folderButton(
                    FRIEND + code,
                    friendName(code) ?? shownShareCode(code),
                    null,
                    'users',
                  ),
                )}
              </ul>
            </>
          )}
          <button
            type="button"
            className={styles.linkButton}
            onClick={() => {
              if (favs.folders.length >= 50) {
                setError(t.foldersFull);
                return;
              }
              setEditing('new');
            }}
          >
            <Icon name="plus" size={18} />
            {t.newFolder}
          </button>
          <button
            type="button"
            className={styles.linkButton}
            onClick={() => {
              if (favs.folders.length >= 50) {
                setError(t.foldersFull);
                return;
              }
              setImporting(true);
            }}
          >
            <Icon name="import" size={18} />
            {t.fromModrinth}
          </button>
          <p className={styles.hint}>{favs.signedIn ? t.accountHint : t.signInHint}</p>
          {favs.waiting > 0 && <p className={styles.hint}>{t.waiting({ count: favs.waiting })}</p>}
        </nav>

        {editing !== null && (
          <FolderDialog
            folder={editing === 'new' ? null : editing}
            onClose={() => {
              setEditing(null);
            }}
            onMade={(id) => {
              choose(id);
            }}
          />
        )}
        {importing && (
          <ModrinthDialog
            signedIn={favs.signedIn}
            onClose={() => {
              setImporting(false);
            }}
            onMade={(id) => {
              choose(id);
            }}
          />
        )}
        {sharing !== null && (
          <FavShareDialog
            folder={sharing}
            onClose={() => {
              setSharing(null);
            }}
          />
        )}
        {deleting !== null && (
          <DeleteFolderDialog
            folder={deleting}
            onClose={() => {
              setDeleting(null);
            }}
          />
        )}
        {making !== null && (folder !== null || friendFolder !== null) && (
          <NewFromFolderDialog
            name={title}
            projects={shownIds}
            cards={cards}
            pack={making === 'pack'}
            onClose={() => {
              setMaking(null);
              onInstalled();
            }}
            onShare={onShare}
          />
        )}
        {installing && instance !== null && (
          <FavInstallDialog
            instance={instance}
            cards={fitting}
            unfit={shown.filter((_, i) => standing[i] === 'none')}
            onClose={() => {
              setInstalling(false);
            }}
            onDone={onInstalled}
          />
        )}
      </div>
    </div>
  );
}

/** A row while one is dragged: the dragged one, or where it would land. */
type RowDrag = 'moving' | 'before' | 'after';

/** What dragging a row to a new place in the folder takes. */
interface Drag {
  state: RowDrag | undefined;
  onGripDown: (event: PointerEvent<HTMLSpanElement>) => void;
}

function Row({
  rowRef,
  card,
  note,
  instance,
  menu,
  waited,
  drag,
  onOpen,
  onAdd,
  onWait,
}: {
  rowRef: (element: HTMLLIElement | null) => void;
  card: FavCard;
  note: string | null;
  instance: InstanceSummary | null;
  menu: MenuItem[];
  /** A version is waited for, for the installation chosen. */
  waited: boolean;
  /** In a folder of one's own shown whole, the row moves by dragging. */
  drag: Drag | null;
  onOpen: () => void;
  onAdd: () => void;
  /** The bell: waits for a version for the installation, or stops. */
  onWait: () => void;
}) {
  const t = strings.mods.favs;
  const titleId = useId();
  const name = card.title || card.slug;
  const standing = standingOf(card);
  let state: { text: string; tone: string } | null = null;
  if (instance !== null) {
    if (standing === 'fits' && card.fit !== null)
      state = { text: t.fits({ number: card.fit.number }), tone: styles.stateFits ?? '' };
    else if (standing === 'installed') state = { text: t.installed, tone: styles.stateThere ?? '' };
    else if (standing === 'none')
      state = { text: t.noVersion({ target: targetOf(instance) }), tone: styles.stateNone ?? '' };
  }
  if (card.kind === 'modpack') state = { text: t.packKind, tone: styles.stateThere ?? '' };
  else if (card.kind === 'datapack' || card.kind === 'world')
    state = { text: t.worldKind, tone: styles.stateThere ?? '' };
  return (
    <li
      ref={rowRef}
      className={[styles.row, drag !== null && styles.rowDraggable].filter(Boolean).join(' ')}
      data-movable={drag !== null || undefined}
      data-drag={drag?.state}
      data-card={card.id}
    >
      {drag !== null && (
        <span
          className={styles.grip}
          title={t.dragHint}
          aria-hidden="true"
          onPointerDown={drag.onGripDown}
        >
          <Icon name="grip" size={16} />
        </span>
      )}
      <ProjectIcon hit={card} className={styles.rowIcon} />
      <div className={styles.rowText}>
        <button type="button" id={titleId} className={styles.rowName} dir="auto" onClick={onOpen}>
          {name}
        </button>
        {note !== null ? (
          <span className={styles.note} dir="auto">
            <Icon name="edit" size={14} />
            {note}
          </span>
        ) : (
          card.author !== null &&
          card.author !== '' && (
            <span className={styles.rowAuthor} dir="auto">
              {card.author}
            </span>
          )
        )}
      </div>
      <span className={styles.rowState}>
        {state !== null && (
          <span className={[styles.state, state.tone].join(' ')}>{state.text}</span>
        )}
      </span>
      <span className={styles.rowAdd}>
        {standing === 'fits' && instance !== null && PUT_IN.has(card.kind) && (
          <button
            type="button"
            className={styles.addButton}
            aria-describedby={titleId}
            onClick={onAdd}
          >
            {t.install}
          </button>
        )}
        {standing === 'none' &&
          instance !== null &&
          ((card.kind !== 'mod' && card.kind !== 'modpack') || instance.loader !== null) && (
            <button
              type="button"
              className={styles.bellButton}
              aria-pressed={waited}
              aria-describedby={titleId}
              title={waited ? t.notifyMeOn : t.notifyMe}
              onClick={onWait}
            >
              <Icon name="bell" size={18} />
              <span className={styles.visuallyHidden}>{t.notifyMe}</span>
            </button>
          )}
      </span>
      <MoreMenu
        label={t.rowMenu({ name })}
        ariaLabel={t.rowMenu({ name })}
        icon={<Icon name="more" size={18} />}
        caret={false}
        current={false}
        buttonClassName={styles.menuButton}
        entries={menu}
      />
    </li>
  );
}

/** A version waited for: what came out of it, and whether it goes in here. */
function WaitRow({
  card,
  wait,
  ready,
  instance,
  onOpen,
  onAdd,
  onStop,
}: {
  card: FavCard;
  wait: FavWait;
  ready: FavReady | undefined;
  instance: InstanceSummary | null;
  onOpen: () => void;
  onAdd: () => void;
  onStop: () => void;
}) {
  const t = strings.mods.favs;
  const titleId = useId();
  const name = card.title || card.slug;
  const target = isolate(targetOfWait(wait));
  const here = waitsHere(wait, instance);
  // A version that fits the installation chosen is out, whatever the last question said.
  const out = here && card.fit !== null ? card.fit.number : ready?.number;
  const state =
    here && card.installed
      ? { text: t.installed, tone: styles.stateThere ?? '' }
      : out !== undefined
        ? { text: t.waitReady({ target, number: isolate(out) }), tone: styles.stateFits ?? '' }
        : { text: t.waitFor({ target }), tone: styles.stateNone ?? '' };
  const installable = here && !card.installed && card.fit !== null && PUT_IN.has(card.kind);
  return (
    <li className={styles.row}>
      <ProjectIcon hit={card} className={styles.rowIcon} />
      <div className={styles.rowText}>
        <button type="button" id={titleId} className={styles.rowName} dir="auto" onClick={onOpen}>
          {name}
        </button>
        {ready !== undefined && !here ? (
          <span className={styles.rowHint}>{t.waitChoose({ target })}</span>
        ) : (
          card.author !== null &&
          card.author !== '' && (
            <span className={styles.rowAuthor} dir="auto">
              {card.author}
            </span>
          )
        )}
      </div>
      <span className={styles.rowState}>
        <span className={[styles.state, state.tone].join(' ')}>{state.text}</span>
      </span>
      <span className={styles.rowAdd}>
        {installable && (
          <button
            type="button"
            className={styles.addButton}
            aria-describedby={titleId}
            onClick={onAdd}
          >
            {t.install}
          </button>
        )}
      </span>
      <button
        type="button"
        className={styles.bellButton}
        aria-pressed="true"
        aria-describedby={titleId}
        title={t.stopWaiting({ target })}
        onClick={onStop}
      >
        <Icon name="bell" size={18} />
        <span className={styles.visuallyHidden}>{t.stopWaiting({ target })}</span>
      </button>
    </li>
  );
}
