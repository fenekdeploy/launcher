import { Loading } from '../../components/Loading';
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from 'react';
import { flushSync } from 'react-dom';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Dialog } from '../../components/Dialog';
import { coveredByDialog } from '../../components/dialogStack';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { LiveStatus } from '../../components/LiveStatus';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { RefreshButton } from '../../components/RefreshButton';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import { Tag } from '../../components/Tag';
import { useFocusBack } from '../../components/useFocusBack';
import a11y from '../../components/a11y.module.css';
import btn from '../../components/Button.module.css';
import type { AppSnapshot, Gallery, InstanceSummary, Screenshot } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { focusLost } from '../../lib/focus';
import { describeIpcError, ipc } from '../../lib/ipc';
import { isolate, numberLocale, strings } from '../../lib/strings';
import { calendarDays, daysAgo, shortWhen } from '../../lib/time';
import { useCommand } from '../../lib/useCommand';
import { InstanceList } from '../instances/InstanceList';
import { gameLabel } from '../instances/loaderLabel';
import { GROUNDS } from '../instances/icons/installIcon';
import { mainActionOf } from '../instances/mainAction';
import { ShareWithFriends } from '../friends/ShareWithFriends';
import { EXAMPLES } from './examples';
import { galleryUrl } from './galleryUrl';
import styles from './Gallery.module.css';
import { onPhone } from '../instances/onPhone';
import { TouchGlyph } from './TouchGlyph';

const t = strings.gallery;

/** Frames in a row of examples or empty places. */
const ROW = 5;

/** A day of one to three shots is as wide as its shots; a busier one takes the row. */
const DAY_WIDTH: Record<number, string | undefined> = {
  1: styles.day1,
  2: styles.day2,
  3: styles.day3,
};

/** The full date and time: what tells two screenshots of one day apart. */
function when(at: string): string {
  return new Date(at).toLocaleString(numberLocale());
}

/** The time of day a shot was taken, its caption among the shots of one day. */
function clock(at: string): string {
  return new Intl.DateTimeFormat(numberLocale(), { hour: 'numeric', minute: '2-digit' }).format(
    new Date(at),
  );
}

/** The local day a shot was taken: what puts it in a group. */
function dayKey(at: string): string {
  const date = new Date(at);
  return `${String(date.getFullYear())}-${String(date.getMonth())}-${String(date.getDate())}`;
}

/** "Today", "Yesterday" or "3 October": a group's name. */
function dayName(at: string, now = Date.now()): string {
  const moment = Date.parse(at);
  if (calendarDays(moment, now) <= 1) {
    const day = daysAgo(moment, now);
    return day.charAt(0).toLocaleUpperCase(numberLocale()) + day.slice(1);
  }
  const date = new Date(moment);
  return new Intl.DateTimeFormat(numberLocale(), {
    ...(date.getFullYear() === new Date(now).getFullYear() ? {} : { year: 'numeric' as const }),
    month: 'long',
    day: 'numeric',
  }).format(date);
}

/** Shots of one installation by day, newest first, as the list gives them. */
function byDay(shots: Screenshot[]): { key: string; shots: Screenshot[] }[] {
  const days: { key: string; shots: Screenshot[] }[] = [];
  for (const shot of shots) {
    const key = dayKey(shot.takenAt);
    const last = days.at(-1);
    if (last?.key === key) last.shots.push(shot);
    else days.push({ key, shots: [shot] });
  }
  return days;
}

/** "Survival, Minecraft 1.21.1": the viewer's title. */
const groupName = (instance: InstanceSummary) =>
  t.group({ name: isolate(instance.displayName), game: isolate(gameLabel(instance)) });

interface Shown {
  instanceId: string;
  file: string;
}

/** Arrow keys typed into a field elsewhere (the Ctrl K palette) move its caret, not the shots. */
function typing(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || target.closest('input, textarea, select') !== null)
  );
}

interface ViewerProps {
  instance: InstanceSummary;
  shots: Screenshot[];
  index: number;
  /** The question about deleting is asked at once (the trash button beside the picture). */
  asking: boolean;
  /** What the last delete did, said in the viewer while it stays open. */
  message: string | null;
  /** What takes the focus back on closing: the thumbnail of the shot shown last. */
  returnFocus: RefObject<HTMLElement | null>;
  /** A delete goes (the gallery's, so it outlives the viewer). */
  deleting: boolean;
  deleteError: string | null;
  onMove: (index: number) => void;
  onClose: () => void;
  /** Deletes the shot; the gallery then shows the next one. */
  onDelete: (shot: Screenshot) => Promise<unknown>;
  /** The shot whose friends window opens at once: the game's [To a friend] asked for it. */
  friendFor?: string | undefined;
}

/** One screenshot at full size over the page, with a strip of the installation's others. */
function Viewer({
  instance,
  shots,
  index,
  asking,
  message,
  returnFocus,
  deleting,
  deleteError,
  onMove,
  onClose,
  onDelete,
  friendFor,
}: ViewerProps) {
  const shot = shots[index];
  const closeRef = useRef<HTMLButtonElement>(null);
  const deleteRef = useRef<HTMLButtonElement>(null);
  const figureRef = useRef<HTMLElement>(null);
  const stripRef = useRef<HTMLUListElement>(null);
  const [confirming, setConfirming] = useState(asking);
  // «Copied», said in the viewer's status line while the button says it.
  const [copiedNote, setCopiedNote] = useState<string | null>(null);
  const open = useCommand((requestId: string, id: string, file: string, reveal: boolean) =>
    ipc.openScreenshot(id, file, reveal, requestId),
  );
  // The question closes after its answer or Cancel: the focus it had goes back to Delete
  // at once, before the dialog would take it to its first control.
  const closeQuestion = () => {
    const at = document.activeElement;
    const had = focusLost() || at?.closest('[role="alertdialog"]') != null;
    flushSync(() => {
      setConfirming(false);
    });
    if (had) (deleteRef.current ?? closeRef.current)?.focus();
  };
  const count = shots.length;
  // While a delete goes, the viewer stays on its shot: what follows it is shown next.
  const go = (next: number) => {
    if (deleting || next < 0 || next >= count || next === index) return;
    setConfirming(false);
    // What the other shot's buttons did is not this one's (reset only clears what ended).
    if (!open.pending) open.reset();
    onMove(next);
  };
  const step = (delta: number) => {
    go(index + delta);
  };
  const stepRef = useRef(step);
  useLayoutEffect(() => {
    stepRef.current = step;
  });
  // The arrow keys work wherever the focus is in the viewer (after a delete the focused
  // button is gone); Escape is the dialog's.
  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
      // A dialog over the viewer (a download question) or a field takes them.
      if (event.defaultPrevented || coveredByDialog(figureRef.current) || typing(event.target)) {
        return;
      }
      event.preventDefault();
      // The next shot is to the right, or to the left right to left.
      const rtl = document.documentElement.dir === 'rtl';
      stepRef.current((event.key === 'ArrowRight') !== rtl ? 1 : -1);
    };
    window.addEventListener('keydown', listener);
    return () => {
      window.removeEventListener('keydown', listener);
    };
  }, []);
  // The strip keeps the shot shown in sight.
  useEffect(() => {
    const current = stripRef.current?.querySelector<HTMLElement>('[aria-current="true"]');
    // jsdom has no scrollIntoView.
    if (current != null && typeof current.scrollIntoView === 'function') {
      current.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
  }, [index]);
  if (shot === undefined) return null;
  const error = open.error ?? deleteError;
  const first = index === 0;
  const last = index === count - 1;

  return (
    <Dialog
      title={groupName(instance)}
      onClose={onClose}
      full
      initialFocus={asking ? 'dialog' : closeRef}
      returnFocus={returnFocus}
    >
      <div className={styles.viewerHead}>
        <p className={styles.meta}>
          {t.details({ date: isolate(when(shot.takenAt)), size: isolate(formatBytes(shot.bytes)) })}
          {shot.width !== null &&
            shot.height !== null &&
            ` · ${isolate(t.dimensions({ width: shot.width, height: shot.height }))}`}
        </p>
        <span className={styles.position}>{t.position({ index: index + 1, count })}</span>
      </div>
      <figure
        ref={figureRef}
        className={[styles.figure, confirming && styles.asking].filter(Boolean).join(' ')}
        data-pad-pages
      >
        <img
          className={styles.full}
          src={galleryUrl('full', instance.id, shot)}
          alt={t.open({ date: when(shot.takenAt) })}
        />
        {/* At the ends they stay focusable: pressed to the end, a button keeps the focus. */}
        <button
          type="button"
          className={[styles.turn, styles.turnBack].join(' ')}
          aria-label={t.previous}
          aria-disabled={first || deleting || undefined}
          onClick={() => {
            step(-1);
          }}
        >
          <Icon name="prev" size={20} mirror />
        </button>
        <button
          type="button"
          className={[styles.turn, styles.turnOn].join(' ')}
          aria-label={t.next}
          aria-disabled={last || deleting || undefined}
          onClick={() => {
            step(1);
          }}
        >
          <Icon name="next" size={20} mirror />
        </button>
      </figure>
      {count > 1 && (
        <ul ref={stripRef} className={styles.strip} aria-label={t.all}>
          {shots.map((one, at) => (
            <li key={one.file}>
              <button
                type="button"
                className={styles.stripShot}
                aria-current={at === index ? 'true' : undefined}
                aria-label={t.open({ date: when(one.takenAt) })}
                onClick={() => {
                  go(at);
                }}
              >
                <img src={galleryUrl('thumb', instance.id, one)} alt="" loading="lazy" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {confirming && (
        <Confirm
          label={shot.file}
          text={t.confirmDelete}
          action={t.delete}
          cancel={t.cancel}
          pending={deleting}
          onYes={() => {
            if (deleting) return;
            if (!open.pending) open.reset();
            void onDelete(shot).then(closeQuestion);
          }}
          onNo={closeQuestion}
        />
      )}
      <footer className={styles.viewerActions}>
        <div className={styles.actions}>
          <CopyShot instanceId={instance.id} file={shot.file} keys onCopied={setCopiedNote} />
          {onPhone() && (
            <PhoneShot
              key={`phone-${shot.file}`}
              instanceId={instance.id}
              file={shot.file}
              onSaid={setCopiedNote}
            />
          )}
          <ShotToFriend
            key={shot.file}
            instanceId={instance.id}
            shot={shot}
            startOpen={friendFor === shot.file}
          />
          {/* A phone has no folder to show or other viewer to hand the file to: its
              Gallery and share sheet take the shot instead (PhoneShot). */}
          {!onPhone() && (
            <>
              <Button
                size="small"
                aria-disabled={open.pending || undefined}
                onClick={() => {
                  if (!open.pending) void open.run(instance.id, shot.file, false);
                }}
              >
                <Icon name="link" size={18} />
                {t.openFile}
              </Button>
              <Button
                size="small"
                aria-disabled={open.pending || undefined}
                onClick={() => {
                  if (!open.pending) void open.run(instance.id, shot.file, true);
                }}
              >
                <Icon name="folder" size={18} />
                {t.reveal}
              </Button>
            </>
          )}
        </div>
        <div className={styles.actions}>
          <bdi dir="ltr" className={styles.file}>
            {shot.file}
          </bdi>
          {!confirming && (
            <Button
              ref={deleteRef}
              size="small"
              variant="danger"
              onClick={() => {
                setConfirming(true);
              }}
            >
              <Icon name="trash" size={18} />
              {t.delete}
            </Button>
          )}
          <Button ref={closeRef} size="small" onClick={onClose}>
            {t.close}
          </Button>
        </div>
      </footer>
      <LiveStatus>{copiedNote ?? message}</LiveStatus>
    </Dialog>
  );
}

/**
 * "To a friend" ("Screenshot to a friend", variant A): the friends window, sending the screenshot
 * through the core into the chat picked. It has no page on the site: the picture is
 * kept by this launcher alone until the friend's has it.
 */
function ShotToFriend({
  instanceId,
  shot,
  startOpen,
}: {
  instanceId: string;
  shot: Screenshot;
  startOpen: boolean;
}) {
  return (
    <ShareWithFriends
      labelled
      startOpen={startOpen}
      className={[btn.button, btn.secondary, btn.small].join(' ')}
      share={{
        send: (room) => ipc.shotSend(room, instanceId, shot.file),
        url: null,
        name: shot.file,
        detail: formatBytes(shot.bytes),
        detailLtr: false,
        icon: (
          <img className={styles.shareThumb} src={galleryUrl('thumb', instanceId, shot)} alt="" />
        ),
        words: strings.friends.shot.share,
      }}
    />
  );
}

/** F2, F1 and F5: what makes a screenshot, and what makes a good one. */
function Keys() {
  // A phone: the game's own touch buttons in place of the keys.
  const phone = onPhone();
  const keys = [
    {
      key: 'F2',
      glyph: 'screenshot' as const,
      name: t.keys.shot,
      hint: phone ? t.phone.shotHint : t.keys.shotHint,
    },
    {
      key: 'F1',
      glyph: 'hide-hud' as const,
      name: t.keys.hide,
      hint: phone ? t.phone.hideHint : t.keys.hideHint,
    },
    {
      key: 'F5',
      glyph: 'view' as const,
      name: t.keys.camera,
      hint: phone ? t.phone.cameraHint : t.keys.cameraHint,
    },
  ];
  return (
    <Panel title={t.keys.title} level={3}>
      <ul className={styles.keys}>
        {keys.map((one) => (
          <li key={one.key} className={styles.keyRow}>
            {phone ? (
              <span className={[styles.keycap, styles.glyphKey].join(' ')} aria-hidden="true">
                <TouchGlyph name={one.glyph} />
              </span>
            ) : (
              <kbd className={styles.keycap}>{one.key}</kbd>
            )}
            <span className={styles.keyText}>
              <span className={styles.keyName}>{one.name}</span>
              <span className={styles.keyHint}>{one.hint}</span>
            </span>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

/** The example shots over the page, one at a time with a strip of the others: what a
 * player's own shots will open into. */
function ExampleViewer({
  index,
  returnFocus,
  onMove,
  onClose,
}: {
  index: number;
  returnFocus: RefObject<HTMLElement | null>;
  onMove: (index: number) => void;
  onClose: () => void;
}) {
  const closeRef = useRef<HTMLButtonElement>(null);
  const figureRef = useRef<HTMLElement>(null);
  const count = EXAMPLES.length;
  const go = (next: number) => {
    if (next >= 0 && next < count) onMove(next);
  };
  const stepRef = useRef((delta: number) => {
    go(index + delta);
  });
  useLayoutEffect(() => {
    stepRef.current = (delta: number) => {
      go(index + delta);
    };
  });
  // The arrow keys turn the examples, as in the shots' own viewer.
  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
      if (event.defaultPrevented || coveredByDialog(figureRef.current) || typing(event.target)) {
        return;
      }
      event.preventDefault();
      const rtl = document.documentElement.dir === 'rtl';
      stepRef.current((event.key === 'ArrowRight') !== rtl ? 1 : -1);
    };
    window.addEventListener('keydown', listener);
    return () => {
      window.removeEventListener('keydown', listener);
    };
  }, []);
  const src = EXAMPLES[index];
  if (src === undefined) return null;
  const label = (at: number) => t.openExample({ index: at + 1, count });
  return (
    <Dialog
      title={t.examples}
      onClose={onClose}
      full
      initialFocus={closeRef}
      returnFocus={returnFocus}
    >
      <div className={styles.viewerHead}>
        <p className={styles.meta}>{t.credit}</p>
        <span className={styles.position}>{t.position({ index: index + 1, count })}</span>
      </div>
      <figure ref={figureRef} className={styles.figure} data-pad-pages>
        <img className={styles.full} src={src} alt={`${t.example} ${String(index + 1)}`} />
        <span className={styles.badge}>{t.example}</span>
        <button
          type="button"
          className={[styles.turn, styles.turnBack].join(' ')}
          aria-label={t.previous}
          aria-disabled={index === 0 || undefined}
          onClick={() => {
            go(index - 1);
          }}
        >
          <Icon name="prev" size={20} mirror />
        </button>
        <button
          type="button"
          className={[styles.turn, styles.turnOn].join(' ')}
          aria-label={t.next}
          aria-disabled={index === count - 1 || undefined}
          onClick={() => {
            go(index + 1);
          }}
        >
          <Icon name="next" size={20} mirror />
        </button>
      </figure>
      <ul className={styles.strip} aria-label={t.examples}>
        {EXAMPLES.map((one, at) => (
          <li key={one}>
            <button
              type="button"
              className={styles.stripShot}
              aria-current={at === index ? 'true' : undefined}
              aria-label={label(at)}
              onClick={() => {
                go(at);
              }}
            >
              <img src={one} alt="" loading="lazy" />
            </button>
          </li>
        ))}
      </ul>
      <footer className={styles.viewerActions}>
        <span />
        <Button ref={closeRef} size="small" onClick={onClose}>
          {t.close}
        </Button>
      </footer>
    </Dialog>
  );
}

/** Real shots marked as examples, with their credit: what an empty screen will hold. Each
 * opens big, as a player's own shot would. */
function Examples({ headingLevel, note }: { headingLevel: 3 | 4; note?: string }) {
  const headingId = useId();
  const Heading = headingLevel === 3 ? 'h3' : 'h4';
  const [shown, setShown] = useState<number | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  return (
    <section className={styles.examples} aria-labelledby={headingId}>
      <div className={styles.rowHead}>
        <Heading id={headingId} className={styles.subTitle}>
          {t.examples}
        </Heading>
        {note !== undefined && <span className={styles.hint}>{note}</span>}
      </div>
      <ul className={styles.row}>
        {EXAMPLES.slice(0, ROW).map((src, at) => (
          <li key={src} className={styles.shot}>
            <button
              type="button"
              className={styles.thumb}
              aria-label={t.openExample({ index: at + 1, count: EXAMPLES.length })}
              onClick={(event) => {
                opener.current = event.currentTarget;
                setShown(at);
              }}
            >
              <img src={src} alt="" loading="lazy" draggable={false} />
              <span className={styles.badge} aria-hidden="true">
                {t.example}
              </span>
            </button>
          </li>
        ))}
      </ul>
      <p className={styles.credit}>{t.credit}</p>
      {shown !== null && (
        <ExampleViewer
          index={shown}
          returnFocus={opener}
          onMove={setShown}
          onClose={() => {
            setShown(null);
          }}
        />
      )}
    </section>
  );
}

/** What the screen shows while there is no installation: how shots come, and the way to the
 * first installation. */
function StartCard({
  onCreate,
  onBringIn,
  writable,
}: {
  onCreate: (() => void) | undefined;
  onBringIn: (() => void) | undefined;
  writable: boolean;
}) {
  const titleId = useId();
  const steps = [
    { key: 'create', title: t.start.create, hint: t.start.createHint },
    { key: 'press', title: onPhone() ? t.phone.pressShot : t.start.press, hint: t.start.pressHint },
    { key: 'look', title: t.start.look, hint: t.start.lookHint },
  ];
  return (
    <section className={styles.startCard} aria-labelledby={titleId}>
      <div className={styles.startHead}>
        <InstanceTile id="" size={56} look={{ kind: 'art', key: 'book', ground: GROUNDS[2] }} />
        <div className={styles.startText}>
          <h3 id={titleId} className={styles.startTitle}>
            {t.start.title}
          </h3>
          <p className={styles.hint}>{t.start.text}</p>
        </div>
      </div>
      <ol className={styles.steps} aria-label={t.start.steps}>
        {steps.map((step, index) => (
          <li key={step.key} className={styles.step}>
            <span className={styles.stepNumber} aria-hidden="true">
              {(index + 1).toLocaleString(numberLocale())}
            </span>
            <span className={styles.keyText}>
              <span className={styles.keyName}>{step.title}</span>
              <span className={styles.keyHint}>{step.hint}</span>
            </span>
          </li>
        ))}
      </ol>
      {(onCreate !== undefined || onBringIn !== undefined) && (
        <div className={styles.startActions}>
          {onCreate !== undefined && (
            <Button variant="primary" onClick={onCreate}>
              <Icon name="plus" size={18} />
              {strings.instances.create}
            </Button>
          )}
          {onBringIn !== undefined && (
            <Button disabled={!writable} onClick={onBringIn}>
              <Icon name="import" size={18} className={styles.mirror} />
              {strings.mods.bringIn.button}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}

interface GalleryViewProps {
  snapshot: AppSnapshot;
  /** The installation shown first (from its page in Installations); the chosen one otherwise. */
  initialInstance?: string | null | undefined;
  /** A shot of that installation to open in the viewer at once (from the feed). */
  initialShot?: string | undefined;
  /** With that shot's friends window open: the game's [To a friend] asked for it. */
  initialFriend?: boolean | undefined;
  /** The new-installation page, offered while there is no installation. */
  onCreate?: (() => void) | undefined;
  /** Bringing an installation in from another launcher. */
  onBringIn?: (() => void) | undefined;
  /** The installation on its own page in Installations. */
  onOpenInstallation?: ((id: string) => void) | undefined;
  /** Its main action in the launch bar: Play, or what it needs first. */
  onPlay?: ((id: string) => void) | undefined;
}

/**
 * Screenshots of every installation, laid out like Installations (variant 1
 * of the Screenshots board): the installations with their last shot on the inline-start
 * side, the chosen one's card beside them with its newest shot and all of them by day. A
 * viewer shows one at full size; an installation without shots says how to take them.
 */
export function GalleryView({
  snapshot,
  initialInstance,
  initialShot,
  initialFriend = false,
  onCreate,
  onBringIn,
  onOpenInstallation,
  onPlay,
}: GalleryViewProps) {
  const installationsId = useId();
  const nameId = useId();
  const allId = useId();
  const latestId = useId();
  const othersId = useId();
  const firstId = useId();
  const [gallery, setGallery] = useState<Gallery | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  // Refresh was pressed and its answer has not come.
  const [chosen, setChosen] = useState(initialInstance ?? snapshot.settings.selectedInstanceId);
  const [arrange, setArrange] = useState<'days' | 'grid'>('days');
  // The shot shown last, kept after the viewer closes: its thumbnail takes the focus back.
  const [selected, setSelected] = useState<Shown | null>(
    initialInstance != null && initialShot !== undefined
      ? { instanceId: initialInstance, file: initialShot }
      : null,
  );
  const [viewing, setViewing] = useState(initialInstance != null && initialShot !== undefined);
  // The viewer opened from the trash button: it asks at once.
  const [asking, setAsking] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  // Counts reloads after a delete: the focus on a thumbnail that went is handed on.
  const [landed, setLanded] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const lastThumb = useRef<HTMLButtonElement>(null);
  // The viewer gives the focus back to the shot shown last, or to the title when it
  // closed with the last one deleted.
  const returnFocus = useMemo<RefObject<HTMLElement | null>>(
    () => ({
      get current() {
        return lastThumb.current ?? heading.current;
      },
    }),
    [],
  );
  // Only the newest answer counts: an older one may arrive after it.
  const asked = useRef(0);
  const remove = useCommand((requestId: string, id: string, file: string) =>
    ipc.deleteScreenshot(id, file, requestId),
  );
  const folder = useCommand((requestId: string, id: string) =>
    ipc.openInstanceFolder(id, requestId, 'screenshots'),
  );

  const reload = useCallback(() => {
    const ask = ++asked.current;
    return ipc
      .listScreenshots()
      .then((found) => {
        if (ask !== asked.current) return;
        setGallery(found);
        setLoadError(null);
      })
      .catch((error: unknown) => {
        if (ask === asked.current) setLoadError(describeIpcError(error));
      });
  }, []);
  useEffect(() => {
    void reload();
  }, [reload]);
  // Reload when a game session or another operation ends: it may have added shots.
  const activeId = snapshot.activeOperation?.operationId ?? null;
  const wasActive = useRef(activeId);
  useEffect(() => {
    const was = wasActive.current;
    wasActive.current = activeId;
    if (was !== null && activeId === null) void reload();
  }, [activeId, reload]);
  useFocusBack(landed, lastThumb, heading);

  const instances = snapshot.instances;
  const instance = instances.find((i) => i.id === chosen) ?? instances[0];
  const shotsOf = (id: string) =>
    gallery?.installations.find((group) => group.instanceId === id)?.screenshots ?? [];
  const shots = instance === undefined ? [] : shotsOf(instance.id);
  const index =
    selected === null || selected.instanceId !== instance?.id
      ? -1
      : shots.findIndex((shot) => shot.file === selected.file);
  const open = viewing && index >= 0;
  const bytes = (list: Screenshot[]) => list.reduce((total, shot) => total + shot.bytes, 0);
  const total = (gallery?.installations ?? []).reduce(
    (sum, group) =>
      sum + (instances.some((i) => i.id === group.instanceId) ? group.screenshots.length : 0),
    0,
  );
  // What the delete finds when it ends: the viewer may have moved, closed or opened again.
  const now = useRef({ shots, selected });
  useLayoutEffect(() => {
    now.current = { shots, selected };
  });
  const deleteShot = async (id: string, shot: Screenshot) => {
    // Emptied first, so the same words are read out again.
    setMessage(null);
    const done = await remove.run(id, shot.file);
    if (done === undefined) return;
    const { shots: shown, selected: current } = now.current;
    // The viewer moves on only from the shot deleted: to the next, or the previous after
    // the last; with the last one it closes.
    if (current !== null && current.instanceId === id && current.file === shot.file) {
      const at = shown.findIndex((one) => one.file === shot.file);
      const next = shown[at + 1] ?? shown[at - 1];
      setSelected(next === undefined ? null : { instanceId: id, file: next.file });
      if (next === undefined) setViewing(false);
    }
    setMessage(t.deleted);
    void reload().then(() => {
      setLanded((n) => n + 1);
    });
  };
  const view = (id: string, file: string, ask = false) => {
    setMessage(null);
    if (!remove.pending) remove.reset();
    setSelected({ instanceId: id, file });
    setAsking(ask);
    setViewing(true);
  };
  const choose = (id: string) => {
    setChosen(id);
    setViewing(false);
    if (!folder.pending) folder.reset();
  };

  /** A row of the installations: how many shots and the last one. */
  const describe = (one: InstanceSummary) => {
    if (gallery === null) {
      return { meta: <bdi>{gameLabel(one)}</bdi>, tone: 'neutral' as const, state: '…' };
    }
    const mine = shotsOf(one.id);
    const newest = mine[0];
    if (newest === undefined) {
      return {
        meta: onPhone() ? t.phone.pressShot : t.pressF2,
        tone: 'neutral' as const,
        state: t.noShots,
      };
    }
    return {
      meta: t.summary({ count: mine.length, size: isolate(formatBytes(bytes(mine))) }),
      tone:
        calendarDays(Date.parse(newest.takenAt)) === 0
          ? ('success' as const)
          : ('neutral' as const),
      state: shortWhen(newest.takenAt, { capital: true }),
    };
  };

  const thumb = (shot: Screenshot, caption: string) => (
    <li key={shot.file} className={styles.shot}>
      <button
        ref={
          selected?.instanceId === instance?.id && selected?.file === shot.file
            ? lastThumb
            : undefined
        }
        type="button"
        className={styles.thumb}
        aria-label={t.open({ date: when(shot.takenAt) })}
        onClick={() => {
          if (instance !== undefined) view(instance.id, shot.file);
        }}
      >
        <img src={galleryUrl('thumb', instance?.id ?? '', shot)} alt="" loading="lazy" />
        <span className={styles.badge} aria-hidden="true">
          {caption}
        </span>
      </button>
    </li>
  );

  // The newest shots of the other installations, for a card that has none yet.
  const others = (gallery?.installations ?? [])
    .flatMap((group) => {
      const owner = instances.find((i) => i.id === group.instanceId);
      return owner === undefined || owner.id === instance?.id
        ? []
        : group.screenshots.map((shot) => ({ owner, shot }));
    })
    .sort((a, b) => Date.parse(b.shot.takenAt) - Date.parse(a.shot.takenAt))
    .slice(0, ROW);
  const most = (gallery?.installations ?? [])
    .flatMap((group) => {
      const owner = instances.find((i) => i.id === group.instanceId);
      return owner === undefined || owner.id === instance?.id
        ? []
        : [{ owner, count: group.screenshots.length }];
    })
    .sort((a, b) => b.count - a.count)[0];
  const action = instance === undefined ? null : mainActionOf(instance, snapshot);
  const newest = shots[0];

  return (
    <Screen
      title={t.title}
      headingRef={heading}
      aside={
        gallery !== null &&
        total > 0 && (
          <span className={styles.total}>
            <span aria-hidden="true">{total.toLocaleString(numberLocale())}</span>
            <span className={a11y.visuallyHidden}>{t.count({ count: total })}</span>
          </span>
        )
      }
      actions={
        <span className={styles.headActions}>
          {gallery !== null && gallery.totalBytes > 0 && (
            <span className={styles.storage}>
              <Icon name="db" size={16} />
              {t.storage({ size: isolate(formatBytes(gallery.totalBytes)) })}
            </span>
          )}
          <RefreshButton
            size="small"
            variant="ghost"
            label={t.refresh}
            iconOnly={onPhone()}
            onRefresh={reload}
          />
        </span>
      }
    >
      {loadError !== null && <Notice tone="danger">{loadError}</Notice>}
      {remove.error !== null && !open && <Notice tone="danger">{remove.error}</Notice>}
      {/* What a delete did, here once the viewer is closed. */}
      <LiveStatus>{open ? null : message}</LiveStatus>
      <div className={styles.screenBody}>
        {instance === undefined ? (
          <>
            <div className={styles.start}>
              <StartCard
                onCreate={onCreate}
                onBringIn={onBringIn}
                writable={snapshot.settings.writable}
              />
              <Keys />
            </div>
            <Examples headingLevel={3} note={t.start.broughtIn} />
          </>
        ) : (
          <div className={styles.layout}>
            <div className={styles.listColumn}>
              <h3 id={installationsId} className={a11y.visuallyHidden}>
                {t.installations}
              </h3>
              <InstanceList
                instances={instances}
                selectedId={instance.id}
                shelf={snapshot.settings}
                labelledBy={installationsId}
                disabled={false}
                describe={describe}
                onSelect={choose}
              />
              <Keys />
            </div>
            <section className={styles.card} aria-labelledby={nameId}>
              <div className={styles.cardHead}>
                <InstanceTile id={instance.id} size={56} />
                <div className={styles.cardText}>
                  <div className={styles.cardTitleRow}>
                    <h3 id={nameId} className={styles.cardTitle}>
                      {instance.displayName}
                    </h3>
                    {gallery !== null &&
                      (shots.length > 0 ? (
                        <Tag tone="success">{t.count({ count: shots.length })}</Tag>
                      ) : (
                        <Tag tone="neutral">{t.noShots}</Tag>
                      ))}
                  </div>
                  <p className={styles.cardLine}>
                    <bdi>{gameLabel(instance)}</bdi>
                    {newest !== undefined && (
                      <>
                        {' · '}
                        {t.lastLine({ date: isolate(shortWhen(newest.takenAt)) })}
                        {' · '}
                        {isolate(formatBytes(bytes(shots)))}
                      </>
                    )}
                  </p>
                </div>
                <div className={styles.cardActions}>
                  <Button
                    size="small"
                    aria-disabled={folder.pending || undefined}
                    onClick={() => {
                      if (!folder.pending) void folder.run(instance.id);
                    }}
                  >
                    <Icon name="folder" size={18} />
                    {t.folder}
                  </Button>
                  {onOpenInstallation !== undefined && (
                    <Button
                      size="small"
                      onClick={() => {
                        onOpenInstallation(instance.id);
                      }}
                    >
                      <Icon name="layers" size={18} />
                      {t.toInstallation}
                    </Button>
                  )}
                </div>
              </div>
              {folder.error !== null && <Notice tone="danger">{folder.error}</Notice>}
              {gallery === null && loadError === null && <Loading label={t.loading} />}
              {newest !== undefined && (
                <section className={styles.latest} aria-labelledby={latestId}>
                  {/* The keyboard opens it with Open; the picture is the mouse's way. */}
                  <button
                    type="button"
                    className={styles.hero}
                    tabIndex={-1}
                    aria-hidden="true"
                    onClick={() => {
                      view(instance.id, newest.file);
                    }}
                  >
                    <img src={galleryUrl('thumb', instance.id, newest)} alt="" />
                  </button>
                  <div className={styles.latestText}>
                    <h4 id={latestId} className={styles.latestTitle}>
                      {t.latest}
                    </h4>
                    <p className={styles.latestWhen}>
                      {shortWhen(newest.takenAt, { time: 'always', capital: true })}
                    </p>
                    <p className={styles.hint}>
                      {newest.width !== null && newest.height !== null && (
                        <>
                          {isolate(t.dimensions({ width: newest.width, height: newest.height }))}
                          {' · '}
                        </>
                      )}
                      {isolate(formatBytes(newest.bytes))}
                    </p>
                    <p className={styles.hint}>
                      <bdi dir="ltr">{newest.file}</bdi>
                    </p>
                    <div className={styles.latestActions}>
                      <Button
                        size="small"
                        onClick={() => {
                          view(instance.id, newest.file);
                        }}
                      >
                        <Icon name="image" size={18} />
                        {t.openHere}
                      </Button>
                      <CopyShot instanceId={instance.id} file={newest.file} />
                      <LatestOpen instanceId={instance.id} file={newest.file} />
                      <Button
                        size="small"
                        variant="ghost"
                        aria-label={t.delete}
                        onClick={() => {
                          view(instance.id, newest.file, true);
                        }}
                      >
                        <Icon name="trash" size={18} />
                      </Button>
                    </div>
                  </div>
                </section>
              )}
              {gallery !== null && shots.length === 0 && (
                <>
                  <section className={styles.firstNote} aria-labelledby={firstId}>
                    {onPhone() ? (
                      <span
                        className={[styles.keycap, styles.bigKey, styles.glyphKey].join(' ')}
                        aria-hidden="true"
                      >
                        <TouchGlyph name="screenshot" size={36} />
                      </span>
                    ) : (
                      <kbd className={[styles.keycap, styles.bigKey].join(' ')} aria-hidden="true">
                        F2
                      </kbd>
                    )}
                    <div className={styles.startText}>
                      <span className={styles.titleTip}>
                        <h4 id={firstId} className={styles.subTitle}>
                          {t.first.title}
                        </h4>
                        <HelpTip label={t.first.title}>
                          {onPhone() ? t.phone.firstText : t.first.text}
                        </HelpTip>
                      </span>
                    </div>
                    {onPlay !== undefined && action !== null && (
                      <Button
                        variant="primary"
                        disabled={!action.enabled}
                        onClick={() => {
                          onPlay(instance.id);
                        }}
                      >
                        <Icon name="play" size={18} />
                        {action.label}
                      </Button>
                    )}
                  </section>
                  {others.length > 0 ? (
                    <section className={styles.part2} aria-labelledby={othersId}>
                      <div className={styles.rowHead}>
                        <h4 id={othersId} className={styles.subTitle}>
                          {t.first.others}
                        </h4>
                        {most !== undefined && (
                          <button
                            type="button"
                            className={styles.link}
                            onClick={() => {
                              choose(most.owner.id);
                            }}
                          >
                            {t.first.most({
                              name: isolate(most.owner.displayName),
                              count: most.count,
                            })}
                          </button>
                        )}
                      </div>
                      <ul className={styles.row}>
                        {others.map(({ owner, shot }) => (
                          <li key={`${owner.id}/${shot.file}`} className={styles.shot}>
                            <button
                              type="button"
                              className={styles.thumb}
                              aria-label={t.first.otherOpen({
                                name: owner.displayName,
                                date: when(shot.takenAt),
                              })}
                              onClick={() => {
                                choose(owner.id);
                                view(owner.id, shot.file);
                              }}
                            >
                              <img
                                src={galleryUrl('thumb', owner.id, shot)}
                                alt=""
                                loading="lazy"
                              />
                              <span className={styles.badge} aria-hidden="true">
                                {owner.displayName}
                              </span>
                            </button>
                          </li>
                        ))}
                      </ul>
                    </section>
                  ) : (
                    <div className={styles.part2}>
                      <Examples headingLevel={4} />
                    </div>
                  )}
                </>
              )}
              {shots.length > 0 && (
                <section className={styles.part2} aria-labelledby={allId}>
                  <div className={styles.rowHead}>
                    <h4 id={allId} className={styles.subTitle}>
                      {t.all}
                    </h4>
                    <Segmented
                      label={t.arrange}
                      compact
                      options={[
                        { value: 'days', label: t.byDays },
                        { value: 'grid', label: t.asGrid },
                      ]}
                      value={arrange}
                      onChange={setArrange}
                    />
                  </div>
                  {arrange === 'grid' ? (
                    <ul className={styles.grid} aria-labelledby={allId}>
                      {shots.map((shot) => thumb(shot, shortWhen(shot.takenAt, { capital: true })))}
                    </ul>
                  ) : (
                    // Days of a few shots sit side by side; a busy day takes the whole row.
                    <div className={styles.days}>
                      {byDay(shots).map((day) => {
                        const name = t.day({
                          day: dayName(day.shots[0]?.takenAt ?? ''),
                          count: day.shots.length,
                        });
                        return (
                          <div
                            key={day.key}
                            className={[styles.day, DAY_WIDTH[day.shots.length] ?? styles.dayWide]
                              .filter(Boolean)
                              .join(' ')}
                          >
                            <h5 className={styles.dayTitle}>{name}</h5>
                            <ul className={styles.grid} aria-label={name}>
                              {day.shots.map((shot) => thumb(shot, clock(shot.takenAt)))}
                            </ul>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </section>
              )}
            </section>
          </div>
        )}
      </div>
      {open && instance !== undefined && (
        <Viewer
          key={asking ? 'asking' : 'shown'}
          instance={instance}
          shots={shots}
          index={index}
          asking={asking}
          message={message}
          returnFocus={returnFocus}
          deleting={remove.pending}
          deleteError={remove.error}
          onMove={(next) => {
            setMessage(null);
            if (!remove.pending) remove.reset();
            const shot = shots[next];
            if (shot !== undefined) setSelected({ instanceId: instance.id, file: shot.file });
          }}
          onClose={() => {
            // Said in the viewer already: the page does not say it again.
            setMessage(null);
            setAsking(false);
            setViewing(false);
          }}
          onDelete={(shot) => deleteShot(instance.id, shot)}
          friendFor={initialFriend && instance.id === initialInstance ? initialShot : undefined}
        />
      )}
    </Screen>
  );
}

/** Opens the newest shot in the system's image viewer. */
function LatestOpen({ instanceId, file }: { instanceId: string; file: string }) {
  const open = useCommand((requestId: string, id: string, name: string) =>
    ipc.openScreenshot(id, name, false, requestId),
  );
  return (
    <>
      <Button
        size="small"
        aria-disabled={open.pending || undefined}
        onClick={() => {
          if (!open.pending) void open.run(instanceId, file);
        }}
      >
        <Icon name="link" size={18} />
        {t.inViewer}
      </Button>
      {open.error !== null && <Notice tone="danger">{open.error}</Notice>}
    </>
  );
}

/**
 * A phone's own ways out for a shot: into the phone's Gallery (Pictures/<the
 * launcher>, Android 10 and newer; the share sheet on 8 and 9) and the share sheet.
 */
function PhoneShot({
  instanceId,
  file,
  onSaid,
}: {
  instanceId: string;
  file: string;
  /** Says «Saved to Gallery» in the viewer's status line. */
  onSaid: (said: string | null) => void;
}) {
  const p = strings.phoneFiles;
  const gallery = useCommand((requestId: string, id: string, name: string) =>
    ipc.screenshotToGallery(id, name, requestId),
  );
  const share = useCommand((requestId: string, id: string, name: string) =>
    ipc.shareScreenshot(id, name, requestId),
  );
  const [inGallery, setInGallery] = useState(false);
  const busy = gallery.pending || share.pending;
  const error = gallery.error ?? share.error;
  return (
    <>
      <Button
        size="small"
        aria-disabled={busy || undefined}
        onClick={() => {
          if (busy) return;
          void gallery.run(instanceId, file).then((went) => {
            if (went === true) {
              setInGallery(true);
              onSaid(p.inGallery);
            }
          });
        }}
      >
        <Icon name={inGallery ? 'check' : 'image'} size={18} />
        {inGallery ? p.inGallery : p.toGallery}
      </Button>
      <Button
        size="small"
        aria-disabled={busy || undefined}
        onClick={() => {
          if (!busy) void share.run(instanceId, file);
        }}
      >
        <Icon name="share" size={18} />
        {p.share}
      </Button>
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </>
  );
}

/** How long the button says «Copied». */
const COPIED_MS = 2000;

/**
 * Puts a shot on the clipboard (the core decodes the file and writes it; nothing reads
 * the clipboard back). With `keys`, Ctrl+C (⌘C) copies it too while nothing is selected
 * or typed in.
 */
function CopyShot({
  instanceId,
  file,
  keys = false,
  onCopied,
}: {
  instanceId: string;
  file: string;
  keys?: boolean;
  /** Says «Copied» in the caller's own status line instead of one of its own. */
  onCopied?: (said: string | null) => void;
}) {
  const copy = useCommand((requestId: string, id: string, name: string) =>
    ipc.copyScreenshot(id, name, requestId),
  );
  const [copied, setCopied] = useState<string | null>(null);
  const shown = `${instanceId}/${file}`;
  const run = () => {
    if (copy.pending) return;
    void copy.run(instanceId, file).then((done) => {
      if (done === true) {
        setCopied(shown);
        onCopied?.(t.copied);
      }
    });
  };
  const runRef = useRef(run);
  const onCopiedRef = useRef(onCopied);
  useLayoutEffect(() => {
    runRef.current = run;
    onCopiedRef.current = onCopied;
  });
  useEffect(() => {
    if (copied === null) return;
    const timer = window.setTimeout(() => {
      setCopied(null);
      onCopiedRef.current?.(null);
    }, COPIED_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);
  useEffect(() => {
    if (!keys) return;
    const listener = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== 'c' || !(event.ctrlKey || event.metaKey)) return;
      if (event.altKey || event.shiftKey || event.defaultPrevented || typing(event.target)) return;
      // Selected text is the player's to copy.
      if ((window.getSelection()?.toString() ?? '') !== '') return;
      event.preventDefault();
      runRef.current();
    };
    window.addEventListener('keydown', listener);
    return () => {
      window.removeEventListener('keydown', listener);
    };
  }, [keys]);
  // «Copied» belongs to the shot it was said for, not to the next one shown.
  const done = copied === shown;
  return (
    <>
      <Button size="small" aria-disabled={copy.pending || undefined} onClick={run}>
        <Icon name={done ? 'check' : 'copy'} size={18} />
        {done ? t.copied : t.copy}
      </Button>
      {onCopied === undefined && (
        <LiveStatus className={a11y.visuallyHidden}>{done ? t.copied : null}</LiveStatus>
      )}
      {copy.error !== null && <Notice tone="danger">{copy.error}</Notice>}
    </>
  );
}
