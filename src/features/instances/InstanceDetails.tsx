import { PlaytimeCard } from '../parental/PlaytimeCard';
import { CameFrom } from '../sync/CameFrom';
import { useId, useRef, useState, type ReactNode, type RefObject } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { useFocusBack } from '../../components/useFocusBack';
import forms from '../../components/forms.module.css';
import type {
  ActiveActivity,
  AppSnapshot,
  GameFolder,
  InstanceSummary,
  ModsRestorePoint,
  QueuedOperation,
  RunSummary,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { GamepadCard } from '../gamepad/GamepadCard';
import { InstanceServersCard } from '../servers/InstanceServersCard';
import { HomeLine } from './FromComputer';
import { InstanceHeader } from './InstanceHeader';
import { Fact, InstanceFacts, InstanceShots } from './InstanceOverview';
import { KeyConflictsCard } from './keys/KeyConflicts';
import { InstanceSaves } from './saves/InstanceSaves';
import styles from './Instances.module.css';
import rows from './Rows.module.css';
import type { MenuItem } from '../../app/MoreMenu';
import { SmoothCard } from './SmoothCard';
import { lastRunLine } from './lastRunLine';
import { RtxCard } from './rtx/RtxCard';
import { onPhone } from './onPhone';
import { TouchCard } from './TouchCard';
import { useHomeState } from './useHomeState';
import { useInstanceData } from './useInstanceData';
import { useRestorePoint } from '../undo/restorePoint';
import { RestorePointLine } from '../undo/UndoChange';

interface InstanceDetailsProps {
  instance: InstanceSummary;
  /** Opens this installation's settings in place of these details. */
  onEditSettings: () => void;
  /** Installation settings, for the focus to come back to from the settings. */
  settingsRef?: RefObject<HTMLButtonElement | null>;
  /** Opens what the installation holds in the Mods tab. */
  onOpenContent?: (() => void) | undefined;
  /** Opens the "Share" screen for one of its worlds, as a map. */
  onShareWorld?: ((folder: string) => void) | undefined;
  onOpenBackups?: (() => void) | undefined;
  /** The modpack it was made from, on its page in the catalog. */
  onOpenPack?: ((projectId: string) => void) | undefined;
  /** The Screenshots screen. */
  onOpenScreenshots?: ((instanceId: string) => void) | undefined;
  /** Something runs, so the installation cannot be deleted now. */
  busy?: boolean;
  onDeleted?: (message: string) => void;
  /** What runs now; Verify files waits while this installation's own operation runs. */
  activeOperation?: ActiveActivity | null;
  /** Installs and repairs waiting their turn. */
  queue?: QueuedOperation[];
  /** The session's last finished game, for how long the last game ran. */
  lastRun?: RunSummary | null;
  /** The state, progress and crash help, between the toolbar and the facts. */
  children?: ReactNode;
  /** Every installation, for "Play in another installation" of a world. */
  instances?: readonly InstanceSummary[];
  /** The crash help shows "Put back as it was" itself. */
  crashed?: boolean;
  /** The whole state, for the installation's own server list (stage 5). */
  snapshot?: AppSnapshot;
}

const t = strings.details;

/** The folders offered as links, besides the game folder itself (in the toolbar) and
 * the worlds (by their row). */
type ShownFolder = Extract<GameFolder, 'mods' | 'saves' | 'resourcepacks' | 'shaderpacks' | 'logs'>;

/**
 * The chosen installation on one surface: its head, the actions, its state, then its
 * facts, folders and notes. Its settings open in place of it.
 */
export function InstanceDetails({
  instance,
  onEditSettings,
  settingsRef,
  onOpenContent,
  onShareWorld,
  onOpenBackups,
  onOpenPack,
  onOpenScreenshots,
  busy = false,
  onDeleted = () => undefined,
  activeOperation = null,
  queue = [],
  lastRun = null,
  children,
  instances = [],
  crashed = false,
  snapshot,
}: InstanceDetailsProps) {
  const headingId = useId();
  const detailsId = useId();
  const repair = useCommand((requestId: string, id: string) => ipc.repairInstance(id, requestId));
  const gameFolder = useCommand((requestId: string, id: string) =>
    ipc.openInstanceFolder(id, requestId, null),
  );
  const openFolder = useCommand((requestId: string, id: string, folder: GameFolder) =>
    ipc.openInstanceFolder(id, requestId, folder),
  );
  const mine = activeOperation?.instanceId === instance.id ? activeOperation : null;
  const queued = queue.find((q) => q.instanceId === instance.id) ?? null;
  const last = instance.lastResult;
  const untrusted =
    lastRun?.kind === 'game' && lastRun.instanceId === instance.id && lastRun.untrusted === true;
  // The head tells about the last game when it can; otherwise its date stays here.
  const playedInHead = lastRunLine(instance, lastRun) !== null;
  const { data, shots } = useInstanceData(instance);
  // "Put back as it was" for a week after a change of the mods.
  const point = useRestorePoint(instance.id, `${lastRun?.runId ?? ''}/${mine?.operationId ?? ''}`);
  // The point just put back stays in sight with what was done, though it is gone.
  const [undone, setUndone] = useState<{ id: string; point: ModsRestorePoint } | null>(null);
  const shownPoint = point ?? (undone?.id === instance.id ? undone.point : null);
  // Mods and shader packs only matter with a mod loader; the worlds have their own row.
  const folders: ShownFolder[] =
    instance.loader === null
      ? ['saves', 'resourcepacks', 'logs']
      : ['mods', 'saves', 'resourcepacks', 'shaderpacks', 'logs'];
  const toolbarError = repair.error ?? gameFolder.error ?? openFolder.error;
  const [noting, setNoting] = useState(false);
  const ownSettings = useRef<HTMLButtonElement>(null);
  const settings = settingsRef ?? ownSettings;
  // A control that goes when an operation starts or ends leaves the focus on Settings.
  useFocusBack(mine === null, settings);

  // An installation from a computer, or one a remembered phone takes from.
  const { home, refresh: refreshHome } = useHomeState(instance.id);

  const tools: MenuItem[] = [
    ...(mine === null && instance.health === 'ready' && queued === null
      ? [
          {
            kind: 'item' as const,
            key: 'verify',
            label: strings.install.verify,
            hint: strings.install.userData,
            onSelect: () => {
              if (!repair.pending) void repair.run(instance.id);
            },
          },
        ]
      : []),
    {
      kind: 'item',
      key: 'folder',
      label: t.folder.game,
      onSelect: () => {
        if (!gameFolder.pending) void gameFolder.run(instance.id);
      },
    },
    ...folders.map((folder) => ({
      kind: 'item' as const,
      key: `folder-${folder}`,
      label: t.folderMenu[folder],
      onSelect: () => {
        if (!openFolder.pending) void openFolder.run(instance.id, folder);
      },
    })),
    ...(onOpenBackups !== undefined
      ? [
          {
            kind: 'item' as const,
            key: 'backups',
            label: strings.nav.backups,
            onSelect: onOpenBackups,
          },
        ]
      : []),
    ...(instance.notes === ''
      ? [
          {
            kind: 'item' as const,
            key: 'note',
            label: t.addNote,
            onSelect: () => {
              setNoting(true);
            },
          },
        ]
      : []),
  ];

  return (
    <section className={styles.panel} aria-labelledby={headingId}>
      <InstanceHeader
        instance={instance}
        headingId={headingId}
        lastRun={lastRun}
        busy={busy}
        onMessage={onDeleted}
        onOpenPack={onOpenPack}
        fromComputer={home?.computer ?? null}
        tools={tools}
        actions={
          onPhone() ? (
            <>
              {onOpenContent !== undefined && (
                <Button
                  aria-label={t.content}
                  title={t.content}
                  onClick={onOpenContent}
                  className={styles.moreButton}
                >
                  <Icon name="mods" size={18} />
                </Button>
              )}
              <Button
                ref={settings}
                aria-label={t.title}
                title={t.title}
                onClick={onEditSettings}
                className={styles.moreButton}
              >
                <Icon name="settings" size={18} />
              </Button>
            </>
          ) : undefined
        }
      />
      {home !== null && <HomeLine instanceId={instance.id} home={home} onChanged={refreshHome} />}
      {!onPhone() && (
        <div className={styles.toolbar}>
          {onOpenContent !== undefined && (
            <Button onClick={onOpenContent}>
              <Icon name="mods" size={18} />
              {t.content}
            </Button>
          )}
          <Button ref={settings} onClick={onEditSettings}>
            <Icon name="settings" size={18} />
            {t.title}
          </Button>
        </div>
      )}
      {toolbarError !== null && <Notice tone="danger">{toolbarError}</Notice>}
      {!crashed && untrusted && (
        // The last game could not check its secure connections.
        <Notice tone="info">
          <p>
            <strong>{strings.crash.untrustedTitle}</strong>
          </p>
          <p>{strings.crash.untrustedFix}</p>
        </Notice>
      )}
      {shownPoint !== null && !crashed && (
        <RestorePointLine
          instanceId={instance.id}
          point={shownPoint}
          held={busy}
          onDone={() => {
            setUndone({ id: instance.id, point: shownPoint });
          }}
        />
      )}
      {children}
      <div className={styles.overview}>
        <h4 id={detailsId} className={styles.visuallyHidden}>
          {t.summaryTitle}
        </h4>
        <InstanceFacts instance={instance} data={data} labelledBy={detailsId}>
          {!playedInHead && instance.lastPlayedAt !== null && (
            <Fact
              icon="clock"
              term={t.lastPlayed}
              title={new Date(instance.lastPlayedAt).toLocaleString(numberLocale(), {
                dateStyle: 'medium',
                timeStyle: 'short',
              })}
            />
          )}
          {last !== null && last.kind !== 'launch' && (
            <Fact
              icon="info"
              term={t.lastResult}
              title={`${strings.diagnostics.kind[last.kind]}: ${strings.diagnostics.outcome[last.outcome]}${
                last.exitCode !== undefined
                  ? ` (${t.exitCode({ code: String(last.exitCode) })})`
                  : ''
              } · ${new Date(last.finishedAt).toLocaleString(numberLocale())}`}
            />
          )}
        </InstanceFacts>
        <CameFrom instanceId={instance.id} played={instance.lastPlayedAt !== null} />
        {instance.rtx !== null && <RtxCard instance={instance} record={instance.rtx} />}
        <PlaytimeCard instance={instance} />
        <div className={rows.group}>
          {instance.rtx === null && instance.health === 'ready' && (
            <SmoothCard instance={instance} />
          )}
          {(instance.health === 'ready' || instance.gamepad !== null) && (
            <GamepadCard instance={instance} />
          )}
          {!onPhone() && instance.health === 'ready' && (
            <KeyConflictsCard
              instance={instance}
              running={
                snapshot?.currentRun?.instanceId === instance.id &&
                snapshot.currentRun.endedAt === null
              }
            />
          )}
        </div>
        {onPhone() && instance.health === 'ready' && (
          // Another installation never shows the last one's layout, errors or "Undo".
          <TouchCard key={`touch-${instance.id}`} instance={instance} />
        )}
        {snapshot !== undefined && <InstanceServersCard instance={instance} snapshot={snapshot} />}
        <InstanceSaves
          // Another installation starts with nothing said of the last one. The keys of
          // this block's children differ: a repeated key made React draw the worlds again
          // each time the notes opened.
          key={`saves-${instance.id}`}
          instance={instance}
          data={data}
          instances={instances}
          busy={busy}
          onShare={onShareWorld}
        />
        <InstanceShots
          instance={instance}
          shots={shots}
          onOpenAll={
            onOpenScreenshots === undefined
              ? undefined
              : () => {
                  onOpenScreenshots(instance.id);
                }
          }
        />
        {(instance.notes !== '' || noting) && (
          <NotesEditor
            key={`notes-${instance.id}`}
            instance={instance}
            startEditing={noting}
            onClose={() => {
              setNoting(false);
            }}
          />
        )}
      </div>
    </section>
  );
}

/** The longest notes the core keeps. */
const NOTES_MAX_LENGTH = 4000;

/** The installation's notes: read here, edited on request, also while it is busy. */
function NotesEditor({
  instance,
  startEditing,
  onClose,
}: {
  instance: InstanceSummary;
  /** Opened from "Add a note" in the menu: the editor shows at once. */
  startEditing: boolean;
  /** The editor closed without notes to show: the block goes with it. */
  onClose: () => void;
}) {
  const headingId = useId();
  const [editing, setEditing] = useState(startEditing);
  const [draft, setDraft] = useState(instance.notes);
  const [saved, setSaved] = useState(false);
  // Focus goes back to "Edit" when the editor closes.
  const focusEdit = useRef(false);
  const save = useCommand((requestId: string, notes: string) =>
    ipc.setInstanceNotes({ instanceId: instance.id, notes }, requestId),
  );
  const changed = draft.trim() !== instance.notes;

  // Saved with words, the block stays to show them (and "Saved.") while the list catches up.
  const stop = (kept = instance.notes !== '') => {
    focusEdit.current = true;
    setEditing(false);
    save.reset();
    if (!kept) onClose();
  };

  if (!editing) {
    return (
      <div className={styles.block}>
        <div className={styles.blockHead}>
          <h4 id={headingId} className={styles.blockTitle}>
            {t.notes}
          </h4>
          <Button
            variant="ghost"
            className={styles.textButton}
            aria-label={t.notesEditLabel}
            ref={(node) => {
              if (node !== null && focusEdit.current) {
                focusEdit.current = false;
                node.focus();
              }
            }}
            onClick={() => {
              setDraft(instance.notes);
              setSaved(false);
              setEditing(true);
            }}
          >
            <Icon name="edit" size={16} />
            {t.notesEdit}
          </Button>
        </div>
        <p
          className={[styles.notesText, instance.notes === '' ? styles.notesEmpty : '']
            .filter(Boolean)
            .join(' ')}
        >
          {instance.notes === '' ? t.notesEmpty : instance.notes}
        </p>
        {saved && (
          <p role="status" className={styles.hint}>
            {t.saved}
          </p>
        )}
      </div>
    );
  }

  return (
    <form
      className={[forms.form, styles.block].join(' ')}
      onSubmit={(event) => {
        event.preventDefault();
        void save.run(draft).then((result) => {
          if (!result) return;
          stop(draft.trim() !== '');
          setSaved(true);
        });
      }}
    >
      <Field label={t.notes} hint={t.notesHint}>
        {(props) => (
          <textarea
            {...props}
            className={[forms.input, styles.notes].join(' ')}
            value={draft}
            maxLength={NOTES_MAX_LENGTH}
            rows={5}
            // Opened on purpose with "Edit": typing starts here.
            autoFocus
            onChange={(event) => {
              setDraft(event.target.value.slice(0, NOTES_MAX_LENGTH));
            }}
            onKeyDown={(event) => {
              if (event.key === 'Escape' && !save.pending) {
                event.preventDefault();
                stop();
              }
            }}
          />
        )}
      </Field>
      <div className={forms.actions}>
        <Button type="submit" variant="primary" disabled={save.pending || !changed}>
          {t.notesSave}
        </Button>
        <Button
          disabled={save.pending}
          onClick={() => {
            stop();
          }}
        >
          {t.cancel}
        </Button>
      </div>
      {save.error !== null && <Notice tone="danger">{save.error}</Notice>}
    </form>
  );
}
