import { useCallback, useEffect, useId, useRef, useState } from 'react';
import type { MenuItem } from '../../../app/MoreMenu';
import { Button } from '../../../components/Button';
import { Confirm } from '../../../components/Confirm';
import { Dialog } from '../../../components/Dialog';
import dialog from '../../../components/Dialog.module.css';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import type {
  InstanceSaves as Saves,
  InstanceSummary,
  SaveSummary,
  SaveSync,
  UserData,
} from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { fitName } from '../duplicateName';
import { strings } from '../../../lib/strings';
import { PICTURE_FILE_BYTES, squarePng } from '../icons/squarePicture';
import instanceStyles from '../Instances.module.css';
import { onPhone } from '../onPhone';
import { PlayElsewhere } from '../PlayElsewhere';
import { SaveDatapacks } from './SaveDatapacks';
import { SaveInfo } from './SaveInfo';
import { SAVE_NAME_CHARS, SaveRename } from './SaveRename';
import { SaveRow } from './SaveRow';
import styles from './Saves.module.css';

const t = strings.details.saves;
const td = strings.details;
/** Worlds on the page itself; the rest are in "All worlds". */
const SHOWN = 3;

/** A line over the list: what was done, with "Bring back" after a delete. */
interface Told {
  tone: 'info' | 'danger';
  text: string;
  /** The backup a deleted world comes back from. */
  undo?: { backupId: string; name: string };
}

/**
 * The installation's worlds ("Installation worlds"): the last played three with
 * what each is, "Play" straight into one, its details and its menu (copy, icon,
 * zip, another installation, delete with "Bring back"), and "All worlds" with "Add
 * from zip". Changes wait while the installation is held (`busy`); the core refuses them then too.
 */
export function InstanceSaves({
  instance,
  data,
  instances = [],
  busy = false,
  onShare,
}: {
  instance: InstanceSummary;
  data: UserData | null;
  instances?: readonly InstanceSummary[];
  busy?: boolean;
  /** Opens the "Share" screen for a world, as a map. */
  onShare?: ((folder: string) => void) | undefined;
}) {
  const headingId = useId();
  const [saves, setSaves] = useState<Saves | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const [told, setTold] = useState<Told | null>(null);
  const [working, setWorking] = useState(false);
  const [info, setInfo] = useState<SaveSummary | null>(null);
  const [all, setAll] = useState(false);
  const [removing, setRemoving] = useState<SaveSummary | null>(null);
  const [withoutCopy, setWithoutCopy] = useState<string | null>(null);
  const [elsewhere, setElsewhere] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<SaveSummary | null>(null);
  const [packsOf, setPacksOf] = useState<SaveSummary | null>(null);
  const iconFor = useRef<SaveSummary | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  const instanceId = instance.id;
  // The folders the page knows of: a change there (a game made a world) reads again.
  const known = data === null ? '' : data.worlds.join('\n');

  useEffect(() => {
    let live = true;
    ipc.instanceSaves(instanceId).then(
      (found) => {
        if (!live) return;
        setSaves(found);
        setLoadError(null);
      },
      (error: unknown) => {
        if (live) setLoadError(describeIpcError(error));
      },
    );
    return () => {
      live = false;
    };
  }, [instanceId, round, known]);

  const reload = useCallback(() => {
    setRound((n) => n + 1);
  }, []);
  const disabled = busy || working;

  /** Runs a change, says how it went and reads the worlds again. */
  const change = useCallback(
    async (work: () => Promise<Told | null>) => {
      if (busy) {
        setTold({ tone: 'danger', text: t.busy });
        return;
      }
      setWorking(true);
      try {
        const done = await work();
        if (done !== null) setTold(done);
      } catch (error) {
        setTold({ tone: 'danger', text: describeIpcError(error) });
      } finally {
        setWorking(false);
        reload();
      }
    },
    [busy, reload],
  );

  const play = (world: SaveSummary) => {
    void change(async () => {
      await ipc.launchWorld(instanceId, world.folder);
      return null;
    });
  };

  const remove = (world: SaveSummary, noCopy: boolean) => {
    void change(async () => {
      const result = await ipc.saveDelete(instanceId, world.folder, noCopy);
      setRemoving(null);
      if (!result.deleted) {
        setWithoutCopy(result.copyFailed ?? '');
        setRemoving(world);
        return null;
      }
      setWithoutCopy(null);
      const left = result.leftFiles === true ? ` ${t.remove.leftFiles}` : '';
      return result.backupId === null
        ? { tone: 'info', text: t.remove.deletedNoCopy({ name: world.name }) + left }
        : {
            tone: 'info',
            text: t.remove.deleted({ name: world.name }) + left,
            undo: { backupId: result.backupId, name: world.name },
          };
    });
  };

  const syncOf = (world: SaveSummary): SaveSync | null => saves?.sync[world.folder] ?? null;

  const entries = (world: SaveSummary): MenuItem[] => [
    ...(onShare === undefined
      ? []
      : [
          {
            kind: 'item' as const,
            key: 'share',
            label: strings.mods.ownShare.button,
            onSelect: () => {
              onShare(world.folder);
            },
          },
        ]),
    {
      kind: 'item',
      key: 'details',
      label: t.menu.details,
      onSelect: () => {
        setInfo(world);
      },
    },
    {
      kind: 'item',
      key: 'rename',
      label: t.menu.rename,
      onSelect: () => {
        setRenaming(world);
      },
    },
    {
      kind: 'item',
      key: 'copy',
      label: t.menu.copy,
      onSelect: () => {
        void change(async () => {
          // The added words stay; a long name is cut to make room for them.
          const name = fitName(t.copyName({ name: world.name }), world.name, SAVE_NAME_CHARS);
          await ipc.saveDuplicate(instanceId, world.folder, name);
          return { tone: 'info', text: t.copied({ name }) };
        });
      },
    },
    {
      kind: 'item',
      key: 'icon',
      label: t.menu.icon,
      onSelect: () => {
        iconFor.current = world;
        picker.current?.click();
      },
    },
    {
      kind: 'item',
      key: 'datapacks',
      label: t.menu.datapacks,
      onSelect: () => {
        setPacksOf(world);
      },
    },
    {
      kind: 'item',
      key: 'zip',
      label: t.menu.zip,
      onSelect: () => {
        void change(async () => {
          const saved = await ipc.saveExport(instanceId, world.folder, world.name, t.zipTitle);
          return saved.saved && saved.fileName !== null
            ? { tone: 'info', text: t.zipSaved({ file: saved.fileName }) }
            : null;
        });
      },
    },
    // A phone's share sheet for the same zip.
    ...(onPhone()
      ? [
          {
            kind: 'item' as const,
            key: 'shareZip',
            label: strings.phoneFiles.shareZip,
            onSelect: () => {
              void change(async () => {
                await ipc.saveExport(instanceId, world.folder, world.name, t.zipTitle, true);
                return null;
              });
            },
          },
        ]
      : []),
    ...(instances.length > 1
      ? [
          {
            kind: 'item' as const,
            key: 'elsewhere',
            label: t.menu.elsewhere,
            onSelect: () => {
              setElsewhere(world.folder);
            },
          },
        ]
      : []),
    // A world of a synced installation can stay on this device only.
    ...(syncOf(world) === null
      ? []
      : [
          {
            kind: 'item' as const,
            key: 'sync',
            label: syncOf(world)?.state === 'hereOnly' ? t.menu.syncOn : t.menu.syncOff,
            onSelect: () => {
              const keep = syncOf(world)?.state !== 'hereOnly';
              void change(async () => {
                await ipc.syncWorldKeepHere(instanceId, world.folder, keep);
                return {
                  tone: 'info',
                  text: keep ? t.syncOff({ name: world.name }) : t.syncOn({ name: world.name }),
                };
              });
            },
          },
        ]),
    { kind: 'separator', key: 'sep' },
    {
      kind: 'item',
      key: 'delete',
      label: t.menu.delete,
      danger: true,
      onSelect: () => {
        setWithoutCopy(null);
        setRemoving(world);
      },
    },
  ];

  const rows = (list: readonly SaveSummary[]) => (
    <ul className={styles.list}>
      {list.map((world) => (
        <SaveRow
          key={world.folder}
          world={world}
          sync={syncOf(world)}
          quickPlay={saves?.quickPlay ?? false}
          disabled={disabled}
          onInfo={() => {
            setInfo(world);
          }}
          onPlay={() => {
            play(world);
          }}
          entries={entries(world)}
        />
      ))}
    </ul>
  );

  const question = removing !== null && (
    <Confirm
      label={t.remove.title({ name: removing.name })}
      action={withoutCopy === null ? t.remove.confirm : t.remove.without}
      cancel={t.remove.cancel}
      pending={working}
      held={busy}
      onYes={() => {
        remove(removing, withoutCopy !== null);
      }}
      onNo={() => {
        setRemoving(null);
        setWithoutCopy(null);
      }}
    >
      <p>
        <strong>{t.remove.title({ name: removing.name })}</strong>
      </p>
      <p>{withoutCopy === null ? t.remove.body : t.remove.copyFailed({ reason: withoutCopy })}</p>
    </Confirm>
  );

  const list = saves?.worlds ?? [];
  const shown = list.slice(0, SHOWN);
  const total = saves?.total ?? data?.worlds.length ?? 0;
  if (saves === null && loadError === null && data === null) return null;

  return (
    <section className={instanceStyles.strip} aria-labelledby={headingId}>
      <div className={instanceStyles.blockHead}>
        <h4 id={headingId} className={instanceStyles.blockTitle}>
          {td.worldsTitle}
        </h4>
        {total > 0 ? (
          <button
            type="button"
            className={instanceStyles.folderLink}
            onClick={() => {
              setAll(true);
            }}
          >
            <Icon name="worlds" size={16} />
            {t.allCount({ count: total })}
          </button>
        ) : (
          <FolderLink instanceId={instanceId} label={td.worldsFolder} />
        )}
      </div>
      {told !== null && (
        <Notice tone={told.tone}>
          <span className={styles.told}>
            <span>{told.text}</span>
            {told.undo !== undefined && (
              <Button
                size="small"
                aria-disabled={disabled || undefined}
                onClick={() => {
                  const undo = told.undo;
                  if (disabled || undo === undefined) return;
                  void change(async () => {
                    await ipc.saveUndelete(instanceId, undo.backupId);
                    return { tone: 'info', text: t.remove.restored({ name: undo.name }) };
                  });
                }}
              >
                <Icon name="undo" size={16} />
                {t.remove.undo}
              </Button>
            )}
          </span>
        </Notice>
      )}
      {loadError !== null && <Notice tone="danger">{loadError}</Notice>}
      {Object.values(saves?.sync ?? {}).some((s) => s.state === 'openElsewhere') && (
        <Notice tone="warning">{t.sync.openNotice}</Notice>
      )}
      {(saves?.worlds.length ?? data?.worlds.length) === 0 && (
        <p className={instanceStyles.hint}>{td.worldsNone}</p>
      )}
      {shown.length > 0 && rows(shown)}
      {!all && question}
      <input
        ref={picker}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        hidden
        aria-label={t.iconTitle}
        onChange={(event) => {
          const file = event.target.files?.[0];
          const world = iconFor.current;
          event.target.value = '';
          if (file === undefined || world === null) return;
          void change(async () => {
            const png = file.size <= PICTURE_FILE_BYTES ? await squarePng(file, 64) : null;
            if (png === null) return { tone: 'danger', text: t.iconBad };
            await ipc.saveSetIcon(instanceId, world.folder, png);
            return { tone: 'info', text: t.iconSet({ name: world.name }) };
          });
        }}
      />
      {info !== null && (
        <SaveInfo
          instanceId={instanceId}
          world={info}
          quickPlay={saves?.quickPlay ?? false}
          disabled={disabled}
          onPlay={() => {
            setInfo(null);
            play(info);
          }}
          onClose={() => {
            setInfo(null);
          }}
          onChanged={reload}
        />
      )}
      {all && (
        <Dialog
          title={t.all.title({ name: instance.displayName })}
          onClose={() => {
            setAll(false);
          }}
          wide
        >
          <div className={styles.allActions}>
            <Button
              size="small"
              aria-disabled={disabled || undefined}
              onClick={() => {
                void change(async () => {
                  const added = await ipc.saveImportZip(instanceId, t.all.pickTitle);
                  return added === null
                    ? null
                    : { tone: 'info', text: t.all.added({ name: added }) };
                });
              }}
            >
              <Icon name="import" size={16} />
              {t.all.addZip}
            </Button>
            <FolderLink instanceId={instanceId} label={t.all.folder} button />
          </div>
          {told !== null && (
            <Notice tone={told.tone}>
              <span>{told.text}</span>
            </Notice>
          )}
          {rows(list)}
          {saves !== null && saves.total > list.length && (
            <p className={dialog.hint}>{t.all.more({ shown: list.length, total: saves.total })}</p>
          )}
          {question}
        </Dialog>
      )}
      {renaming !== null && (
        <SaveRename
          world={renaming}
          disabled={disabled}
          onRename={async (name) => {
            await ipc.saveRename(instanceId, renaming.folder, name);
            setTold({ tone: 'info', text: t.rename.done({ name }) });
            reload();
          }}
          onClose={() => {
            setRenaming(null);
          }}
        />
      )}
      {packsOf !== null && (
        <SaveDatapacks
          instanceId={instanceId}
          world={packsOf}
          disabled={disabled}
          onClose={() => {
            setPacksOf(null);
          }}
        />
      )}
      {elsewhere !== null && (
        <PlayElsewhere
          instance={instance}
          world={elsewhere}
          instances={instances}
          onClose={() => {
            setElsewhere(null);
          }}
        />
      )}
    </section>
  );
}

/** The installation's worlds folder: as a link in the head, or a button in "All worlds". */
function FolderLink({
  instanceId,
  label,
  button = false,
}: {
  instanceId: string;
  label: string;
  button?: boolean;
}) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const open = () => {
    if (pending) return;
    setPending(true);
    setError(null);
    ipc
      .openInstanceFolder(instanceId, crypto.randomUUID(), 'saves')
      .catch((failed: unknown) => {
        setError(describeIpcError(failed));
      })
      .finally(() => {
        setPending(false);
      });
  };
  return (
    <>
      {button ? (
        <Button size="small" aria-disabled={pending || undefined} onClick={open}>
          <Icon name="folder" size={16} />
          {label}
        </Button>
      ) : (
        <button
          type="button"
          className={instanceStyles.folderLink}
          aria-disabled={pending || undefined}
          onClick={open}
        >
          <Icon name="folder" size={16} />
          {label}
        </button>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </>
  );
}
