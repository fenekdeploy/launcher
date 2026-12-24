import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon, type IconName } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type {
  CrashChangesStep,
  ChangeKind,
  CrashDiagnosis,
  InstanceSummary,
  ModsFix,
  RunChange,
} from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { shortWhen } from '../../lib/time';
import { AddDialog } from '../mods/AddDialog';
import { changeText, memory } from './changeText';
import { crashPlace } from './crashPlace';
import styles from './CrashChanges.module.css';

const t = strings.crash.changes;

const icons: Record<ChangeKind, IconName> = {
  modAdded: 'plus',
  modRemoved: 'trash',
  modUpdated: 'up',
  modReplaced: 'refresh',
  modOn: 'power',
  modOff: 'power',
  loader: 'layers',
  liteloader: 'layers',
  game: 'cube',
  java: 'java',
  memory: 'memory',
  jvmArgs: 'sliders',
  gameArgs: 'sliders',
  switch: 'sliders',
  packAdded: 'image',
  packRemoved: 'image',
  packChanged: 'image',
  configAdded: 'edit',
  configRemoved: 'edit',
  configChanged: 'edit',
  launcher: 'update',
};

/** Counts a step in the anonymous statistics; a failure changes nothing. */
function count(step: CrashChangesStep) {
  ipc.statsCrashChanges(step).catch(() => {
    // Statistics off or the core busy: nothing to show.
  });
}

/** What a row's button does, when it has one. */
type RowFix =
  | { kind: 'back'; label: string; versionId: string }
  | { kind: 'enable'; label: string; file: string; on: boolean }
  | { kind: 'memory'; label: string; mib: number }
  | { kind: 'java'; label: string; major: number };

function rowFix(change: RunChange): RowFix | null {
  switch (change.kind) {
    case 'modUpdated':
    case 'modReplaced':
      return change.back !== undefined && change.from !== undefined
        ? {
            kind: 'back',
            label: t.putBack({ version: isolate(change.from) }),
            versionId: change.back.version,
          }
        : null;
    case 'modAdded':
      return change.file !== undefined
        ? { kind: 'enable', label: t.turnOff, file: change.file, on: false }
        : null;
    case 'modOff':
      return change.file !== undefined
        ? { kind: 'enable', label: t.turnOn, file: `${change.file}.disabled`, on: true }
        : null;
    case 'memory': {
      const mib = Number(change.from);
      return Number.isInteger(mib) && mib > 0
        ? { kind: 'memory', label: t.memoryBack({ memory: isolate(memory(change.from)) }), mib }
        : null;
    }
    case 'java': {
      // Only the launcher's own Java can be put back (`launcher>…`).
      const major = Number(change.from);
      return change.name?.startsWith('launcher>') === true && Number.isInteger(major) && major > 0
        ? { kind: 'java', label: t.javaBack({ major }), major }
        : null;
    }
    default:
      return null;
  }
}

interface CrashChangesProps {
  instance: InstanceSummary;
  diagnosis: CrashDiagnosis;
  /** Something runs: no change to the installation now. */
  busy: boolean;
  onOpenBackups: () => void;
}

/**
 * What changed in the installation since its last good game, and for a crash in the
 * world which mod, which thing and where. Between the cause and the helper.
 */
export function CrashChanges({ instance, diagnosis, busy, onOpenBackups }: CrashChangesProps) {
  const changes = diagnosis.changes;
  const inWorld = diagnosis.inWorld;
  const culprit = inWorld?.mod;
  const [adding, setAdding] = useState<{ versionId: string; title: string } | null>(null);
  const [working, setWorking] = useState<number | null>(null);
  const [done, setDone] = useState<number[]>([]);
  const [error, setError] = useState<string | null>(null);
  // "Stop the broken creature" (variant C): the world copied, then the guard on.
  const [guarding, setGuarding] = useState<'idle' | 'working' | 'done'>('idle');
  // "Update <mod>" when the catalog has a newer version of the mod the crash points at.
  const [update, setUpdate] = useState<{ id: string; fix: ModsFix | null } | null>(null);
  const culpritId = culprit?.id ?? null;
  useEffect(() => {
    if (culpritId === null) return;
    let live = true;
    ipc
      .modsFix(instance.id, culpritId)
      .then((fix) => {
        if (live) setUpdate({ id: culpritId, fix });
      })
      .catch(() => {
        // Offline or the catalog does not answer: the other buttons stay.
      });
    return () => {
      live = false;
    };
  }, [instance.id, culpritId]);
  const updateFix = update !== null && update.id === culpritId ? update.fix : null;
  // What the block showed, once for this crash.
  const shown =
    changes === undefined ? null : changes.items.length > 0 ? 'changed' : ('same' as const);
  useEffect(() => {
    if (shown !== null) count(shown);
    if (culpritId !== null) count('world_mod');
  }, [shown, culpritId]);
  if (changes === undefined && inWorld === undefined) return null;

  const items = changes?.items ?? [];
  // The mod the crash points at comes first, when it changed too.
  const ordered = [
    ...items.filter((c) => culprit !== undefined && c.modId === culprit.id),
    ...items.filter((c) => culprit === undefined || c.modId !== culprit.id),
  ];

  const run = (index: number, fix: RowFix, change: RunChange) => {
    count(
      fix.kind === 'back'
        ? 'put_back'
        : fix.kind === 'enable'
          ? fix.on
            ? 'turn_on'
            : 'turn_off'
          : fix.kind,
    );
    if (fix.kind === 'back') {
      setAdding({ versionId: fix.versionId, title: change.name ?? '' });
      return;
    }
    const work =
      fix.kind === 'enable'
        ? ipc.modsSetEnabled(instance.id, fix.file, fix.on)
        : fix.kind === 'memory'
          ? ipc.updateInstanceSettings({
              instanceId: instance.id,
              maxHeapMib: fix.mib,
              resolution: instance.resolution,
              memoryAuto: false,
            })
          : ipc.useLauncherJava({ instanceId: instance.id, major: fix.major });
    setWorking(index);
    setError(null);
    work
      .then(() => {
        setDone((was) => [...was, index]);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setWorking(null);
      });
  };

  const thing = diagnosis.details.entity ?? diagnosis.details.block;
  const folder = inWorld?.folder;
  const offerGuard =
    thing !== undefined &&
    folder !== undefined &&
    instance.guardOffered &&
    !instance.guard &&
    guarding !== 'done';
  const guard = () => {
    if (folder === undefined) return;
    setGuarding('working');
    setError(null);
    ipc
      .createBackup(instance.id, { kind: 'world', name: folder })
      .then(() => ipc.setInstanceGuard({ instanceId: instance.id, on: true }))
      .then(() => {
        setGuarding('done');
      })
      .catch((e: unknown) => {
        setGuarding('idle');
        setError(describeIpcError(e));
      });
  };
  const { where } = crashPlace(diagnosis);
  const culpritChanged =
    ordered.length > 0 && culprit !== undefined && ordered[0]?.modId === culprit.id;

  return (
    <section
      className={[styles.block, styles.inCard].join(' ')}
      aria-labelledby={`changes-${instance.id}`}
    >
      {changes === undefined ? null : items.length === 0 ? (
        <>
          <h5 className={styles.title} id={`changes-${instance.id}`}>
            <Icon name="check" />
            {t.same}
            {inWorld !== undefined && <HelpTip label={t.same}>{t.sameHint}</HelpTip>}
          </h5>
        </>
      ) : (
        <>
          <h5 className={styles.title} id={`changes-${instance.id}`}>
            <Icon name="clock" />
            {t.title}
          </h5>
          <p className={styles.muted}>{t.since({ date: shortWhen(changes.since) })}</p>
          <ul className={styles.rows}>
            {ordered.map((change, index) => {
              const fix = rowFix(change);
              return (
                <li key={`${change.kind} ${change.name ?? ''} ${String(index)}`}>
                  <Icon name={icons[change.kind]} />
                  <span className={styles.text} dir="auto">
                    {changeText(change)}
                  </span>
                  {fix !== null && !done.includes(index) && (
                    <Button
                      size="small"
                      className={index === 0 && fix.kind === 'back' ? undefined : styles.quiet}
                      variant={index === 0 && fix.kind === 'back' ? 'secondary' : 'ghost'}
                      disabled={busy || working !== null}
                      aria-busy={working === index || undefined}
                      onClick={() => {
                        run(index, fix, change);
                      }}
                    >
                      {fix.label}
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
          <p className={styles.muted}>
            {[
              changes.more !== undefined && changes.more > 0 && t.more({ count: changes.more }),
              t.caution,
            ]
              .filter(Boolean)
              .join(' · ')}
          </p>
        </>
      )}
      {inWorld !== undefined && (culprit !== undefined || where !== null) && (
        <>
          {culprit !== undefined && (
            <p className={styles.culprit} dir="auto">
              {t.mod}{' '}
              <strong>
                {culprit.name}
                {culprit.version !== undefined && ` ${culprit.version}`}
              </strong>
              {culpritChanged && <span className={styles.muted}> · {t.modChanged}</span>}
            </p>
          )}
          <div className={styles.actions}>
            {updateFix !== null && culprit !== undefined && (
              <Button
                variant="primary"
                size="small"
                disabled={busy}
                onClick={() => {
                  count('update_mod');
                  setAdding({ versionId: updateFix.versionId, title: updateFix.title });
                }}
              >
                {t.updateMod({ name: isolate(culprit.name) })}
              </Button>
            )}
            {offerGuard && (
              <span className={styles.withTip}>
                <Button
                  size="small"
                  variant={updateFix === null ? 'primary' : 'secondary'}
                  disabled={busy || guarding === 'working'}
                  onClick={guard}
                >
                  {diagnosis.details.block !== undefined ? t.guardBlock : t.guard}
                </Button>
                <HelpTip label={diagnosis.details.block !== undefined ? t.guardBlock : t.guard}>
                  {t.guardHint({ world: isolate(inWorld.world ?? folder) })}
                </HelpTip>
              </span>
            )}
            {inWorld.world !== undefined && (
              <Button
                size="small"
                onClick={() => {
                  count('restore_world');
                  onOpenBackups();
                }}
              >
                {t.restoreWorld}
              </Button>
            )}
          </div>
          {guarding === 'done' && <Notice tone="info">{t.guardDone}</Notice>}
          {instance.guard && guarding !== 'done' && thing !== undefined && (
            <p className={styles.muted}>{t.guardOn}</p>
          )}
        </>
      )}
      {done.length > 0 && <Notice tone="info">{t.done}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {adding !== null && (
        <AddDialog
          target={{
            instance,
            versionId: adding.versionId,
            title: adding.title,
            kind: 'mod',
            replaces: null,
            world: null,
          }}
          onClose={() => {
            setAdding(null);
          }}
          onDone={() => {
            setUpdate(null);
          }}
        />
      )}
    </section>
  );
}
