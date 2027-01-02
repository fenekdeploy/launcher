import { lazy, Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Button } from '../components/Button';
import { Icon } from '../components/Icon';
import { Logo } from '../components/Logo';
import { FailedCard, RetryButton } from '../components/LoadFailed';
import { Notice } from '../components/Notice';
import { StatusBadge } from '../components/StatusBadge';
import { hasPlayer } from '../features/accounts/players';
import { RunStatus } from '../features/diagnostics/RunStatus';
import { crashToShow, markCrashShown } from './crashLanding';
import { CrashSheet } from '../features/instances/CrashSheet';
import { onOpenCrashSheet } from '../features/instances/crashSheetOpen';
import { askSmooth } from '../features/instances/smoothAsk';
import { progressPercent } from '../lib/format';
import { useShownError } from '../lib/useShownError';
import {
  firstScreenDrawn,
  ipc,
  onAchievementsChanged,
  onGameInvite,
  onGameShot,
  onReviewsUnseen,
  onSiteLink,
} from '../lib/ipc';
import {
  instanceLinkOf,
  helpLinkOf,
  filmLinkOf,
  inviteLinkOf,
  isSiteLink,
  OPEN_SCREENS,
  openScreenOf,
  playLinkOf,
  serverLinkOf,
  shareLinkOf,
  versionLinkOf,
  type OpenScreen,
  type PlayLink,
} from '../lib/siteLinks';
import type { HelpLink, InstanceLink } from '../lib/siteLinks';
import { loadAddedSiteLanguages } from '../lib/sitePage';
import type { SharedServer } from '../lib/serverShare';
import { StorageIssues } from '../features/diagnostics/StorageIssues';
import type { CreateRequest } from '../features/instances/InstancesView';
import type {
  AppSnapshot,
  CrashAction,
  GameShot,
  InstanceSummary,
  ModsKind,
  NetworkStatus,
  PhonePickFolder,
  PhoneScreen,
  SiteLink,
} from '../lib/contracts';
import { noteOffline } from '../lib/shownErrors';
import { appStore, useAppStore } from '../lib/store';
import { type SettingsSection, strings } from '../lib/strings';
import { applyQuiet } from '../lib/theme';
import { useLanguage } from '../lib/useLanguage';
import { mainActionOf } from '../features/instances/mainAction';
import styles from './App.module.css';
import { CommandPalette } from './CommandPalette';
import { DataUnavailable, WriteToUs } from './DataUnavailable';
import { LaunchBar, type LaunchRequest } from './LaunchBar';
import { useBackCloses, usePhoneBack } from './useBackCloses';
import { onPhone } from '../features/instances/onPhone';
import { useLatestRelease, useQuickPlay } from './useQuickPlay';
import { useCompatRetry } from './useCompatRetry';
import type { PaletteTarget } from './palette';
import { QuitControl } from './QuitControl';
import { CopyFailedDialog } from '../features/undo/CopyFailedDialog';
import { CloseDialog } from './CloseDialog';
import { LeaveDialog } from './LeaveDialog';
import { NickWindow } from '../features/accounts/NickWindow';
import { RecoveryWatch } from '../features/accounts/AccountSafety';
import { leaveGuarded } from '../lib/unsaved';
import { ConfirmComputer } from '../features/accounts/ConfirmComputer';
import { WorldFromPhone } from '../features/instances/FromComputer';
import { TakeFromComputer } from '../features/instances/TakeFromComputer';
import { FolderFallbackSheet } from '../features/files/FolderFallbackSheet';
import { GameAddFile } from '../features/files/GameAddFile';
import { type GameAddOutcome, pickForGame } from '../features/files/gameAdd';
import { OpenedSheet } from '../features/files/OpenedSheet';
import { RailDiscord } from './RailDiscord';
import { RailEarn } from './RailEarn';
import { RailUser } from './RailUser';
import { AchievementToast } from '../features/achievements/AchievementToast';
import { checkAchievements, useAchievements } from '../features/achievements/achievements';
import {
  AboutView,
  AccountView,
  BackupsView,
  DiagnosticsView,
  EarnView,
  GalleryView,
  InstancesView,
  ModsView,
  ReviewsView,
  ServersView,
  SettingsView,
  SkinsView,
  ThemesView,
  WorldsView,
} from './screens';
import { StartBar, StartScreen } from './StartPlaceholder';
import { AppProviders } from './AppProviders';
import { isWinter } from '../features/themes/winter';
import { onOpenReview, type ReviewPrefill } from '../features/reviews/openReview';
import { ErrorBoundary } from '../features/reports/ErrorBoundary';
import { FailureOffer } from '../features/reports/FailureOffer';
import { DataPlaceNotice } from '../features/settings/DataPlaceNotice';
import { UpdateBadge } from '../features/updates/UpdateBadge';
import { UpdateReadyBar } from '../features/updates/UpdateReadyBar';
import { WhatsNew } from '../features/updates/WhatsNew';
import { DownloadManager } from '../features/downloads/DownloadManager';
import { CreateSessionStore } from '../features/skins/createKit';
import { FriendsCorner } from '../features/friends/FriendsCorner';
import { FENEK } from '../features/friends/fenekStore';
import { FilmingWorld } from '../features/filming/FilmingWorld';
import { cameByInvite } from '../features/friends/cameBy';
import { hideFriends, showChat, showFriends } from '../features/friends/showChat';
import { LaunchCheck } from '../features/mods/LaunchCheck';
import { LaunchSafetyCheck } from '../features/mods/LaunchSafetyCheck';
import { DriverWarning } from '../features/mods/DriverWarning';
import { PackUpdatePrompt } from '../features/mods/PackUpdatePrompt';
import { SmoothAutoWindow } from '../features/instances/SmoothAutoWindow';
import { MeteredApproval } from '../features/network/MeteredApproval';
import { RosettaDialog } from '../features/diagnostics/RosettaDialog';
import { SpaceHintBar } from '../features/space/SpaceHintBar';
import { SpaceHost } from '../features/space/SpaceHost';
import { AddToAppMenu } from '../features/updates/AddToAppMenu';
import { SteamOffer } from '../features/steam/SteamOffer';
import { BigScreen } from '../features/gamepad/bigscreen/BigScreen';
import { useBigScreenRequest } from '../features/gamepad/bigscreen/request';
import { PadKeyboard } from '../features/gamepad/keyboard/PadKeyboard';
import { PadHints } from '../features/gamepad/mode/PadHints';
import { useGamepadMode } from '../features/gamepad/mode/useGamepadMode';
import { MoveToApplications } from '../features/updates/MoveToApplications';
import type { ModsSection } from '../features/mods/ModsView';
import { SEEN_EVENT, unseenDecisions } from '../features/servers/monitor/decisions';
import { FeedView } from '../features/feed/FeedView';
import { StatsNotice } from '../features/settings/StatsNotice';
import { SiteLinkCards } from './SiteLinkCards';
import { SoonItem } from './SoonItem';
import { useTheme } from './useTheme';
import { useAppInfo } from './useAppInfo';
import { MoreMenu, type MenuItem } from './MoreMenu';
import {
  type View,
  VIEW_ICONS,
  menuEntries,
  menuViews,
  rememberedView,
  rowViews,
  toolViews,
  startViewOf,
  viewShown,
} from './navigation';
import { guardPlayers } from '../lib/launchCheck';
import { InstanceIconsProvider } from '../features/instances/icons/InstanceIcons';
import { PAGE_SCROLL_ID, scrollPageTo } from '../lib/pageScroll';
import { UPRIGHT, useMedia, useSideways } from '../lib/phoneScreen';
import { prefetchServerAds } from '../features/feed/useServerAds';
import { StartChecklist, type StartTask } from '../features/welcome/StartChecklist';
import { Welcome, type WelcomeNext } from '../features/welcome/Welcome';
import { noteOnboarding, welcomeOpen } from '../lib/onboarding';

/**
 * Compact status of the running operation in the rail, visible on every screen. An
 * install or repair shows in the Downloads row and the launch bar instead.
 */
function ActivityIndicator({ snapshot }: { snapshot: AppSnapshot }) {
  const active = snapshot.activeOperation;
  if (active === null || active.kind === 'install' || active.kind === 'repair') return null;
  const progress = snapshot.operationProgress;
  const percent = progressPercent(progress?.operationId === active.operationId ? progress : null);
  return (
    <p className={styles.activity} role="status">
      <StatusBadge
        tone="neutral"
        label={strings.activity[active.kind]}
        className={styles.railChip}
      />
      {percent !== null && strings.activity.percent({ percent })}
    </p>
  );
}

/** Shown while the internet cannot be reached: a row of the rail that checks again. */
function NetworkIndicator({ network }: { network: NetworkStatus }) {
  const checking = useShownError();
  return (
    <div role="status">
      {network === 'offline' && (
        <button
          type="button"
          className={styles.navItem}
          title={checking.error ?? strings.network.offlineHint}
          onClick={() => {
            checking.clear();
            void ipc.checkNetwork().catch(checking.catcher);
          }}
        >
          <Icon name="offline" />
          <span className={[styles.navLabel, styles.offline].join(' ')}>
            <span>{strings.network.offline}</span>
            <span className={styles.checkAgain}>{strings.network.check}</span>
          </span>
        </button>
      )}
    </div>
  );
}

/** Shared while there is no snapshot, so the pictures are not read again each render. */
const NO_INSTANCES: readonly InstanceSummary[] = [];

/** The catalog's section for a game folder the phone's game screen names. */
const CATALOG_OF_FOLDER: Record<PhonePickFolder, ModsKind> = {
  mods: 'mod',
  resourcepacks: 'resourcepack',
  shaderpacks: 'shader',
};
/** A phone's console screen, loaded when it first opens. */
const ConsoleScreen = lazy(() =>
  import('../features/console/ConsoleApp').then((module) => ({ default: module.ConsoleApp })),
);

/** The rail's id: the drawer that a phone's Menu tab opens. */
const RAIL_ID = 'app-rail';
/** Screens in a phone's tab bar, beside Menu; the rest are in the drawer. */
const PHONE_TABS: readonly View[] = ['servers', 'feed', 'home', 'mods'];
/** Most previous top-level screens kept for Android Back navigation. */
const MAX_VIEW_HISTORY = 12;
/** How long a phone's way back to Worlds counts as part of the game's "Invite friends". */
const INVITE_MS = 10_000;

/** On its side a phone has the height for Worlds too, unless its screen is very low. */
const ROOM_FOR_WORLDS = '(min-height: 370px)';

/** Starts each screen at its top: they all share one scrolling box. It stands before the
 * screen, whose own effects (a place it comes back to) then have the last word. */
function PageTop({ view }: { view: View }) {
  useLayoutEffect(() => {
    scrollPageTo(0);
  }, [view]);
  return null;
}

export function App() {
  const state = useAppStore();
  const achievements = useAchievements();
  // The Rust core's build profile: a debug core is a development build even
  // when its frontend was bundled.
  const { state: appInfo } = useAppInfo();
  // The screen the player chose; null until the start screen is known.
  const [chosenView, setView] = useState<View | null>(null);
  // The big screen: large tiles with no rail, over whatever screen was open.
  const [bigScreen, setBigScreen] = useState(false);
  const stopping = useShownError();
  const consoleOpening = useShownError();
  const { clear: clearConsoleError, catcher: consoleFailed } = consoleOpening;
  const [settingsSection, setSettingsSection] = useState<SettingsSection>('general');
  const [modsSection, setModsSection] = useState<ModsSection>('mod');
  const [modsInstance, setModsInstance] = useState<string | null>(null);
  // The new-installation form asked for from elsewhere (the feed's Install, the
  // command palette): Installations opens it, keyed by when it was asked.
  const [createRequest, setCreateRequest] = useState<(CreateRequest & { at: number }) | null>(null);
  /** When a help guide's link asked for the chosen installation's settings. */
  const [settingsRequest, setSettingsRequest] = useState<number | null>(null);
  // A room joined from a chat invite: Worlds opens on it.
  const [worldsRoom, setWorldsRoom] = useState<{ id: string; at: number } | null>(null);
  // Create a world asked for an installation with mods (W12): the installations there
  // were then. A new one with a mod loader, once installed, opens the dialog again on it.
  const [modsWanted, setModsWanted] = useState<readonly string[] | null>(null);
  const [worldsCreate, setWorldsCreate] = useState<{ source: string; at: number } | null>(null);
  // "Invite friends" pressed in the game's menu, and when: Worlds opens that window.
  const [worldsInvite, setWorldsInvite] = useState<number | null>(null);
  // A mod's page asked for from the command palette or a website link: Mods opens on it.
  const [modsProject, setModsProject] = useState<{
    id: string;
    at: number;
    linked?: boolean;
  } | null>(null);
  // A pack's code from a link (`fenek://share/<code>`): Mods opens its dialog.
  const [modsShare, setModsShare] = useState<{
    code: string;
    from?: string | null;
    at: number;
  } | null>(null);
  // A world shared as a map from its installation's page: Mods opens its Share screen.
  const [modsShareFile, setModsShareFile] = useState<{ path: string; at: number } | null>(null);
  // A favourites folder to show first: "Waiting for a version" from the feed.
  const [modsFolder, setModsFolder] = useState<{ id: string; at: number } | null>(null);
  // An installation's screenshots asked for from its page: Screenshots opens on it.
  const [galleryRequest, setGalleryRequest] = useState<{
    id: string;
    shot?: string;
    /** The shot's friends window opens too (the game's [To a friend]). */
    friend?: boolean;
    at: number;
  } | null>(null);
  // A server of the feed's servers tile: Servers opens at it.
  const [serverRequest, setServerRequest] = useState<{
    id: string | null;
    listing?: { id: string; address: string; play?: PlayLink | undefined };
    at: number;
  } | null>(null);
  // Counts navigations: Installations and Mods start afresh on each one, so a form or
  // a mod page left open gives way to what was asked for (from the rail or the palette).
  const [visits, setVisits] = useState(0);
  // The command palette (Ctrl+K, ⌘K on macOS), and a main action it asked the launch bar to run.
  const [paletteOpen, setPaletteOpen] = useState(false);
  /** A phone's screen (below 600 px): the rail is a drawer, opened from the tab bar. */
  const [drawerOpen, setDrawerOpen] = useState(false);
  // A phone has no windows: the console opens as a screen of its own over the page,
  // which Back or its arrow closes, back where the player was.
  const [consoleScreen, setConsoleScreen] = useState(false);
  const upright = useMedia(UPRIGHT);
  const sideways = useSideways();
  const roomForWorlds = useMedia(ROOM_FOR_WORLDS);
  const phone = upright || sideways;
  const railRef = useRef<HTMLElement>(null);
  const drawerButton = useRef<HTMLButtonElement>(null);
  /** More in the rail was opened this many times: the Downloads panel closes for it. */
  const [moreOpened, setMoreOpened] = useState(0);
  const [launchRequest, setLaunchRequest] = useState<LaunchRequest | null>(null);
  // A review started from elsewhere (a crash, a failure, an ad), and the
  // answers to reviews not read yet.
  const [review, setReview] = useState<{ prefill: ReviewPrefill; at: number } | null>(null);
  /** A review asked for while the welcome is open: shown over it, with a way back. */
  const [welcomeReview, setWelcomeReview] = useState(false);
  const [unseenAnswers, setUnseenAnswers] = useState(0);
  const [reviewsTab, setReviewsTab] = useState<'new' | 'mine'>('new');
  const [reviewsOpenKey, setReviewsOpenKey] = useState(0);
  const [dismissedAnswersFor, setDismissedAnswersFor] = useState(0);
  const prevLauncherAccountRef = useRef<string | null | undefined>(undefined);
  // A moderator decided on one of the player's servers: a mark on Servers.
  const [serverNews, setServerNews] = useState(0);
  // Keeps the skin generator's variants across screen switches for the signed-in account.
  const [skinCreateSession] = useState(() => new CreateSessionStore());
  const snapshot = state.status === 'ready' ? state.snapshot : null;
  // A phone's Menu tab says Update while a launcher update can be installed.
  const updateWaits =
    snapshot !== null &&
    snapshot.update.version !== null &&
    ['available', 'downloading', 'ready'].includes(snapshot.update.phase);
  const launcherAccountId =
    snapshot !== null &&
    snapshot.account.launcherAccount.id !== null &&
    !snapshot.account.launcherAccount.needsSignIn
      ? snapshot.account.launcherAccount.id
      : null;
  useEffect(() => {
    if (launcherAccountId === null) skinCreateSession.clear();
    else skinCreateSession.get(launcherAccountId);
  }, [launcherAccountId, skinCreateSession]);
  // The start screen is picked once, from the first state the core sends.
  const [rootView, setRootView] = useState<View | null>(null);
  const [viewHistory, setViewHistory] = useState<View[]>([]);
  if (chosenView === null && snapshot !== null) {
    const start = startViewOf(snapshot);
    setView(start);
    setRootView(start);
  }
  const settings = snapshot?.settings;
  // The feed switched off while open gives way to Installations.
  const view = chosenView !== null && viewShown(chosenView, settings) ? chosenView : 'home';
  const effectiveRoot = rootView !== null && viewShown(rootView, settings) ? rootView : 'home';
  const recordVisit = (from: View, to: View) => {
    if (to === from) return;
    if (to === effectiveRoot) {
      setViewHistory([]);
      return;
    }
    setViewHistory((prev) =>
      [...prev.filter((item) => item !== to && item !== from), from].slice(-MAX_VIEW_HISTORY),
    );
  };
  const madeForWorld =
    modsWanted === null
      ? undefined
      : snapshot?.instances.find(
          (i) => !modsWanted.includes(i.id) && i.loader !== null && i.health === 'ready' && !i.busy,
        );
  if (madeForWorld !== undefined) {
    setModsWanted(null);
    setWorldsCreate((current) => ({ source: madeForWorld.id, at: (current?.at ?? 0) + 1 }));
    recordVisit(view, 'worlds');
    setView('worlds');
    setVisits((count) => count + 1);
  }
  const tabs = rowViews.filter((item) => viewShown(item, settings));
  /** Opens a screen; with "Last opened" the core remembers it for the next start. Settings
   * not saved yet ask first. */
  const navigateNow = (next: View, options?: { fromBack?: boolean }) => {
    if (options?.fromBack !== true) recordVisit(view, next);
    setView(next);
    setConsoleScreen(false);
    setBigScreen(false);
    setDrawerOpen(false);
    setVisits((count) => count + 1);
    setCreateRequest(null);
    setSettingsRequest(null);
    setModsProject(null);
    setModsShare(null);
    setModsShareFile(null);
    setModsFolder(null);
    setGalleryRequest(null);
    setServerRequest(null);
    setWorldsCreate(null);
    setWorldsInvite(null);
    setWorldsRoom(null);
    // Worlds opened by the player: the dialog that asked is given up.
    if (next === 'worlds') setModsWanted(null);
    const remembered = rememberedView(next);
    if (
      settings?.startView === 'last' &&
      settings.writable &&
      remembered !== null &&
      remembered !== settings.lastView
    ) {
      // Only a convenience: a failure leaves the previous screen remembered.
      void ipc.setAppSettings({ lastView: remembered }).catch(() => undefined);
    }
  };
  const navigate = (next: View) => {
    leaveGuarded(() => {
      navigateNow(next);
    });
  };
  /** Goes to `next`, then asks it for something (a project, a form, a server): after the
   * question about changes not saved, since going clears every such request. */
  const navigateThen = (next: View, then: () => void) => {
    leaveGuarded(() => {
      navigateNow(next);
      then();
    });
  };
  /** Settings → Privacy, from the line about the statistics. */
  const openPrivacy = () => {
    leaveGuarded(() => {
      setSettingsSection('privacy');
      navigate('settings');
    });
  };
  const openConsole = () => {
    if (onPhone()) {
      setDrawerOpen(false);
      setConsoleScreen(true);
      return;
    }
    clearConsoleError();
    void ipc.openConsole().catch(consoleFailed);
  };
  useBackCloses(
    consoleScreen,
    () => {
      setConsoleScreen(false);
    },
    'subscreen',
  );
  usePhoneBack(
    drawerOpen,
    () => {
      setDrawerOpen(false);
      drawerButton.current?.focus();
    },
    'overlay',
  );
  usePhoneBack(
    paletteOpen,
    () => {
      setPaletteOpen(false);
    },
    'overlay',
  );
  usePhoneBack(
    bigScreen,
    () => {
      setBigScreen(false);
    },
    'subscreen',
  );
  // macOS takes ⌘ where the others take Ctrl; there Ctrl+K deletes to the end of a line.
  const macos = appInfo.status === 'ready' && appInfo.info.os === 'macos';
  /**
   * Makes an installation the chosen one, as Installations does; false when the
   * settings cannot be written or the change failed.
   */
  const chooseInstallation = async (instanceId: string): Promise<boolean> => {
    if (snapshot === null) return false;
    if (instanceId === snapshot.settings.selectedInstanceId) return true;
    if (!snapshot.settings.writable) return false;
    try {
      await ipc.setAppSettings({ selectedInstanceId: instanceId });
    } catch {
      return false;
    }
    // Events normally bring the change; a refresh covers a missed one.
    appStore.refresh();
    return true;
  };
  /** The installation's main action, run in the launch bar once it is the chosen one: there
   * its progress and errors show. */
  const playInstallation = (instanceId: string) => {
    const instance = snapshot?.instances.find((i) => i.id === instanceId);
    if (snapshot === null || instance === undefined) return;
    const runs = mainActionOf(instance, snapshot).enabled;
    void chooseInstallation(instance.id).then((ok) => {
      if (ok && runs) setLaunchRequest({ instanceId: instance.id, at: Date.now() });
    });
  };
  // A crash not seen yet: its installation, with the crash card in sight. A new window
  // already opened there (startViewOf); a window kept through the run goes there now.
  const crash = snapshot === null ? null : crashToShow(snapshot);
  const crashRunId = crash?.runId ?? null;
  const [revealCrash, setRevealCrash] = useState<{ runId: string; at: number } | null>(null);
  const [crashSheet, setCrashSheet] = useState<{
    runId: string;
    install: boolean;
    /** The fix asked for in the uninstaller. */
    press?: CrashAction | null;
  } | null>(null);
  const landOnCrash = useRef<(() => void) | null>(null);
  useEffect(() => {
    landOnCrash.current =
      crash === null
        ? null
        : () => {
            // Settings typed but not saved are asked about first.
            leaveGuarded(() => {
              markCrashShown(crash.runId);
              void chooseInstallation(crash.instanceId);
              if (view !== 'home') navigate('home');
              setRevealCrash({ runId: crash.runId, at: Date.now() });
              setCrashSheet({ runId: crash.runId, install: false });
            });
          };
  });
  useEffect(() => {
    if (crashRunId !== null) landOnCrash.current?.();
  }, [crashRunId]);
  // Fenek's card opens the window of the last crash again.
  const lastRunId = snapshot?.lastRun?.runId ?? null;
  useEffect(
    () =>
      onOpenCrashSheet((install) => {
        if (lastRunId !== null) setCrashSheet({ runId: lastRunId, install });
      }),
    [lastRunId],
  );
  // Achievements: checked once the launcher is ready, after each game and when a
  // word they count is noted.
  const coreReady = snapshot !== null;
  const gameEnded = snapshot?.lastRun?.endedAt ?? null;
  useEffect(() => {
    if (coreReady) void checkAchievements();
  }, [coreReady, gameEnded]);
  useEffect(
    () =>
      onAchievementsChanged(() => {
        void checkAchievements();
      }),
    [],
  );
  // Direct3D 12 did not open the game in compatibility mode: LLVMpipe, at once.
  useCompatRetry(snapshot, playInstallation);
  // Play on the latest release while nothing is installed (the first-run board).
  /** The Studio mod whose filming world is being made, by its slug. */
  const [filming, setFilming] = useState<string | null>(null);
  const quickPlay = useQuickPlay(snapshot, chooseInstallation, setLaunchRequest);
  const latest = useLatestRelease(snapshot !== null && snapshot.instances.length === 0);
  // The welcome at the first start takes the whole window until it is gone through.
  const welcome = snapshot !== null && welcomeOpen(snapshot);
  const welcomeShown = useRef(welcome);
  const hasBackView = !welcome && viewHistory.some((item) => viewShown(item, settings));
  const stepBackView = (): boolean | undefined => {
    for (let i = viewHistory.length - 1; i >= 0; i -= 1) {
      const target = viewHistory[i];
      if (target !== undefined && viewShown(target, settings)) {
        const remaining = viewHistory.slice(0, i);
        const step = { ran: false };
        leaveGuarded(() => {
          step.ran = true;
          setViewHistory(remaining);
          navigateNow(target, { fromBack: true });
        });
        if (!step.ran || remaining.some((item) => viewShown(item, settings))) return false;
        return;
      }
    }
    setViewHistory([]);
  };
  usePhoneBack(hasBackView, stepBackView, 'view');
  // While a game with "Smooth play" runs the window keeps still.
  const run = snapshot?.currentRun ?? null;
  const quiet =
    run !== null &&
    run.kind === 'game' &&
    run.endedAt === null &&
    (snapshot?.instances.some((i) => i.id === run.instanceId && i.smooth !== null) ?? false);
  useEffect(() => {
    applyQuiet(quiet);
  }, [quiet]);
  useEffect(() => {
    void loadAddedSiteLanguages();
  }, []);
  // The phone's game screen brought the launcher back for "Invite friends" (stage
  // 15): the Worlds tab, where the world opens for friends. A computer answers nothing.
  // The screen the phone's game screen asked for: "Invite friends" and the buttons of its
  // windows for a folder, for the game that runs.
  const toGameScreen = useRef<(screen: PhoneScreen) => void>(() => undefined);
  const laterGameScreen = useRef<PhoneScreen | null>(null);
  const [gameAdd, setGameAdd] = useState<GameAddOutcome | null>(null);
  useEffect(() => {
    toGameScreen.current = (screen) => {
      if (screen === 'worlds') {
        // The mod's button in the game's menu asks for its window too: it stays.
        if (view === 'worlds' && worldsInvite !== null && Date.now() - worldsInvite < INVITE_MS)
          return;
        navigate('worlds');
        return;
      }
      if (screen === 'gallery') {
        navigate('screenshots');
        return;
      }
      // Asked before the launcher has loaded (it started from the game's window): kept
      // until it has, since the phone asks only once.
      if (snapshot === null) {
        laterGameScreen.current = screen;
        return;
      }
      const instanceId =
        // eslint-disable-next-line @typescript-eslint/no-unnecessary-condition -- the core may leave it out
        snapshot.currentRun?.instanceId ?? snapshot.settings.selectedInstanceId ?? null;
      if (instanceId === null) return;
      const [step, folder] = screen.split('-') as ['catalog' | 'add' | 'files', PhonePickFolder];
      if (step === 'add') {
        void pickForGame({ instanceId, folder }).then(setGameAdd);
        return;
      }
      navigate('mods');
      setModsInstance(instanceId);
      setModsSection(step === 'files' ? 'installed' : CATALOG_OF_FOLDER[folder]);
    };
  });
  const loaded = snapshot !== null;
  useEffect(() => {
    const screen = laterGameScreen.current;
    if (!loaded || screen === null) return;
    laterGameScreen.current = null;
    toGameScreen.current(screen);
  }, [loaded]);
  // Our /link page opened on this phone with a computer's sign-in code (stage 6):
  // the confirmation, which names the computer and waits for a press.
  const [linkCode, setLinkCode] = useState<string | null>(null);
  // Our /take page opened on this phone with a computer's QR code: the
  // installation it gives, once its player says "Give".
  const [takeLink, setTakeLink] = useState<string | null>(null);
  useEffect(() => {
    if (!onPhone()) return undefined;
    const asked = () => {
      if (document.visibilityState !== 'visible') return;
      ipc
        .phoneLinkCode()
        .then((code) => {
          if (code !== null) setLinkCode(code);
        })
        .catch(() => undefined);
      ipc
        .phoneTakeLink()
        .then((link) => {
          if (link !== null) setTakeLink(link);
        })
        .catch(() => undefined);
      ipc
        .phoneWantedScreen()
        .then((screen) => {
          if (screen === null) return;
          // The friends sheet, left open, would cover the tab on a phone.
          hideFriends();
          toGameScreen.current(screen);
        })
        .catch(() => undefined);
    };
    asked();
    document.addEventListener('visibilitychange', asked);
    return () => {
      document.removeEventListener('visibilitychange', asked);
    };
  }, []);
  useEffect(() => {
    welcomeShown.current = welcome;
    noteOnboarding(snapshot?.settings.onboarding ?? null);
  });
  const offline = snapshot?.network === 'offline';
  useEffect(() => {
    noteOffline(offline);
  }, [offline]);
  // The system says that a network came or went: the core looks at once, not at its next
  // turn. Only a sign: a network can be there without the internet, so the core decides.
  useEffect(() => {
    const look = () => {
      void ipc.checkNetwork().catch(() => undefined);
    };
    window.addEventListener('online', look);
    window.addEventListener('offline', look);
    return () => {
      window.removeEventListener('online', look);
      window.removeEventListener('offline', look);
    };
  }, []);

  // The servers beside an own world on Worlds (signed out) are asked for ahead, so the
  // screen opens with them and nothing moves when they come.
  const ownAccount = snapshot?.account.launcherAccount;
  // Not while the feed is off: then the launcher asks the feed's service for nothing
  // until a screen of its own does.
  const askAds =
    snapshot !== null &&
    !offline &&
    snapshot.settings.feed.enabled &&
    (ownAccount?.id === null || ownAccount?.needsSignIn === true);
  useEffect(() => {
    if (askAds) prefetchServerAds('worlds');
  }, [askAds]);
  // A website link opens its project's page in Mods, where its buttons wait a
  // second. While the welcome is open the link waits in the core.
  const openLink = useRef<(link: SiteLink) => void>(() => undefined);
  const openServer = useRef<(server: SharedServer, play?: PlayLink) => void>(() => undefined);
  const openShare = useRef<(code: string, from?: string) => void>(() => undefined);
  const openScreen = useRef<(screen: OpenScreen) => void>(() => undefined);
  const openInstance = useRef<(link: InstanceLink) => void>(() => undefined);
  const openHelp = useRef<(link: HelpLink) => void>(() => undefined);
  const openVersion = useRef<(version: string) => void>(() => undefined);
  useEffect(() => {
    // A game version's link from the site's "Almost there!": the new-installation form
    // with it chosen, as the feed's Install opens it. Creating stays a press.
    openVersion.current = (version) => {
      leaveGuarded(() => {
        navigateThen('home', () => {
          setCreateRequest({ version, loader: null, at: Date.now() });
        });
      });
    };
    // An installation's shortcut or Steam tile: its page, and its game when the
    // core says the shortcut is the installation's own.
    openInstance.current = (link) => {
      if (snapshot?.instances.some((i) => i.id === link.instanceId) !== true) return;
      leaveGuarded(() => {
        navigate('home');
        const at = snapshot.instances.find((i) => i.id === link.instanceId);
        // Its card on the installation's page turns "Smooth play" on, where there is one.
        const card = at?.health === 'ready' && at.rtx === null && at.smooth === null;
        if (link.start && link.smooth && card)
          void chooseInstallation(link.instanceId).then((ok) => {
            if (!ok) return;
            askSmooth(link.instanceId, () => {
              openInstance.current({ ...link, smooth: false });
            });
          });
        else if (link.start) playInstallation(link.instanceId);
        else void chooseInstallation(link.instanceId);
      });
    };
    // A help guide's screen: it only opens, as the guide's step says.
    const openScreenNow = (screen: OpenScreen) => {
      if (screen === 'big-screen') {
        setBigScreen(true);
        return;
      }
      if (screen === 'mods' || screen === 'worlds' || screen === 'skins' || screen === 'servers') {
        navigate(screen);
        return;
      }
      if (screen === 'accounts') {
        navigate('account');
        return;
      }
      if (screen === 'friends') {
        showFriends();
        return;
      }
      if (screen === 'themes' || screen === 'earn' || screen === 'backups') {
        navigate(screen);
        return;
      }
      if (screen === 'settings' || screen.startsWith('settings-')) {
        setSettingsSection(
          screen === 'settings-feed'
            ? 'feed'
            : screen === 'settings-privacy'
              ? 'privacy'
              : screen === 'settings-voice'
                ? 'voice'
                : 'general',
        );
        navigate('settings');
        return;
      }
      navigateThen('home', () => {
        if (screen === 'new-installation')
          setCreateRequest({ version: null, loader: null, at: Date.now() });
        else if (screen === 'installation-settings') setSettingsRequest(Date.now());
      });
    };
    openScreen.current = (screen) => {
      // Every step after the question, if settings are not saved yet.
      leaveGuarded(() => {
        openScreenNow(screen);
      });
    };
    // What the player asked for in the uninstaller.
    openHelp.current = (help) => {
      leaveGuarded(() => {
        if (help.what === 'fenek') {
          showChat(FENEK);
          return;
        }
        if (help.what === 'crash') {
          markCrashShown(help.runId);
          void chooseInstallation(help.instanceId);
          navigate('home');
          setCrashSheet({ runId: help.runId, install: false, press: help.fix });
          return;
        }
        const { way } = help;
        const screen = OPEN_SCREENS.find((name) => name === way.launcher);
        if (screen === undefined) return;
        if (screen === 'mods' && modsInstance === null)
          setModsInstance(snapshot?.settings.selectedInstanceId ?? null);
        openScreenNow(screen);
        // The first visit's screen of Accounts holds the nick and the sign-in themselves.
        if (screen === 'accounts' && snapshot !== null && !hasPlayer(snapshot.account, null))
          return;
        void import('./guide').then(({ runGuide }) => runGuide(way.open, way.ring));
      });
    };
    // A server's link (a friend's page on the site): an ad in Servers, a catalog
    // server opened in the catalog, found there by its address.
    // A link to play opens it with the play it asks.
    openServer.current = (server, play) => {
      if (server.kind === 'ad') {
        navigateThen('servers', () => {
          setServerRequest({ id: server.id, at: Date.now() });
        });
        return;
      }
      ipc
        .monitorServer(server.id)
        .then(({ server: found }) => {
          navigateThen('servers', () => {
            setServerRequest({
              id: null,
              listing: { id: found.id, address: found.address, play },
              at: Date.now(),
            });
          });
        })
        .catch(() => {
          navigate('servers');
        });
    };
    // A pack's code: its dialog in Mods shows the pack; installing stays a press.
    openShare.current = (code, from) => {
      navigateThen('mods', () => {
        setModsShare({ code, from: from ?? null, at: Date.now() });
      });
    };
    openLink.current = (link) => {
      navigateThen('mods', () => {
        if (modsInstance === null) setModsInstance(snapshot?.settings.selectedInstanceId ?? null);
        setModsSection(link.kind);
        setModsProject({ id: link.slug, at: Date.now(), linked: true });
      });
    };
  });
  const linksOpen = snapshot !== null && !welcome;
  useEffect(() => {
    if (!linksOpen) return;
    const take = () => {
      ipc
        .siteLinkTake()
        .then((link) => {
          const server = serverLinkOf(link);
          const share = shareLinkOf(link);
          const screen = openScreenOf(link);
          const instance = instanceLinkOf(link);
          const version = versionLinkOf(link);
          const help = helpLinkOf(link);
          const invite = inviteLinkOf(link);
          const film = filmLinkOf(link);
          if (help !== null) openHelp.current(help);
          else if (instance !== null) openInstance.current(instance);
          else if (version !== null) openVersion.current(version);
          else if (server !== null) openServer.current(server, playLinkOf(link) ?? undefined);
          else if (share !== null) openShare.current(share);
          else if (screen !== null) openScreen.current(screen);
          else if (invite !== null) cameByInvite(invite);
          else if (film !== null) setFilming(film);
          else if (isSiteLink(link)) openLink.current(link);
        })
        .catch(() => undefined);
    };
    take();
    const stop = onSiteLink(take);
    // A phone opened by a server's page on our site comes back to the front: the
    // core asks the app for the link when the interface takes one.
    const shown = () => {
      if (document.visibilityState === 'visible') take();
    };
    if (onPhone()) document.addEventListener('visibilitychange', shown);
    return () => {
      stop();
      document.removeEventListener('visibilitychange', shown);
    };
  }, [linksOpen]);
  // The game's [To a friend] ("Screenshot to a friend"): the shot opens in Screenshots with its
  // friends window, where the player picks who gets it. Nothing goes by itself.
  const openGameShot = useRef<(shot: GameShot) => void>(() => undefined);
  useEffect(() => {
    openGameShot.current = (shot) => {
      navigateThen('screenshots', () => {
        setGalleryRequest({ id: shot.instanceId, shot: shot.file, friend: true, at: Date.now() });
      });
    };
  });
  useEffect(() => {
    if (!linksOpen) return;
    const take = () => {
      ipc
        .gameShotTake()
        .then((shot) => {
          if (shot !== null) openGameShot.current(shot);
        })
        .catch(() => undefined);
    };
    take();
    return onGameShot(take);
  }, [linksOpen]);
  // "Invite friends" in the game's own menus: Worlds, with the window that picks
  // a friend open. The world opens only with the invite sent from it.
  const openGameInvite = useRef<() => void>(() => undefined);
  useEffect(() => {
    openGameInvite.current = () => {
      leaveGuarded(() => {
        hideFriends();
        navigateNow('worlds');
        // After navigate, which clears the request.
        setWorldsInvite(Date.now());
      });
    };
  });
  useEffect(() => {
    if (!linksOpen) return;
    const take = () => {
      ipc
        .gameInviteTake()
        .then((asked) => {
          if (asked) openGameInvite.current();
        })
        .catch(() => undefined);
    };
    take();
    return onGameInvite(take);
  }, [linksOpen]);
  /** Opens where the welcome led. */
  const afterWelcome = (next: WelcomeNext) => {
    switch (next.kind) {
      case 'feed':
        navigate(viewShown('feed', settings) ? 'feed' : 'home');
        return;
      case 'pack':
        navigateThen('mods', () => {
          setModsSection('modpack');
          if (next.projectId !== undefined) setModsProject({ id: next.projectId, at: Date.now() });
        });
        return;
      case 'bringIn':
        // After navigate, which clears the request.
        navigateThen('home', () => {
          setCreateRequest({ version: null, loader: null, bringIn: true, at: Date.now() });
        });
        return;
      case 'create':
        navigateThen('home', () => {
          setCreateRequest({ version: null, loader: null, at: Date.now() });
        });
        return;
    }
  };
  const startViews: Record<StartTask, View> = {
    nick: 'account',
    install: 'home',
    mod: 'mods',
    skin: 'skins',
    world: 'worlds',
    theme: 'themes',
  };
  // «Where to start» above the feed, or on Installations when the feed is off.
  const startList =
    snapshot?.settings.onboarding.checklist === true ? (
      <StartChecklist
        snapshot={snapshot}
        onGo={(task) => {
          navigate(startViews[task]);
        }}
      />
    ) : null;
  /** Carries out what was chosen in the command palette, which closes first. */
  const runPaletteNow = (target: PaletteTarget, main: boolean) => {
    switch (target.kind) {
      case 'view':
        if (target.view === 'reviews') setReview(null);
        navigate(target.view);
        return;
      case 'console':
        openConsole();
        return;
      case 'settings':
        setSettingsSection(target.section);
        navigate('settings');
        return;
      case 'modsSection':
        setModsSection(target.section);
        navigate('mods');
        return;
      case 'newInstallation':
        // After navigate, which clears the request.
        navigateThen('home', () => {
          setCreateRequest({
            version: target.version ?? null,
            loader: target.loader,
            at: Date.now(),
          });
        });
        return;
      case 'installation': {
        const instance = snapshot?.instances.find((i) => i.id === target.instanceId);
        if (snapshot === null || instance === undefined) return;
        const chosen = instance.id === snapshot.settings.selectedInstanceId;
        if (!main || (!chosen && !snapshot.settings.writable)) {
          navigate('home');
          void chooseInstallation(instance.id);
          return;
        }
        // The main action runs in the launch bar, where its progress and errors show,
        // once the installation is the chosen one. Launching can ask about the mods
        // in a dialog: the palette is closed by then.
        playInstallation(instance.id);
        return;
      }
      case 'installedMod':
        navigateThen('mods', () => {
          setModsInstance(target.instanceId);
          setModsSection('installed');
          if (target.projectId !== null) setModsProject({ id: target.projectId, at: Date.now() });
        });
        return;
      case 'catalogMod':
        navigateThen('mods', () => {
          if (modsInstance === null) setModsInstance(snapshot?.settings.selectedInstanceId ?? null);
          setModsSection(target.section ?? 'mod');
          setModsProject({ id: target.projectId, at: Date.now() });
        });
        return;
    }
  };
  const runPalette = (target: PaletteTarget, main: boolean) => {
    setPaletteOpen(false);
    // Every step after the question, if settings are not saved yet.
    leaveGuarded(() => {
      runPaletteNow(target, main);
    });
  };
  const openReviewsMine = () => {
    setReview(null);
    setReviewsTab('mine');
    setReviewsOpenKey((k) => k + 1);
    navigate('reviews');
  };
  const menuItems: MenuItem[] = menuEntries.map((entry, index) =>
    entry === 'separator'
      ? { kind: 'separator', key: `separator-${String(index)}` }
      : entry === 'console'
        ? {
            kind: 'item',
            key: entry,
            label: strings.nav.console,
            current: false,
            onSelect: openConsole,
          }
        : {
            kind: 'item',
            key: entry,
            label: strings.nav[entry],
            current: view === entry,
            ...(entry === 'reviews' && unseenAnswers > 0 ? { badge: unseenAnswers } : {}),
            onSelect: () => {
              if (entry === 'reviews') {
                setReview(null);
                setReviewsTab(unseenAnswers > 0 ? 'mine' : 'new');
                setReviewsOpenKey((k) => k + 1);
              }
              navigate(entry);
            },
          },
  );
  const inMenu = menuViews.includes(view);
  // The tab bar of a phone: the screens played most, and the drawer for the rest.
  const barTabs = tabs.filter(
    (item) => PHONE_TABS.includes(item) || (item === 'worlds' && sideways && roomForWorlds),
  );
  const inDrawer = chosenView !== null && !barTabs.includes(view);
  // Answers to reviews: asked at start only when an open review exists (zero requests
  // otherwise), pushed live via `reviews://unseen` when background polling finds replies,
  // and synced once on sign-in to pull replies from other devices.
  const ready = state.status === 'ready';
  // Which tabs were opened today, a flag each (stage 3): never their
  // order, their time or each press.
  useEffect(() => {
    if (!ready) return;
    void ipc.statsTab(view).catch(() => undefined);
  }, [ready, view]);
  useEffect(() => {
    if (!ready) return;
    void ipc
      .reviewsMine()
      .then((mine) => {
        setUnseenAnswers(mine.unseen);
      })
      .catch(() => undefined);
    return onReviewsUnseen((count) => {
      setUnseenAnswers(count);
    });
  }, [ready]);
  useEffect(() => {
    if (!ready) return;
    const prev = prevLauncherAccountRef.current;
    prevLauncherAccountRef.current = launcherAccountId;
    // One-time sync only when the player actually signs in (null -> id or account switch),
    // never on normal startup, so users without reviews make zero network requests.
    if (prev !== undefined && prev !== launcherAccountId && launcherAccountId !== null) {
      void ipc
        .reviewsMine(true)
        .then((mine) => {
          setUnseenAnswers(mine.unseen);
        })
        .catch(() => undefined);
    }
  }, [ready, launcherAccountId]);
  // The player's servers in the catalog: asked at start and every hour while signed
  // in; «My servers» clears the mark once it has shown what was decided.
  const launcherAccount = snapshot?.account.launcherAccount.id ?? null;
  useEffect(() => {
    if (!ready || launcherAccount === null) return;
    let live = true;
    const ask = () => {
      void ipc
        .monitorMine()
        .then((mine) => {
          if (live) setServerNews(unseenDecisions(mine).length);
        })
        .catch(() => undefined);
    };
    ask();
    const timer = window.setInterval(ask, 3_600_000);
    const seen = () => {
      setServerNews(0);
    };
    window.addEventListener(SEEN_EVENT, seen);
    return () => {
      live = false;
      window.clearInterval(timer);
      window.removeEventListener(SEEN_EVENT, seen);
    };
  }, [ready, launcherAccount]);
  // A Play with nobody set to play opens Accounts instead: the
  // player sets their name there first.
  const shownSnapshot = useRef(snapshot);
  const recordVisitRef = useRef((to: View) => {
    recordVisit(view, to);
  });
  useEffect(() => {
    shownSnapshot.current = snapshot;
    recordVisitRef.current = (to: View) => {
      recordVisit(view, to);
    };
  });
  useEffect(
    () =>
      guardPlayers({
        has: (instanceId) => {
          const now = shownSnapshot.current;
          if (now === null) return true;
          const instance =
            instanceId === null ? undefined : now.instances.find((item) => item.id === instanceId);
          return hasPlayer(now.account, instance?.profile ?? null);
        },
        missing: () => {
          recordVisitRef.current('account');
          setView('account');
          // Out from under the big screen and the console, where Accounts would not show.
          setBigScreen(false);
          setConsoleScreen(false);
          setVisits((count) => count + 1);
        },
      }),
    [],
  );
  // The review screen is a menu screen: never remembered as the start one.
  useEffect(
    () =>
      onOpenReview((prefill) => {
        // The welcome has no rail and takes the whole window: the review opens over it.
        if (welcomeShown.current) {
          setReview({ prefill, at: Date.now() });
          setWelcomeReview(true);
          return;
        }
        // Settings not saved yet ask first.
        leaveGuarded(() => {
          setReview({ prefill, at: Date.now() });
          recordVisitRef.current('reviews');
          setView('reviews');
        });
      }),
    [],
  );
  // Its form starts from the top, wherever the screen it was opened from stood.
  const reviewAt = review?.at ?? null;
  useEffect(() => {
    if (reviewAt !== null) scrollPageTo(0);
  }, [reviewAt]);
  useTheme(snapshot?.settings.theme, snapshot?.settings.appearance);
  // Snow in winter: looked at when the settings change, enough for a season.
  const snowOn = snapshot?.settings.appearance.snow === true;
  const motionOn = snapshot?.settings.appearance.motion !== false;
  const snow = useMemo(() => {
    const lies = snowOn && isWinter(new Date());
    return { lies, falls: lies && motionOn };
  }, [snowOn, motionOn]);
  // A language change remounts the screens so every text is read again.
  const lang = useLanguage(snapshot?.settings.language);
  // Once the interface shows real content, a new version's start counts as
  // good; one that never gets here is left after a few starts.
  const shown = snapshot !== null;
  useEffect(() => {
    if (!shown) return;
    void ipc.interfaceReady().catch(() => undefined);
    // Once the screen is on the glass (the frame after the next), the calls that wait for it go.
    requestAnimationFrame(() => {
      requestAnimationFrame(firstScreenDrawn);
    });
  }, [shown]);
  // Ctrl+Shift+L (Cmd+Shift+L on macOS) opens the console.
  const consoleKey = useRef(openConsole);
  useEffect(() => {
    consoleKey.current = openConsole;
  });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.shiftKey && event.code === 'KeyL') {
        event.preventDefault();
        consoleKey.current();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
    };
  }, []);
  // Ctrl+K (⌘K on macOS) opens or closes the command palette, never over another
  // modal dialog. A key of this window only: no shortcut reaches the system or the game.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.code !== 'KeyK' || event.shiftKey || event.altKey || event.isComposing) return;
      if (macos ? !event.metaKey || event.ctrlKey : !event.ctrlKey || event.metaKey) return;
      event.preventDefault();
      if (event.repeat) return;
      if (paletteOpen) setPaletteOpen(false);
      else if (!welcomeShown.current && document.querySelector('[aria-modal="true"]') === null)
        setPaletteOpen(true);
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
    };
  }, [macos, paletteOpen]);

  // A gamepad drives the launcher while it is held: Y the search, LB and RB the
  // screens of the rail, B with nothing to close back to Installations.
  const railViews = [...tabs, ...toolViews];
  useGamepadMode({
    onSearch: () => {
      if (paletteOpen) setPaletteOpen(false);
      else if (!welcomeShown.current && document.querySelector('[aria-modal="true"]') === null)
        setPaletteOpen(true);
    },
    onSection: (step) => {
      if (railViews.length === 0) return;
      const at = railViews.indexOf(view);
      const next = railViews[(Math.max(0, at) + step + railViews.length) % railViews.length];
      if (next !== undefined && next !== view) navigate(next);
    },
    onBack: () => {
      if (bigScreen) setBigScreen(false);
      else if (view !== 'home') navigate('home');
    },
    onBigScreen: () => {
      setBigScreen((now) => !now);
    },
  });
  useBigScreenRequest(() => {
    setBigScreen(true);
  });

  // The drawer takes the focus as it opens and gives it back to Menu as it closes.
  // Escape closes it unless a panel or menu in it took the key or a dialog is open; a
  // window grown past a phone's width closes it too, since the rail is in place there.
  useEffect(() => {
    if (!drawerOpen) return;
    const rail = railRef.current;
    const first =
      rail?.querySelector<HTMLElement>('nav [aria-current="page"]') ??
      rail?.querySelector<HTMLElement>('nav button');
    first?.focus();
    const close = () => {
      setDrawerOpen(false);
      drawerButton.current?.focus();
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing) return;
      if (rail?.querySelector('[aria-expanded="true"]')) return;
      if (document.querySelector('[aria-modal="true"]') !== null) return;
      close();
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
    };
  }, [drawerOpen]);
  // A window grown past a phone's width has the rail in place: no drawer is left open.
  if (drawerOpen && !phone) setDrawerOpen(false);

  return (
    <InstanceIconsProvider instances={snapshot?.instances ?? NO_INSTANCES}>
      <AchievementToast
        onOpen={() => {
          navigate('account');
        }}
        onCosmetics={() => {
          navigate('skins');
        }}
      />
      <AppProviders snow={snow} account={launcherAccount}>
        {welcome ? (
          <>
            {/* Kept while a review is open over it, with what was typed and chosen. */}
            <div className={styles.welcomeBox} hidden={welcomeReview}>
              <Welcome key={lang} snapshot={snapshot} onDone={afterWelcome} />
            </div>
            {welcomeReview && (
              <div className={styles.welcomeReview}>
                <main className={styles.content}>
                  <ReviewsView
                    key={review?.at ?? 0}
                    snapshot={snapshot}
                    prefill={review?.prefill ?? null}
                    onUnseen={setUnseenAnswers}
                    onBack={() => {
                      setWelcomeReview(false);
                    }}
                  />
                </main>
              </div>
            )}
          </>
        ) : (
          <div className={styles.shell} key={lang} data-big={bigScreen || undefined}>
            {/* Concept A: the rail on the inline-start side holds the brand, the screens,
          friends, downloads, More and who plays; the launch bar sits at the foot. */}
            <header
              id={RAIL_ID}
              ref={railRef}
              className={styles.rail}
              data-open={drawerOpen || undefined}
            >
              <div className={styles.brandRow}>
                <Logo />
                <h1 className={styles.brand}>
                  <span className={styles.brandName}>{strings.brand.name}</span>{' '}
                  <span className={styles.brandSuffix}>{strings.brand.suffix}</span>
                </h1>
                {/* Only on a phone, where the rail is a drawer over the page. */}
                <button
                  type="button"
                  className={styles.drawerClose}
                  aria-label={strings.nav.closeMenu}
                  title={strings.nav.closeMenu}
                  onClick={() => {
                    setDrawerOpen(false);
                    drawerButton.current?.focus();
                  }}
                >
                  <Icon name="x" />
                </button>
              </div>
              {/* A phone's drawer leads with a waiting launcher update. */}
              {phone && snapshot !== null && (
                <UpdateBadge update={snapshot.update} inGame={snapshot.currentRun !== null} />
              )}
              {/* Find: the command palette, outside the main nav (it is not a screen). */}
              <button
                type="button"
                className={[styles.navItem, styles.find].join(' ')}
                aria-haspopup="dialog"
                aria-expanded={paletteOpen}
                aria-keyshortcuts={macos ? 'Meta+K' : 'Control+K'}
                title={strings.palette.findHint({ keys: macos ? '⌘K' : 'Ctrl+K' })}
                onClick={(event) => {
                  // Focus comes back here when the palette closes, on macOS too.
                  event.currentTarget.focus();
                  setPaletteOpen(true);
                }}
              >
                <Icon name="search" />
                <span className={styles.navLabel}>{strings.palette.find}</span>
              </button>
              {appInfo.status === 'ready' && appInfo.info.buildProfile === 'debug' && (
                <StatusBadge
                  tone="neutral"
                  label={strings.devBuildTag}
                  className={styles.railChip}
                />
              )}
              {appInfo.status === 'ready' && appInfo.info.testProfile !== null && (
                <StatusBadge
                  tone="warning"
                  label={strings.testProfileTag({ name: appInfo.info.testProfile })}
                  className={styles.railChip}
                />
              )}
              <nav aria-label={strings.nav.label} className={styles.nav}>
                {tabs.map((item) => {
                  const icon = VIEW_ICONS[item];
                  return (
                    <button
                      key={item}
                      type="button"
                      className={styles.navItem}
                      // On its side a phone's menu leaves out what stands in the tab bar.
                      data-tabbed={barTabs.includes(item) || undefined}
                      // No screen is current until the start screen is known.
                      aria-current={chosenView !== null && view === item ? 'page' : undefined}
                      title={strings.nav[item]}
                      onClick={() => {
                        navigate(item);
                      }}
                    >
                      <Icon name={icon} />
                      <span className={styles.navLabel}>{strings.nav[item]}</span>
                      {item === 'servers' && serverNews > 0 && (
                        <>
                          <span className={styles.newsDot} aria-hidden="true" />
                          <span className={styles.visuallyHidden}>{strings.nav.serversNews}</span>
                        </>
                      )}
                    </button>
                  );
                })}
                <SoonItem icon="car" label={strings.nav.gtaRp} />
              </nav>
              <div className={styles.railEnd}>
                {snapshot !== null && <ActivityIndicator snapshot={snapshot} />}
                {snapshot !== null && <NetworkIndicator network={snapshot.network} />}
                {snapshot !== null && (
                  <RailEarn
                    account={snapshot.account.launcherAccount.id}
                    current={chosenView !== null && view === 'earn'}
                    onOpen={() => {
                      navigate('earn');
                    }}
                  />
                )}
                {snapshot !== null && snapshot.discordCommunity && !snapshot.parental.on && (
                  <RailDiscord />
                )}
                <nav aria-label={strings.nav.tools} className={styles.tools}>
                  {snapshot !== null && (
                    <FriendsCorner
                      snapshot={snapshot}
                      onOpenProject={(link) => {
                        openLink.current(link);
                      }}
                      onOpenShare={(code, from) => {
                        openShare.current(code, from);
                      }}
                      onOpenFeed={() => {
                        navigate('feed');
                      }}
                      onOpenReviews={openReviewsMine}
                      onOpenServer={(server, address) => {
                        navigateThen('servers', () => {
                          setServerRequest(
                            server.kind === 'ad'
                              ? { id: server.id, at: Date.now() }
                              : { id: null, listing: { id: server.id, address }, at: Date.now() },
                          );
                        });
                      }}
                      onOpenWorld={(id) => {
                        navigateThen('worlds', () => {
                          setWorldsRoom({ id, at: Date.now() });
                        });
                      }}
                      onOpenAccounts={() => {
                        navigate('account');
                      }}
                      onOpenWorlds={() => {
                        navigate('worlds');
                      }}
                      onOpenView={navigate}
                      onPlayInstallation={playInstallation}
                      onNewInstallation={(version = null, loader = null, bringIn = false) => {
                        // After navigate, which clears the request.
                        navigateThen('home', () => {
                          setCreateRequest({ version, loader, bringIn, at: Date.now() });
                        });
                      }}
                    />
                  )}
                  {toolViews.map((item) => (
                    <button
                      key={item}
                      type="button"
                      className={styles.navItem}
                      aria-current={chosenView !== null && view === item ? 'page' : undefined}
                      title={strings.nav[item]}
                      onClick={() => {
                        navigate(item);
                      }}
                    >
                      <Icon name={VIEW_ICONS[item]} />
                      <span className={styles.navLabel}>{strings.nav[item]}</span>
                      {item === 'account' && achievements.unseen > 0 && (
                        <span className={styles.railCount}>
                          <span aria-hidden="true">
                            {achievements.unseen > 99 ? '99+' : achievements.unseen}
                          </span>
                          <span className={styles.visuallyHidden}>
                            {strings.achievements.newCount({ count: achievements.unseen })}
                          </span>
                        </span>
                      )}
                    </button>
                  ))}
                  {snapshot !== null && (
                    <DownloadManager
                      snapshot={snapshot}
                      closeSignal={moreOpened}
                      onSheet={() => {
                        setDrawerOpen(false);
                      }}
                    />
                  )}
                  {sideways ? (
                    menuItems.map(
                      (entry) =>
                        entry.kind === 'item' && (
                          <button
                            key={entry.key}
                            type="button"
                            className={styles.navItem}
                            aria-current={entry.current === true ? 'page' : undefined}
                            onClick={() => {
                              setDrawerOpen(false);
                              entry.onSelect();
                            }}
                          >
                            <Icon name={VIEW_ICONS[entry.key as View | 'console']} />
                            <span className={styles.navLabel}>{entry.label}</span>
                            {entry.badge !== undefined && (
                              <span className={styles.railCount}>
                                <span aria-hidden="true">{entry.badge}</span>
                                <span className={styles.visuallyHidden}>
                                  {strings.nav.newAnswers({ count: entry.badge })}
                                </span>
                              </span>
                            )}
                          </button>
                        ),
                    )
                  ) : (
                    <MoreMenu
                      onOpen={() => {
                        setMoreOpened((count) => count + 1);
                      }}
                      label={
                        inMenu
                          ? strings.nav.moreCurrent({ view: strings.nav[view] })
                          : strings.nav.more
                      }
                      current={inMenu}
                      entries={menuItems}
                      news={
                        unseenAnswers > 0 ? strings.nav.newAnswers({ count: unseenAnswers }) : null
                      }
                      icon={<Icon name="more" />}
                      menuClassName={styles.railMenu}
                    />
                  )}
                </nav>
                {!phone && snapshot !== null && (
                  <UpdateBadge update={snapshot.update} inGame={snapshot.currentRun !== null} />
                )}
                {snapshot !== null ? (
                  <RailUser
                    account={snapshot.account}
                    activeKind={snapshot.activeOperation?.kind ?? null}
                    onOpen={() => {
                      navigate('account');
                    }}
                  />
                ) : (
                  // Quit and its app-menu listener stay while the core is loading or failed.
                  <div className={styles.user}>
                    <QuitControl activeKind={null} compact />
                  </div>
                )}
              </div>
            </header>
            {drawerOpen && (
              <div
                className={styles.scrim}
                aria-hidden="true"
                onClick={() => {
                  setDrawerOpen(false);
                }}
              />
            )}

            <div className={styles.column} inert={drawerOpen}>
              {/* The page scrolls in its own box above the launch bar, so its scrollbar
                  never leaves a gap beside the bar. */}
              <div id={PAGE_SCROLL_ID} className={styles.page} hidden={consoleScreen}>
                <PageTop view={view} />
                {bigScreen && snapshot !== null && (
                  <BigScreen
                    snapshot={snapshot}
                    onPlay={playInstallation}
                    onNew={() => {
                      openScreen.current('new-installation');
                    }}
                    onOpen={(place) => {
                      if (place === 'friends') showFriends();
                      else navigate(place);
                    }}
                    onLeave={() => {
                      setBigScreen(false);
                    }}
                  />
                )}
                {/* Focusable from code: focus lands here when what the palette was opened from is gone. */}
                <main
                  className={styles.content}
                  tabIndex={-1}
                  hidden={bigScreen && snapshot !== null}
                >
                  {consoleOpening.error !== null && (
                    <Notice tone="danger">{consoleOpening.error}</Notice>
                  )}
                  <ErrorBoundary resetKey={view}>
                    {view === 'about' ? (
                      <AboutView snapshot={snapshot} />
                    ) : state.status === 'loading' ? (
                      // The start placeholder stays until the start screen is known.
                      <>
                        <p role="status" className={styles.visuallyHidden}>
                          {strings.bootstrap.loading}
                        </p>
                        <StartScreen />
                      </>
                    ) : state.status === 'error' ? (
                      <FailedCard
                        whole
                        title={strings.bootstrap.errorTitle}
                        text={strings.bootstrap.errorText}
                        detail={state.message}
                        reportButton={<WriteToUs />}
                        actions={<RetryButton onRetry={appStore.refresh} />}
                      />
                    ) : state.snapshot.dataRoot.status === 'unavailable' ? (
                      <DataUnavailable error={state.snapshot.dataRoot.error} />
                    ) : (
                      <>
                        <StorageIssues issues={state.snapshot.storageIssues} />
                        <UpdateReadyBar
                          update={state.snapshot.update}
                          inGame={state.snapshot.currentRun !== null}
                        />
                        <SpaceHintBar
                          changes={state.snapshot.recentOperations[0]?.operationId ?? null}
                        />
                        {unseenAnswers > 0 &&
                          view !== 'reviews' &&
                          dismissedAnswersFor < unseenAnswers && (
                            <Notice
                              tone="info"
                              actions={
                                <Button size="small" onClick={openReviewsMine}>
                                  {strings.reviews.mineTab}
                                </Button>
                              }
                              onDismiss={() => {
                                setDismissedAnswersFor(unseenAnswers);
                              }}
                            >
                              {strings.nav.newAnswers({ count: unseenAnswers })}
                            </Notice>
                          )}
                        {view === 'feed' && (
                          <FeedView
                            snapshot={state.snapshot}
                            onOpenInstallations={(instanceId) => {
                              navigate('home');
                              if (
                                instanceId !== null &&
                                instanceId !== state.snapshot.settings.selectedInstanceId
                              ) {
                                void ipc
                                  .setAppSettings({ selectedInstanceId: instanceId })
                                  .catch(() => undefined);
                              }
                            }}
                            onInstallVersion={(versionId) => {
                              navigateThen('home', () => {
                                setCreateRequest({
                                  version: versionId,
                                  loader: null,
                                  at: Date.now(),
                                });
                              });
                            }}
                            onOpenMods={(instanceId) => {
                              setModsInstance(instanceId);
                              setModsSection('installed');
                              navigate('mods');
                            }}
                            onOpenWaits={(instanceId) => {
                              navigateThen('mods', () => {
                                if (instanceId !== null) setModsInstance(instanceId);
                                setModsSection('favourites');
                                setModsFolder({ id: 'waiting', at: Date.now() });
                              });
                            }}
                            onPlay={playInstallation}
                            onOpenWorld={(id) => {
                              navigateThen('worlds', () => {
                                setWorldsRoom({ id, at: Date.now() });
                              });
                            }}
                            onOpenAccounts={() => {
                              navigate('account');
                            }}
                            onOpenBackups={() => {
                              navigate('backups');
                            }}
                            onOpenScreenshot={(instanceId, file) => {
                              navigateThen('screenshots', () => {
                                setGalleryRequest({ id: instanceId, shot: file, at: Date.now() });
                              });
                            }}
                            onOpenScreenshots={() => {
                              navigate('screenshots');
                            }}
                            onOpenServers={(id) => {
                              navigateThen('servers', () => {
                                setServerRequest({ id, at: Date.now() });
                              });
                            }}
                            onOpenProject={(id) => {
                              navigateThen('mods', () => {
                                setModsProject({ id, at: Date.now() });
                              });
                            }}
                            onOpenModsCatalog={(instanceId) => {
                              if (instanceId !== null) setModsInstance(instanceId);
                              setModsSection('mod');
                              navigate('mods');
                            }}
                            onOpenMonitorServer={(id, address) => {
                              navigateThen('servers', () => {
                                setServerRequest({
                                  id: null,
                                  listing: { id, address },
                                  at: Date.now(),
                                });
                              });
                            }}
                            onOpenFeedSettings={() => {
                              setSettingsSection('feed');
                              navigate('settings');
                            }}
                            start={startList}
                            onOurAction={(action) => {
                              // Our news's buttons: each a screen of the launcher.
                              switch (action.kind) {
                                case 'rtx':
                                  navigateThen('home', () => {
                                    setCreateRequest({
                                      version: null,
                                      loader: null,
                                      rtx: true,
                                      at: Date.now(),
                                    });
                                  });
                                  break;
                                case 'newInstall':
                                  openScreen.current('new-installation');
                                  break;
                                case 'skins':
                                case 'worlds':
                                case 'friends':
                                case 'settings':
                                  openScreen.current(action.kind);
                                  break;
                                case 'mod':
                                  openLink.current({ kind: 'mod', slug: action.project });
                                  break;
                                case 'pack':
                                  openLink.current({ kind: 'modpack', slug: action.project });
                                  break;
                                case 'version':
                                  navigateThen('home', () => {
                                    setCreateRequest({
                                      version: action.id,
                                      loader: null,
                                      at: Date.now(),
                                    });
                                  });
                                  break;
                                case 'article':
                                case 'link':
                                  // The feed opens these itself.
                                  break;
                              }
                            }}
                          />
                        )}
                        {view === 'feed' && (
                          <StatsNotice
                            settings={state.snapshot.settings}
                            onSettings={openPrivacy}
                          />
                        )}
                        {view === 'home' &&
                          !viewShown('feed', state.snapshot.settings) &&
                          startList}
                        {view === 'home' && <WhatsNew update={state.snapshot.update} />}
                        {view === 'home' && <FailureOffer />}
                        {view === 'home' && <DataPlaceNotice where="home" />}
                        {view === 'home' && (
                          <>
                            {/* A game that crashed is told with its installation, beside
                                what to do: the last run's panel would say it twice. */}
                            <RunStatus
                              current={state.snapshot.currentRun}
                              last={
                                state.snapshot.lastRun?.diagnosis != null
                                  ? null
                                  : state.snapshot.lastRun
                              }
                              names={
                                new Map(state.snapshot.instances.map((i) => [i.id, i.displayName]))
                              }
                              onStop={(runId, how) => {
                                stopping.clear();
                                return ipc.stopGame(runId, how).catch((error: unknown) => {
                                  stopping.catcher(error);
                                  throw error;
                                });
                              }}
                            />
                            {stopping.error !== null && (
                              <Notice tone="danger">{stopping.error}</Notice>
                            )}
                            <InstancesView
                              key={`${String(visits)}:${String(createRequest?.at ?? 0)}:${String(settingsRequest ?? 0)}`}
                              snapshot={state.snapshot}
                              revealCrash={revealCrash}
                              createRequest={createRequest}
                              settingsAsked={settingsRequest !== null}
                              quickPlay={quickPlay}
                              onPlay={playInstallation}
                              onOpenPacks={(projectId) => {
                                navigateThen('mods', () => {
                                  setModsSection('modpack');
                                  if (projectId !== undefined) {
                                    setModsProject({ id: projectId, at: Date.now() });
                                  }
                                });
                              }}
                              onOpenBackups={() => {
                                navigate('backups');
                              }}
                              onOpenScreenshots={(instanceId) => {
                                navigateThen('screenshots', () => {
                                  setGalleryRequest({ id: instanceId, at: Date.now() });
                                });
                              }}
                              onOpenContent={(instanceId) => {
                                setModsInstance(instanceId);
                                setModsSection('installed');
                                navigate('mods');
                              }}
                              onShareWorld={(instanceId, folder) => {
                                navigateThen('mods', () => {
                                  setModsInstance(instanceId);
                                  setModsShareFile({ path: `saves/${folder}`, at: Date.now() });
                                });
                              }}
                              onOpenPack={(instanceId, projectId) => {
                                navigateThen('mods', () => {
                                  setModsInstance(instanceId);
                                  setModsSection('modpack');
                                  setModsProject({ id: projectId, at: Date.now() });
                                });
                              }}
                            />
                            {!state.snapshot.settings.feed.enabled && (
                              <StatsNotice
                                settings={state.snapshot.settings}
                                onSettings={openPrivacy}
                              />
                            )}
                          </>
                        )}
                        {view === 'mods' && (
                          <ModsView
                            key={`${String(visits)}:${String(modsProject?.at ?? 0)}:${String(modsShare?.at ?? 0)}:${String(modsFolder?.at ?? 0)}:${String(modsShareFile?.at ?? 0)}`}
                            initialProject={modsProject?.id ?? null}
                            initialShare={modsShare?.code ?? null}
                            initialShareFrom={modsShare?.from ?? null}
                            initialFolder={modsFolder?.id ?? null}
                            initialShareFile={modsShareFile?.path ?? null}
                            onShareFileBack={() => {
                              navigate('home');
                            }}
                            linked={modsProject?.linked === true}
                            snapshot={state.snapshot}
                            instanceId={modsInstance}
                            section={modsSection}
                            onSection={setModsSection}
                            onInstance={setModsInstance}
                          />
                        )}
                        {view === 'worlds' && (
                          <WorldsView
                            key={[worldsRoom?.at, worldsCreate?.at, worldsInvite].join(':')}
                            inviteAsked={worldsInvite !== null}
                            initialRoom={worldsRoom?.id ?? null}
                            initialCreate={
                              worldsCreate === null ? null : { source: worldsCreate.source }
                            }
                            snapshot={state.snapshot}
                            onPickGame={() => {
                              navigate('home');
                            }}
                            onNeedMods={(way) => {
                              const known = state.snapshot.instances.map((i) => i.id);
                              if (way === 'create') {
                                // After navigate, which clears the request.
                                navigateThen('home', () => {
                                  setCreateRequest({
                                    version: null,
                                    loader: 'fabric',
                                    at: Date.now(),
                                  });
                                });
                              } else {
                                navigate('mods');
                                setModsSection('modpack');
                              }
                              setModsWanted(known);
                            }}
                          />
                        )}
                        {view === 'servers' && (
                          <ServersView
                            key={serverRequest?.at ?? 0}
                            snapshot={state.snapshot}
                            initialServer={serverRequest?.id ?? null}
                            initialListing={serverRequest?.listing ?? null}
                            onOpenGameSettings={() => {
                              leaveGuarded(() => {
                                setSettingsSection('game');
                                navigate('settings');
                              });
                            }}
                          />
                        )}
                        {view === 'skins' && (
                          <SkinsView snapshot={state.snapshot} createSession={skinCreateSession} />
                        )}
                        {view === 'account' && (
                          <AccountView
                            snapshot={state.snapshot}
                            onOpenSkins={() => {
                              navigate('skins');
                            }}
                            onOpenWorlds={() => {
                              navigate('worlds');
                            }}
                          />
                        )}
                        {view === 'backups' && (
                          <BackupsView
                            snapshot={state.snapshot}
                            onCreate={() => {
                              // After navigate, which clears the request.
                              navigateThen('home', () => {
                                setCreateRequest({ version: null, loader: null, at: Date.now() });
                              });
                            }}
                            onBringIn={() => {
                              navigateThen('home', () => {
                                setCreateRequest({
                                  version: null,
                                  loader: null,
                                  bringIn: true,
                                  at: Date.now(),
                                });
                              });
                            }}
                            onOpenInstallation={(id) => {
                              navigate('home');
                              void chooseInstallation(id);
                            }}
                          />
                        )}
                        {view === 'screenshots' && (
                          <GalleryView
                            key={galleryRequest?.at ?? 0}
                            snapshot={state.snapshot}
                            initialInstance={galleryRequest?.id}
                            initialShot={galleryRequest?.shot}
                            initialFriend={galleryRequest?.friend}
                            onCreate={() => {
                              navigateThen('home', () => {
                                setCreateRequest({ version: null, loader: null, at: Date.now() });
                              });
                            }}
                            onBringIn={() => {
                              navigateThen('home', () => {
                                setCreateRequest({
                                  version: null,
                                  loader: null,
                                  bringIn: true,
                                  at: Date.now(),
                                });
                              });
                            }}
                            onOpenInstallation={(id) => {
                              navigate('home');
                              void chooseInstallation(id);
                            }}
                            onPlay={playInstallation}
                          />
                        )}
                        {view === 'themes' && <ThemesView snapshot={state.snapshot} />}
                        {view === 'settings' && (
                          <SettingsView
                            snapshot={state.snapshot}
                            section={settingsSection}
                            onSection={setSettingsSection}
                            onOpenThemes={() => {
                              navigate('themes');
                            }}
                          />
                        )}
                        {view === 'diagnostics' && <DiagnosticsView snapshot={state.snapshot} />}
                        {view === 'earn' && (
                          <EarnView
                            network={state.snapshot.network}
                            account={state.snapshot.account.launcherAccount.id}
                            update={state.snapshot.update}
                            appVersion={state.snapshot.appVersion}
                            onOpenAccounts={() => {
                              navigate('account');
                            }}
                          />
                        )}
                        {view === 'reviews' && (
                          <ReviewsView
                            key={`${String(review?.at ?? 0)}:${String(reviewsOpenKey)}`}
                            snapshot={state.snapshot}
                            prefill={review?.prefill ?? null}
                            initialTab={reviewsTab}
                            onUnseen={(count) => {
                              setUnseenAnswers(count);
                              if (count === 0) setDismissedAnswersFor(0);
                            }}
                            onShow={(way) => {
                              void import('./guide').then(({ runGuide }) =>
                                runGuide(way.open, way.ring),
                              );
                            }}
                          />
                        )}
                      </>
                    )}
                  </ErrorBoundary>
                </main>

                {snapshot !== null && <MeteredApproval snapshot={snapshot} />}
                {snapshot !== null && <RosettaDialog snapshot={snapshot} />}
                {snapshot !== null && (
                  <SpaceHost
                    snapshot={snapshot}
                    onOpenBackups={() => {
                      navigate('backups');
                    }}
                  />
                )}
                {(() => {
                  const run = snapshot?.lastRun ?? null;
                  if (snapshot === null || run === null || run.runId !== crashSheet?.runId)
                    return null;
                  const { diagnosis } = run;
                  const instance = snapshot.instances.find((i) => i.id === run.instanceId);
                  if (diagnosis === null || instance === undefined) return null;
                  const close = () => {
                    setCrashSheet(null);
                  };
                  return (
                    <CrashSheet
                      key={crashSheet.install ? 'install' : (crashSheet.press ?? 'crash')}
                      install={crashSheet.install}
                      press={crashSheet.press ?? null}
                      instance={instance}
                      run={{ ...run, diagnosis }}
                      busy={snapshot.activeOperation !== null}
                      onEditSettings={() => {
                        close();
                        // From any screen, and from the phone's console over it.
                        void chooseInstallation(instance.id).then((ok) => {
                          if (!ok) return;
                          navigateThen('home', () => {
                            setSettingsRequest(Date.now());
                          });
                        });
                      }}
                      onOpenBackups={() => {
                        close();
                        navigate('backups');
                      }}
                      onPlay={(instanceId) => {
                        close();
                        playInstallation(instanceId);
                      }}
                      onSearch={() => {
                        close();
                        void chooseInstallation(instance.id);
                        if (view !== 'home') navigate('home');
                      }}
                      onClose={close}
                    />
                  );
                })()}
                {linksOpen && (
                  <SiteLinkCards
                    onOpen={(link) => {
                      openLink.current(link);
                    }}
                  />
                )}
                {snapshot !== null && <PackUpdatePrompt instances={snapshot.instances} />}
                {snapshot !== null && <SmoothAutoWindow instances={snapshot.instances} />}
                <LaunchSafetyCheck />
                <DriverWarning />
                <LaunchCheck
                  instances={snapshot?.instances ?? []}
                  onOpenMods={(instanceId) => {
                    setModsInstance(instanceId);
                    setModsSection('installed');
                    navigate('mods');
                  }}
                />
              </div>
              {consoleScreen && (
                <Suspense fallback={null}>
                  <ConsoleScreen
                    onBack={() => {
                      setConsoleScreen(false);
                    }}
                  />
                </Suspense>
              )}
              {state.status === 'loading' && <StartBar />}
              {snapshot !== null && snapshot.dataRoot.status !== 'unavailable' && (
                <LaunchBar
                  snapshot={snapshot}
                  request={launchRequest ?? undefined}
                  latest={latest}
                  quickPlay={quickPlay}
                  onOpenConsole={openConsole}
                  onOpenInstallations={
                    view === 'home'
                      ? undefined
                      : () => {
                          navigate('home');
                        }
                  }
                />
              )}
              <PadHints />
              <PadKeyboard />
              {/* A phone's tabs (below 600 px): after the rail, so its nav stays the first. */}
              {phone && (
                <nav aria-label={strings.nav.screens} className={styles.tabBar}>
                  {barTabs.map((item) => (
                    <button
                      key={item}
                      type="button"
                      className={styles.tab}
                      aria-current={chosenView !== null && view === item ? 'page' : undefined}
                      onClick={() => {
                        navigate(item);
                      }}
                    >
                      <Icon name={VIEW_ICONS[item]} />
                      <span className={styles.tabLabel}>{strings.nav[item]}</span>
                      {item === 'servers' && serverNews > 0 && (
                        <>
                          <span className={styles.tabDot} aria-hidden="true" />
                          <span className={styles.visuallyHidden}>{strings.nav.serversNews}</span>
                        </>
                      )}
                    </button>
                  ))}
                  <button
                    ref={drawerButton}
                    type="button"
                    className={styles.tab}
                    aria-controls={RAIL_ID}
                    aria-expanded={drawerOpen}
                    data-current={inDrawer || undefined}
                    onClick={() => {
                      // The big screen has no rail to slide in: the menu opens over the
                      // usual screens, as every other tab leaves the big screen.
                      setBigScreen(false);
                      setDrawerOpen(true);
                    }}
                  >
                    <Icon name={updateWaits ? 'update' : 'more'} />
                    <span className={styles.tabLabel}>
                      {updateWaits
                        ? strings.nav.update
                        : inDrawer && !sideways
                          ? strings.nav[view]
                          : strings.nav.menu}
                    </span>
                    {unseenAnswers > 0 && <span className={styles.tabDot} aria-hidden="true" />}
                  </button>
                </nav>
              )}
            </div>
            {paletteOpen && (
              <CommandPalette
                snapshot={snapshot}
                macos={macos}
                onClose={() => {
                  setPaletteOpen(false);
                }}
                onChoose={runPalette}
              />
            )}
          </div>
        )}
        {/* macOS: opened from its disk image, it offers to move into Applications. */}
        <MoveToApplications />
        {/* Linux AppImage: it offers to put itself into the application menu. */}
        <AddToAppMenu />
        <SteamOffer />
        {/* Closing the window asks first: the first time, or a world open to friends. */}
        <CloseDialog settings={snapshot?.settings ?? null} macos={macos} />
        <LeaveDialog />
        <CopyFailedDialog />
        {/* The nick in Minecraft: by itself after a sign-in without one. */}
        {snapshot !== null && <NickWindow account={snapshot.account} />}
        {/* "Is this you?": a recovery of the account waits to finish. */}
        {snapshot !== null && <RecoveryWatch account={snapshot.account.launcherAccount} />}
        {/* A file another app opened in the launcher on a phone, or one the import
            dialog was given that is no installation. */}
        {snapshot !== null && (
          <OpenedSheet
            instances={snapshot.instances}
            onOpenPack={(projectId) => {
              navigateThen('mods', () => {
                setModsSection('modpack');
                setModsProject({ id: projectId, at: Date.now() });
              });
            }}
            onOpenSkins={() => {
              navigate('skins');
            }}
          />
        )}
        <FolderFallbackSheet />
        <GameAddFile outcome={gameAdd} onChange={setGameAdd} />
        {takeLink !== null && (
          <TakeFromComputer
            key={takeLink}
            link={takeLink}
            onPlay={(made) => {
              setTakeLink(null);
              void chooseInstallation(made.id).then((ok) => {
                if (ok) setLaunchRequest({ instanceId: made.id, at: Date.now() });
              });
            }}
            onClose={() => {
              setTakeLink(null);
            }}
          />
        )}
        <WorldFromPhone />
        {filming !== null && snapshot !== null && (
          <FilmingWorld
            key={filming}
            slug={filming}
            snapshot={snapshot}
            onPlay={async (instanceId, world) => {
              await chooseInstallation(instanceId);
              await ipc.launchWorld(instanceId, world);
              setFilming(null);
            }}
            onClose={() => {
              setFilming(null);
            }}
          />
        )}
        {linkCode !== null && snapshot !== null && (
          <ConfirmComputer
            key={linkCode}
            code={linkCode}
            account={snapshot.account.launcherAccount}
            onClose={() => {
              setLinkCode(null);
            }}
          />
        )}
      </AppProviders>
    </InstanceIconsProvider>
  );
}
