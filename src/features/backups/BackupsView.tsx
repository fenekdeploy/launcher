import { Loading } from '../../components/Loading';
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Fact, Facts } from '../../components/Facts';
import { InstanceTile } from '../../components/InstanceTile';
import a11y from '../../components/a11y.module.css';
import { Field } from '../../components/Field';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { LiveStatus } from '../../components/LiveStatus';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import { Switch } from '../../components/Switch';
import { Tag } from '../../components/Tag';
import { useFocusBack } from '../../components/useFocusBack';
import forms from '../../components/forms.module.css';
import type {
  AppSnapshot,
  BackupInfo,
  BackupOverview,
  BackupScope,
  InstanceSummary,
  UserData,
} from '../../lib/contracts';
import { formatBytes, toInt } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { isolate, numberLocale, strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { useCommand } from '../../lib/useCommand';
import { dateForName, fitName } from '../instances/duplicateName';
import { InstanceList } from '../instances/InstanceList';
import { gameLabel } from '../instances/loaderLabel';
import { GROUNDS } from '../instances/icons/installIcon';
import { isHeld } from '../instances/held';
import styles from './Backups.module.css';

const t = strings.backups;

/** Automatic backups kept per world at most (`backup::MAX_KEEP`). */
const KEEP_MAX = 100;

/** The full date and time, for the questions. */
function when(at: string): string {
  return new Date(at).toLocaleString(numberLocale());
}

/** "Today, 19:55", "18 October, 21:10": the time on older days too, as a day can have
 * several backups. */
const shortDate = (at: string, capital = true) =>
  isolate(shortWhen(at, { time: 'always', capital }));

function scopeLabel(scope: BackupScope): string {
  return scope.kind === 'world' ? t.scopeWorld({ name: isolate(scope.name) }) : t.scopeInstallation;
}

/** "42 files · 5.0 MiB · 1.0 MiB new". */
const sizeOf = (backup: BackupInfo) =>
  t.size({
    files: backup.fileCount,
    total: isolate(formatBytes(backup.totalBytes)),
    added: isolate(formatBytes(backup.newBytes)),
  });

/** The panel a press came from: its line says what the press did. */
type Where = 'worlds' | 'list' | 'deleted';

/** Which backups the history shows. */
type Shown = 'all' | BackupScope['kind'];

/** A question waiting for the user: restore in place or delete. */
type Asking = { action: 'restore' | 'delete'; backup: BackupInfo; at: Where } | null;

/** Backup settings, for every installation: automatic backups after playing and how
 * many to keep. */
function BackupSettings({ snapshot }: { snapshot: AppSnapshot }) {
  const settings = snapshot.settings;
  // What the field shows: the saved number until it is edited (no remount after a save,
  // so Save keeps the focus).
  const [keep, setKeep] = useState<string | null>(null);
  // Saves refused for a number out of range: each one says so again.
  const [refused, setRefused] = useState(0);
  const invalid = refused > 0;
  const errorId = useId();
  const update = useCommand(
    (requestId: string, patch: { backupAfterPlay?: boolean; backupKeep?: number }) =>
      ipc.setAppSettings(patch, requestId),
  );
  const value = keep ?? String(settings.backupKeep);
  const disabled = !settings.writable;
  return (
    <Panel title={t.auto} level={3}>
      <Switch
        label={t.afterPlay}
        hint={t.afterPlayHint}
        checked={settings.backupAfterPlay}
        disabled={disabled}
        pending={update.pending}
        onChange={(on) => void update.run({ backupAfterPlay: on })}
      />
      <form
        className={styles.keep}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          if (update.pending) return;
          // Junk never reaches the settings: only a whole number in the range goes.
          const kept = toInt(value);
          if (!(kept >= 1 && kept <= KEEP_MAX)) {
            setRefused((n) => n + 1);
            return;
          }
          setRefused(0);
          if (kept === settings.backupKeep) {
            setKeep(null);
            return;
          }
          void update.run({ backupKeep: kept }).then((done) => {
            if (done !== undefined) setKeep(null);
          });
        }}
      >
        <Field label={t.keep} hint={t.keepHint}>
          {(props) => (
            <div className={styles.keepRow}>
              <input
                {...props}
                aria-describedby={
                  [props['aria-describedby'], invalid ? errorId : undefined]
                    .filter(Boolean)
                    .join(' ') || undefined
                }
                className={[forms.input, styles.number].join(' ')}
                type="number"
                inputMode="numeric"
                min={1}
                max={KEEP_MAX}
                dir="ltr"
                value={value}
                disabled={disabled}
                readOnly={update.pending}
                aria-invalid={invalid || undefined}
                onChange={(event) => {
                  setKeep(event.target.value);
                  setRefused(0);
                }}
              />
              <Button
                type="submit"
                size="small"
                disabled={disabled}
                aria-disabled={update.pending || undefined}
              >
                {t.save}
              </Button>
            </div>
          )}
        </Field>
        {invalid && (
          <div key={refused} id={errorId}>
            <Notice tone="danger">{t.keepRange({ max: KEEP_MAX })}</Notice>
          </div>
        )}
      </form>
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
    </Panel>
  );
}

/** How a press may go: its own work keeps the buttons focusable, a wait set by
 * something else (a game, an install) disables them. */
interface Pressable {
  own: boolean;
  waiting: boolean;
}

/** A world of the installation as a tile: its name, its last backup and Back up. */
function WorldRow({
  name,
  last,
  own,
  waiting,
  onBackUp,
}: Pressable & { name: string; last: BackupInfo | undefined; onBackUp: () => void }) {
  const nameId = useId();
  return (
    <li className={styles.world}>
      <span className={styles.worldName}>
        <bdi id={nameId}>{name}</bdi>
      </span>
      <span
        className={[styles.worldState, last === undefined && styles.warn].filter(Boolean).join(' ')}
      >
        <Icon name={last === undefined ? 'warn' : 'shield'} size={14} />
        {last === undefined ? t.never : t.lastBackup({ date: shortDate(last.createdAt, false) })}
      </span>
      <span className={styles.worldActions}>
        <Button
          size="small"
          aria-describedby={nameId}
          disabled={waiting}
          aria-disabled={own || undefined}
          onClick={onBackUp}
        >
          <Icon name="copies" size={18} />
          {t.backUp}
        </Button>
      </span>
    </li>
  );
}

/** A backup: what it holds and why it was made, its actions, then their question. */
function BackupRow({
  backup,
  orphan = false,
  own,
  waiting,
  onAsk,
  onRestoreCopy,
  onRestoreNew,
  onBringBack,
  question,
}: Pressable & {
  backup: BackupInfo;
  /** Of a deleted installation: named by it, brought back or deleted. */
  orphan?: boolean;
  onAsk: (action: 'restore' | 'delete', button: HTMLButtonElement) => void;
  onRestoreCopy?: () => void;
  onRestoreNew?: () => void;
  onBringBack?: () => void;
  question: ReactNode;
}) {
  const titleId = useId();
  const whenId = useId();
  // Backups of one world differ by their date: the buttons say both.
  const press = {
    size: 'small',
    'aria-describedby': `${titleId} ${whenId}`,
    disabled: waiting,
    'aria-disabled': own || undefined,
  } as const;
  // Only a whole installation with its version can come back; its worlds only go.
  const canReturn =
    orphan && backup.scope.kind === 'installation' && backup.versionId !== undefined;
  return (
    <li className={[styles.item, styles.stack].join(' ')}>
      <span className={styles.itemName}>
        {orphan ? (
          <bdi id={titleId}>{backup.instanceName}</bdi>
        ) : (
          <span id={titleId}>{scopeLabel(backup.scope)}</span>
        )}
        <Tag>
          {backup.reason === 'before_update' && backup.scope.kind === 'world'
            ? t.reason.before_mods
            : t.reason[backup.reason]}
        </Tag>
      </span>
      <span className={styles.itemMeta}>
        <span id={whenId}>
          {orphan && `${scopeLabel(backup.scope)} · `}
          {shortDate(backup.createdAt)}
        </span>{' '}
        · <bdi>{backup.versionLabel}</bdi> · <span>{sizeOf(backup)}</span>
      </span>
      <span className={styles.itemActions}>
        {canReturn && (
          <Button {...press} onClick={onBringBack}>
            {t.bringBack}
          </Button>
        )}
        {!orphan && (
          <Button
            {...press}
            onClick={(event) => {
              onAsk('restore', event.currentTarget);
            }}
          >
            {t.restore}
          </Button>
        )}
        {!orphan && backup.scope.kind === 'world' && (
          <Button {...press} onClick={onRestoreCopy}>
            {t.restoreCopy}
          </Button>
        )}
        {/* A whole installation becomes a second one beside it. */}
        {!orphan && backup.scope.kind === 'installation' && backup.versionId !== undefined && (
          <Button {...press} onClick={onRestoreNew}>
            {t.restoreNew}
          </Button>
        )}
        <Button
          {...press}
          variant="ghost"
          onClick={(event) => {
            onAsk('delete', event.currentTarget);
          }}
        >
          {t.delete}
        </Button>
      </span>
      {question !== null && <div className={styles.itemWide}>{question}</div>}
    </li>
  );
}

/**
 * What deleting the backups of each deleted installation frees: the files no
 * other installation's backups use. Shown, not read out: a delete says what it freed.
 */
function DeletedSpace({
  orphaned,
  overview,
}: {
  orphaned: BackupInfo[];
  overview: BackupOverview;
}) {
  const groups: { id: string; name: string; count: number; bytes: number }[] = [];
  for (const backup of orphaned) {
    const group = groups.find((g) => g.id === backup.instanceId);
    if (group !== undefined) {
      group.count += 1;
      continue;
    }
    const bytes = overview.deletedBytes.find((d) => d.instanceId === backup.instanceId)?.bytes;
    // One the core did not count (it changed since): no line rather than a wrong one.
    if (bytes !== undefined) {
      groups.push({ id: backup.instanceId, name: backup.instanceName, count: 1, bytes });
    }
  }
  if (groups.length === 0) return null;
  const counted = groups.reduce((sum, g) => sum + g.count, 0);
  const together =
    groups.length > 1 &&
    counted === orphaned.length &&
    overview.deletedBytes.length === groups.length;
  // The size keeps its number and unit on one line.
  const space = (count: number, bytes: number) =>
    t.deletedSpace({ count, size: isolate(formatBytes(bytes).replace(/ /g, '\u00a0')) });
  return (
    <Facts>
      {groups.map((g) => (
        <Fact key={g.id} term={<bdi>{g.name}</bdi>}>
          {space(g.count, g.bytes)}
        </Fact>
      ))}
      {together && <Fact term={t.deletedAll}>{space(counted, overview.deletedTotalBytes)}</Fact>}
    </Facts>
  );
}
/** A backup counts as recent for a week: older, the list says its date without the tick. */
const RECENT_MS = 7 * 24 * 60 * 60 * 1000;

/** Made within the last week, as the list shows it now. */
function recent(at: string, now = Date.now()): boolean {
  return now - Date.parse(at) < RECENT_MS;
}

/** The backups of one installation, counted. */
interface Kept {
  count: number;
  /** What they added together: the space they take, shared files once. */
  bytes: number;
  /** The newest. */
  last: BackupInfo | undefined;
}

function keptBy(backups: BackupInfo[]): Map<string, Kept> {
  const kept = new Map<string, Kept>();
  for (const backup of backups) {
    const one = kept.get(backup.instanceId) ?? { count: 0, bytes: 0, last: undefined };
    one.count += 1;
    one.bytes += backup.newBytes;
    // Newest first: the first one met is the last made.
    one.last ??= backup;
    kept.set(backup.instanceId, one);
  }
  return kept;
}

/** What a backup of the whole installation holds: counted from its folder when known. */
function Holds({ data, headingLevel }: { data: UserData | null; headingLevel: 3 | 4 }) {
  const headingId = useId();
  const Heading = `h${String(headingLevel)}` as 'h3' | 'h4';
  const parts = [
    {
      key: 'worlds',
      icon: 'worlds',
      text: data === null ? t.partsHint.worlds : t.count.worlds({ count: data.worlds.length }),
    },
    {
      key: 'mods',
      icon: 'mods',
      text: data === null ? t.partsHint.mods : t.count.mods({ count: data.mods }),
    },
    {
      key: 'packs',
      icon: 'image',
      text:
        data === null
          ? t.partsHint.packs
          : t.count.packs({ count: data.resourcePacks + data.shaderPacks }),
    },
    { key: 'settings', icon: 'sliders', text: t.partsHint.settings },
  ] as const;
  return (
    <section className={styles.holds} aria-labelledby={headingId}>
      <div className={styles.holdsHead}>
        <Heading id={headingId} className={styles.subTitle}>
          {t.holds}
        </Heading>
        <HelpTip label={t.holds}>{t.holdsHint}</HelpTip>
      </div>
      <ul className={styles.parts}>
        {parts.map((part) => (
          <li key={part.key} className={styles.part}>
            <span className={styles.partIcon} aria-hidden="true">
              <Icon name={part.icon} size={18} />
            </span>
            <span className={styles.partText}>
              <span className={styles.partName}>{t.parts[part.key]}</span>
              <span className={styles.partHint}>{part.text}</span>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** What the screen shows while there is no installation: how backups go, and the way
 * to the first installation. */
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
    { key: 'play', title: t.start.play, hint: t.start.playHint },
    { key: 'save', title: t.start.save, hint: t.start.saveHint },
    { key: 'back', title: t.start.back, hint: t.start.backHint },
  ];
  return (
    <section className={styles.startCard} aria-labelledby={titleId}>
      <div className={styles.startHead}>
        <InstanceTile id="" size={56} look={{ kind: 'art', key: 'chest', ground: GROUNDS[3] }} />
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
            <span className={styles.partText}>
              <span className={styles.partName}>{step.title}</span>
              <span className={styles.partHint}>{step.hint}</span>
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

interface BackupsViewProps {
  snapshot: AppSnapshot;
  /** The new-installation page, offered while there is no installation. */
  onCreate?: (() => void) | undefined;
  /** Bringing an installation in from another launcher. */
  onBringIn?: (() => void) | undefined;
  /** The installation on its own page in Installations. */
  onOpenInstallation?: ((id: string) => void) | undefined;
}

/**
 * Incremental backups of worlds and whole installations, laid out like
 * Installations (variant 1 of the Backups board): the installations with their
 * last backup on the inline-start side, the chosen one's card beside them. Back up now,
 * restore in place or as a copy, delete, see the space used, and bring back a deleted
 * installation.
 */
export function BackupsView({
  snapshot,
  onCreate,
  onBringIn,
  onOpenInstallation,
}: BackupsViewProps) {
  const { instances } = snapshot;
  const listHeadingId = useId();
  const installationsId = useId();
  const deletedHeadingId = useId();
  const wholeHintId = useId();
  const nameId = useId();
  const worldsHeadingId = useId();
  const firstId = useId();
  const [chosen, setChosen] = useState(snapshot.settings.selectedInstanceId);
  const [overview, setOverview] = useState<BackupOverview | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [asking, setAsking] = useState<Asking>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [where, setWhere] = useState<Where | null>(null);
  const [shown, setShown] = useState<Shown>('all');
  // A press here started the operation the snapshot shows (see `own`).
  const [startedHere, setStartedHere] = useState(false);
  // A press with the focus on the screen: while it goes, a row that leaves with the focus
  // hands it on (a deleted backup, an installation brought back). After a mouse press in
  // macOS WebKit the focus stays on the page, and then nothing moves.
  const [handOn, setHandOn] = useState(false);
  // The panel of the last question, for the focus when its button cannot take it back.
  const [askedAt, setAskedAt] = useState<Where>('list');
  const heading = useRef<HTMLHeadingElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const deletedRef = useRef<HTMLUListElement>(null);
  // Restore or Delete that asked: the focus goes back to it when the question closes.
  const opener = useRef<HTMLButtonElement | null>(null);
  // The press has its answer: the next list shown is the one after it.
  const settled = useRef(false);
  // Only the newest answer counts: an older one may arrive after it.
  const asked = useRef(0);
  const instance = instances.find((i) => i.id === chosen) ?? instances[0];

  const reload = useCallback(() => {
    const ask = ++asked.current;
    return ipc
      .listBackups()
      .then((found) => {
        if (ask !== asked.current) return;
        setOverview(found);
        setLoadError(null);
        if (settled.current) {
          settled.current = false;
          setHandOn(false);
        }
      })
      .catch((error: unknown) => {
        if (ask === asked.current) setLoadError(describeIpcError(error));
      });
  }, []);
  useEffect(() => {
    void reload();
  }, [reload]);
  // Again when an operation ends: automatic backups run after a game session.
  const activeId = snapshot.activeOperation?.operationId ?? null;
  const wasActive = useRef(activeId);
  useEffect(() => {
    const was = wasActive.current;
    wasActive.current = activeId;
    if (was !== null && activeId === null) void reload();
  }, [activeId, reload]);

  const create = useCommand((requestId: string, id: string, scope: BackupScope) =>
    ipc.createBackup(id, scope, requestId),
  );
  const restore = useCommand((requestId: string, id: string, asCopy: boolean) =>
    ipc.restoreBackup(id, asCopy, requestId),
  );
  const restoreAsNew = useCommand((requestId: string, id: string, name: string) =>
    ipc.restoreBackupAsNew(id, name, requestId),
  );
  const remove = useCommand((requestId: string, id: string) => ipc.deleteBackup(id, requestId));
  const working = create.pending || restore.pending || restoreAsNew.pending || remove.pending;
  // Each command takes the launcher's activity, so the snapshot shows this screen's own
  // backup too, and may still show it after the answer: until it leaves, the pressed
  // button stays focusable (a disabled one loses the focus in WebView2 and WebKit).
  const operation = snapshot.activeOperation;
  const ours = operation !== null && (operation.kind === 'backup' || operation.kind === 'restore');
  if (startedHere && !working && !ours) setStartedHere(false);
  const own = working || (startedHere && ours);
  // Another installation's game or download goes on beside a backup.
  const waitsFor = (id: string) => !own && isHeld(id, snapshot);
  const waiting =
    instance === undefined
      ? !own && operation !== null && operation.instanceId === null
      : waitsFor(instance.id);
  const error = create.error ?? restore.error ?? restoreAsNew.error ?? remove.error;

  const all = overview?.backups ?? [];
  const kept = keptBy(all);
  const backups = instance === undefined ? [] : all.filter((b) => b.instanceId === instance.id);
  const firstCopy = instance !== undefined && overview !== null && backups.length === 0;
  // What the first backup would hold and take, asked for only while there is none.
  const [data, setData] = useState<{ id: string; data: UserData } | null>(null);
  const inspectFor = firstCopy ? instance.id : null;
  useEffect(() => {
    if (inspectFor === null) return;
    let live = true;
    ipc
      .inspectInstance(inspectFor)
      .then((found) => {
        if (live) setData({ id: inspectFor, data: found });
      })
      // Without the numbers the card says what goes in, not how much.
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [inspectFor]);
  const holds = data !== null && data.id === inspectFor ? data.data : null;

  useFocusBack(
    asking === null ? null : `${asking.action}:${asking.backup.id}`,
    opener,
    askedAt === 'deleted' ? deletedRef : listRef,
    heading,
  );

  /** A press from a panel: what the others said goes, and its line says it is working. */
  const start = (at: Where) => {
    setStartedHere(true);
    setWhere(at);
    setMessage(null);
    create.reset();
    restore.reset();
    restoreAsNew.reset();
    remove.reset();
    settled.current = false;
    setHandOn(root.current?.contains(document.activeElement) ?? false);
  };
  /** What a press did; the list is asked again, and the rows it changes hand the focus on. */
  const after = (text: string | null) => {
    if (text === null) {
      setHandOn(false);
      return;
    }
    setMessage(text);
    settled.current = true;
    void reload();
  };
  const backUp = (id: string, scope: BackupScope) => {
    if (own) return;
    start('worlds');
    void create.run(id, scope).then((done) => {
      after(done ? t.created({ what: scopeLabel(done.scope) }) : null);
    });
  };
  const askAbout = (
    backup: BackupInfo,
    at: Where,
    action: 'restore' | 'delete',
    button: HTMLButtonElement,
  ) => {
    if (own) return;
    opener.current = button;
    setAskedAt(at);
    setAsking({ action, backup, at });
  };
  const restoreCopy = (backup: BackupInfo) => {
    if (own) return;
    start('list');
    void restore.run(backup.id, true).then((done) => {
      after(done?.world ? t.restoredCopy({ name: isolate(done.world) }) : null);
    });
  };
  const restoreNew = (backup: BackupInfo) => {
    if (own) return;
    start('list');
    const date = dateForName(backup.createdAt, numberLocale());
    const name = fitName(t.newName({ name: backup.instanceName, date }), backup.instanceName);
    void restoreAsNew.run(backup.id, name).then((done) => {
      after(done?.instanceId === undefined ? null : t.restoredNew({ name: isolate(name) }));
    });
  };
  const bringBack = (backup: BackupInfo) => {
    if (own) return;
    start('deleted');
    void restore.run(backup.id, false).then((done) => {
      after(done === undefined ? null : t.broughtBack({ name: isolate(backup.instanceName) }));
    });
  };
  const choose = (id: string) => {
    setChosen(id);
    setAsking(null);
    setShown('all');
    if (own) return;
    // What was said about another installation goes with it.
    setWhere(null);
    setMessage(null);
    create.reset();
    restore.reset();
    restoreAsNew.reset();
    remove.reset();
  };
  const question = (backup: BackupInfo) => {
    if (asking?.backup.id !== backup.id) return null;
    const { action, at } = asking;
    return (
      <Confirm
        label={at === 'deleted' ? backup.instanceName : scopeLabel(backup.scope)}
        text={
          action === 'restore'
            ? t.confirmRestore({
                what: scopeLabel(backup.scope),
                date: isolate(when(backup.createdAt)),
              })
            : t.confirmDelete({ date: isolate(when(backup.createdAt)) })
        }
        action={action === 'restore' ? t.restore : t.delete}
        actionVariant={action === 'restore' ? 'primary' : 'danger'}
        cancel={strings.createForm.cancel}
        pending={false}
        held={own || waitsFor(backup.instanceId)}
        onYes={() => {
          setAsking(null);
          start(at);
          if (action === 'restore') {
            void restore.run(backup.id, false).then((done) => {
              after(done ? t.restored : null);
            });
          } else {
            void remove.run(backup.id).then((freed) => {
              after(freed === undefined ? null : t.deleted({ size: isolate(formatBytes(freed)) }));
            });
          }
        }}
        onNo={() => {
          setAsking(null);
        }}
      />
    );
  };
  // What the last press did, in its own panel: seen where the press was.
  const saying = (at: Where) => where === at && (own || message !== null || error !== null);
  const said = (at: Where) => (
    <>
      <LiveStatus>{where !== at ? null : working ? t.working : message}</LiveStatus>
      {where === at && error !== null && <Notice tone="danger">{error}</Notice>}
    </>
  );
  const loading = overview === null && loadError === null && <Loading label={t.loading} />;

  // Backups of deleted installations.
  const orphaned = all.filter((b) => !instances.some((i) => i.id === b.instanceId));
  const worldsOf = (id: string) => overview?.worlds.find((w) => w.instanceId === id)?.worlds ?? [];
  const worlds = instance === undefined ? [] : worldsOf(instance.id);
  // A backup of the whole installation holds its worlds too.
  const lastOf = (name: string) =>
    backups.find((b) => b.scope.kind === 'installation' || b.scope.name === name);
  const unsaved = worlds.filter((name) => lastOf(name) === undefined).length;
  // The filter shows only when both kinds are there to tell apart.
  const kinds = new Set(backups.map((b) => b.scope.kind));
  const filtering = kinds.size > 1;
  const listed =
    !filtering || shown === 'all' ? backups : backups.filter((b) => b.scope.kind === shown);
  useFocusBack(
    handOn ? [...listed, ...orphaned].map((b) => b.id).join(' ') : null,
    where === 'deleted' ? deletedRef : listRef,
    heading,
  );

  /** A row of the installations: how many backups and the last one. */
  const describe = (one: InstanceSummary) => {
    if (overview === null) {
      return { meta: <bdi>{gameLabel(one)}</bdi>, tone: 'neutral' as const, state: '…' };
    }
    const mine = kept.get(one.id);
    if (mine?.last === undefined) {
      return {
        meta: t.withoutCopy({ count: worldsOf(one.id).length }),
        tone: 'warning' as const,
        state: t.noCopies,
      };
    }
    return {
      meta: t.copies({ count: mine.count, size: isolate(formatBytes(mine.bytes)) }),
      tone: recent(mine.last.createdAt) ? ('success' as const) : ('neutral' as const),
      state: shortWhen(mine.last.createdAt, { time: 'always', capital: true }),
    };
  };

  const deletedPanel = (orphaned.length > 0 || saying('deleted')) && (
    // After the last one is brought back, the panel stays while it says so.
    <Panel title={t.deletedTitle} level={3} headingId={deletedHeadingId} help={t.deletedHint}>
      {overview !== null && <DeletedSpace orphaned={orphaned} overview={overview} />}
      {said('deleted')}
      {orphaned.length > 0 && (
        <ul
          ref={deletedRef}
          className={[styles.items, styles.stackList].join(' ')}
          aria-labelledby={deletedHeadingId}
          tabIndex={-1}
        >
          {orphaned.map((backup) => (
            <BackupRow
              key={backup.id}
              backup={backup}
              orphan
              own={own}
              waiting={waitsFor(backup.instanceId)}
              onAsk={(action, button) => {
                askAbout(backup, 'deleted', action, button);
              }}
              onBringBack={() => {
                bringBack(backup);
              }}
              question={question(backup)}
            />
          ))}
        </ul>
      )}
    </Panel>
  );

  const mine = instance === undefined ? undefined : kept.get(instance.id);
  const total = instances.reduce((sum, one) => sum + (kept.get(one.id)?.count ?? 0), 0);

  return (
    <Screen
      title={strings.nav.backups}
      headingRef={heading}
      aside={
        overview !== null &&
        total > 0 && (
          <span className={styles.total}>
            <span aria-hidden="true">{total.toLocaleString(numberLocale())}</span>
            <span className={a11y.visuallyHidden}>{t.copiesCount({ count: total })}</span>
          </span>
        )
      }
      actions={
        overview !== null && (
          <span className={styles.storage}>
            <Icon name="db" size={16} />
            {t.storage({ size: isolate(formatBytes(overview.storeBytes)) })}
          </span>
        )
      }
    >
      {loadError !== null && <Notice tone="danger">{loadError}</Notice>}
      {waiting && <Notice tone="info">{t.busy}</Notice>}
      <div ref={root} className={styles.screenBody}>
        {instance === undefined ? (
          <>
            <div className={styles.start}>
              <StartCard
                onCreate={onCreate}
                onBringIn={onBringIn}
                writable={snapshot.settings.writable}
              />
              <BackupSettings snapshot={snapshot} />
            </div>
            <Holds data={null} headingLevel={3} />
            {deletedPanel}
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
              <BackupSettings snapshot={snapshot} />
            </div>
            <div className={styles.main}>
              <section className={styles.card} aria-labelledby={nameId}>
                <div className={styles.cardHead}>
                  <InstanceTile id={instance.id} size={56} />
                  <div className={styles.cardText}>
                    <div className={styles.cardTitleRow}>
                      <h3 id={nameId} className={styles.cardTitle}>
                        {instance.displayName}
                      </h3>
                      {overview !== null &&
                        (mine === undefined ? (
                          <Tag tone="warning">{t.noneYet}</Tag>
                        ) : unsaved > 0 ? (
                          <Tag tone="warning">{t.withoutCopy({ count: unsaved })}</Tag>
                        ) : (
                          <Tag tone="success">{t.protected}</Tag>
                        ))}
                    </div>
                    <p className={styles.cardLine}>
                      <bdi>{gameLabel(instance)}</bdi>
                      {mine?.last !== undefined && (
                        <>
                          {' · '}
                          {t.lastLine({ date: shortDate(mine.last.createdAt, false) })}
                          {' · '}
                          {t.copies({ count: mine.count, size: isolate(formatBytes(mine.bytes)) })}
                        </>
                      )}
                    </p>
                  </div>
                  {onOpenInstallation !== undefined && (
                    <Button
                      size="small"
                      onClick={() => {
                        onOpenInstallation(instance.id);
                      }}
                    >
                      <Icon name="layers" size={18} />
                      {t.open}
                    </Button>
                  )}
                </div>
                <div className={styles.whole}>
                  <Button
                    variant={firstCopy ? 'primary' : 'secondary'}
                    aria-describedby={wholeHintId}
                    disabled={waiting}
                    aria-disabled={own || undefined}
                    onClick={() => {
                      backUp(instance.id, { kind: 'installation' });
                    }}
                  >
                    <Icon name="copies" size={18} />
                    {t.whole}
                  </Button>
                  {/* "What goes into the copy" below shows the same parts. */}
                  <span id={wholeHintId} className={a11y.visuallyHidden}>
                    {t.wholeHint}
                  </span>
                </div>
                {firstCopy && (
                  <div className={styles.first}>
                    <section className={styles.firstNote} aria-labelledby={firstId}>
                      <InstanceTile
                        id=""
                        size={56}
                        look={{ kind: 'art', key: 'chest', ground: GROUNDS[3] }}
                      />
                      <div className={styles.startText}>
                        <h4 id={firstId} className={styles.subTitle}>
                          {t.none}
                        </h4>
                        <p className={styles.hint}>
                          {holds === null
                            ? t.hint
                            : t.firstSize({ size: isolate(formatBytes(holds.bytes)) })}
                        </p>
                      </div>
                    </section>
                    <Holds data={holds} headingLevel={4} />
                  </div>
                )}
                <section className={styles.part2} aria-labelledby={worldsHeadingId}>
                  <h4 id={worldsHeadingId} className={styles.subTitle}>
                    {t.worlds}
                  </h4>
                  {overview !== null &&
                    (worlds.length === 0 ? (
                      <p className={styles.hint}>{t.noWorlds}</p>
                    ) : (
                      <ul className={styles.worlds}>
                        {worlds.map((name) => (
                          <WorldRow
                            key={name}
                            name={name}
                            last={lastOf(name)}
                            own={own}
                            waiting={waiting}
                            onBackUp={() => {
                              backUp(instance.id, { kind: 'world', name });
                            }}
                          />
                        ))}
                      </ul>
                    ))}
                  {said('worlds')}
                </section>
                {(!firstCopy || saying('list')) && (
                  <section className={styles.part2} aria-labelledby={listHeadingId}>
                    <div className={styles.historyHead}>
                      <h4 id={listHeadingId} className={styles.subTitle}>
                        {t.list}
                        {overview !== null && ' '}
                        {overview !== null && (
                          <span className={styles.count}>
                            {backups.length.toLocaleString(numberLocale())}
                          </span>
                        )}
                      </h4>
                      {filtering && (
                        <Segmented
                          label={t.show}
                          compact
                          options={(['all', 'world', 'installation'] as const).map((kind) => ({
                            value: kind,
                            label: t.filter[kind],
                          }))}
                          value={shown}
                          onChange={setShown}
                        />
                      )}
                    </div>
                    {said('list')}
                    {loading}
                    {listed.length > 0 && (
                      <ul
                        ref={listRef}
                        className={[styles.items, styles.stackList].join(' ')}
                        aria-labelledby={listHeadingId}
                        tabIndex={-1}
                      >
                        {listed.map((backup) => (
                          <BackupRow
                            key={backup.id}
                            backup={backup}
                            own={own}
                            waiting={waiting}
                            onAsk={(action, button) => {
                              askAbout(backup, 'list', action, button);
                            }}
                            onRestoreCopy={() => {
                              restoreCopy(backup);
                            }}
                            onRestoreNew={() => {
                              restoreNew(backup);
                            }}
                            question={question(backup)}
                          />
                        ))}
                      </ul>
                    )}
                  </section>
                )}
              </section>
              {deletedPanel}
            </div>
          </div>
        )}
      </div>
    </Screen>
  );
}
