import { onPhone } from './onPhone';
import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { useFocusBack } from '../../components/useFocusBack';
import type { AppSnapshot, LoaderKind, ModsImportPlace } from '../../lib/contracts';
import { ipc, onFeedModUpdates } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { ImportDialog } from '../mods/ImportDialog';
import { MoveCard } from './MoveCard';
import { CrashHelp } from './CrashHelp';
import { GuardPanel } from './GuardPanel';
import { CrashSearch } from './CrashSearch';
import { CRASH_SEARCH_ID } from './crashSearchCard';
import { useBisect } from './useBisect';
import { CreateInstanceForm } from './CreateInstanceForm';
import { InstallationsStart, type QuickStart } from './InstallationsStart';
import { MoodBuilder } from './moods/MoodBuilder';
import { RtxSetup } from './rtx/RtxSetup';
import { MAX_BLOCKS, MAX_BLOCKS_WEAK } from './moods/selection';
import { InstallPanel } from './InstallPanel';
import { InstanceDetails } from './InstanceDetails';
import { InstanceList } from './InstanceList';
import { isHeld } from './held';
import { groupsOf } from './shelf';
import { InstanceSettings } from './InstanceSettings';
import styles from './Instances.module.css';
import { leaveGuarded } from '../../lib/unsaved';

interface InstancesViewProps {
  snapshot: AppSnapshot;
  onOpenBackups?: () => void;
  /** What an installation holds, in the Mods tab. */
  onOpenContent?: (instanceId: string) => void;
  /** Opens the "Share" screen for a world of an installation, as a map. */
  onShareWorld?: (instanceId: string, folder: string) => void;
  /** The modpack an installation was made from, on its page in the catalog. */
  onOpenPack?: (instanceId: string, projectId: string) => void;
  /**
   * Opens the new-installation form, with this game version (the feed's Install) or
   * mod loader (the command palette) chosen when given.
   */
  createRequest?: CreateRequest | null | undefined;
  /** Opens on the chosen installation's settings (a help guide's link). */
  settingsAsked?: boolean | undefined;
  /** Play on the latest release, offered while there is no installation. */
  quickPlay?: QuickStart | undefined;
  /** The catalog's modpacks, or one of them by its project ID, offered while there is
   * no installation and under the new-installation page. */
  onOpenPacks?: ((projectId?: string) => void) | undefined;
  /** The Screenshots screen. */
  onOpenScreenshots?: ((instanceId: string) => void) | undefined;
  /** Plays an installation, as Play on the launch bar does (a brought-in one). */
  onPlay?: ((instanceId: string) => void) | undefined;
  /** The run whose crash card is scrolled into sight: the launcher came back after it. */
  revealCrash?: { runId: string; at: number } | null | undefined;
}

export interface CreateRequest {
  version: string | null;
  loader: LoaderKind | null;
  /** Bring an installation in from another launcher instead (from Backups). */
  bringIn?: boolean;
  /** Minecraft with ray tracing's page instead (from our news in the feed). */
  rtx?: boolean;
}

const t = strings.instances;

/**
 * Installations (concept A): the list on the inline-start side, the chosen one on a
 * surface beside it, or its settings in place of it. Creating one takes the whole
 * screen until it is done.
 */
export function InstancesView({
  snapshot,
  onOpenBackups = () => undefined,
  onOpenContent,
  onShareWorld,
  onOpenPack,
  createRequest = null,
  settingsAsked = false,
  quickPlay,
  onOpenPacks,
  onOpenScreenshots,
  onPlay,
  revealCrash = null,
}: InstancesViewProps) {
  const headingId = useId();
  const [creating, setCreating] = useState(
    createRequest !== null && createRequest.bringIn !== true && createRequest.rtx !== true,
  );
  // What the form opens on: the request it came with, or what the empty screen chose.
  const [request, setRequest] = useState<CreateRequest | null>(createRequest);
  // An installation by mood: the builder, on the mood chosen (null: none yet).
  const [moods, setMoods] = useState<{ mood: string | null } | null>(null);
  // RTX Remix's page.
  const [rtx, setRtx] = useState(createRequest?.rtx === true);
  const [deleted, setDeleted] = useState<string | null>(null);
  const [bringing, setBringing] = useState(createRequest?.bringIn === true);
  // The phone launcher the home card moves from.
  const [moveFrom, setMoveFrom] = useState<ModsImportPlace | undefined>(undefined);
  const moved = useCommand((requestId: string) =>
    ipc.setAppSettings({ onboarding: { hintSeen: 'phone_move' } }, requestId),
  );
  // The chosen installation's settings show in place of its details; another row chosen
  // meanwhile shows its own.
  const [editing, setEditing] = useState(settingsAsked && createRequest === null);
  // Installations whose modpack has a newer version, as the feed found.
  const [packNewer, setPackNewer] = useState<ReadonlySet<string>>(new Set());
  const feed = snapshot.settings.feed;
  const asksFeed = feed.enabled && feed.modUpdates && snapshot.instances.length > 0;
  useEffect(() => {
    if (!asksFeed) return undefined;
    let live = true;
    const take = (cards: readonly { instanceId: string; pack: unknown }[] | null) => {
      if (!live || cards === null) return;
      setPackNewer(new Set(cards.filter((c) => c.pack !== null).map((c) => c.instanceId)));
    };
    // Offline or off in the feed's settings: no label.
    ipc
      .feedModUpdates()
      .then(take)
      .catch(() => undefined);
    const stop = onFeedModUpdates(take);
    return () => {
      live = false;
      stop();
    };
  }, [asksFeed]);
  const settingsHeading = useRef<HTMLHeadingElement>(null);
  const settingsButton = useRef<HTMLButtonElement>(null);
  // Set when the form closes, so focus comes back to the button that opens it.
  const returnFocus = useRef(false);
  const select = useCommand((requestId: string, id: string) =>
    ipc.setAppSettings({ selectedInstanceId: id }, requestId),
  );
  const instances = snapshot.instances;
  const selectedId = snapshot.settings.selectedInstanceId;
  const selected = instances.find((i) => i.id === selectedId) ?? null;
  // The explanation stays until the installation's game starts again.
  const lastRun = snapshot.lastRun;
  // A crash search shows its own card; its runs to the menu are not crashes.
  const bisect = useBisect(selected?.id ?? null);
  const crashed =
    selected !== null &&
    snapshot.currentRun === null &&
    bisect.state === 'idle' &&
    lastRun !== null &&
    lastRun.instanceId === selected.id &&
    lastRun.probe === undefined &&
    lastRun.diagnosis !== null
      ? { ...lastRun, diagnosis: lastRun.diagnosis }
      : null;
  // The launcher came back after this crash: its card is brought into sight once.
  const crashCard = useRef<HTMLDivElement>(null);
  const revealAt = crashed !== null && crashed.runId === revealCrash?.runId ? revealCrash.at : null;
  useEffect(() => {
    const card = crashCard.current;
    if (revealAt !== null && card !== null && typeof card.scrollIntoView === 'function')
      card.scrollIntoView({ block: 'start' });
  }, [revealAt]);
  // So is a search that begins: its progress is why the crash's window closed.
  const searchCard = useRef<HTMLDivElement>(null);
  const searching = bisect.state === 'reading' || bisect.state === 'running';
  useEffect(() => {
    const card = searchCard.current;
    if (searching && card !== null && typeof card.scrollIntoView === 'function')
      card.scrollIntoView({ block: 'nearest' });
  }, [searching]);
  const settingsOpen = editing && selected !== null;
  // The button pressed goes with the view it opened: the settings' title takes the focus,
  // and Back gives it to Installation settings.
  useFocusBack(settingsOpen, settingsHeading, settingsButton);
  const openSettings = () => {
    setEditing(true);
  };

  if (rtx) {
    return (
      <RtxSetup
        physicalMib={snapshot.memory.policy?.physicalMib ?? null}
        onDone={() => {
          returnFocus.current = true;
          setRtx(false);
          setEditing(false);
        }}
      />
    );
  }

  if (moods !== null) {
    return (
      <MoodBuilder
        initialMood={moods.mood}
        maxBlocks={snapshot.memory.policy?.lowMemory === true ? MAX_BLOCKS_WEAK : MAX_BLOCKS}
        onDone={() => {
          returnFocus.current = true;
          setMoods(null);
          setEditing(false);
        }}
      />
    );
  }

  if (creating) {
    return (
      <CreateInstanceForm
        network={snapshot.network}
        fixedHeapMib={snapshot.settings.defaultMaxHeapMib}
        initialVersion={request?.version ?? null}
        initialLoader={request?.loader ?? null}
        onBringIn={
          snapshot.settings.writable
            ? () => {
                setCreating(false);
                setBringing(true);
              }
            : undefined
        }
        onOpenPacks={onOpenPacks}
        onOpenMoods={() => {
          setCreating(false);
          setMoods({ mood: null });
        }}
        onOpenRtx={() => {
          setCreating(false);
          setRtx(true);
        }}
        onDone={() => {
          returnFocus.current = true;
          setCreating(false);
          // A new installation opens on its details, where its install shows: the page
          // made it the chosen one.
          setEditing(false);
        }}
      />
    );
  }

  const bringIn = bringing && (
    <ImportDialog
      existing={snapshot.instances}
      moveFrom={moveFrom}
      onClose={() => {
        setBringing(false);
        setMoveFrom(undefined);
      }}
      onDone={(id) => {
        // A move from another phone launcher is done: the home card goes.
        if (moveFrom !== undefined && !moved.pending) void moved.run();
        // The new installation is the one to play next, shown with its details.
        setEditing(false);
        if (id !== selectedId) void select.run(id);
      }}
      onPlay={onPlay}
    />
  );

  const moveCard = (
    <MoveCard
      snapshot={snapshot}
      onGo={(place) => {
        setMoveFrom(place);
        setBringing(true);
      }}
    />
  );

  if (instances.length === 0) {
    return (
      <>
        {deleted !== null && <Notice tone="info">{deleted}</Notice>}
        <InstallationsStart
          snapshot={snapshot}
          headingId={headingId}
          quickPlay={quickPlay}
          onOpenPacks={onOpenPacks}
          onOpenMood={(mood) => {
            setMoods({ mood });
          }}
          onAllSettings={(chosen) => {
            setRequest(chosen);
            setCreating(true);
          }}
          onBringIn={() => {
            setBringing(true);
          }}
          moveCard={moveCard}
        />
        {bringIn}
      </>
    );
  }

  if (settingsOpen) {
    return (
      <InstanceSettings
        key={selected.id}
        instance={selected}
        memory={snapshot.memory}
        queued={snapshot.queue.some((q) => q.instanceId === selected.id)}
        labels={snapshot.settings.instanceLabels}
        defaults={snapshot.settings}
        groups={groupsOf(
          snapshot.instances.filter((i) => i.id !== selected.id),
          new Intl.Collator(numberLocale(), { sensitivity: 'base' }).compare,
        )}
        headingRef={settingsHeading}
        busy={isHeld(selected.id, snapshot)}
        onOpenBackups={onOpenBackups}
        onMakeSimilar={() => {
          leaveGuarded(() => {
            setRequest({ version: null, loader: selected.loader?.kind ?? null });
            setCreating(true);
          });
        }}
        onDeleted={(message) => {
          setEditing(false);
          setDeleted(message);
        }}
        onBack={() => {
          setEditing(false);
        }}
      />
    );
  }

  return (
    <section className={styles.screen} aria-labelledby={headingId}>
      <header className={styles.pageHead}>
        <div className={styles.pageTitleRow}>
          <h2 id={headingId} className={styles.pageTitle}>
            {t.title}
          </h2>
          {instances.length > 0 && (
            <span className={styles.count}>
              <span aria-hidden="true">{instances.length.toLocaleString(numberLocale())}</span>
              <span className={styles.visuallyHidden}>{t.count({ count: instances.length })}</span>
            </span>
          )}
        </div>
        <div className={styles.pageActions}>
          <Button
            variant="ghost"
            disabled={!snapshot.settings.writable}
            aria-label={onPhone() ? strings.mods.bringIn.button : undefined}
            title={onPhone() ? strings.mods.bringIn.button : undefined}
            onClick={() => {
              setBringing(true);
            }}
          >
            <Icon name="import" size={18} className={styles.mirror} />
            {!onPhone() && strings.mods.bringIn.button}
          </Button>
        </div>
      </header>
      {bringIn}
      {deleted !== null && <Notice tone="info">{deleted}</Notice>}
      {moveCard}
      <div className={styles.layout}>
        <div className={styles.listColumn}>
          <InstanceList
            instances={instances}
            packNewer={packNewer}
            selectedId={selectedId}
            shelf={snapshot.settings}
            labelledBy={headingId}
            // A choice cannot be saved with read-only settings; finding still works.
            disabled={!snapshot.settings.writable}
            onSelect={(id) => {
              // Rows stay enabled while a choice is saved, so focus stays on the row.
              if (select.pending) return;
              setDeleted(null);
              void select.run(id);
            }}
            onCreate={() => {
              setCreating(true);
            }}
            // Back from the new installation form (or a mood or RTX), the focus returns here.
            createRef={(node) => {
              if (node !== null && returnFocus.current) {
                returnFocus.current = false;
                node.focus();
              }
            }}
          />
          {select.error !== null && <Notice tone="danger">{select.error}</Notice>}
        </div>
        <div className={styles.main}>
          {selected === null ? (
            <p className={styles.choose}>{t.choose}</p>
          ) : (
            <InstanceDetails
              key={selected.id}
              instance={selected}
              instances={snapshot.instances}
              snapshot={snapshot}
              onEditSettings={openSettings}
              settingsRef={settingsButton}
              onShareWorld={
                onShareWorld === undefined
                  ? undefined
                  : (folder) => {
                      onShareWorld(selected.id, folder);
                    }
              }
              onOpenContent={
                onOpenContent === undefined
                  ? undefined
                  : () => {
                      onOpenContent(selected.id);
                    }
              }
              onOpenBackups={onOpenBackups}
              onOpenPack={
                onOpenPack === undefined
                  ? undefined
                  : (projectId) => {
                      onOpenPack(selected.id, projectId);
                    }
              }
              onOpenScreenshots={onOpenScreenshots}
              busy={isHeld(selected.id, snapshot)}
              onDeleted={setDeleted}
              activeOperation={snapshot.activeOperation}
              queue={snapshot.queue}
              lastRun={snapshot.lastRun}
              crashed={crashed !== null}
            >
              <InstallPanel
                key={`install-${selected.id}`}
                instance={selected}
                activeOperation={snapshot.activeOperation}
                progress={snapshot.operationProgress}
                recentOperations={snapshot.recentOperations}
                queue={snapshot.queue}
                network={snapshot.network}
                restarted={[snapshot.currentRun, lastRun].some(
                  (run) =>
                    run !== null &&
                    run.instanceId === selected.id &&
                    (run.graphicsRetry === true || run.graphicsRestarted === true),
                )}
              />
              {bisect.state !== 'idle' && (
                <div ref={searchCard} id={CRASH_SEARCH_ID}>
                  <CrashSearch
                    key={`search-${selected.id}`}
                    instanceId={selected.id}
                    status={bisect}
                    busy={snapshot.activeOperation !== null}
                  />
                </div>
              )}
              <GuardPanel
                key={`guard-${selected.id}`}
                instance={selected}
                busy={snapshot.activeOperation !== null}
              />
              {crashed !== null && (
                <div ref={crashCard}>
                  <CrashHelp
                    key={`crash-${crashed.runId}`}
                    instance={selected}
                    run={crashed}
                    onEditSettings={openSettings}
                    onOpenBackups={onOpenBackups}
                    busy={snapshot.activeOperation !== null}
                    onPlay={onPlay}
                  />
                </div>
              )}
            </InstanceDetails>
          )}
        </div>
      </div>
    </section>
  );
}
