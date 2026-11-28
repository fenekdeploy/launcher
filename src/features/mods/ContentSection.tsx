import buttons from '../../components/Button.module.css';
import { onPhone } from '../instances/onPhone';
import { MoreMenu } from '../../app/MoreMenu';
import { Loading, LoadingGrid } from '../../components/Loading';
import { EmptyContent } from './EmptyContent';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import forms from '../../components/forms.module.css';
import { Choice } from '../../components/Choice';
import { Confirm } from '../../components/Confirm';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Switch } from '../../components/Switch';
import { Tag } from '../../components/Tag';
import { useFocusBack } from '../../components/useFocusBack';
import type {
  ContentIdentified,
  ContentItem,
  ContentUpdate,
  ContentView,
  InstanceSummary,
  ModsFolderCheck,
  ModsKind,
  ModsNeededBy,
  ModsOwnMod,
  ModsPackNewest,
  ModsVersion,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { ProjectIcon } from './CatalogTile';
import { ExportDialog } from './ExportDialog';
import { SaveInstalledDialog } from './favs/SaveInstalledDialog';
import { ImportBand } from './ImportReport';
import { PublishDialog } from './PublishDialog';
import { ShareCodeDialog } from './ShareCodeDialog';
import { isolate } from './helpers';
import { PackCodeDialog } from './PackCodeDialog';
import { PackDialog } from './PackDialog';
import { updateEach } from './updateAll';
import { duplicateFirst } from '../instances/duplicateFirst';
import { FixableProblems } from './FixableProblems';
import { LinksDialog } from './LinksDialog';
import { MoodNews } from '../instances/moods/MoodNews';
import catalog from './Catalog.module.css';
import styles from './Mods.module.css';
import { withCopy } from '../undo/copyGuard';

const FOLDERS = ['mods', 'resourcepacks', 'shaderpacks', 'datapacks'] as const;

/** A file's row stays while it is turned off or on (its path gains or loses ".disabled"). */
const rowName = (item: ContentItem) => JSON.stringify([item.world, item.folder, item.name]);

/** A path as when the file is on: an offer or a name found for a file follows it when it is turned off or on. */
const onPath = (path: string) =>
  path.endsWith('.disabled') ? path.slice(0, -'.disabled'.length) : path;

/** Where an update stands while "Update all" runs. */
interface Batch {
  done: number;
  total: number;
  failed: number;
}

/** "First on a duplicate" for the mod updates: the copy, then the updates in it. */
type DuplicateRun =
  | { step: 'copying'; bytes: number; totalBytes: number }
  | { step: 'updating'; done: number; total: number }
  | { step: 'done'; duplicate: InstanceSummary; failed: number };

/** A shared pack's version number is when it was shared (`share::meta`), not a name. */
function shareTime(number: string): boolean {
  return /^\d{10}$/.test(number);
}

interface Props {
  instance: InstanceSummary;
  onOpen: (projectId: string) => void;
  /** Opens the add dialog for a newer version that replaces this file. */
  onUpdate: (update: ContentUpdate, title: string, world: string | null) => void;
  /** Opens a section of the catalog, from the empty list. */
  onBrowse: (section: ModsKind) => void;
  /** Bumped by the parent after an install, to read the folder again. */
  revision: number;
}

function Row({
  item,
  update,
  known,
  own,
  waiting,
  pending,
  onCheck,
  onToggle,
  onRemove,
  onOpen,
  onUpdate,
  onPin,
  unusedLibrary,
  onLinks,
}: {
  item: ContentItem;
  update: ContentUpdate | undefined;
  known: ContentIdentified | undefined;
  /** The name and version a jar the launcher did not install gives itself. */
  own: ModsOwnMod | undefined;
  /** Something else holds the installation (the game runs, it installs): nothing changes. */
  waiting: boolean;
  /** A change on this tab goes: the controls wait for it but keep the focus. */
  pending: boolean;
  /** Which mods need this one, before it is turned off or removed. */
  onCheck: () => Promise<ModsNeededBy | null>;
  onToggle: () => void;
  /** Removes the file, and these files with it. */
  onRemove: (also: string[]) => void;
  onOpen: (projectId: string) => void;
  /** Opens the newer version, named as the row names the file. */
  onUpdate: (title: string) => void;
  /** Pins the file against updates, or unpins it. */
  onPin: () => void;
  /** Added because another mod needed it, and no turned-on mod needs it now. */
  unusedLibrary: boolean;
  /** Opens what the mod needs and what needs it. */
  onLinks: () => void;
}) {
  const t = strings.mods.content;
  // Asking before turning a mod off (when others need it) or removing a file.
  const [asking, setAsking] = useState<'off' | 'remove' | null>(null);
  // What asked last: the focus goes back to it when the question closes.
  const [askedBy, setAskedBy] = useState<'off' | 'remove'>('remove');
  const [needs, setNeeds] = useState<ModsNeededBy | null>(null);
  const [checkingNeeds, setCheckingNeeds] = useState(false);
  const [alsoUnused, setAlsoUnused] = useState(true);
  const titleId = useId();
  const switchInput = useRef<HTMLInputElement>(null);
  const removeButton = useRef<HTMLButtonElement>(null);
  useFocusBack(
    asking,
    ...(askedBy === 'off' ? [switchInput, removeButton] : [removeButton, switchInput]),
  );
  const isMod = item.folder === 'mods' && !item.directory;
  const ask = (then: (found: ModsNeededBy | null) => void) => {
    if (!isMod) {
      then(null);
      return;
    }
    setCheckingNeeds(true);
    void onCheck()
      .catch(() => null)
      .then((found) => {
        setCheckingNeeds(false);
        then(found);
      });
  };
  const toggle = () => {
    if (!item.enabled) {
      onToggle();
      return;
    }
    ask((found) => {
      if (found === null || (found.neededBy.length === 0 && (found.worlds ?? []).length === 0)) {
        onToggle();
      } else {
        setNeeds(found);
        setAskedBy('off');
        setAsking('off');
      }
    });
  };
  const stopAsking = () => {
    setAsking(null);
    setNeeds(null);
  };
  const neededBy = needs !== null && needs.neededBy.length > 0 ? needs.neededBy : null;
  const inWorlds = needs !== null && (needs.worlds ?? []).length > 0 ? needs.worlds : null;
  const unused =
    asking === 'remove' && needs !== null && needs.unused.length > 0 ? needs.unused : null;
  // A file the launcher did not install (a modpack's, the player's) is
  // named as the catalog shows it; one the catalog does not know, by the
  // name and version its mod gives itself, else by its file name.
  const title = item.title ?? known?.title ?? own?.name ?? item.name;
  const versionNumber = item.versionNumber ?? known?.versionNumber ?? own?.version ?? null;
  const project = item.projectId ?? known?.projectId ?? null;
  const source = item.source ?? known?.source ?? null;
  return (
    <li className={styles.item}>
      <ProjectIcon
        hit={{ icon: item.icon ?? known?.icon ?? null, title, slug: item.name }}
        className={styles.itemIcon}
      />
      <span className={styles.itemName}>
        <bdi id={titleId}>{title}</bdi>
        {versionNumber !== null && (
          <span className={styles.itemVersion}>
            <bdi>{versionNumber}</bdi>
          </span>
        )}
        {item.pinned && (
          <span className={styles.itemPin} title={t.pinnedHint}>
            <Icon name="pin" size={14} />
            <span className={catalog.visuallyHidden}>{t.pinnedHint}</span>
          </span>
        )}
        {!item.enabled && <Tag>{t.off}</Tag>}
        {item.dependency &&
          (unusedLibrary ? <Tag tone="warning">{t.unusedLibrary}</Tag> : <Tag>{t.dependency}</Tag>)}
        {item.fromPack ? <Tag>{t.fromPack}</Tag> : item.projectId === null && <Tag>{t.byHand}</Tag>}
        {update !== undefined && (
          <Tag tone="warning">{t.updateTo({ version: isolate(update.toNumber) })}</Tag>
        )}
      </span>
      <span className={styles.itemMeta}>
        {source !== null && `${isolate(strings.mods.sources[source])} · `}
        <bdi dir="ltr">{item.path}</bdi>
        {/* "1.3 MiB" stays whole right to left. */}
        {!item.directory && ` · ${isolate(formatBytes(item.size))}`}
        {item.world !== null && ` · ${t.inWorld({ world: isolate(item.world) })}`}
      </span>
      {/* The buttons repeat in every row: each is described by its row's name. */}
      <span className={styles.itemControls}>
        {!item.directory && (
          <Switch
            className={styles.itemSwitch}
            inputRef={switchInput}
            checked={item.enabled}
            disabled={waiting}
            pending={pending || checkingNeeds || asking !== null}
            onChange={toggle}
            label={
              <>
                <span className={catalog.visuallyHidden}>{t.toggle({ name: isolate(title) })}</span>
                <span aria-hidden="true">{t.on}</span>
              </>
            }
          />
        )}
        <span className={styles.itemActions}>
          {update !== undefined && (
            <Button
              size="small"
              aria-describedby={titleId}
              disabled={waiting}
              aria-disabled={pending || undefined}
              onClick={() => {
                if (!pending) onUpdate(title);
              }}
            >
              {t.update}
            </Button>
          )}
          {project !== null && (
            <Button
              size="small"
              aria-describedby={titleId}
              onClick={() => {
                onOpen(project);
              }}
            >
              {t.open}
            </Button>
          )}
          {isMod && (
            <Button size="small" variant="ghost" aria-describedby={titleId} onClick={onLinks}>
              {t.links}
            </Button>
          )}
          {!item.directory && (
            <Button
              size="small"
              variant="ghost"
              aria-pressed={item.pinned}
              aria-describedby={titleId}
              aria-label={item.pinned ? t.unpin : t.pin}
              title={item.pinned ? t.unpin : t.pin}
              disabled={waiting}
              aria-disabled={pending || undefined}
              onClick={() => {
                if (!pending) onPin();
              }}
            >
              <Icon name="pin" size={16} />
            </Button>
          )}
          {!item.directory && asking === null && (
            <Button
              ref={removeButton}
              size="small"
              aria-describedby={titleId}
              disabled={waiting}
              aria-disabled={pending || checkingNeeds || undefined}
              onClick={() => {
                if (pending || checkingNeeds) return;
                ask((found) => {
                  setNeeds(found);
                  setAlsoUnused(true);
                  setAskedBy('remove');
                  setAsking('remove');
                });
              }}
            >
              {t.remove}
            </Button>
          )}
        </span>
      </span>
      {checkingNeeds && (
        <p role="status" className={styles.itemWide}>
          {t.checkingNeeds}
        </p>
      )}
      {asking !== null && (
        <div className={styles.itemWide}>
          <Confirm
            label={title}
            action={asking === 'off' ? t.turnOffAnyway : t.confirmRemove}
            actionVariant={asking === 'off' ? 'primary' : 'danger'}
            cancel={t.cancel}
            // The answer closes the question at once; while something else runs it
            // waits, and Cancel still closes.
            pending={false}
            held={waiting || pending}
            onYes={() => {
              const also = unused !== null && alsoUnused ? unused.map((u) => u.path) : [];
              const wanted = asking;
              stopAsking();
              if (wanted === 'off') onToggle();
              else onRemove(also);
            }}
            onNo={stopAsking}
          >
            {asking === 'remove' && <p>{t.removeQuestion({ name: isolate(title) })}</p>}
            {neededBy !== null && <p>{t.neededBy({ names: neededBy.map(isolate).join(', ') })}</p>}
            {inWorlds && <p>{t.inWorlds({ worlds: inWorlds.map(isolate).join(', ') })}</p>}
            {unused !== null && (
              <Choice
                type="checkbox"
                checked={alsoUnused}
                title={t.alsoRemove({ names: unused.map((u) => isolate(u.title)).join(', ') })}
                onChange={(event) => {
                  setAlsoUnused(event.target.checked);
                }}
              />
            )}
          </Confirm>
        </div>
      )}
    </li>
  );
}

/**
 * The content of an installation's game folder: turn files on or off,
 * remove them, and update what the catalog knows.
 */
export function ContentSection({ instance, onOpen, onUpdate, onBrowse, revision }: Props) {
  const t = strings.mods.content;
  const id = instance.id;
  const [view, setView] = useState<ContentView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  // Offers for the folder as it was at `revision`: a file turned off or on keeps its
  // offer, one removed takes it away.
  const [checked, setChecked] = useState<{
    revision: number;
    updates: ContentUpdate[];
  } | null>(null);
  // What the modpack the installation was made from has newer: asked when the
  // tab opens and with each check; `failed` when a check could not tell.
  const [packCheck, setPackCheck] = useState<{
    revision: number;
    versionId: string;
    found: ModsPackNewest | { state: 'failed' };
  } | null>(null);
  // What the catalog recognized at the last look at the folder, so a
  // modpack's files show their titles and icons without a check.
  const [named, setNamed] = useState<{ id: string; known: ContentIdentified[] } | null>(null);
  const known = named?.id === id ? named.known : [];
  // What the mods' jars say, read after the list: it never holds the list up.
  const [jars, setJars] = useState<({ id: string } & ModsFolderCheck) | null>(null);
  const jarsAsked = useRef(0);
  const read = jars?.id === id ? jars : null;
  const [checking, setChecking] = useState(false);
  const [batch, setBatch] = useState<Batch | null>(null);
  const [duplicateRun, setDuplicateRun] = useState<DuplicateRun | null>(null);
  const [updatingPack, setUpdatingPack] = useState<ModsVersion | null>(null);
  const [enteringCode, setEnteringCode] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const [sharing, setSharing] = useState(false);
  const [saving, setSaving] = useState(false);
  // The mod whose links are open.
  const [linksOf, setLinksOf] = useState<{ path: string; title: string } | null>(null);
  // Files the catalog has since marked as malware (stage 6).
  const [harmful, setHarmful] = useState<string[]>([]);
  const folder = useCommand((requestId: string) => ipc.openInstanceFolder(id, requestId, 'mods'));
  const checkButton = useRef<HTMLButtonElement>(null);
  const root = useRef<HTMLDivElement>(null);
  // Counts the lists read again after a change made from this tab: a row or a warning
  // that had the focus may have gone with them.
  const [landed, setLanded] = useState(0);
  const pack = view?.pack ?? null;
  const packFound =
    packCheck !== null && packCheck.revision === revision && packCheck.versionId === pack?.versionId
      ? packCheck.found
      : null;
  const packOffer = packFound?.state === 'newer' ? packFound.version : null;
  const shared = (pack?.share ?? null) !== null;

  const load = useCallback(
    (refocus = false) => {
      const arrived = () => {
        if (refocus) setLanded((n) => n + 1);
      };
      void ipc
        .modsContent(id)
        .then((found) => {
          setView(found);
          arrived();
        })
        .catch((e: unknown) => {
          setError(describeIpcError(e));
        });
      // Offline or unanswered: nothing to warn about yet.
      void ipc
        .modsHarmful(id)
        .then((found) => {
          setHarmful(found);
          arrived();
        })
        .catch(() => undefined);
      // Offline or unanswered: the files keep their names.
      void ipc
        .modsIdentify(id)
        .then((known) => {
          setNamed({ id, known });
        })
        .catch(() => undefined);
      // Only the last answer counts: a toggle asks again before the one before is back.
      const asked = ++jarsAsked.current;
      void ipc
        .modsFolderCheck(id)
        .then((found) => {
          if (asked !== jarsAsked.current || !found) return;
          setJars({
            id,
            problems: found.problems,
            own: found.own,
            unused: found.unused ?? [],
          });
        })
        .catch(() => undefined);
    },
    [id],
  );

  useEffect(() => {
    load();
  }, [load, revision]);

  const change = (action: Promise<void>) => {
    // Only a change pressed from here hands the focus on after it (a mouse press in
    // WebKit leaves the focus on the page: it is not moved, nor the page scrolled).
    const fromHere = root.current?.contains(document.activeElement) === true;
    setWorking(true);
    setError(null);
    setBatch(null);
    action
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setWorking(false);
        load(fromHere);
      });
  };

  // The newest version of the pack: by the code it came by, else for this Minecraft
  // version among the catalog's; the pack's own files are updated with it. A check
  // that could not tell says so (`failed`), never that the pack is the newest.
  const packVersion = pack?.versionId ?? null;
  const packCode = pack?.share ?? null;
  const askPack = useCallback(
    (quiet: boolean) => {
      if (packVersion === null) return Promise.resolve();
      return ipc
        .modsPackNewest(id)
        .then((found) => {
          setPackCheck({ revision, versionId: packVersion, found });
        })
        .catch(() => {
          if (!quiet)
            setPackCheck({ revision, versionId: packVersion, found: { state: 'failed' } });
        });
    },
    [id, revision, packVersion],
  );

  // Once when the tab opens, and again after a code is entered: offline, it says nothing.
  useEffect(() => {
    void askPack(true);
  }, [askPack, packCode]);

  const check = () => {
    setChecking(true);
    setError(null);
    Promise.all([ipc.modsUpdates(id), ipc.modsIdentify(id), askPack(false)])
      .then(([offers, identified]) => {
        // What the pack brought is updated with the pack.
        const own = new Set((view?.items ?? []).filter((i) => i.fromPack).map((i) => i.path));
        setChecked({
          revision,
          updates: offers.filter((o) => !own.has(o.path)),
        });
        setNamed({ id, known: identified });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setChecking(false);
      });
  };

  // One after another; one that cannot go (something missing or in the way)
  // is counted and left for the player to open.
  const updateAll = async (offers: ContentUpdate[]) => {
    setError(null);
    setBatch({ done: 0, total: offers.length, failed: 0 });
    try {
      await updateEach(id, offers, (done, failed) => {
        setBatch({ done, total: offers.length, failed });
      });
    } catch (e: unknown) {
      // The copy before it failed and the player cancelled: nothing changed.
      setBatch(null);
      setError(describeIpcError(e));
      return;
    }
    // The offers were for the files as they were: the check after it says what is left.
    setChecked(null);
    load();
    check();
  };

  // The updates go into a duplicate; this installation stays as it is.
  const firstOnDuplicate = async (offers: ContentUpdate[]) => {
    setError(null);
    setBatch(null);
    setDuplicateRun({ step: 'copying', bytes: 0, totalBytes: 0 });
    try {
      const made = await duplicateFirst(instance, (p) => {
        setDuplicateRun({ step: 'copying', bytes: p.bytes, totalBytes: p.totalBytes });
      });
      setDuplicateRun({ step: 'updating', done: 0, total: offers.length });
      // Nothing to put back in a duplicate made for this: no copy before it.
      const { failed } = await updateEach(
        made.id,
        offers,
        (done) => {
          setDuplicateRun({ step: 'updating', done, total: offers.length });
        },
        true,
      );
      setDuplicateRun({ step: 'done', duplicate: made, failed });
    } catch (e: unknown) {
      setDuplicateRun(null);
      setError(describeIpcError(e));
    }
  };

  const duplicating = duplicateRun !== null && duplicateRun.step !== 'done';
  const updatingAll = (batch !== null && batch.done < batch.total) || duplicating;
  // Something else holds the installation (the game runs, it installs): nothing here
  // changes, and the controls say so. A change made here holds them too, but they keep
  // the focus while it goes.
  const waiting = instance.busy;
  const own = working || updatingAll;
  const items = view?.items ?? [];
  // Each offer for a file still there, at its path now.
  const offered = new Map(
    (checked?.revision === revision ? checked.updates : []).map((u) => [onPath(u.path), u]),
  );
  const updates =
    checked?.revision === revision
      ? items.flatMap((item) => {
          // A pinned file is offered nothing.
          const offer = item.pinned ? undefined : offered.get(onPath(item.path));
          return offer === undefined ? [] : [{ ...offer, path: item.path }];
        })
      : null;
  const byPath = new Map((updates ?? []).map((u) => [u.path, u]));
  const knownByPath = new Map(known.map((k) => [onPath(k.path), k]));
  const ownByPath = new Map((read?.own ?? []).map((o) => [onPath(o.path), o]));
  const unusedNow = new Set((read?.unused ?? []).map(onPath));
  // What a file goes by in the links, as its row names it.
  const byOnPath = new Map(items.map((i) => [onPath(i.path), i]));
  const lookOf = (path: string) => {
    const item = byOnPath.get(onPath(path));
    if (item === undefined) return null;
    const named = knownByPath.get(onPath(path));
    return {
      title: item.title ?? named?.title ?? item.name,
      icon: item.icon ?? named?.icon ?? null,
    };
  };
  // One line at the toolbar's end says what the last check or "Update all" found. It
  // stays the same element, so each new answer is read out.
  const batchText =
    duplicateRun?.step === 'copying'
      ? strings.duplicateInstance.making({
          name: instance.displayName,
          done: formatBytes(duplicateRun.bytes),
          total: formatBytes(duplicateRun.totalBytes),
        })
      : duplicateRun?.step === 'updating'
        ? t.updating({ done: duplicateRun.done, total: duplicateRun.total })
        : batch === null
          ? null
          : updatingAll
            ? t.updating({ done: batch.done, total: batch.total })
            : batch.failed > 0
              ? t.updatedSome({ failed: batch.failed })
              : t.updatedAll;
  const offersText =
    // A check asked again keeps saying what the last one found, so the line does not
    // blink away and back; after "Update all" the old offers are not said.
    updates === null || updatingAll || (checking && batch !== null)
      ? null
      : [
          updates.length > 0
            ? t.updatesFound({ count: updates.length })
            : packOffer === null
              ? t.upToDate
              : null,
          packOffer === null
            ? null
            : shared
              ? t.packOfferedShared
              : t.packOffered({ version: isolate(packOffer.number) }),
        ]
          .filter((part) => part !== null)
          .join(' ');
  const status = [batchText, offersText].filter((part) => part !== null && part !== '').join(' ');
  // What had the focus went (a removed row or warning, Update all once nothing is left
  // to update): it goes to Check for updates.
  useFocusBack(landed, checkButton);
  useFocusBack(checked?.revision === revision ? checked.updates : null, checkButton);
  const rowNames = new Map<string, number>();
  for (const item of items) rowNames.set(rowName(item), (rowNames.get(rowName(item)) ?? 0) + 1);
  // Two files that share a name (one of them put there by hand) keep their own rows.
  const rowKey = (item: ContentItem) =>
    (rowNames.get(rowName(item)) ?? 0) > 1 ? item.path : rowName(item);
  // The toolbar's actions, as buttons on a computer and some behind ⋯ on a phone.
  const phone = onPhone();
  const openFolder = () => {
    if (!folder.pending) void folder.run();
  };
  const openExport = () => {
    if (!own) setExporting(true);
  };
  const openPublish = () => {
    if (!own) setPublishing(true);
  };
  const openSave = () => {
    setSaving(true);
  };
  const shareButton = (
    <Button
      size="small"
      disabled={waiting}
      aria-disabled={own || undefined}
      onClick={() => {
        if (!own) setSharing(true);
      }}
    >
      <Icon name="key" size={18} />
      {t.shareCode}
    </Button>
  );
  return (
    <div ref={root} className={styles.installed}>
      {instance.busy && <Notice tone="info">{t.busy}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {duplicateRun?.step === 'done' && (
        <Notice tone="info">
          <p>
            {strings.duplicateInstance.updatedInDuplicate({
              name: duplicateRun.duplicate.displayName,
              original: instance.displayName,
            })}
            {duplicateRun.failed > 0 && ` ${t.updatedSome({ failed: duplicateRun.failed })}`}
          </p>
          <Button
            size="small"
            onClick={() => {
              void ipc
                .setAppSettings({ selectedInstanceId: duplicateRun.duplicate.id })
                .catch(() => undefined);
            }}
          >
            {strings.duplicateInstance.openDuplicate}
          </Button>
        </Notice>
      )}
      <ImportBand
        instance={instance}
        revision={revision}
        onOpenProject={onOpen}
        onChanged={() => {
          load();
        }}
      />
      {harmful.length > 0 && (
        <Notice tone="danger">
          <p>
            <strong>{t.harmfulTitle}</strong>
          </p>
          <p>{t.harmfulText}</p>
          <ul className={styles.contentList}>
            {harmful.map((path) => (
              <li key={path} className={styles.contentRow}>
                <span className={styles.cardBody}>
                  <bdi dir="ltr">{path}</bdi>
                </span>
                <Button
                  size="small"
                  disabled={waiting}
                  aria-disabled={own || undefined}
                  onClick={() => {
                    if (!own)
                      change(withCopy(id, (withoutCopy) => ipc.modsRemove(id, path, withoutCopy)));
                  }}
                >
                  {t.remove}
                </Button>
              </li>
            ))}
          </ul>
        </Notice>
      )}
      {read !== null && (
        <FixableProblems
          instance={instance}
          problems={read.problems}
          onChanged={() => {
            load();
          }}
        />
      )}
      {pack !== null && (
        <div className={styles.packCard}>
          <ProjectIcon
            hit={{ icon: pack.icon, title: pack.title, slug: pack.title }}
            className={styles.packIcon}
          />
          <span className={styles.itemName}>
            <span>
              {packCode !== null
                ? t.packShared({ title: isolate(pack.title), code: isolate(packCode) })
                : packFound?.state === 'needsCode' && shareTime(pack.versionNumber)
                  ? t.packNamed({ title: isolate(pack.title) })
                  : t.pack({ title: isolate(pack.title), version: isolate(pack.versionNumber) })}
            </span>
            {packOffer !== null && (
              <Tag tone="warning">
                {shared ? t.packNewer : t.updateTo({ version: isolate(packOffer.number) })}
              </Tag>
            )}
            {packFound?.state === 'revoked' && <Tag>{t.packRevokedTag}</Tag>}
          </span>
          <span className={styles.itemMeta}>
            {packFound?.state === 'revoked'
              ? t.packRevoked
              : packFound?.state === 'needsCode'
                ? t.packNeedsCode
                : t.packHint}
            {checked?.revision === revision &&
              (packFound?.state === 'latest'
                ? ` ${t.packLatest}`
                : packFound?.state === 'failed'
                  ? ` ${t.packUnchecked}`
                  : '')}
          </span>
          {packCode !== null && packFound?.state !== 'revoked' && !pack.unfollowed && (
            <label className={[forms.choice, styles.packCardWide].join(' ')}>
              <input
                type="checkbox"
                checked={pack.autoUpdate}
                disabled={waiting}
                onChange={(event) => {
                  const auto = event.target.checked;
                  setError(null);
                  ipc
                    .modsPackAnswer({ instanceId: id, auto })
                    .then((saved) => {
                      setView((v) => (v === null ? v : { ...v, pack: saved }));
                    })
                    .catch((e: unknown) => {
                      setError(describeIpcError(e));
                    });
                }}
              />
              {strings.mods.packUpdate.auto}
            </label>
          )}
          {packCode !== null && packFound?.state !== 'revoked' && (
            <label className={[forms.choice, styles.packCardWide].join(' ')}>
              <input
                type="checkbox"
                checked={pack.unfollowed}
                disabled={waiting}
                onChange={(event) => {
                  const unfollowed = event.target.checked;
                  setError(null);
                  ipc
                    .modsPackAnswer({ instanceId: id, auto: pack.autoUpdate, unfollowed })
                    .then((saved) => {
                      setView((v) => (v === null ? v : { ...v, pack: saved }));
                    })
                    .catch((e: unknown) => {
                      setError(describeIpcError(e));
                    });
                }}
              />
              {strings.mods.packUpdate.unfollow}
            </label>
          )}
          <span className={styles.itemActions}>
            {packOffer !== null && (
              <Button
                size="small"
                disabled={waiting}
                aria-disabled={own || undefined}
                onClick={() => {
                  if (!own) setUpdatingPack(packOffer);
                }}
              >
                {shared ? t.packUpdateShared : t.packUpdate({ version: isolate(packOffer.number) })}
              </Button>
            )}
            {packFound?.state === 'needsCode' && (
              <Button
                size="small"
                disabled={waiting}
                aria-disabled={own || undefined}
                onClick={() => {
                  if (!own) setEnteringCode(true);
                }}
              >
                <Icon name="key" size={18} />
                {t.packEnterCode}
              </Button>
            )}
            {!shared && packFound?.state !== 'needsCode' && (
              <Button
                size="small"
                onClick={() => {
                  onOpen(pack.projectId);
                }}
              >
                {t.open}
              </Button>
            )}
          </span>
        </div>
      )}
      {/* An installation by mood: a new block of its mood, and its set's update. */}
      <MoodNews
        instance={instance}
        revision={revision}
        held={own}
        onChanged={() => {
          load();
        }}
      />
      <div className={styles.toolbar}>
        <Button
          ref={checkButton}
          size="small"
          disabled={waiting}
          aria-disabled={checking || own || undefined}
          aria-busy={checking || undefined}
          aria-label={phone ? t.check : undefined}
          title={phone ? t.check : undefined}
          onClick={() => {
            if (checking || own) return;
            setBatch(null);
            check();
          }}
        >
          {/* The words stay, so the buttons after it do not move; the grid says it waits. */}
          {checking ? <LoadingGrid /> : <Icon name="refresh" size={18} />}
          {!phone && t.check}
        </Button>
        {updates !== null && updates.length > 1 && (
          <Button
            variant="primary"
            size="small"
            disabled={waiting}
            aria-disabled={own || checking || undefined}
            onClick={() => {
              if (!own && !checking) void updateAll(updates);
            }}
          >
            {t.updateAll({ count: updates.length })}
          </Button>
        )}
        {updates !== null && updates.length > 0 && (
          <Button
            size="small"
            disabled={waiting}
            aria-disabled={own || checking || undefined}
            onClick={() => {
              if (!own && !checking) void firstOnDuplicate(updates);
            }}
          >
            {strings.duplicateInstance.firstOnDuplicate}
          </Button>
        )}
        {phone ? (
          // A phone: the code beside the check, the rest behind ⋯.
          <>
            {shareButton}
            <MoreMenu
              label={strings.nav.more}
              icon={<Icon name="more" size={18} />}
              iconOnly
              caret={false}
              current={false}
              buttonClassName={[buttons.button, buttons.secondary, buttons.small].join(' ')}
              entries={[
                { kind: 'item', key: 'folder', label: t.openFolder, onSelect: openFolder },
                { kind: 'item', key: 'export', label: t.export, onSelect: openExport },
                { kind: 'item', key: 'publish', label: t.publish, onSelect: openPublish },
                ...(view === null
                  ? []
                  : [
                      {
                        kind: 'item' as const,
                        key: 'save',
                        label: strings.mods.favs.saveInstalled,
                        onSelect: openSave,
                      },
                    ]),
              ]}
            />
          </>
        ) : (
          <>
            <Button size="small" aria-disabled={folder.pending || undefined} onClick={openFolder}>
              <Icon name="folder" size={18} />
              {t.openFolder}
            </Button>
            <Button
              size="small"
              disabled={waiting}
              aria-disabled={own || undefined}
              onClick={openExport}
            >
              {t.export}
            </Button>
            <Button
              size="small"
              disabled={waiting}
              aria-disabled={own || undefined}
              onClick={openPublish}
            >
              {t.publish}
            </Button>
            {shareButton}
            <Button size="small" disabled={view === null} onClick={openSave}>
              <Icon name="bookmark" size={18} />
              {strings.mods.favs.saveInstalled}
            </Button>
          </>
        )}
        <p role="status" className={styles.toolbarStatus}>
          {status}
        </p>
      </div>
      {folder.error !== null && <Notice tone="danger">{folder.error}</Notice>}
      {view === null ? (
        error === null && <Loading label={strings.mods.loading} />
      ) : items.length === 0 ? (
        <EmptyContent instance={instance} onBrowse={onBrowse} />
      ) : (
        FOLDERS.map((group) => {
          const inFolder = items.filter((i) => i.folder === group);
          if (inFolder.length === 0) return null;
          return (
            <Panel key={group} title={t.folders[group]} level={3} count={inFolder.length}>
              <ul className={styles.items}>
                {inFolder.map((item) => (
                  <Row
                    key={rowKey(item)}
                    item={item}
                    update={byPath.get(item.path)}
                    known={knownByPath.get(onPath(item.path))}
                    own={ownByPath.get(onPath(item.path))}
                    waiting={waiting}
                    pending={own}
                    onOpen={onOpen}
                    onCheck={() => ipc.modsNeededBy(id, item.path)}
                    onToggle={() => {
                      change(ipc.modsSetEnabled(id, item.path, !item.enabled));
                    }}
                    onRemove={(also) => {
                      change(
                        (async () => {
                          await withCopy(id, (withoutCopy) =>
                            ipc.modsRemove(id, item.path, withoutCopy),
                          );
                          for (const path of also) await ipc.modsRemove(id, path, true);
                        })(),
                      );
                    }}
                    onUpdate={(title) => {
                      const offer = byPath.get(item.path);
                      if (offer !== undefined) onUpdate(offer, title, item.world);
                    }}
                    onPin={() => {
                      change(ipc.modsPin(id, item.path, !item.pinned).then(() => undefined));
                    }}
                    unusedLibrary={unusedNow.has(onPath(item.path))}
                    onLinks={() => {
                      setLinksOf({ path: item.path, title: lookOf(item.path)?.title ?? item.name });
                    }}
                  />
                ))}
              </ul>
            </Panel>
          );
        })
      )}
      {enteringCode && pack !== null && (
        <PackCodeDialog
          instanceId={id}
          title={pack.title}
          onClose={() => {
            setEnteringCode(false);
          }}
          onSaved={(saved) => {
            setView((v) => (v === null ? v : { ...v, pack: saved }));
          }}
        />
      )}
      {updatingPack !== null && pack !== null && (
        <PackDialog
          title={pack.title}
          version={updatingPack}
          updating={instance}
          share={packCode}
          onOpenDuplicate={(id) => {
            void ipc.setAppSettings({ selectedInstanceId: id }).catch(() => undefined);
          }}
          onClose={() => {
            setUpdatingPack(null);
          }}
          onDone={() => {
            setChecked(null);
            load();
          }}
        />
      )}
      {linksOf !== null && (
        <LinksDialog
          instance={instance}
          start={linksOf}
          look={lookOf}
          waiting={waiting}
          onChanged={() => {
            load();
          }}
          onClose={() => {
            setLinksOf(null);
          }}
        />
      )}
      {saving && (
        <SaveInstalledDialog
          name={instance.displayName}
          projects={items.flatMap((item) => {
            const project = item.projectId ?? knownByPath.get(onPath(item.path))?.projectId;
            return project === undefined ? [] : [project];
          })}
          onClose={() => {
            setSaving(false);
          }}
        />
      )}
      {exporting && (
        <ExportDialog
          instance={instance}
          onClose={() => {
            setExporting(false);
          }}
        />
      )}
      {sharing && (
        <ShareCodeDialog
          instance={instance}
          onClose={() => {
            setSharing(false);
          }}
        />
      )}
      {publishing && (
        <PublishDialog
          instance={instance}
          onClose={() => {
            setPublishing(false);
          }}
          onOpen={(projectId) => {
            setPublishing(false);
            onOpen(projectId);
          }}
        />
      )}
    </div>
  );
}
