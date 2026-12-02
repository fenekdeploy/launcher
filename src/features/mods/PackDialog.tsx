import { useEffect, useId, useRef, useState } from 'react';
import { ProgressBar } from '../../components/ProgressBar';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type {
  DuplicateProgress,
  InstanceSummary,
  ModsChanges,
  ModsPack,
  ModsPackReport,
  ModsProgress,
  ModsVersion,
} from '../../lib/contracts';
import { formatBytes, gameVersionName } from '../../lib/format';
import { describeIpcError, ipc, onModsProgress } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Dialog } from '../../components/Dialog';
import styles from './Mods.module.css';
import { markStep } from '../../lib/onboarding';
import { PackChanges } from './PackChanges';
import { PackPicker } from './PackPicker';
import { type PackPick, startPick, ticked, unticked } from './packPick';
import { withCopy } from '../undo/copyGuard';
import { duplicateFirst } from '../instances/duplicateFirst';

const metered = strings.metered;
const MIB = 1024 * 1024;
/** How often the catalog is asked while it prepares a pack. */
const POLL_MS = 3000;
const MAX_NAME = 64;

const FAILURES = [
  'bad_pack',
  'held',
  'unsupported_pack',
  'unsupported_host',
  'too_big',
  'hash_mismatch',
] as const;

/** Why the catalog could not prepare a pack, in the player's words. */
function packFailure(error: string | null): string {
  const t = strings.mods.pack.failures;
  return (FAILURES as readonly (string | null)[]).includes(error)
    ? t[error as (typeof FAILURES)[number]]
    : t.other;
}

type Stage =
  | { step: 'preparing' }
  | { step: 'ready' }
  | { step: 'creating' }
  | { step: 'duplicating'; name: string }
  | { step: 'installing'; instance: InstanceSummary }
  | { step: 'stopped'; instance: InstanceSummary }
  | { step: 'done'; instance: InstanceSummary; report: ModsPackReport };

function percent(progress: ModsProgress | null): number | null {
  if (progress === null) return null;
  if (progress.phase === 'downloading' && progress.totalBytes > 0) {
    return Math.min(100, Math.floor((progress.bytes / progress.totalBytes) * 100));
  }
  if (progress.phase === 'unpacking' && progress.totalFiles > 0) {
    return Math.min(100, Math.floor((progress.files / progress.totalFiles) * 100));
  }
  return null;
}

/**
 * Installing a modpack as a new installation (stage 3): the catalog
 * prepares the pack's files, the player names the installation, and the
 * launcher creates it and puts the files in. With `updating`, the version
 * goes into that installation made from the same pack, after a backup.
 */
export function PackDialog({
  title,
  version,
  updating = null,
  share = null,
  autoStart = false,
  duplicate = false,
  onClose,
  onDone,
  onOpenDuplicate,
}: {
  title: string;
  version: ModsVersion;
  updating?: InstanceSummary | null;
  /** The code the pack was shared by: a pack the catalog never shows. */
  share?: string | null;
  /** An update that starts once the pack is ready, unless it asks first on a metered
   * connection (Play of a pack whose updates go in without asking). */
  autoStart?: boolean;
  /** An update started this way goes into a duplicate made first. */
  duplicate?: boolean;
  onClose: () => void;
  /** The installation the pack went into: the duplicate for "First on a duplicate". */
  onDone: (instanceId: string) => void;
  /** Selects the duplicate an update went into; without it there is no such button. */
  onOpenDuplicate?: ((instanceId: string) => void) | undefined;
}) {
  const t = strings.mods.pack;
  const nameId = useId();
  const [pack, setPack] = useState<ModsPack | null>(null);
  const [stage, setStage] = useState<Stage>({ step: 'preparing' });
  const [error, setError] = useState<string | null>(null);
  // A shared pack's version number is when it was shared: its name alone.
  const [name, setName] = useState(
    (share === null ? `${title} ${version.number}` : title).trim().slice(0, MAX_NAME),
  );
  const [progress, setProgress] = useState<ModsProgress | null>(null);
  // What the player ticks before a new installation; null until the catalog
  // lists it, and then the pack goes in as the core decides (optional ones off).
  const [pick, setPick] = useState<PackPick | null>(null);
  const [picking, setPicking] = useState(false);
  const [picked, setPicked] = useState(false);
  const instanceId =
    stage.step === 'installing' || stage.step === 'stopped' || stage.step === 'done'
      ? stage.instance.id
      : null;
  // One installation however often the button is pressed.
  const createRequest = useRef(crypto.randomUUID());
  // What the update changes, under the pack's line (stage 3); nothing when the
  // catalog cannot tell.
  const [changes, setChanges] = useState<ModsChanges | null>(null);
  // Added mods the player unticked in the update window; sent only once the
  // player changed a tick, else the core's own rule (optional ones off) holds.
  const [newOff, setNewOff] = useState<ReadonlySet<string> | null>(null);
  const updatingId = updating?.id ?? null;
  const [copied, setCopied] = useState<DuplicateProgress | null>(null);
  // The duplicate the update went into ("First on a duplicate").
  const [intoDuplicate, setIntoDuplicate] = useState<InstanceSummary | null>(null);
  useEffect(() => {
    if (updatingId === null || autoStart) return undefined;
    let live = true;
    ipc
      .modsPackChanges(updatingId, version.id)
      .then((found) => {
        if (live) setChanges(found);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [updatingId, version.id, autoStart]);

  // Asked once to prepare, then looked at until it is ready or failed.
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = (prepare: boolean) => {
      ipc
        .modsPack(version.id, prepare)
        .then((found) => {
          if (!live) return;
          setPack(found);
          if (found.state === 'ready') {
            setStage({ step: 'ready' });
          } else if (found.state !== 'failed') {
            timer = setTimeout(() => {
              look(false);
            }, POLL_MS);
          }
        })
        .catch((e: unknown) => {
          if (live) setError(describeIpcError(e));
        });
    };
    look(true);
    return () => {
      live = false;
      if (timer !== undefined) clearTimeout(timer);
    };
  }, [version.id]);

  const ready = stage.step === 'ready';
  useEffect(() => {
    if (!ready || updatingId !== null) return undefined;
    let live = true;
    ipc
      .modsPackItems(version.id)
      .then((items) => {
        if (live && items.length > 0) setPick((now) => now ?? startPick(items));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [ready, updatingId, version.id]);

  useEffect(() => {
    if (instanceId === null) return undefined;
    return onModsProgress((p) => {
      if (p.instanceId === instanceId) setProgress(p);
    });
  }, [instanceId]);

  const apply = (instance: InstanceSummary) => {
    setError(null);
    setProgress(null);
    setStage({ step: 'installing', instance });
    const payload = {
      instanceId: instance.id,
      version: version.id,
      ...(share === null ? {} : { share }),
      ...(updating === null && pick !== null ? { off: unticked(pick) } : {}),
      ...(updating !== null && newOff !== null ? { off: [...newOff].sort() } : {}),
    };
    (updating !== null
      ? withCopy(instance.id, (withoutCopy) => ipc.modsUpdatePack({ ...payload, withoutCopy }))
      : ipc.modsApplyPack(payload)
    )
      .then((report) => {
        setStage({ step: 'done', instance, report });
        onDone(instance.id);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'stopped', instance });
      });
  };

  const install = () => {
    setError(null);
    setStage({ step: 'creating' });
    ipc
      .modsCreatePackInstance(
        { version: version.id, displayName: name.trim() },
        createRequest.current,
      )
      .then((made) => {
        markStep('mod');
        apply(made);
      })
      .catch((e: unknown) => {
        // A recorded failure would be replayed for the same request.
        createRequest.current = crypto.randomUUID();
        setError(describeIpcError(e));
        setStage({ step: 'ready' });
      });
  };

  // "First on a duplicate": the duplicate first, then the update goes into it.
  const firstOnDuplicate = (original: InstanceSummary) => {
    setError(null);
    setCopied(null);
    setStage({ step: 'duplicating', name: original.displayName });
    duplicateFirst(original, setCopied)
      .then((made) => {
        setIntoDuplicate(made);
        apply(made);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'ready' });
      });
  };

  const started = useRef(false);
  useEffect(() => {
    if (!autoStart || started.current || updating === null) return;
    if (stage.step !== 'ready' || pack === null || pack.approval !== null) return;
    started.current = true;
    queueMicrotask(() => {
      if (duplicate) firstOnDuplicate(updating);
      else apply(updating);
    });
  });

  const busy =
    stage.step === 'creating' || stage.step === 'installing' || stage.step === 'duplicating';
  const close = () => {
    if (!busy) onClose();
  };
  const shown = percent(progress);
  const loaders = strings.loaders.names;
  const nameOk = name.trim().length > 0 && name.trim().length <= MAX_NAME;

  return (
    <Dialog
      title={
        picking && pick !== null
          ? t.pick.title
          : updating !== null
            ? t.updateTitle({ title })
            : t.title({ title })
      }
      onClose={close}
      wide
    >
      {picking && pick !== null && stage.step === 'ready' ? (
        <PackPicker
          pick={pick}
          onChange={setPick}
          onDone={() => {
            setPicked(true);
            setPicking(false);
          }}
        />
      ) : (
        <>
          {stage.step === 'preparing' &&
            (pack?.state === 'failed' ? (
              <Notice tone="danger">{packFailure(pack.error)}</Notice>
            ) : (
              error === null && (
                <p role="status">
                  {pack !== null && pack.total > 0
                    ? t.fetching({ kept: pack.kept, total: pack.total })
                    : t.preparing}
                </p>
              )
            ))}

          {stage.step !== 'preparing' && pack !== null && stage.step !== 'done' && (
            <>
              <p>
                {strings.loaders.game({ version: gameVersionName(pack.game ?? '') })}
                {' · '}
                {pack.loader === null
                  ? t.noLoader
                  : `${loaders[pack.loader.kind]} ${pack.loader.version}`}
                {' · '}
                {t.mods({ count: pack.mods })}
              </p>
              <p className={styles.muted}>
                {t.size({ size: formatBytes(pack.totalBytes) })}
                {pack.skipped > 0 && ` ${t.skipped({ count: pack.skipped })}`}
              </p>
            </>
          )}

          {stage.step === 'ready' && pack !== null && (
            <>
              {updating !== null ? (
                <>
                  {changes !== null && (
                    <PackChanges
                      changes={changes}
                      ticks={{
                        off:
                          newOff ??
                          new Set(
                            changes.added.flatMap((a) =>
                              a.optional === true ? (a.paths ?? []) : [],
                            ),
                          ),
                        onToggle: (paths, on) => {
                          setNewOff((now) => {
                            const next = new Set(
                              now ??
                                changes.added.flatMap((a) =>
                                  a.optional === true ? (a.paths ?? []) : [],
                                ),
                            );
                            for (const p of paths) {
                              if (on) next.delete(p);
                              else next.add(p);
                            }
                            return next;
                          });
                        },
                      }}
                    />
                  )}
                  <Notice tone="info" dismissKey="mods.packUpdateBackup">
                    {t.updateNote}
                  </Notice>
                </>
              ) : (
                <div className={styles.field}>
                  <label htmlFor={nameId}>{t.name}</label>
                  <input
                    id={nameId}
                    className={forms.input}
                    value={name}
                    maxLength={MAX_NAME}
                    onChange={(event) => {
                      setName(event.target.value);
                    }}
                  />
                </div>
              )}
              {updating === null && pick !== null && (
                <p className={[styles.muted, styles.pickLine].join(' ')}>
                  <span>
                    {ticked(pick) === pick.items.length
                      ? t.pickAll({ total: pick.items.length })
                      : t.pickSome({ on: ticked(pick), total: pick.items.length })}
                  </span>
                  <Button
                    size="small"
                    variant="ghost"
                    onClick={() => {
                      setPicking(true);
                    }}
                  >
                    {picked ? t.pickChange : t.pickOpen}
                  </Button>
                </p>
              )}
              {pack.approval !== null && (
                <Notice tone="warning">
                  <p>
                    <strong>
                      {metered.approvalTitle({ size: formatBytes(pack.approval.bytes) })}
                    </strong>
                  </p>
                  <p>
                    {pack.approval.reason === 'over_limit'
                      ? metered.approvalOverLimit({
                          size: formatBytes(pack.approval.bytes),
                          used: formatBytes(pack.approval.monthBytes),
                          limit: formatBytes(pack.approval.monthlyLimitMib * MIB),
                        })
                      : metered.approvalLarge({
                          files: pack.approval.files,
                          size: formatBytes(pack.approval.bytes),
                        })}
                  </p>
                </Notice>
              )}
            </>
          )}

          {stage.step === 'creating' && <p role="status">{t.creating}</p>}

          {stage.step === 'duplicating' && (
            <div role="status" className={styles.progress}>
              <p>
                {strings.duplicateInstance.making({
                  name: stage.name,
                  done: formatBytes(copied?.bytes ?? 0),
                  total: formatBytes(copied?.totalBytes ?? 0),
                })}
              </p>
              <ProgressBar
                max={copied === null || copied.totalBytes === 0 ? 1 : copied.totalBytes}
                value={copied?.bytes ?? 0}
                label={strings.duplicateInstance.action}
              />
            </div>
          )}

          {stage.step === 'installing' && (
            <div role="status" className={styles.progress}>
              <p>
                {progress?.phase === 'downloading'
                  ? strings.mods.add.downloading({
                      files: progress.files,
                      total: progress.totalFiles,
                    })
                  : progress?.phase === 'unpacking'
                    ? t.unpacking({ files: progress.files, total: progress.totalFiles })
                    : strings.mods.add.starting}
              </p>
              {shown !== null && (
                <ProgressBar max={100} value={shown} label={strings.mods.add.progress} />
              )}
            </div>
          )}

          {stage.step === 'stopped' && (
            <Notice tone="info">{updating !== null ? t.updateStopped : t.stopped}</Notice>
          )}

          {stage.step === 'done' && (
            <Notice tone="info">
              <p>
                {updating === null
                  ? t.done({ name: stage.instance.displayName })
                  : share === null
                    ? t.updated({ version: version.number })
                    : t.updatedShared}
              </p>
              {stage.report.keptYours > 0 && (
                <p>{t.keptYours({ count: stage.report.keptYours })}</p>
              )}
              {stage.report.leftOut > 0 && <p>{t.leftOut({ count: stage.report.leftOut })}</p>}
              {stage.report.removedByYou > 0 && (
                <p>{t.removedByYou({ count: stage.report.removedByYou })}</p>
              )}
              {stage.report.pinned > 0 && <p>{t.pinnedKept({ count: stage.report.pinned })}</p>}
              {intoDuplicate !== null && updating !== null && (
                <p>
                  {strings.duplicateInstance.updatedInDuplicate({
                    name: intoDuplicate.displayName,
                    original: updating.displayName,
                  })}
                </p>
              )}
            </Notice>
          )}

          {error !== null && <Notice tone="danger">{error}</Notice>}

          <div className={forms.actions}>
            {stage.step === 'ready' &&
              (updating !== null ? (
                <>
                  <Button
                    variant="primary"
                    onClick={() => {
                      apply(updating);
                    }}
                  >
                    {t.updateStart}
                  </Button>
                  <Button
                    onClick={() => {
                      firstOnDuplicate(updating);
                    }}
                  >
                    {strings.duplicateInstance.firstOnDuplicate}
                  </Button>
                </>
              ) : (
                <Button variant="primary" disabled={!nameOk} onClick={install}>
                  {t.start}
                </Button>
              ))}
            {stage.step === 'installing' && (
              <Button
                onClick={() => {
                  void ipc.modsCancel(stage.instance.id).catch(() => undefined);
                }}
              >
                {strings.mods.add.stop}
              </Button>
            )}
            {stage.step === 'duplicating' && updating !== null && (
              <Button
                onClick={() => {
                  void ipc.modsCancel(updating.id).catch(() => undefined);
                }}
              >
                {strings.duplicateInstance.stop}
              </Button>
            )}
            {stage.step === 'done' && intoDuplicate !== null && onOpenDuplicate !== undefined && (
              <Button
                onClick={() => {
                  onOpenDuplicate(intoDuplicate.id);
                }}
              >
                {strings.duplicateInstance.openDuplicate}
              </Button>
            )}
            {stage.step === 'stopped' && (
              <Button
                variant="primary"
                onClick={() => {
                  apply(stage.instance);
                }}
              >
                {t.retry}
              </Button>
            )}
            {!busy && (
              <Button variant={stage.step === 'done' ? 'primary' : 'secondary'} onClick={onClose}>
                {stage.step === 'done' ? t.close : strings.mods.add.cancel}
              </Button>
            )}
          </div>
        </>
      )}
    </Dialog>
  );
}
