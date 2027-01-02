// The single typed entry point for Tauri IPC. UI code must not call `invoke` or
// `listen` directly, so every command name, payload shape and event subscription is
// declared in one place.
import { invoke as tauriInvoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { showFolderFallback } from '../features/files/folderFallback';
import { diskStopped } from '../features/space/spaceStore';
import { gameCover } from './gameCover';
import {
  askDriverBeforeLaunch,
  askPackUpdate,
  askSafetyBeforeLaunch,
  askToStart,
  playerReady,
} from './launchCheck';
import { noteCommand } from './shownErrors';
import { language, localizeError, noteShown } from './strings';
import { strings } from './strings';
import {
  type AchievementsCheck,
  type BrokenDriver,
  type AchievementsView,
  type PhonePickFolder,
  type PhoneScreen,
  type PhonePickResult,
  type PrelaunchSafetyAction,
  type SafetyConfirmChoice,
  type SafetyConfirmResult,
  type SafetyPrompt,
  type ServerPackPreview,
  type ServerPackRequest,
  type ServerPackResult,
  type ServerPackSource,
  type ServerPackStage,
  type AdvancedLaunchView,
  type JarModsView,
  type CrashChangesStep,
  type McSkinSource,
  type NickCheck,
  type NickView,
  type PresenceMode,
  type McSkinView,
  type SetAdvancedLaunchPayload,
  type BisectChangedEvent,
  type BisectOffer,
  type MakeSharedResult,
  type SharedSetting,
  type BisectStatus,
  BACKEND_EVENT_NAMES,
  type AppInfo,
  type PhoneJava,
  type PhoneJavaChoice,
  type HelperOutcome,
  type CrashSolution,
  type GameLicenses,
  type AddedToAppMenu,
  type AppMenuOffer,
  type AppPlace,
  type AppSnapshot,
  type BackendEvent,
  type CancelAck,
  type CatalogView,
  type ConsolePage,
  type ConsoleStepId,
  type ConsoleStepsPage,
  type StopAnswer,
  type StopHow,
  type CrashKind,
  type ErrorCode,
  type CreateInstancePayload,
  type Delivery,
  type EarnJoined,
  type EarnPayoutDone,
  type EarnPlatform,
  type EarnVideoDone,
  type EarnView,
  type FailureSummary,
  type ReportPreview,
  type LogShareCause,
  type LogShareLink,
  type LogSharePreview,
  type LogShareSubject,
  type MyReviews,
  type ReviewDraft,
  type ReviewFound,
  type ReviewHint,
  type ReportSubject,
  type DataLocation,
  type DataMoveProgress,
  type DataPlace,
  type SpaceHint,
  type SpaceView,
  type InstallSize,
  type DataRisk,
  type ExportResult,
  type ExternalLink,
  type FolderFallback,
  type GameFolder,
  type InstanceSummary,
  type LauncherError,
  type LifecycleScenario,
  type MovedToApplications,
  type LocationTarget,
  type LoaderChoice,
  type LoaderKind,
  type LoaderVersion,
  type MutationRequest,
  type ModsImportQueued,
  type FilmedMod,
  type ModsPackQueued,
  type ModsYoursPick,
  type OperationStarted,
  type PreparingPackView,
  type PlanSummary,
  type QuitAction,
  type QuitResult,
  type RunSummary,
  type SettingsPatch,
  type BackupInfo,
  type BackupOverview,
  type Gallery,
  type PutTouchLayoutPayload,
  type TouchChanged,
  type TouchFound,
  type TouchLayoutFile,
  type TouchLayoutPayload,
  type TouchLayoutView,
  type TouchLoaded,
  type TouchPictures,
  type GameServersView,
  type GameServerStatus,
  type GameServersPayload,
  type InstanceServersView,
  type KeyConflictsView,
  type KeySetAnswer,
  type TrafficSummary,
  type UpdateSpace,
  type UpdateView,
  type LauncherAccountEmail,
  type LauncherAccountProblem,
  type LauncherPhoneCode,
  type AccountSafetyView,
  type ComputerAsking,
  FRIENDS_PROBLEMS,
  FENEK_PROBLEMS,
  type FenekAnswer,
  type FenekShot,
  type FenekWay,
  type FenekProblem,
  type FenekReason,
  type FenekTurn,
  MC_ACT_PROBLEMS,
  type McActProblem,
  type McFriendsAction,
  type McFriendsView,
  type SyncParts,
  type SyncCloudProvider,
  type SyncMoveStep,
  type SyncTransfer,
  type SyncView,
  SHOT_PROBLEMS,
  type ShotFetched,
  type ShotProblem,
  VOICE_PROBLEMS,
  LAUNCHER_ACCOUNT_PROBLEMS,
  type ChatMessage,
  type Reacted,
  type EditedMessage,
  type FriendAction,
  type FriendRequestResult,
  type FriendsProblem,
  type FriendInvite,
  type FriendsView,
  type InviteHost,
  type InvitePlace,
  type CallView,
  type VoiceDevices,
  type VoiceState,
  type VoiceProblem,
  SKINS_PROBLEMS,
  type OpenedAnswer,
  type PickedFile,
  type PickedTexture,
  type SkinCreateAsked,
  type SkinCreateOutcome,
  type SkinCreateState,
  type SkinRecipe,
  type SkinWords,
  type CapeFinish,
  type CapeRecipe,
  type DrawnCape,
  type DrawnSkin,
  type FinishedSkin,
  type SkinFinish,
  type SkinPartChoice,
  type SkinKind,
  type SentEntry,
  type SkinsProblem,
  type Wardrobe,
  type Closet,
  type DecorCatalog,
  type DecorMine,
  type Trophy,
  type WardrobeChange,
  type CatalogMineChange,
  type CatalogPage,
  type CatalogReportReason,
  type CatalogQuery,
  FEED_PROBLEMS,
  type FeedBlock,
  type FeedPage,
  type FeedProblem,
  type FeedStream,
  type FeedVideo,
  type FeedView,
  type ServerAdsView,
  type MonitorCategory,
  type MonitorBuildFacts,
  type MonitorBuildInstance,
  type MonitorDetails,
  type MonitorPage,
  type MonitorQuery,
  type MonitorCheck,
  type MonitorClaim,
  type MonitorForm,
  type MonitorProblem,
  type BuildForm,
  type JoinRules,
  type MyServers,
  type ServerAlerts,
  MONITOR_PROBLEMS,
  type AdEvent,
  type AdSpot,
  type AdPlace,
  type StatsSent,
  type NoteView,
  type OwnChannel,
  type OwnStreamer,
  type ChannelMark,
  type FavoriteFeed,
  type FeedMarks,
  type MarkList,
  type LocalWorld,
  type WorldTarget,
  type InstanceSaves,
  type SaveDetails,
  type WorldRules,
  type WorldRulesChange,
  type SaveDatapack,
  type SaveDeleted,
  type WorldAdvancements,
  type WorldQuests,
  type SharedQuests,
  type QuestsOf,
  type WorldsCreatePayload,
  type WorldsDevice,
  type WorldsImportable,
  type WorldsActivity,
  type WorldsMapOf,
  type WorldsWorldMod,
  type WorldsImportPayload,
  type WorldsInstance,
  type WorldsModSources,
  type WorldsKeep,
  type WorldsUpdatePreview,
  type WorldsNewInvite,
  type WorldsCommands,
  type WorldsSettingsChange,
  type WorldsConsoleLines,
  type WorldsDeletedRoom,
  type WorldsHandoffStatus,
  type WorldsHandoffSummary,
  type WorldsPreview,
  type WorldsProblem,
  type WorldsRoom,
  type WorldsRoomPage,
  type WorldsConnection,
  type WorldsState,
  type WorldsVersionChoice,
  WORLDS_PROBLEMS,
  type BackupScope,
  type JavaCheck,
  type NoTokenProfile,
  type ProfileRef,
  type SetInstanceJavaPayload,
  type SmoothPayload,
  type SmoothPreview,
  type DriverOffer,
  type PlaytimeView,
  type ParentalSetPinPayload,
  type ParentalRecovery,
  type ParentalPinPayload,
  type ParentalView,
  type ParentalAnswer,
  type ParentalRulesPayload,
  type ParentalMoreTimePayload,
  type RtxOffer,
  type RtxReportsPayload,
  type RtxSetUpPayload,
  type RtxSwitchPayload,
  type GamepadPayload,
  type UseLauncherJavaPayload,
  type SetInstanceLoaderPayload,
  type MemoryRecommendation,
  type ResetChoice,
  type ResetPreview,
  type ResetReport,
  type UserData,
  type DuplicatePreview,
  type RestoreResult,
  type DuplicateProgress,
  type BackAsk,
  type BackWorld,
  type GiveCode,
  type GiveEvent,
  type HomeEvent,
  type HomeState,
  type RememberedPhone,
  type UpdateOffer,
  type TakeEvent,
  type TakeOffer,
  type RenameInstancePayload,
  type SetInstanceGuardPayload,
  type SetInstanceNotesPayload,
  type SetInstanceIconPayload,
  type SetInstanceShelfPayload,
  type LabelDraft,
  type InstanceIconExtras,
  type SettingsView,
  type CoreSiteLink,
  type GameShot,
  type UpdateInstanceSettingsPayload,
  type ContentIdentified,
  type ContentUpdate,
  type FeedUpdatesCard,
  type WorldReminder,
  type Outage,
  type WeekSummary,
  type ContentPack,
  type ContentView,
  type ModsImportRequest,
  type ModsInstallPayload,
  type ModsNeededBy,
  type ModsLinks,
  type InviteStep,
  type LinksStep,
  type ModsPack,
  type ModsMoods,
  type ModsMoodChoice,
  type ModsMoodNews,
  type ModsMoodPlan,
  type ModsMoodProgress,
  type ContentWork,
  type FavCards,
  type FavOp,
  type FavPick,
  type FavPlan,
  type FavsView,
  type FavShared,
  type FavReady,
  type FavCollection,
  type FavInstancePayload,
  type FavPairs,
  type ModsPackItem,
  type ModsPackNewest,
  type ModsPackDue,
  type ModsChanges,
  type ModsExportChoice,
  type ModsExportFormat,
  type ModsExportResult,
  type ModsOwnPack,
  type Mine,
  type ModsPublishCheck,
  type ModsShare,
  type ModsShareLook,
  type ModsShareMembers,
  type ModsShareAuthorAdded,
  type ModsShareAuthors,
  type ModsShareHistory,
  type ModsShareRestored,
  type ModsOwnFileDraft,
  type ModsOwnFileForm,
  type ModsOwnFileWho,
  type ModsOwnFileShared,
  type ModsPublished,
  type ModsPublishForm,
  type ModsReportReason,
  type ModsPlan,
  type ModsRestorePoint,
  type ModsUndone,
  type ModsSetProblem,
  type ModsFolderCheck,
  type ModsImportBatch,
  type ModsContentDropReport,
  type ModsImportCheck,
  type ModsImportPlace,
  type DroppedFile,
  type FileDropSignal,
  type GameLanguages,
  type ModsWorldPayload,
  type ModsWorldPlan,
  type ModsProgress,
  type ModsProject,
  type ModsReview,
  type ModsSearchPage,
  type ModsSearchQuery,
  type ModsSource,
  type ModsVersion,
  type ModsCategoryCount,
  type ModsCollection,
  type ModsHit,
  type ModsKind,
  type ModsVersionPage,
  type ModsVersionsQuery,
  type ModsFix,
  type ModsInstalledMatch,
  type NotificationTarget,
  type WorldsRoomIcon,
  type PhoneLogin,
  type SteamCoversPayload,
  type SteamOutcome,
  type SteamState,
  type LeavePreview,
  type LeaveDone,
} from './contracts';

function newRequestId(): string {
  return crypto.randomUUID();
}

function mutation<T>(payload: T, requestId: string = newRequestId()): MutationRequest<T> {
  return { requestId, payload };
}

/** The interface's language for the catalog's translations; none for the catalog's source language. */
function catalogLanguage(): string | null {
  const tag = language();
  return tag === 'en' ? null : tag;
}

/** The new version by the code a Play asks about (stage 3). */
function packDue(instanceId: string): Promise<ModsPackDue | null> {
  return invoke<ModsPackDue | null>('mods_pack_due', { instanceId });
}

/** The computer's graphics driver when the game is known to crash in it (Windows
 * only); none when it cannot be told, so Play never stops on this. */
function brokenDriver(instanceId: string): Promise<BrokenDriver | null> {
  return invoke<BrokenDriver | null>('broken_driver_before_launch', { instanceId }).catch(
    () => null,
  );
}

/** The question about the installation's risky or blocked mods before the game starts
 * false when the player did not go on. Every way to start the game asks it. */
async function safeToStart(instanceId: string): Promise<boolean> {
  const safety = await invoke<SafetyPrompt | null>('mods_safety_before_launch', {
    instanceId,
  }).catch(() => null);
  // eslint-disable-next-line @typescript-eslint/no-unnecessary-condition -- the core may answer with nothing
  return askSafetyBeforeLaunch(safety ?? null);
}

/** On a phone, the installation's picture for the game screen while the game starts;
 * the game starts without it when it cannot be drawn or kept. */
async function keepGameCover(instanceId: string): Promise<void> {
  const png = await gameCover(instanceId);
  if (png === null) return;
  await invoke<null>('phone_game_cover', { instanceId, png }).catch(() => undefined);
}

export const ipc = {
  getAppInfo: (): Promise<AppInfo> => invoke<AppInfo>('get_app_info'),
  /** Null on a computer: the game's libraries come with the game there. */
  gameLicenses: (): Promise<GameLicenses | null> => invoke<GameLicenses | null>('game_licenses'),
  getAppSnapshot: (): Promise<AppSnapshot> => invoke<AppSnapshot>('get_app_snapshot'),
  createInstance: (payload: CreateInstancePayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('create_instance', { request: mutation(payload, requestId) }),
  getDataLocation: (): Promise<DataLocation> => invoke<DataLocation>('get_data_location'),
  pickDataFolder: (title?: string): Promise<string | null> =>
    invoke<string | null>('pick_data_folder', { title }),
  moveDataLocation: (
    target: LocationTarget,
    path: string | null,
    requestId?: string,
  ): Promise<DataLocation> =>
    invoke<DataLocation>('move_data_location', {
      request: mutation({ target, path }, requestId),
    }),
  /** Whether the data folder is in a cloud, on a network or read-only. */
  getDataPlace: (): Promise<DataPlace> => invoke<DataPlace>('get_data_place'),
  /** Why a folder picked for the data is a poor place, or null. */
  assessDataFolder: (path: string): Promise<DataRisk | null> =>
    invoke<DataRisk | null>('assess_data_folder', { path }),
  /** "Keep": the home screen no longer warns about this folder. */
  keepDataPlace: (requestId?: string): Promise<boolean> =>
    invoke<boolean>('keep_data_place', { request: mutation({}, requestId) }),
  /** "Move": copies the data to a safe folder and restarts the launcher. */
  moveDataToSafety: (requestId?: string): Promise<void> =>
    invoke('move_data_to_safety', { request: mutation({}, requestId) }),
  /** "Free": deletes the old copy a move left; `forget` keeps it and stops asking. */
  freeOldData: (forget: boolean, requestId?: string): Promise<number> =>
    invoke<number>('free_old_data', { request: mutation({ forget }, requestId) }),
  /** "Not enough space": free space, what Clear frees, other disks, the bin. */
  spaceView: (opened: boolean): Promise<SpaceView> => invoke<SpaceView>('space_view', { opened }),
  /** Free bytes on the data folder's disk, cheap enough to ask every few seconds. */
  spaceFree: (): Promise<number | null> => invoke<number | null>('space_free'),
  /** The home screen's word on a nearly full disk: a roomier disk, or a warning; null with room. */
  spaceHint: (): Promise<SpaceHint | null> => invoke<SpaceHint | null>('space_hint'),
  /** "Clear": removes what no installation uses; on a phone also asks Android for `need`. */
  spaceSweep: (
    need: number | null,
    requestId?: string,
  ): Promise<{ bytes: number; files: number }> =>
    invoke<{ bytes: number; files: number }>('space_sweep', {
      request: mutation({ need }, requestId),
    }),
  /** "Move": copies the data to one of the window's disks and restarts the launcher. */
  spaceMoveToDisk: (mount: string, requestId?: string): Promise<void> =>
    invoke('space_move_to_disk', { request: mutation({ mount }, requestId) }),
  /** "Empty": the Recycle Bin after Windows' own question; true when emptied. */
  spaceEmptyBin: (requestId?: string): Promise<boolean> =>
    invoke<boolean>('space_empty_bin', { request: mutation({}, requestId) }),
  /** The system's own cleaning screen. */
  spaceOpenSystem: (): Promise<void> => invoke('space_open_system'),
  /** Counts an install that went on by itself once there was room. */
  spaceContinued: (): Promise<void> => invoke('space_continued'),
  spaceInstallSize: (instanceId: string): Promise<InstallSize> =>
    invoke<InstallSize>('space_install_size', { instanceId }),
  listBackups: (): Promise<BackupOverview> => invoke<BackupOverview>('list_backups'),
  createBackup: (instanceId: string, scope: BackupScope, requestId?: string): Promise<BackupInfo> =>
    invoke<BackupInfo>('create_backup', { request: mutation({ instanceId, scope }, requestId) }),
  restoreBackup: (backupId: string, asCopy: boolean, requestId?: string): Promise<RestoreResult> =>
    invoke<RestoreResult>('restore_backup', {
      request: mutation({ backupId, asCopy }, requestId),
    }),
  /** A backup of a whole installation as a new installation named `displayName`. */
  restoreBackupAsNew: (
    backupId: string,
    displayName: string,
    requestId?: string,
  ): Promise<RestoreResult> =>
    invoke<RestoreResult>('restore_backup', {
      request: mutation({ backupId, asCopy: true, displayName }, requestId),
    }),
  deleteBackup: (backupId: string, requestId?: string): Promise<number> =>
    invoke<number>('delete_backup', { request: mutation({ backupId }, requestId) }),
  /** For an installation (counting its mods) or a new one of a version. */
  recommendMemory: (
    target: { instanceId: string } | { versionId: string; modded: boolean },
  ): Promise<MemoryRecommendation> => invoke<MemoryRecommendation>('recommend_memory', target),
  resetPreview: (): Promise<ResetPreview> => invoke<ResetPreview>('reset_preview'),
  resetLauncher: (choice: ResetChoice, requestId?: string): Promise<ResetReport> =>
    invoke<ResetReport>('reset_launcher', { request: mutation(choice, requestId) }),
  inspectInstance: (instanceId: string): Promise<UserData> =>
    invoke<UserData>('inspect_instance', { instanceId }),
  /** What duplicating an installation takes. */
  instanceDuplicatePreview: (instanceId: string): Promise<DuplicatePreview> =>
    invoke<DuplicatePreview>('instance_duplicate_preview', { instanceId }),
  /** Duplicates an installation: the new one, selected. Progress comes as
   * `instances://duplicate`; `modsCancel` of the original stops it. */
  duplicateInstance: (
    payload: {
      instanceId: string;
      displayName: string;
      worlds: boolean;
      screenshots: boolean;
      /** Select it once made (the default); "First on a duplicate" keeps the original. */
      select?: boolean;
    },
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('instance_duplicate', { request: mutation(payload, requestId) }),
  /** Sums an installation and shows a code for the phone; what happens next
   * comes as `transfer://give`. */
  transferGiveStart: (instanceId: string): Promise<GiveCode> =>
    invoke<GiveCode>('transfer_give_start', { instanceId }),
  /** The player's answer to "Give to the phone …?". */
  transferGiveAnswer: (give: boolean): Promise<void> =>
    invoke<undefined>('transfer_give_answer', { give }),
  /** Closes the computer's code; a transfer under way stops. */
  transferGiveStop: (): Promise<void> => invoke<undefined>('transfer_give_stop'),
  /** Connects to the computer of a link from the camera and waits for its "Give". */
  transferTakeOpen: (link: string): Promise<TakeOffer> =>
    invoke<TakeOffer>('transfer_take_open', { link }),
  /** Takes the installation with the chosen worlds; the bar comes as `transfer://take`. */
  transferTake: (worlds: string[]): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('transfer_take', { worlds }),
  /** Stops taking; what came stays for the next scan. */
  transferTakeStop: (): Promise<void> => invoke<undefined>('transfer_take_stop'),
  /** The computer's answer to "Take the world from the phone?" (stage 7). */
  transferBackAnswer: (give: boolean): Promise<void> =>
    invoke<undefined>('transfer_back_answer', { give }),
  /** The phones this computer remembers for an installation. */
  transferPhones: (instanceId: string): Promise<RememberedPhone[]> =>
    invoke<RememberedPhone[]>('transfer_phones', { instanceId }),
  /** "Forget": the phone needs a new code to take from this computer. */
  transferForget: (phone: string): Promise<void> => invoke<undefined>('transfer_forget', { phone }),
  /** What the phone's page shows of an installation from a computer. */
  transferHomeState: (instanceId: string): Promise<HomeState> =>
    invoke<HomeState>('transfer_home_state', { instanceId }),
  /** "Don't wait": the worlds that waited stay on the computer. */
  transferStopWaiting: (instanceId: string): Promise<void> =>
    invoke<undefined>('transfer_stop_waiting', { instanceId }),
  /** Finds the computer at home and says what an update brings. */
  transferUpdateOpen: (instanceId: string): Promise<UpdateOffer> =>
    invoke<UpdateOffer>('transfer_update_open', { instanceId }),
  /** Takes the update found; the bar comes as `transfer://take`. */
  transferUpdate: (): Promise<InstanceSummary> => invoke<InstanceSummary>('transfer_update'),
  /** The phone's worlds of an installation, for giving one back. */
  transferBackWorlds: (instanceId: string): Promise<BackWorld[]> =>
    invoke<BackWorld[]>('transfer_back_worlds', { instanceId }),
  /** Gives a world back to the computer at home; the bar comes as `transfer://take`. */
  transferGiveBack: (instanceId: string, world: string): Promise<void> =>
    invoke<undefined>('transfer_give_back', { instanceId, world }),
  /** Deletes an installation, after a backup when `backup`; returns that backup. */
  deleteInstance: (
    instanceId: string,
    backup: boolean,
    requestId?: string,
  ): Promise<BackupInfo | null> =>
    invoke<BackupInfo | null>('delete_instance', {
      request: mutation({ instanceId, backup }, requestId),
    }),
  checkJava: (instanceId: string, path: string): Promise<JavaCheck> =>
    invoke<JavaCheck>('check_java', { payload: { instanceId, path } }),
  pickJavaFile: (title?: string): Promise<string | null> =>
    invoke<string | null>('pick_java_file', { title }),
  setInstanceJava: (
    payload: SetInstanceJavaPayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('set_instance_java', { request: mutation(payload, requestId) }),
  phoneJavas: (): Promise<PhoneJava[]> => invoke<PhoneJava[]>('phone_javas'),
  phoneJavaChoice: (instanceId: string): Promise<PhoneJavaChoice | null> =>
    invoke<PhoneJavaChoice | null>('phone_java_choice', { instanceId }),
  removePhoneJava: (major: number): Promise<PhoneJava[]> =>
    invoke<PhoneJava[]>('remove_phone_java', { payload: { major } }),
  advancedLaunch: (instanceId: string): Promise<AdvancedLaunchView> =>
    invoke<AdvancedLaunchView>('advanced_launch', { instanceId }),
  setAdvancedLaunch: (
    payload: SetAdvancedLaunchPayload,
    requestId?: string,
  ): Promise<AdvancedLaunchView> =>
    invoke<AdvancedLaunchView>('set_advanced_launch', { request: mutation(payload, requestId) }),
  /** Opens the launcher's own dialog for what waits; only its yes confirms. */
  confirmAdvancedLaunch: (instanceId: string): Promise<AdvancedLaunchView> =>
    invoke<AdvancedLaunchView>('confirm_advanced_launch', { instanceId }),
  useLauncherJava: (
    payload: UseLauncherJavaPayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('use_launcher_java', { request: mutation(payload, requestId) }),
  /** Whether this computer runs RTX Remix. */
  rtxCheck: (): Promise<RtxOffer> => invoke<RtxOffer>('rtx_check'),
  /** Makes a new 1.21.1 Fabric installation RTX Remix's. */
  rtxSetUp: (payload: RtxSetUpPayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('rtx_set_up', { request: mutation(payload, requestId) }),
  /** Moves an RTX Remix installation to a release, with NVIDIA's pack and world on or
   * off; its install then fetches what that needs. */
  rtxSwitch: (payload: RtxSwitchPayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('rtx_switch', { request: mutation(payload, requestId) }),
  rtxReports: (payload: RtxReportsPayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('rtx_reports', { request: mutation(payload, requestId) }),
  instancePlaytime: (instanceId: string): Promise<PlaytimeView> =>
    invoke<PlaytimeView>('instance_playtime', { instanceId }),
  parentalSetPin: (payload: ParentalSetPinPayload, requestId?: string): Promise<ParentalRecovery> =>
    invoke<ParentalRecovery>('parental_set_pin', { request: mutation(payload, requestId) }),
  parentalUnlock: (payload: ParentalPinPayload, requestId?: string): Promise<ParentalAnswer> =>
    invoke<ParentalAnswer>('parental_unlock', { request: mutation(payload, requestId) }),
  parentalLock: (requestId?: string): Promise<ParentalView> =>
    invoke<ParentalView>('parental_lock', { request: mutation({}, requestId) }),
  parentalSetRules: (payload: ParentalRulesPayload, requestId?: string): Promise<ParentalView> =>
    invoke<ParentalView>('parental_set_rules', { request: mutation(payload, requestId) }),
  parentalMoreTime: (
    payload: ParentalMoreTimePayload,
    requestId?: string,
  ): Promise<ParentalAnswer> =>
    invoke<ParentalAnswer>('parental_more_time', { request: mutation(payload, requestId) }),
  parentalOff: (payload: ParentalPinPayload, requestId?: string): Promise<ParentalAnswer> =>
    invoke<ParentalAnswer>('parental_off', { request: mutation(payload, requestId) }),
  smoothOn: (payload: SmoothPayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('smooth_on', { request: mutation(payload, requestId) }),
  smoothOff: (payload: SmoothPayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('smooth_off', { request: mutation(payload, requestId) }),
  smoothTold: (payload: SmoothPayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('smooth_told', { request: mutation(payload, requestId) }),
  smoothNeed: (instanceId: string): Promise<SmoothPreview> =>
    invoke<SmoothPreview>('smooth_need', { instanceId }),
  driverOffer: (): Promise<DriverOffer | null> => invoke<DriverOffer | null>('driver_offer'),
  /** `crash`: the vendor of the driver a game crashed in (`details.vendor`). */
  openDriverPage: (crash?: string): Promise<void> =>
    invoke('open_driver_page', crash === undefined ? {} : { crash }),
  gamepadOn: (payload: GamepadPayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('gamepad_on', { request: mutation(payload, requestId) }),
  gamepadOff: (payload: GamepadPayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('gamepad_off', { request: mutation(payload, requestId) }),
  gameServers: (): Promise<GameServersView> => invoke<GameServersView>('game_servers'),
  gameServerStatus: (address: string, instanceId?: string): Promise<GameServerStatus> =>
    invoke<GameServerStatus>('game_server_status', { address, instanceId: instanceId ?? null }),
  instanceServers: (instanceId: string): Promise<InstanceServersView> =>
    invoke<InstanceServersView>('instance_servers', { instanceId }),
  editInstanceServers: (
    instanceId: string,
    change: GameServersPayload,
    requestId?: string,
  ): Promise<InstanceServersView> =>
    invoke<InstanceServersView>('edit_instance_servers', {
      request: mutation({ instanceId, change }, requestId),
    }),
  keyConflicts: (instanceId: string): Promise<KeyConflictsView> =>
    invoke<KeyConflictsView>('key_conflicts', { instanceId }),
  keySet: (
    payload: {
      instanceId: string;
      action: string;
      key: string | null;
      modifier: string | null;
      anyway: boolean;
    },
    requestId?: string,
  ): Promise<KeySetAnswer> =>
    invoke<KeySetAnswer>('key_set', { request: mutation(payload, requestId) }),
  keyFine: (
    payload: { instanceId: string; key: string; modifier: string | null },
    requestId?: string,
  ): Promise<KeyConflictsView> =>
    invoke<KeyConflictsView>('key_fine', { request: mutation(payload, requestId) }),
  keyConflictsShown: (): Promise<void> => invoke('key_conflicts_shown'),
  editGameServers: (payload: GameServersPayload, requestId?: string): Promise<GameServersView> =>
    invoke<GameServersView>('edit_game_servers', { request: mutation(payload, requestId) }),
  touchLayout: (instanceId: string): Promise<TouchLayoutView> =>
    invoke<TouchLayoutView>('touch_layout', { instanceId }),
  setTouchLayout: (payload: TouchLayoutPayload, requestId?: string): Promise<TouchChanged> =>
    invoke<TouchChanged>('set_touch_layout', { request: mutation(payload, requestId) }),
  putTouchLayout: (payload: PutTouchLayoutPayload, requestId?: string): Promise<TouchChanged> =>
    invoke<TouchChanged>('put_touch_layout', { request: mutation(payload, requestId) }),
  undoTouchLayout: (undo: number, requestId?: string): Promise<void> =>
    invoke('undo_touch_layout', { request: mutation({ undo }, requestId) }),
  /** The game's own editor over the last screenshot; whether the player kept the layout. */
  arrangeTouchLayout: (instanceId: string): Promise<boolean> =>
    invoke<boolean>('arrange_touch_layout', { instanceId }),
  touchCode: (instanceId: string): Promise<string> => invoke<string>('touch_code', { instanceId }),
  /** The saved file's name; null when the player closed the dialog. */
  saveTouchLayout: (instanceId: string, title: string): Promise<string | null> =>
    invoke<string | null>('save_touch_layout', { instanceId, title }),
  loadTouchLayout: (from: 'file' | 'clipboard', title: string): Promise<TouchLoaded> =>
    invoke<TouchLoaded>('load_touch_layout', { from, title }),
  readTouchCode: (text: string): Promise<TouchFound | null> =>
    invoke<TouchFound | null>('read_touch_code', { text }),
  /** null where no phone answers: the interface places the controls itself. */
  touchPictures: (
    instanceId: string | null,
    layouts: readonly TouchLayoutFile[],
  ): Promise<TouchPictures | null> =>
    invoke<TouchPictures | null>('touch_pictures', { instanceId, layouts }),
  openTouchHelp: (language: string): Promise<void> => invoke('open_touch_help', { language }),
  setInstanceLoader: (
    payload: SetInstanceLoaderPayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('set_instance_loader', { request: mutation(payload, requestId) }),
  /** "Stop the broken thing" (variant C): the guard on or off, or what it stopped seen. */
  setInstanceGuard: (
    payload: SetInstanceGuardPayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('set_instance_guard', { request: mutation(payload, requestId) }),
  setInstanceNotes: (
    payload: SetInstanceNotesPayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('set_instance_notes', { request: mutation(payload, requestId) }),
  setInstanceIcon: (
    payload: SetInstanceIconPayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('set_instance_icon', { request: mutation(payload, requestId) }),
  setInstanceShelf: (
    payload: SetInstanceShelfPayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('set_instance_shelf', { request: mutation(payload, requestId) }),
  setInstanceLabels: (labels: LabelDraft[], requestId?: string): Promise<SettingsView> =>
    invoke<SettingsView>('set_instance_labels', { request: mutation({ labels }, requestId) }),
  setGroupCollapsed: (
    group: string,
    collapsed: boolean,
    requestId?: string,
  ): Promise<SettingsView> =>
    invoke<SettingsView>('set_group_collapsed', {
      request: mutation({ group, collapsed }, requestId),
    }),
  instanceIconExtras: (): Promise<InstanceIconExtras[]> =>
    invoke<InstanceIconExtras[]>('instance_icon_extras'),
  renameInstance: (payload: RenameInstancePayload, requestId?: string): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('rename_instance', { request: mutation(payload, requestId) }),
  updateInstanceSettings: (
    payload: UpdateInstanceSettingsPayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('update_instance_settings', { request: mutation(payload, requestId) }),
  /** "Make shared": every installation with its own value takes the shared one. */
  makeInstancesShared: (setting: SharedSetting, requestId?: string): Promise<MakeSharedResult> =>
    invoke<MakeSharedResult>('make_instances_shared', {
      request: mutation({ setting }, requestId),
    }),
  setAppSettings: (patch: SettingsPatch, requestId?: string): Promise<SettingsView> =>
    invoke<SettingsView>('set_app_settings', { request: mutation(patch, requestId) }),
  /** Brings the main launcher window forward (reserved core IPC endpoint). */
  showMainWindow: (): Promise<void> => invoke('show_main_window'),
  /** The close dialog's «Keep»: the window closes, the launcher stays in the tray. */
  windowToBackground: (): Promise<void> => invoke('window_to_background'),
  /** The settings screen holds changes not saved yet: closing the window asks. */
  setUnsavedSettings: (unsaved: boolean): Promise<void> =>
    invoke('set_unsaved_settings', { unsaved }),
  /** Closes the main window as its close button does, once unsaved settings are settled. */
  closeMainWindow: (): Promise<void> => invoke('close_main_window'),
  /** The launcher's settings as a fresh install has them: what "Reset" puts back. */
  settingsDefaults: (): Promise<SettingsView> => invoke<SettingsView>('settings_defaults'),
  /** Opens or focuses the console window. */
  openConsole: (): Promise<void> => invoke('open_console'),
  /** Console entries after `after` and the game that runs now; only the console window may call this. */
  readConsole: (after: number): Promise<ConsolePage> =>
    invoke<ConsolePage>('read_console', { after }),
  /** The console's steps, null when nothing changed since `after`; `whole` asks for
   * all files of one step. */
  readConsoleSteps: (
    after: number | null,
    whole: { task: number; step: ConsoleStepId } | null,
  ): Promise<ConsoleStepsPage | null> =>
    invoke<ConsoleStepsPage | null>('read_console_steps', { after, whole }),
  /** Cancel on an installation in the console's steps. */
  consoleCancelTask: (task: number): Promise<void> => invoke('console_cancel_task', { task }),
  /** The window after the last crash in the main window; `install` opens it on the mod the
   * game needs. */
  consoleOpenCrash: (install: boolean): Promise<void> => invoke('console_open_crash', { install }),
  /** "Stop game" in the console window: the core finds the player's game. */
  consoleStopGame: (how: StopHow): Promise<StopAnswer> =>
    invoke<StopAnswer>('console_stop_game', { how }),
  beginLogin: (requestId?: string): Promise<{ operationId: string }> =>
    invoke<{ operationId: string }>('begin_login', { request: mutation({}, requestId) }),
  /** A Microsoft sign-in from another device: the code and its QR. */
  beginPhoneLogin: (requestId?: string): Promise<PhoneLogin> =>
    invoke<PhoneLogin>('begin_phone_login', { request: mutation({}, requestId) }),
  cancelLogin: (operationId: string, requestId?: string): Promise<void> =>
    invoke('cancel_login', { request: mutation({ operationId }, requestId) }),
  /** Removes one Microsoft account (or retries a pending removal). */
  signOut: (profileId: string, requestId?: string): Promise<void> =>
    invoke('sign_out', { request: mutation({ profileId }, requestId) }),
  verifyAccount: (profileId: string, requestId?: string): Promise<void> =>
    invoke('verify_account', { request: mutation({ profileId }, requestId) }),
  addNoTokenProfile: (name: string, requestId?: string): Promise<NoTokenProfile> =>
    invoke<NoTokenProfile>('add_notoken_profile', { request: mutation({ name }, requestId) }),
  removeNoTokenProfile: (profileId: string, requestId?: string): Promise<void> =>
    invoke('remove_notoken_profile', { request: mutation({ profileId }, requestId) }),
  setDefaultProfile: (profile: ProfileRef | null, requestId?: string): Promise<void> =>
    invoke('set_default_profile', { request: mutation({ profile }, requestId) }),
  setInstanceProfile: (
    instanceId: string,
    profile: ProfileRef | null,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('set_instance_profile', {
      request: mutation({ instanceId, profile }, requestId),
    }),
  openExternal: (link: ExternalLink): Promise<void> => invoke('open_external', { link }),
  /** The site's help page of a crash's cause, in this language when the site has it. */
  openCrashHelp: (kind: CrashKind, language: string): Promise<void> =>
    invoke('open_crash_help', { kind, language }),
  helpErrorCodes: (): Promise<ErrorCode[]> => invoke<ErrorCode[]>('help_error_codes'),
  siteLanguages: (): Promise<string[]> => invoke<string[]>('site_languages'),
  gameLanguages: (): Promise<GameLanguages> => invoke<GameLanguages>('game_languages'),
  openErrorHelp: (code: ErrorCode, language: string): Promise<void> =>
    invoke('open_error_help', { code, language }),
  installInstance: (instanceId: string, requestId?: string): Promise<OperationStarted> =>
    invoke<OperationStarted>('install_instance', {
      request: mutation({ instanceId }, requestId),
    }),
  repairInstance: (instanceId: string, requestId?: string): Promise<OperationStarted> =>
    invoke<OperationStarted>('repair_instance', {
      request: mutation({ instanceId }, requestId),
    }),
  cancelOperation: (operationId: string, requestId?: string): Promise<CancelAck> =>
    invoke<CancelAck>('cancel_operation', { request: mutation({ operationId }, requestId) }),
  answerDownload: (operationId: string, allow: boolean, requestId?: string): Promise<true> =>
    invoke('answer_download', { request: mutation({ operationId, allow }, requestId) }).then(
      () => true as const,
    ),
  checkNetwork: (): Promise<void> => invoke('check_network'),
  getTraffic: (): Promise<TrafficSummary> => invoke<TrafficSummary>('get_traffic'),
  resetTraffic: (requestId?: string): Promise<TrafficSummary> =>
    invoke<TrafficSummary>('reset_traffic', { request: mutation({}, requestId) }),
  listScreenshots: (): Promise<Gallery> => invoke<Gallery>('list_screenshots'),
  deleteScreenshot: (instanceId: string, file: string, requestId?: string): Promise<true> =>
    invoke('delete_screenshot', { request: mutation({ instanceId, file }, requestId) }).then(
      () => true as const,
    ),
  copyScreenshot: (instanceId: string, file: string, requestId?: string): Promise<true> =>
    invoke('copy_screenshot', { request: mutation({ instanceId, file }, requestId) }).then(
      () => true as const,
    ),
  /** A file the import dialog handed over or another app opened in the launcher on a phone,
   * once; null when none waits. */
  phoneOpenedFile: (): Promise<OpenedAnswer | null> =>
    invoke<OpenedAnswer | null>('phone_opened_file'),
  /** The opened file is not wanted: its copy goes. */
  phoneOpenedDrop: (): Promise<void> => invoke('phone_opened_drop'),
  /** Puts the opened world, mod or resource pack into an installation; the name it got. */
  phoneOpenedAdd: (sha1: string, instanceId: string): Promise<string> =>
    invoke<string>('phone_opened_add', { sha1, instanceId }),
  /** The opened skin's file, for the wardrobe to check as a picked one. */
  phoneOpenedSkin: (sha1: string): Promise<PickedFile> =>
    invoke<PickedFile>('phone_opened_skin', { sha1 }),
  /** Picks a mod (through the unified safety gate), resource pack or shader pack from the phone's file picker. */
  phonePickGameFile: (
    instanceId: string,
    folder: PhonePickFolder,
    title?: string,
  ): Promise<PhonePickResult | null> =>
    invoke<PhonePickResult | null>('phone_pick_game_file', { instanceId, folder, title }),
  /** A phone's share sheet for a screenshot. */
  shareScreenshot: (instanceId: string, file: string, requestId?: string): Promise<true> =>
    invoke('share_screenshot', { request: mutation({ instanceId, file }, requestId) }).then(
      () => true as const,
    ),
  /** A screenshot into the phone's Gallery; false when the share sheet opened instead
   * (Android 8 and 9). */
  screenshotToGallery: (instanceId: string, file: string, requestId?: string): Promise<boolean> =>
    invoke<boolean>('screenshot_to_gallery', {
      request: mutation({ instanceId, file }, requestId),
    }),
  openScreenshot: (
    instanceId: string,
    file: string,
    reveal: boolean,
    requestId?: string,
  ): Promise<void> =>
    invoke('open_screenshot', { request: mutation({ instanceId, file, reveal }, requestId) }),
  /** An installation's jar mods. */
  instanceJarMods: (instanceId: string): Promise<JarModsView> =>
    invoke<JarModsView>('instance_jar_mods', { instanceId }),
  /** Adds a jar mod picked in the native dialog; null when it was closed. */
  addInstanceJarMod: (instanceId: string, title?: string): Promise<JarModsView | null> =>
    invoke<JarModsView | null>('instance_jar_mods_add', { instanceId, title }),
  moveInstanceJarMod: (instanceId: string, sha1: string, up: boolean): Promise<JarModsView> =>
    invoke<JarModsView>('instance_jar_mods_move', { instanceId, sha1, up }),
  removeInstanceJarMod: (instanceId: string, sha1: string): Promise<JarModsView> =>
    invoke<JarModsView>('instance_jar_mods_remove', { instanceId, sha1 }),
  /** The game folder, or one of its known folders. */
  openInstanceFolder: async (
    instanceId: string,
    requestId?: string,
    folder: GameFolder | null = null,
  ): Promise<void> => {
    const fallback = await invoke<FolderFallback | null | undefined>('open_instance_folder', {
      request: mutation({ instanceId, folder }, requestId),
    });
    if (fallback != null) showFolderFallback(fallback);
  },
  /** Saves the diagnostic zip where the player picks; with `share`, a phone's share
   * sheet instead. */
  exportDiagnostics: (
    runId: string | null,
    requestId?: string,
    title?: string,
    share = false,
  ): Promise<ExportResult> =>
    invoke<ExportResult>('export_diagnostics', {
      request: mutation({ runId, title, share }, requestId),
    }),
  /** Plays as the installation's profile: a Microsoft account, or the demo. */
  /**
   * Starts the game; with `server` (a friend's invite or a server ad) straight into
   * that server. `ad` names the ad whose Play it was, for the statistics.
   * When the mods' own files say it may not start, the player is asked first
   * `null` when they chose not to, or when nobody is set to play it yet (then
   * Accounts opens to set a name).
   */
  launchGame: async (
    instanceId: string,
    requestId?: string,
    server?: string,
    ad?: string,
    /** The catalog server's number, when Play of a catalog server starts it. */
    catalog?: string,
  ): Promise<RunSummary | null> => {
    if (!playerReady(instanceId)) return null;
    if (!(await askPackUpdate(instanceId, () => packDue(instanceId)))) return null;
    if (!(await safeToStart(instanceId))) return null;
    const found = await invoke<ModsSetProblem[] | null>('mods_check', { instanceId }).catch(
      () => null,
    );
    if (!(await askToStart(instanceId, Array.isArray(found) ? found : []))) return null;
    if (!(await askDriverBeforeLaunch(await brokenDriver(instanceId)))) return null;
    await keepGameCover(instanceId);
    return invoke<RunSummary>('launch_game', {
      request: mutation(
        server === undefined
          ? { instanceId }
          : ad !== undefined
            ? { instanceId, server, ad }
            : catalog !== undefined
              ? { instanceId, server, catalog: true, catalogServer: catalog }
              : { instanceId, server },
        requestId,
      ),
    });
  },
  /** Starts the game straight into a single-player world of its saves where quick
   * play exists (1.20 and later), else at its menu. Asks as Play does. */
  launchWorld: async (
    instanceId: string,
    world: string,
    requestId?: string,
  ): Promise<RunSummary | null> => {
    if (!playerReady(instanceId)) return null;
    if (!(await askPackUpdate(instanceId, () => packDue(instanceId)))) return null;
    if (!(await safeToStart(instanceId))) return null;
    const found = await invoke<ModsSetProblem[] | null>('mods_check', { instanceId }).catch(
      () => null,
    );
    if (!(await askToStart(instanceId, Array.isArray(found) ? found : []))) return null;
    if (!(await askDriverBeforeLaunch(await brokenDriver(instanceId)))) return null;
    await keepGameCover(instanceId);
    return invoke<RunSummary>('launch_game', {
      request: mutation({ instanceId, world }, requestId),
    });
  },
  /** The other installations a world can be played in. */
  worldTargets: (instanceId: string, save: string): Promise<WorldTarget[]> =>
    invoke<WorldTarget[]>('world_targets', { instanceId, save }),
  /** Copies a world into another installation; the copy's folder name. */
  worldCopy: (instanceId: string, save: string, to: string, requestId?: string): Promise<string> =>
    invoke<string>('world_copy', { request: mutation({ instanceId, save, to }, requestId) }),
  /** The worlds of an installation, played last first. */
  instanceSaves: (instanceId: string): Promise<InstanceSaves> =>
    invoke<InstanceSaves>('instance_saves', { instanceId }),
  saveDetails: (instanceId: string, save: string): Promise<SaveDetails> =>
    invoke<SaveDetails>('save_details', { instanceId, save }),
  /** Copies a world in its installation under `name`; the copy's folder. */
  saveDuplicate: (
    instanceId: string,
    save: string,
    name: string,
    requestId?: string,
  ): Promise<string> =>
    invoke<string>('save_duplicate', { request: mutation({ instanceId, save, name }, requestId) }),
  /** Gives a world a new name in the game; its folder stays. */
  saveRename: (instanceId: string, save: string, name: string, requestId?: string): Promise<void> =>
    invoke('save_rename', { request: mutation({ instanceId, save, name }, requestId) }),
  /** Changes a world's difficulty, its lock, cheats, hardcore or the player's mode
   * its rules after. `back`: "Put it back". */
  saveSetRules: (
    instanceId: string,
    save: string,
    change: WorldRulesChange,
    back = false,
    requestId?: string,
  ): Promise<WorldRules> =>
    invoke<WorldRules>('save_set_rules', {
      request: mutation({ instanceId, save, change, back }, requestId),
    }),
  /** Sets a world's icon from a 64×64 PNG (base64). */
  saveSetIcon: (instanceId: string, save: string, png: string, requestId?: string): Promise<void> =>
    invoke('save_set_icon', { request: mutation({ instanceId, save, png }, requestId) }),
  /** Saves a world as a zip where the player chooses. */
  saveExport: (
    instanceId: string,
    save: string,
    name: string,
    title?: string,
    share = false,
  ): Promise<ExportResult> =>
    invoke<ExportResult>('save_export', { instanceId, save, name, title: title ?? null, share }),
  /** Adds a world from a zip the player picks; its folder, null when closed. */
  saveImportZip: (instanceId: string, title?: string): Promise<string | null> =>
    invoke<string | null>('save_import_zip', { instanceId, title: title ?? null }),
  /** Deletes a world after a backup; without one only with `withoutCopy`. */
  saveDelete: (
    instanceId: string,
    save: string,
    withoutCopy = false,
    requestId?: string,
  ): Promise<SaveDeleted> =>
    invoke<SaveDeleted>('save_delete', {
      request: mutation({ instanceId, save, withoutCopy }, requestId),
    }),
  /** "Reset": a deleted world from its backup; its folder. */
  saveUndelete: (instanceId: string, backupId: string, requestId?: string): Promise<string> =>
    invoke<string>('save_undelete', { request: mutation({ instanceId, backupId }, requestId) }),
  /** A world's data packs, on and off, by name. */
  saveDatapacks: (instanceId: string, save: string): Promise<SaveDatapack[]> =>
    invoke<SaveDatapack[]>('save_datapacks', { instanceId, save }),
  /** Turns one of a world's data packs on or off. */
  saveSetDatapack: (
    instanceId: string,
    save: string,
    file: string,
    on: boolean,
    requestId?: string,
  ): Promise<void> =>
    invoke('save_set_datapack', { request: mutation({ instanceId, save, file, on }, requestId) }),
  stopGame: (runId: string, how: StopHow, requestId?: string): Promise<StopAnswer> =>
    invoke<StopAnswer>('stop_game', { request: mutation({ runId, how }, requestId) }),
  listSupportedVersions: (refresh: boolean): Promise<CatalogView> =>
    invoke<CatalogView>('list_supported_versions', { refresh }),
  previewInstallPlan: (versionId: string, loader: LoaderChoice | null): Promise<PlanSummary> =>
    invoke<PlanSummary>('preview_install_plan', { versionId, loader }),
  listLoaderGameVersions: (kind: LoaderKind): Promise<string[]> =>
    invoke<string[]>('list_loader_game_versions', { kind }),
  listLoaderVersions: (kind: LoaderKind, gameVersion: string): Promise<LoaderVersion[]> =>
    invoke<LoaderVersion[]>('list_loader_versions', { kind, gameVersion }),
  requestQuit: (action: QuitAction, requestId?: string): Promise<QuitResult> =>
    invoke<QuitResult>('request_quit', { request: mutation({ action }, requestId) }),
  listLauncherFailures: (): Promise<FailureSummary[]> =>
    invoke<FailureSummary[]>('list_launcher_failures'),
  dismissLauncherFailure: (id: string): Promise<void> => invoke('dismiss_launcher_failure', { id }),
  /** What a report would send, scrubbed; nothing leaves the computer yet. */
  previewCrashReport: (subject: ReportSubject): Promise<ReportPreview> =>
    invoke<ReportPreview>('preview_crash_report', { subject }),
  sendCrashReport: (previewId: string, files: string[], note: string): Promise<Delivery> =>
    invoke<Delivery>('send_crash_report', { previewId, files, note }),
  previewLogShare: (subject: LogShareSubject): Promise<LogSharePreview> =>
    invoke<LogSharePreview>('preview_log_share', { subject }),
  createLogShare: (
    previewId: string,
    file: string,
    language: string,
    cause: LogShareCause | null,
  ): Promise<LogShareLink> =>
    invoke<LogShareLink>('create_log_share', { previewId, file, language, cause }),
  listLogShares: (): Promise<LogShareLink[]> => invoke<LogShareLink[]>('list_log_shares'),
  deleteLogShare: (id: string): Promise<void> => invoke<undefined>('delete_log_share', { id }),
  /** Opens one of the player's own links in the browser; the core opens no other address. */
  openLogShare: (id: string): Promise<void> => invoke<undefined>('open_log_share', { id }),
  reviewsLogs: (instanceId: string | null, runId: string | null): Promise<ReviewFound> =>
    invoke<ReviewFound>('reviews_logs', { instanceId, runId }),
  reviewsTextFile: (name: string, text: string): Promise<ReviewFound> =>
    invoke<ReviewFound>('reviews_text_file', { name, text }),
  reviewsScreenshot: (instanceId: string, file: string): Promise<string> =>
    invoke<string>('reviews_screenshot', { instanceId, file }),
  reviewsSend: (draft: ReviewDraft): Promise<Delivery> =>
    invoke<Delivery>('reviews_send', { draft }),
  reviewsMine: (refresh = false): Promise<MyReviews> =>
    invoke<MyReviews>('reviews_mine', { refresh }),
  reviewsSeen: (): Promise<void> => invoke('reviews_seen'),
  /** The launcher's place for what the review just sent asks for, or null. */
  reviewsHint: (): Promise<ReviewHint | null> => invoke<ReviewHint | null>('reviews_hint'),
  /** The place under the sent review was seen. */
  reviewsHintsSeen: (): Promise<void> => invoke('reviews_hints_seen'),
  reviewsDelete: (id: number): Promise<void> => invoke('reviews_delete', { id }),
  /** The creator program's rules and the player's cabinet; never fails. */
  earnView: (refresh = false): Promise<EarnView> => invoke<EarnView>('earn_view', { refresh }),
  earnJoin: (terms: number, adult: boolean): Promise<EarnJoined> =>
    invoke<EarnJoined>('earn_join', { terms, adult }),
  earnAddVideo: (url: string): Promise<EarnVideoDone> =>
    invoke<EarnVideoDone>('earn_add_video', { url }),
  earnRecheck: (id: number): Promise<EarnVideoDone> =>
    invoke<EarnVideoDone>('earn_recheck', { id }),
  earnOpenVideo: (platform: EarnPlatform, url: string): Promise<void> =>
    invoke('earn_open_video', { platform, url }),
  earnPayout: (
    rail: string,
    address: string,
    memo: string,
    amountMicro: number,
  ): Promise<EarnPayoutDone> =>
    invoke<EarnPayoutDone>('earn_payout', { rail, address, memo, amountMicro }),
  earnCancelPayout: (id: number): Promise<EarnPayoutDone> =>
    invoke<EarnPayoutDone>('earn_cancel_payout', { id }),
  earnOpenTx: (url: string): Promise<void> => invoke('earn_open_tx', { url }),
  sendExplanationFeedback: (
    kind: string,
    signature: string,
    helpful: boolean,
    helper = false,
  ): Promise<void> => invoke('send_explanation_feedback', { kind, signature, helpful, helper }),
  /** The owner's known solution of this crash and the version it is fixed in, from
   * the list kept on this computer; nothing about the crash is sent. */
  crashSolution: (
    instanceId: string,
    kind: string,
    signature: string,
    language: string,
  ): Promise<CrashSolution> =>
    invoke<CrashSolution | null>('crash_solution', { instanceId, kind, signature, language }).then(
      (answer) => answer ?? {},
    ),
  /** "Ask the helper": sends the error's lines of this run and the
   *  mod list to the crash helper, only on the player's press. */
  crashAsk: (
    instanceId: string,
    runId: string,
    kind: string,
    signature: string,
    language: string,
  ): Promise<HelperOutcome> =>
    invoke<HelperOutcome>('crash_ask', { instanceId, runId, kind, signature, language }),
  /** The last ping and ad counts as they went, and today's ping. */
  statsSent: (): Promise<StatsSent> => invoke<StatsSent>('stats_sent'),
  /** A tab opened: the core counts each once a day, as a word. */
  statsTab: (view: string): Promise<void> => invoke('stats_tab', { view }),
  /** A step of "What changed" in the crash window, as a word the core knows. */
  statsCrashChanges: (step: CrashChangesStep): Promise<void> =>
    invoke('stats_crash_changes', { step }),
  /** A step of the "Links" dialog, as a word the core knows. */
  statsLinks: (step: LinksStep): Promise<void> => invoke('stats_links', { step }),
  /** A step of an invite link, as a word the core knows. Nobody waits for it. */
  statsInvite: (step: InviteStep): void => {
    void invoke('stats_invite', { step }).catch(() => undefined);
  },
  /** An anonymous Fenek AI assistant interaction in the launcher. */
  statsFenek: (
    step:
      | 'opened'
      | 'from_crash'
      | 'asked'
      | 'show'
      | 'project'
      | 'help'
      | 'action'
      | 'act_done'
      | 'act_undo'
      | 'suggest'
      | 'helped_yes'
      | 'helped_no'
      | 'report',
    act?: string,
  ): Promise<void> => invoke('stats_fenek', { step, act: act ?? null }),
  /** The gamepad mode turned on. */
  statsPadMode: (): Promise<void> => invoke('stats_pad_mode'),
  /** The big screen or the launcher's own keyboard opened. */
  statsPadPart: (part: 'big_screen' | 'pad_keyboard'): Promise<void> =>
    invoke('stats_pad_part', { part }),
  checkForUpdate: (): Promise<UpdateView> => invoke<UpdateView>('check_for_update'),
  /** What an update stopped by a full disk still waits for; with room, it goes on. */
  updateSpace: (): Promise<UpdateSpace | null> => invoke<UpdateSpace | null>('update_space'),
  downloadUpdate: (): Promise<UpdateView> => invoke<UpdateView>('download_update'),
  /** Installs the downloaded update and starts the new version. */
  /** The launcher starts anew: its folder could not be opened. */
  restartLauncher: (): Promise<void> => invoke('restart_launcher'),
  restartToUpdate: (): Promise<void> => invoke('restart_to_update'),
  dismissWhatsNew: (): Promise<void> => invoke('dismiss_whats_new'),
  /** "Faster": what downloads now goes at full speed although the game runs. */
  fasterDownloads: (): Promise<boolean> => invoke<boolean>('faster_downloads'),
  openUpdatePage: (): Promise<void> => invoke('open_update_page'),
  /** Opens the launcher account's window on its sign-in or registration page, in the
   * launcher's look when `theme` is given (pageLook). */
  launcherAccountOpen: (
    screen: 'login' | 'register' | 'delete',
    title?: string,
    theme?: string,
  ): Promise<void> => invoke('launcher_account_open', { screen, title, theme }),
  /** Stops waiting for a sign-in in the account's window or the browser. */
  launcherAccountCancel: (): Promise<void> => invoke('launcher_account_cancel'),
  /** Signs out; `forget` (a school or shared computer) forgets this device too,
   * so nobody using it later can get the account back from it. */
  launcherAccountSignOut: (forget = false): Promise<void> =>
    invoke('launcher_account_sign_out', { forget }),
  /** A sign-in from a phone: its code and QR code. Rejects with a
   * LauncherAccountProblem string. */
  launcherAccountPhoneBegin: (): Promise<LauncherPhoneCode> =>
    invoke<LauncherPhoneCode>('launcher_account_phone_begin'),
  launcherAccountPhoneCancel: (operationId: string): Promise<void> =>
    invoke('launcher_account_phone_cancel', { operationId }),
  /** On a phone: which computer a code from an opened /link asks for. Rejects
   * with a LauncherAccountProblem string. */
  launcherAccountComputerLook: (code: string): Promise<ComputerAsking> =>
    invoke<ComputerAsking>('launcher_account_computer_look', { code }),
  launcherAccountComputerDecide: (code: string, approve: boolean, anyway = false): Promise<void> =>
    invoke('launcher_account_computer_decide', { code, approve, anyway }),
  /** Null when the nick changed, else what went wrong. */
  launcherAccountSetNick: (nick: string): Promise<LauncherAccountProblem | null> =>
    invoke<LauncherAccountProblem | null>('launcher_account_set_nick', { nick }),
  launcherAccountResendConfirmation: (): Promise<LauncherAccountProblem | null> =>
    invoke<LauncherAccountProblem | null>('launcher_account_resend_confirmation'),
  /** The account's own address, shown while it is put right, and whether a letter to it
   * came back (`bounced`). Rejects with a LauncherAccountProblem string. */
  launcherAccountEmail: (): Promise<LauncherAccountEmail> =>
    invoke<LauncherAccountEmail>('launcher_account_email'),
  /** A new address for the account: `password` empty first; `password_needed`
   * asks for it. The service sends the letter to confirm it there. */
  launcherAccountSetEmail: (
    email: string,
    password: string,
  ): Promise<LauncherAccountProblem | null> =>
    invoke<LauncherAccountProblem | null>('launcher_account_set_email', { email, password }),
  /** Asks the server again; whether the email is confirmed now. Rejects with a
   * LauncherAccountProblem string. */
  launcherAccountRecheck: (): Promise<boolean> => invoke<boolean>('launcher_account_recheck'),
  // Getting the account back without its email. These reject with a
  // LauncherAccountProblem string.
  accountSafety: (): Promise<AccountSafetyView> => invoke<AccountSafetyView>('account_safety'),
  /** Sends a confirmation link to a grown-up's address. */
  accountSafetyAdultEmail: (email: string, password: string): Promise<AccountSafetyView> =>
    invoke<AccountSafetyView>('account_safety_adult_email', { email, password }),
  /** Asks to remove it: it goes after 7 days, and the address hears of it first. */
  accountSafetyRemoveAdult: (password: string): Promise<AccountSafetyView> =>
    invoke<AccountSafetyView>('account_safety_remove_adult', { password }),
  /** A new recovery code, shown once; the old one stops working. */
  accountSafetyNewCode: (password: string): Promise<string> =>
    invoke<string>('account_safety_new_code', { password }),
  /** Saves the picture of the code (base64 PNG) where the player picks, or shares it on a
   * phone: its file name, or null when the window was closed. */
  accountSafetySaveCode: (data: string, title: string, share = false): Promise<string | null> =>
    invoke<string | null>('account_safety_save_code', { data, title, share }),
  /** Forgets a device: its launcher can no longer bring the account back. */
  accountSafetyForgetDevice: (id: string): Promise<AccountSafetyView> =>
    invoke<AccountSafetyView>('account_safety_forget_device', { id }),
  /** "It's not me": stops a recovery waiting to finish. */
  accountSafetyStopRecovery: (id: string): Promise<AccountSafetyView> =>
    invoke<AccountSafetyView>('account_safety_stop_recovery', { id }),
  /** Opens the account's security hub in the system browser. */
  accountSafetyOpenSecurity: (
    section?: 'security' | 'totp' | 'passkeys' | 'protection' | 'social',
    look?: string,
  ): Promise<void> => invoke('account_safety_open_security', { section, look }),
  // Sync between the player's devices. These reject with a SyncProblem string.
  syncState: (): Promise<SyncView> => invoke<SyncView>('sync_state'),
  syncTurnOn: (): Promise<SyncView> => invoke<SyncView>('sync_turn_on'),
  syncTurnOff: (): Promise<SyncView> => invoke<SyncView>('sync_turn_off'),
  /** Triggers an immediate sync round (reserved core IPC endpoint). */
  syncNow: (): Promise<void> => invoke('sync_now'),
  syncSetParts: (parts: SyncParts): Promise<SyncView> =>
    invoke<SyncView>('sync_set_parts', { parts }),
  syncForgetDevice: (device: string): Promise<SyncView> =>
    invoke<SyncView>('sync_forget_device', { device }),
  /** Ends once the player signed in in the browser, cancelled, or the wait ran out. */
  syncCloudConnect: (provider: SyncCloudProvider): Promise<SyncView> =>
    invoke<SyncView>('sync_cloud_connect', { provider }),
  syncCloudReopen: (): Promise<boolean> => invoke<boolean>('sync_cloud_reopen'),
  syncCloudCancel: (): Promise<void> => invoke('sync_cloud_cancel'),
  syncCloudDisconnect: (): Promise<SyncView> => invoke<SyncView>('sync_cloud_disconnect'),
  /** Keeps a world on this device only, or lets it sync again. */
  syncWorldKeepHere: (instanceId: string, folder: string, keep: boolean): Promise<void> =>
    invoke('sync_world_keep_here', { instanceId, folder, keep }),
  /** Brings one of the account's worlds from the cloud to this device now. */
  syncWorldBring: (key: string): Promise<SyncView> => invoke<SyncView>('sync_world_bring', { key }),
  /** Moves the account's worlds from the other cloud into the one connected here. */
  syncCloudMove: (): Promise<SyncView> => invoke<SyncView>('sync_cloud_move'),
  // Friends and chats. These reject with a FriendsProblem string;
  // `friendsProblem` reads it.
  friendsState: (): Promise<FriendsView> => invoke<FriendsView>('friends_state'),
  friendsRequest: (nick: string): Promise<FriendRequestResult> =>
    invoke<FriendRequestResult>('friends_request', { nick }),
  /** The player's own invite link; `renew` changes it. */
  friendsInvite: (renew = false): Promise<FriendInvite> =>
    invoke<FriendInvite>('friends_invite', { renew }),
  friendsInviteLook: (code: string): Promise<InviteHost> =>
    invoke<InviteHost>('friends_invite_look', { code }),
  friendsInviteJoin: (code: string): Promise<void> => invoke('friends_invite_join', { code }),
  /** Opens a messenger with the message, or with null a phone's share sheet. */
  friendsInviteSend: (code: string, text: string, place: InvitePlace | null): Promise<void> =>
    invoke('friends_invite_send', { code, text, place }),
  friendsAct: (action: FriendAction, id: string): Promise<void> =>
    invoke('friends_act', { action, id }),
  /** Minecraft's own friends of a Microsoft account. */
  mcFriendsState: (): Promise<McFriendsView> => invoke<McFriendsView>('mc_friends_state'),
  /** The "Minecraft" tab opened or closed. */
  mcFriendsOpen: (open: boolean): Promise<void> => invoke('mc_friends_open', { open }),
  /** Shows another saved Microsoft account's friends; null when it is not saved. */
  mcFriendsChoose: (profileId: string): Promise<McFriendsView | null> =>
    invoke<McFriendsView | null>('mc_friends_choose', { profileId }),
  /** Rejects with an McActProblem. */
  mcFriendsAct: (action: McFriendsAction, target: string): Promise<McFriendsView> =>
    invoke<McFriendsView>('mc_friends_act', { action, target }),
  /** The game's "Friend list" and "Accept friend requests"; rejects with an McActProblem. */
  mcFriendsSetPrefs: (friends: boolean, acceptInvites: boolean): Promise<McFriendsView> =>
    invoke<McFriendsView>('mc_friends_set_prefs', { friends, acceptInvites }),
  /** "Play together" was pressed: an anonymous count only. */
  mcFriendsPlayTogether: (): Promise<void> => invoke('mc_friends_play_together'),
  /** What a Microsoft account wears in Minecraft; rejects with an McSkinProblem. */
  mcSkinState: (profileId: string | null): Promise<McSkinView> =>
    invoke<McSkinView>('mc_skin_state', { profileId }),
  /** Puts a skin on in Minecraft; rejects with an McSkinProblem. */
  mcSkinWear: (profileId: string, source: McSkinSource): Promise<McSkinView> =>
    invoke<McSkinView>('mc_skin_wear', { profileId, source }),
  /** Puts back a skin worn before; rejects with an McSkinProblem. */
  mcSkinRestore: (profileId: string, key: string): Promise<McSkinView> =>
    invoke<McSkinView>('mc_skin_restore', { profileId, key }),
  /** Wears one of the account's capes, or none; rejects with an McSkinProblem. */
  mcSkinCape: (profileId: string, capeId: string | null): Promise<McSkinView> =>
    invoke<McSkinView>('mc_skin_cape', { profileId, capeId }),
  /** The note about a change made on minecraft.net was read. */
  mcSkinSeen: (profileId: string): Promise<McSkinView> =>
    invoke<McSkinView>('mc_skin_seen', { profileId }),
  /** The nick window's account: the one signed in without a nick for null;
   * rejects with a NickProblem. */
  nickView: (profileId: string | null): Promise<NickView> =>
    invoke<NickView>('nick_view', { profileId }),
  /** Whether Minecraft has a nick free; rejects with a NickProblem. */
  nickCheck: (profileId: string | null, name: string): Promise<NickCheck> =>
    invoke<NickCheck>('nick_check', { profileId, name }),
  /** Up to three free nicks made of words; rejects with a NickProblem. */
  nickSuggest: (profileId: string | null): Promise<string[]> =>
    invoke<string[]>('nick_suggest', { profileId }),
  /** Makes the signed-in account's nick, which saves the account; rejects with a NickProblem. */
  nickCreate: (name: string, suggested: boolean): Promise<NickView> =>
    invoke<NickView>('nick_create', { name, suggested }),
  /** Changes a saved account's nick; rejects with a NickProblem. */
  nickChange: (profileId: string, name: string, suggested: boolean): Promise<NickView> =>
    invoke<NickView>('nick_change', { profileId, name, suggested }),
  /** Checks the account waiting for its Xbox profile or nick again. */
  nickRecheck: (): Promise<void> => invoke<undefined>('nick_recheck'),
  /** The direct chat with a friend (made when there is none); its room id. */
  friendsOpenDirect: (id: string): Promise<string> => invoke<string>('friends_open_direct', { id }),
  friendsCreateGroup: (name: string, members: string[]): Promise<string> =>
    invoke<string>('friends_create_group', { name, members }),
  /** Owner: add, remove or rename (`name`); anyone: remove themselves (leave). */
  friendsChangeRoom: (
    room: string,
    action: 'add' | 'remove' | 'name',
    value: string,
  ): Promise<void> => invoke('friends_change_room', { room, action, value }),
  /** Up to 50 messages before `before`, oldest first. */
  friendsMessages: (room: string, before: number | null): Promise<ChatMessage[]> =>
    invoke<ChatMessage[]>('friends_messages', { room, before }),
  friendsSend: (room: string, body: string, replyTo?: number): Promise<ChatMessage> =>
    invoke<ChatMessage>(
      'friends_send',
      replyTo === undefined ? { room, body } : { room, body, replyTo },
    ),
  /** Sends a modpack's card by its code ("Invite friends"): friends only, 20 a day. */
  friendsSendPack: (room: string, code: string): Promise<ChatMessage> =>
    invoke<ChatMessage>('friends_send_pack', { room, code }),
  /** Toggles a curated reaction (safe Unicode emoji or Fenek emote ID) on a message. */
  friendsReact: (message: number, emoji: string): Promise<Reacted> =>
    invoke<Reacted>('friends_react', { message, emoji }),
  /** Sends a built-in Fenek sticker emote (`kind = "emote"`) to a room. */
  friendsSendEmote: (room: string, emote: string): Promise<ChatMessage> =>
    invoke<ChatMessage>('friends_send_emote', { room, emote }),
  /** Sets per-room notification mute (`0` = unmuted, `-1` = forever, `>0` = Unix seconds). */
  friendsSetRoomMute: (room: string, until: number): Promise<void> =>
    invoke('friends_set_room_mute', { room, until }),
  /** Edits the text of one's own message within the 15-minute window. */
  friendsEdit: (message: number, body: string): Promise<ChatMessage> =>
    invoke<ChatMessage>('friends_edit', { message, body }),
  /** Deletes one's own message (excluding ended call records). */
  friendsDelete: (message: number): Promise<void> => invoke('friends_delete', { message }),
  friendsRead: (room: string, upto: number): Promise<void> =>
    invoke('friends_read', { room, upto }),
  friendsReport: (message: number, reason: string): Promise<void> =>
    invoke('friends_report', { message, reason }),
  friendsDeclineAll: (): Promise<void> => invoke('friends_decline_all'),
  // Fenek, the AI helper in Friends. These reject with a FenekProblem string.
  /** Whether Fenek answers now. */
  fenekStatus: (): Promise<boolean> => invoke<boolean>('fenek_status'),
  /** Asks Fenek, with the conversation's latest turns. */
  fenekAsk: (text: string, lang: string, earlier: FenekTurn[]): Promise<FenekAnswer> =>
    invoke<FenekAnswer>('fenek_ask', { text, lang, earlier }),
  /** Reports one of Fenek's answers, with the question before it and what was wrong. */
  fenekReport: (
    question: string,
    answer: FenekAnswer,
    reason: FenekReason,
    lang: string,
  ): Promise<void> => invoke('fenek_report', { question, answer, reason, lang }),
  /** Opens a help page of the site one of Fenek's answers named. */
  /** Sends one question Fenek could not answer to the help's list, on the player's press. */
  fenekSuggest: (question: string, lang: string): Promise<void> =>
    invoke('fenek_suggest', { question, lang }),
  /** The player saw the team's replies written up to `at` (Unix seconds). */
  fenekRepliesSeen: (at: number): Promise<void> => invoke('fenek_replies_seen', { at }),
  fenekOpenHelp: (path: string): Promise<void> => invoke('fenek_open_help', { path }),
  /** The way to the screen an answer shows, or null for one this launcher does not show. */
  fenekShowWay: (shot: FenekShot): Promise<FenekWay | null> =>
    invoke<FenekWay | null>('fenek_show_way', { shot }),
  // Screenshots to friends ("Screenshot to a friend"). These reject with a ShotProblem string.
  /** Sends a gallery screenshot into a chat: its message, as the chat shows it. */
  shotSend: (room: string, instanceId: string, file: string): Promise<ChatMessage> =>
    invoke<ChatMessage>('shot_send', { room, instanceId, file }),
  /** Fetches a friend's screenshot, unless it is here already. */
  shotFetch: (message: number): Promise<ShotFetched> =>
    invoke<ShotFetched>('shot_fetch', { message }),
  /** A screenshot as the core made it again, as a `data:` URL. */
  shotPicture: (message: number): Promise<string> => invoke<string>('shot_picture', { message }),
  /** Saves a friend's screenshot where the player picks: its file name, or null when
   * the window was closed. */
  shotSave: (message: number, title: string, share = false): Promise<string | null> =>
    invoke<string | null>('shot_save', { message, title, share }),
  /** Puts a friend's screenshot on the clipboard. */
  shotCopy: (message: number): Promise<void> => invoke('shot_copy', { message }),
  /** Reports a screenshot in a chat, with this launcher's copy of the picture. */
  shotReport: (message: number, reason: string): Promise<void> =>
    invoke('shot_report', { message, reason }),
  /** Reports a waiting request as spam; it goes. */
  friendsReportRequest: (id: string): Promise<void> => invoke('friends_report_request', { id }),
  friendsSetVisible: (visible: boolean): Promise<void> =>
    invoke('friends_set_visible', { visible }),
  friendsSetStatus: (status: PresenceMode): Promise<void> =>
    invoke('friends_set_status', { status }),
  // Voice calls with friends. These reject with a VoiceProblem string.
  voiceDevices: (): Promise<VoiceDevices> => invoke<VoiceDevices>('voice_devices'),
  voiceState: (): Promise<VoiceState> => invoke<VoiceState>('voice_state'),
  voiceCalls: (): Promise<CallView[]> => invoke<CallView[]>('voice_calls'),
  /** Starts the room's call, or sits in it (taking a ringing call). */
  voiceJoin: (room: string): Promise<void> => invoke('voice_join', { room }),
  /** Leaves the room's call, or turns down one that rings. */
  voiceLeave: (room: string): Promise<void> => invoke('voice_leave', { room }),
  voiceSet: (change: { muted?: boolean; deafened?: boolean }): Promise<void> =>
    invoke('voice_set', change),
  voiceHold: (held: boolean): Promise<void> => invoke('voice_hold', { held }),
  /** One friend's volume in this call, percent 0 to 200. */
  voicePeerVolume: (id: string, volume: number): Promise<void> =>
    invoke('voice_peer_volume', { id, volume }),
  voiceTest: (on: boolean): Promise<void> => invoke('voice_test', { on }),
  // The launcher account's skin and cape. These reject with a
  // SkinsProblem string; `skinsProblem` reads it.
  skinsMine: (): Promise<Wardrobe> => invoke<Wardrobe>('skins_mine'),
  /** A worn texture by its hash, as a `data:` URL. */
  skinsTexture: (hash: string): Promise<string> => invoke<string>('skins_texture', { hash }),
  // 3D cosmetics.
  skinsDecorCatalog: (): Promise<DecorCatalog> => invoke<DecorCatalog>('skins_decor_catalog'),
  /** A cosmetic's card picture, as a `data:` URL. */
  skinsDecorPreview: (hash: string): Promise<string> =>
    invoke<string>('skins_decor_preview', { hash }),
  /** A cosmetic's model: the JSON the mod reads, checked again by `parseDecorModel`. */
  skinsDecorModel: (hash: string): Promise<unknown> =>
    invoke<unknown>('skins_decor_model', { hash }),
  /** A cosmetic's texture as a `data:` URL, in the colours it takes on this skin. */
  skinsDecorTexture: (id: string, skin: string | null): Promise<string> =>
    invoke<string>('skins_decor_texture', { id, skin }),
  skinsDecorMine: (): Promise<DecorMine> => invoke<DecorMine>('skins_decor_mine'),
  /** Wears these cosmetics and nothing else. */
  skinsDecorWear: (ids: string[], trophies?: Trophy[]): Promise<DecorMine> =>
    invoke<DecorMine>('skins_decor_wear', { ids, trophies: trophies ?? null }),
  /** Other players' heads by nick (up to 200): a square PNG `data:` URL, or null
   * for a nick without a skin of ours. */
  skinsHeads: (nicks: string[]): Promise<Record<string, string | null>> =>
    invoke<Record<string, string | null>>('skins_heads', { nicks }),
  /** The heads of the Microsoft accounts signed in here, by profile ID: the skin
   * Mojang serves for each, or null (draw the default). */
  skinsMicrosoftHeads: (): Promise<Record<string, string | null>> =>
    invoke<Record<string, string | null>>('skins_microsoft_heads'),
  /** Takes the skin or cape another player wears, by nick, as a picked one. */
  skinsByNick: (kind: SkinKind, nick: string): Promise<PickedTexture> =>
    invoke<PickedTexture>('skins_by_nick', { kind, nick }),
  /** Picks a picture in the native dialog and gives it back as it is, for the page
   * to fix (fixFile.ts) and hand to `skinsTake`; null if the dialog was closed. */
  skinsPick: (kind: SkinKind, title?: string): Promise<PickedFile | null> =>
    invoke<PickedFile | null>('skins_pick', { kind, title }),
  /** A file dropped on the page: its name and its contents in base64. */
  skinsTake: (
    kind: SkinKind,
    name: string,
    data: string,
    basedOn: string | null = null,
  ): Promise<PickedTexture> => invoke<PickedTexture>('skins_take', { kind, name, data, basedOn }),
  /** "Create": four random recipes, made here without a model. */
  skinsCreateRandom: (): Promise<SkinRecipe[]> => invoke<SkinRecipe[]>('skins_create_random'),
  /** Four recipes like this one ("Similar"). */
  skinsCreateSimilar: (recipe: SkinRecipe): Promise<SkinRecipe[]> =>
    invoke<SkinRecipe[]>('skins_create_similar', { recipe }),
  /** A recipe drawn here. */
  skinsCreateDraw: (recipe: SkinRecipe): Promise<DrawnSkin> =>
    invoke<DrawnSkin>('skins_create_draw', { recipe }),
  /** Every choice of a part, each drawn into the recipe ("By parts"). */
  skinsCreateChoices: (recipe: SkinRecipe, field: string): Promise<SkinPartChoice[]> =>
    invoke<SkinPartChoice[]>('skins_create_choices', { recipe, field }),
  /** Whether words are taken now and from this account, and how many are left today. */
  skinsCreateState: (): Promise<SkinCreateState> => invoke<SkinCreateState>('skins_create_state'),
  /** "Come up with 4 variants": the words go to the skins service and the model. */
  skinsCreateAsk: (words: SkinWords): Promise<SkinCreateAsked> =>
    invoke<SkinCreateAsked>('skins_create_ask', { words }),
  /** Where an ask is; its skins, checked again by the core, when done. */
  skinsCreateResult: (id: string): Promise<SkinCreateOutcome> =>
    invoke<SkinCreateOutcome>('skins_create_result', { id }),
  /** A recipe drawn and kept as the picked skin, to wear or keep as an upload. */
  skinsCreateTake: (
    recipe: SkinRecipe,
    title: string,
    finish: SkinFinish | null = null,
  ): Promise<PickedTexture> =>
    invoke<PickedTexture>('skins_create_take', { recipe, title, finish }),
  /** A recipe drawn at the size and with the animation picked, for the wardrobe's "Create". */
  skinsCreateFinish: (recipe: SkinRecipe, finish: SkinFinish): Promise<FinishedSkin> =>
    invoke<FinishedSkin>('skins_create_finish', { recipe, finish }),
  /** Four random cape recipes, made here without a model. */
  skinsCreateCapeRandom: (): Promise<CapeRecipe[]> =>
    invoke<CapeRecipe[]>('skins_create_cape_random'),
  /** Four cape recipes like this one ("Similar"). */
  skinsCreateCapeSimilar: (recipe: CapeRecipe): Promise<CapeRecipe[]> =>
    invoke<CapeRecipe[]>('skins_create_cape_similar', { recipe }),
  /** A cape matched to a skin recipe's palette and motif. */
  skinsCreateCapeForSkin: (recipe: SkinRecipe): Promise<CapeRecipe> =>
    invoke<CapeRecipe>('skins_create_cape_for_skin', { recipe }),
  /** A cape recipe drawn here at its optional size and animation. */
  skinsCreateCapeDraw: (recipe: CapeRecipe, finish: CapeFinish | null = null): Promise<DrawnCape> =>
    invoke<DrawnCape>('skins_create_cape_draw', { recipe, finish }),
  /** Every choice of a cape part, each drawn static into the recipe ("By parts"). */
  skinsCreateCapeChoices: (recipe: CapeRecipe, field: string): Promise<SkinPartChoice[]> =>
    invoke<SkinPartChoice[]>('skins_create_cape_choices', { recipe, field }),
  /** A cape recipe drawn and kept as the picked cape, to wear or keep as an upload. */
  skinsCreateCapeTake: (
    recipe: CapeRecipe,
    title: string,
    finish: CapeFinish | null = null,
  ): Promise<PickedTexture> =>
    invoke<PickedTexture>('skins_create_cape_take', { recipe, title, finish }),
  /** Saves a picture of the character (a PNG in base64) where the player chooses;
   * the file's name, or null if the dialog was closed. */
  skinsSavePicture: (
    data: string,
    name: string,
    title?: string,
    share = false,
  ): Promise<string | null> =>
    invoke<string | null>('skins_save_picture', { data, name, title, share }),
  skinsSaveTexture: (
    kind: SkinKind,
    data: string,
    name: string,
    title?: string,
    share = false,
  ): Promise<string | null> =>
    invoke<string | null>('skins_save_texture', { kind, data, name, title, share }),
  /** Uploads what was picked for `kind`. */
  skinsUpload: (kind: SkinKind, slim: boolean, frameMs: number[] | null): Promise<Wardrobe> =>
    invoke<Wardrobe>('skins_upload', { kind, slim, frameMs }),
  skinsRemove: (kind: SkinKind): Promise<Wardrobe> => invoke<Wardrobe>('skins_remove', { kind }),
  /** Reports the skin or cape another player is seen in. */
  skinsReport: (kind: SkinKind, nick: string): Promise<void> =>
    invoke('skins_report', { kind, nick }),
  /** The account's wardrobe. */
  skinsWardrobe: (): Promise<Closet> => invoke<Closet>('skins_wardrobe'),
  /** Uploads what was picked for `kind` into the wardrobe without wearing it
   * (counted as an upload); an empty name lets the interface name it. */
  skinsKeep: (
    kind: SkinKind,
    slim: boolean,
    frameMs: number[] | null,
    name: string,
  ): Promise<Closet> => invoke<Closet>('skins_keep', { kind, slim, frameMs, name }),
  skinsWardrobeChange: (change: WardrobeChange): Promise<Closet> =>
    invoke<Closet>('skins_wardrobe_change', { change }),
  /** A page of the catalog: anyone may look, no account is needed. */
  skinsCatalog: (query: CatalogQuery): Promise<CatalogPage> =>
    invoke<CatalogPage>('skins_catalog', { query }),
  /** What the account sent to the catalog, after a change if one is given. */
  skinsCatalogMine: (change?: CatalogMineChange): Promise<SentEntry[]> =>
    invoke<SentEntry[]>('skins_catalog_mine', { change: change ?? null }),
  /** Reports a shown catalog entry of someone else's. */
  skinsCatalogReport: (id: string, reason: CatalogReportReason): Promise<void> =>
    invoke('skins_catalog_report', { id, reason }),
  /** Saves the account's data as a file; its name, or null if the dialog was closed. */
  launcherAccountExport: (title?: string): Promise<string | null> =>
    invoke<string | null>('launcher_account_export', { title }),
  // The catalog of mods.
  /** Hits' summaries come translated into the interface's language when the catalog has them. */
  modsSearch: (query: ModsSearchQuery): Promise<ModsSearchPage> =>
    invoke<ModsSearchPage>('mods_search', { query: { ...query, lang: catalogLanguage() } }),
  /** By our ID or the slug, with its machine translation into the interface's language. */
  modsProject: (project: string): Promise<ModsProject> =>
    invoke<ModsProject>('mods_project', { project, lang: catalogLanguage() }),
  /** Newest first, without changelogs. */
  modsVersions: (
    project: string,
    game: string | null,
    loader: string | null,
  ): Promise<ModsVersion[]> => invoke<ModsVersion[]>('mods_versions', { project, game, loader }),
  /** A page of versions, newest first, with the game versions and loaders to filter by. */
  modsVersionsPage: (project: string, query: ModsVersionsQuery): Promise<ModsVersionPage> =>
    invoke<ModsVersionPage>('mods_versions_page', { project, query }),
  /** How many projects the search finds in each category of its kind. */
  modsCategories: (query: ModsSearchQuery): Promise<ModsCategoryCount[]> =>
    invoke<ModsCategoryCount[]>('mods_categories', { query }),
  /** Our released review of a project, in one of its languages; null when none. */
  modsReview: (project: string): Promise<ModsReview | null> =>
    invoke<ModsReview | null>('mods_review', { project, lang: language() }),
  /** Up to five projects like this one. */
  modsSimilar: (project: string, game: string | null, loader: string | null): Promise<ModsHit[]> =>
    invoke<ModsHit[]>('mods_similar', { project, game, loader }),
  /** The catalog's collections; each lists with `modsSearch` and its `query`. */
  modsCollections: (
    kind: ModsKind,
    game: string | null,
    loader: string | null,
  ): Promise<ModsCollection[]> =>
    invoke<ModsCollection[]>('mods_collections', { kind, game, loader }),
  modsVersion: (version: string): Promise<ModsVersion> =>
    invoke<ModsVersion>('mods_version', { version }),
  /** Asks the catalog to keep a version's files. */
  modsFetchVersion: (version: string): Promise<void> => invoke('mods_fetch_version', { version }),
  modsImports: (): Promise<ModsImportRequest[]> => invoke<ModsImportRequest[]>('mods_imports'),
  modsImport: (input: string): Promise<ModsImportRequest> =>
    invoke<ModsImportRequest>('mods_import', { input }),
  modsImportState: (request: string): Promise<ModsImportRequest> =>
    invoke<ModsImportRequest>('mods_import_state', { request }),
  modsChoose: (request: string, source: ModsSource, id: string): Promise<ModsImportRequest> =>
    invoke<ModsImportRequest>('mods_choose', { request, source, id }),
  modsPlan: (payload: ModsInstallPayload): Promise<ModsPlan> =>
    invoke<ModsPlan>('mods_plan', { payload }),
  /** What adding a map as a new world will do. */
  modsWorldPlan: (payload: ModsWorldPayload): Promise<ModsWorldPlan> =>
    invoke<ModsWorldPlan>('mods_world_plan', { payload }),
  /** Picks an instance, game folder or mods folder (or a zip of one); null when closed. */
  modsImportPick: (
    folder: boolean,
    title: string,
    handOver = false,
  ): Promise<ModsImportBatch | null> =>
    invoke<ModsImportBatch | null>('mods_import_pick', { folder, title, handOver }),
  /** Reads the one folder, zip or.mrpack dropped on the window. */
  modsImportDropped: (): Promise<ModsImportBatch> => invoke<ModsImportBatch>('mods_import_dropped'),
  /** Copies content files dropped on the Installed tab into mods, resourcepacks or shaderpacks. */
  modsContentDrop: (instanceId: string): Promise<ModsContentDropReport> =>
    invoke<ModsContentDropReport>('mods_content_drop', { instanceId }),
  /** Confirms or cancels a staged local-file safety prompt (drop, jar mod, or phone picker). */
  modsSafetyConfirm: (token: string, choice: SafetyConfirmChoice): Promise<SafetyConfirmResult> =>
    invoke<SafetyConfirmResult>('mods_safety_confirm', { token, choice }),
  /** Fast pre-launch safety inspection of an installation's mods/ and jar_mods. */
  modsSafetyBeforeLaunch: (instanceId: string): Promise<SafetyPrompt | null> =>
    invoke<SafetyPrompt | null>('mods_safety_before_launch', { instanceId }),
  /** Applies the player's decision for flagged files detected before launch. */
  modsSafetyResolvePrelaunch: (
    instanceId: string,
    action: PrelaunchSafetyAction,
    sha1s: string[],
  ): Promise<void> => invoke('mods_safety_resolve_prelaunch', { instanceId, action, sha1s }),
  /** Where Prism Launcher and MultiMC keep their instances on this computer. */
  modsImportPlaces: (): Promise<ModsImportPlace[]> =>
    invoke<ModsImportPlace[]>('mods_import_places'),
  /** Reads the instances of one of those places. */
  modsImportPlace: (key: number): Promise<ModsImportBatch> =>
    invoke<ModsImportBatch>('mods_import_place', { key }),
  /** Opens Android's folder window on another phone launcher's folder;
   * `null` when the player picked another folder. */
  modsImportPhone: (key: number): Promise<ModsImportBatch | null> =>
    invoke<ModsImportBatch | null>('mods_import_phone', { key }),
  /** The files dropped on the window, read by the core: whole up to `maxBytes`,
   * else their last `tailBytes` (0: nothing). Taken once. */
  droppedFiles: (maxBytes: number, tailBytes: number): Promise<DroppedFile[]> =>
    invoke<DroppedFile[]>('dropped_files', { maxBytes, tailBytes }),
  /**
   * What the catalog knows of a picked source before the copy; `deep` also asks it
   * to look for what it lacks, and for each mod by its ID for `game` and `loader`.
   */
  modsImportCheck: (
    key: number,
    deep: boolean,
    game: string | null,
    loader: LoaderKind | null,
  ): Promise<ModsImportCheck> =>
    invoke<ModsImportCheck>('mods_import_check', { key, deep, game, loader }),
  /** What came over when the installation was brought in; null without, or once closed. */
  modsImportReportOf: (instanceId: string): Promise<ModsImportCheck | null> =>
    invoke<ModsImportCheck | null>('mods_import_report', { instanceId }),
  /** Closes that report's band. */
  modsImportClose: (instanceId: string): Promise<void> =>
    invoke('mods_import_close', { instanceId }),
  /** A modpack version; `prepare` asks the catalog to keep its files (once). */
  modsPack: (version: string, prepare: boolean): Promise<ModsPack> =>
    invoke<ModsPack>('mods_pack', { version, prepare }),
  /** The files of a ready modpack version the player may untick ("Pack mods"). */
  modsPackItems: (version: string): Promise<ModsPackItem[]> =>
    invoke<ModsPackItem[]>('mods_pack_items', { version }),
  /** What an installation by mood is made of for a game version, its first one by
   * default. */
  modsMoods: (game: string | null): Promise<ModsMoods> => invoke<ModsMoods>('mods_moods', { game }),
  /** What a chosen set would download, and on a metered connection why it asks first. */
  modsMoodPlan: (payload: ModsMoodChoice): Promise<ModsMoodPlan> =>
    invoke<ModsMoodPlan>('mods_mood_plan', { payload }),
  /** What an installation's page shows of its mood: a block to add, and how many of its
   * mods have another version in its set (stage 5). Offline it fails. */
  modsMoodNews: (instanceId: string): Promise<ModsMoodNews> =>
    invoke<ModsMoodNews>('mods_mood_news', { instanceId }),
  /** "No, thanks": the block is never offered to this installation again. */
  modsMoodDecline: (
    payload: { instanceId: string; block: string },
    requestId?: string,
  ): Promise<void> => invoke('mods_mood_decline', { request: mutation(payload, requestId) }),
  /** Non-blocking modpack install or update queued into InstallService / Downloads. */
  modsEnqueuePackInstall: (
    payload: {
      instanceId?: string | null;
      displayName?: string | null;
      version: string;
      share?: string | null;
      off?: string[] | null;
      update?: boolean;
      withoutCopy?: boolean;
      launchAfter?: boolean;
      /** An update's picks for the player's own mods. */
      yours?: ModsYoursPick[];
    },
    requestId?: string,
  ): Promise<ModsPackQueued> =>
    invoke<ModsPackQueued>('mods_enqueue_pack_install', { request: mutation(payload, requestId) }),
  /** Retries a pending modpack update without making a pre-update backup. */
  modsRetryPackWithoutCopy: (instanceId: string, requestId?: string): Promise<OperationStarted> =>
    invoke<OperationStarted>('mods_retry_pack_without_copy', {
      request: mutation({ instanceId }, requestId),
    }),
  /** Moves a catalog-preparing modpack into the background Downloads panel. */
  modsQueuePreparingPack: (
    payload: {
      version: string;
      title: string;
      displayName: string;
      share?: string | null;
    },
    requestId?: string,
  ): Promise<PreparingPackView> =>
    invoke<PreparingPackView>('mods_queue_preparing_pack', {
      request: mutation(payload, requestId),
    }),
  /** Cancels or dismisses a background preparing-pack entry from Downloads. */
  modsCancelPreparingPack: (id: string, requestId?: string): Promise<boolean> =>
    invoke<boolean>('mods_cancel_preparing_pack', { request: mutation({ id }, requestId) }),
  /**
   * Queues content work on an installation: mods, a map, "Update all" or a mood's
   * update. "Downloads" shows it; the job's id.
   */
  modsEnqueueContent: (
    payload: { instanceId: string; title: string; work: ContentWork },
    requestId?: string,
  ): Promise<string> =>
    invoke<string>('mods_enqueue_content', { request: mutation(payload, requestId) }),
  /** Stops a waiting or running content job, or clears a finished one from "Downloads". */
  modsCancelContent: (id: string, requestId?: string): Promise<boolean> =>
    invoke<boolean>('mods_cancel_content', { request: mutation({ id }, requestId) }),
  /** A content job whose copy of the worlds failed goes again without it. */
  modsRetryContentWithoutCopy: (id: string, requestId?: string): Promise<string> =>
    invoke<string>('mods_retry_content_without_copy', {
      request: mutation({ id }, requestId),
    }),
  /** Creates a mood installation and queues mods + Minecraft/loader install in Downloads. */
  modsEnqueueMoodInstall: (
    payload: {
      mood: string;
      game: string;
      blocks: string[];
      displayName: string;
      surprise?: boolean;
    },
    requestId?: string,
  ): Promise<ModsPackQueued> =>
    invoke<ModsPackQueued>('mods_enqueue_mood_install', {
      request: mutation(payload, requestId),
    }),
  /** A Studio mod's filming worlds, by its slug. */
  filmingWorlds: (slug: string): Promise<FilmedMod> =>
    invoke<FilmedMod>('filming_worlds', { slug }),
  /** The picture of one of its places, as a `data:` address. */
  filmingPicture: (slug: string, place: string): Promise<string> =>
    invoke<string>('filming_picture', { slug, place }),
  /** Makes an installation with the mod and a filming world, and queues its install. */
  filmingCreate: (
    payload: { slug: string; place: string; displayName: string; worldName: string },
    requestId?: string,
  ): Promise<ModsPackQueued> =>
    invoke<ModsPackQueued>('filming_create', { request: mutation(payload, requestId) }),
  /** Creates one or more imported installations and queues copying + Minecraft/loader install in Downloads. */
  modsEnqueueImport: (
    builds: {
      key: number;
      displayName: string;
      gameVersion: string;
      loader: LoaderKind | null;
    }[],
    requestId?: string,
  ): Promise<ModsImportQueued> =>
    invoke<ModsImportQueued>('mods_enqueue_import', {
      request: mutation({ builds }, requestId),
    }),
  /** Saves an installation as a `.mrpack` or a CurseForge app zip where the player chooses. */
  modsExportPack: (
    instanceId: string,
    choice: ModsExportChoice,
    title?: string,
    share = false,
    format: ModsExportFormat = 'mrpack',
  ): Promise<ModsExportResult> =>
    invoke<ModsExportResult>('mods_export_pack', {
      payload: { instanceId, choice, title: title ?? null, share, format },
    }),
  /** What sharing an installation would take, and where it went before. */
  modsPublishCheck: (instanceId: string, choice: ModsExportChoice): Promise<ModsPublishCheck> =>
    invoke<ModsPublishCheck>('mods_publish_check', { instanceId, choice }),
  /** Picks a picture for what is shared, an icon or a screenshot up to 2 MB
   * for its page; `null` when the dialog was closed. */
  modsPublishIcon: (title?: string, screenshot = false): Promise<{ preview: string } | null> =>
    invoke<{ preview: string } | null>('mods_publish_icon', {
      title: title ?? null,
      screenshot,
    }),
  /** Shares an installation with friends, by a link or with everyone. */
  modsPublish: (payload: {
    instanceId: string;
    form: ModsPublishForm;
    who: ModsOwnFileWho;
    picture: string | null;
    asNew: boolean;
  }): Promise<ModsPublished> => invoke<ModsPublished>('mods_publish', { payload }),
  /** The names and logos of some jars of an installation. */
  modsShareLooks: (instanceId: string, paths: string[]): Promise<ModsShareLook[]> =>
    invoke<ModsShareLook[]>('mods_share_looks', { instanceId, paths }),
  /** What the share form of a player's own file starts with. */
  modsOwnFileDraft: (instanceId: string, path: string): Promise<ModsOwnFileDraft> =>
    invoke<ModsOwnFileDraft>('mods_own_file_draft', { instanceId, path }),
  /** Shares a player's own file with friends, by a link or with everyone. */
  modsOwnFileShare: (payload: {
    instanceId: string;
    path: string;
    form: ModsOwnFileForm;
  }): Promise<ModsOwnFileShared> => invoke<ModsOwnFileShared>('mods_own_file_share', { payload }),
  /** Fenek's quick code for an installation; unchanged, the same code. */
  modsShare: (instanceId: string): Promise<ModsShare> =>
    invoke<ModsShare>('mods_share', { instanceId }),
  /** Where a friend's code leads. */
  modsShared: (code: string): Promise<ModsShare> => invoke<ModsShare>('mods_shared', { code }),
  /** Puts a player's own file a friend shared by code into an installation. */
  modsInstallShared: (payload: {
    instanceId: string;
    code: string;
    from: string;
  }): Promise<string> => invoke<string>('mods_install_shared', { payload }),
  /** The newest version of the pack an installation was made from. */
  modsPackNewest: (instanceId: string): Promise<ModsPackNewest> =>
    invoke<ModsPackNewest>('mods_pack_newest', { instanceId }),
  /** Gives an installation the code its pack was shared by; only that pack's code. */
  modsPackCode: (instanceId: string, code: string): Promise<ContentPack> =>
    invoke<ContentPack>('mods_pack_code', { instanceId, code }),
  /** The new version by the code to ask about at Play; `null` when there is none. */
  modsPackDue: (instanceId: string): Promise<ModsPackDue | null> =>
    invoke<ModsPackDue | null>('mods_pack_due', { instanceId }),
  /** What another version of an installation's pack changes. */
  modsPackChanges: (instanceId: string, version: string): Promise<ModsChanges> =>
    invoke<ModsChanges>('mods_pack_changes', { instanceId, version }),
  /** Keeps the answer at Play: the version played without, and "Update without asking". */
  modsPackAnswer: (payload: {
    instanceId: string;
    declined?: string | null;
    auto: boolean;
    unfollowed?: boolean;
  }): Promise<ContentPack> => invoke<ContentPack>('mods_pack_answer', { payload }),
  /** What sharing an installation again changes for friends; `null` when nothing. */
  /** What an update changes: for everyone (`listed`) or for the code's friends. */
  modsShareChanges: (instanceId: string, listed: boolean): Promise<ModsChanges | null> =>
    invoke<ModsChanges | null>('mods_share_changes', { instanceId, listed }),
  /** Who has the pack of the account's code ("Installed by"). */
  modsShareMembers: (code: string): Promise<ModsShareMembers> =>
    invoke<ModsShareMembers>('mods_share_members', { code }),
  /** Takes a friend off the code's list "Installed by". */
  modsShareMemberRemove: (code: string, account: string): Promise<void> =>
    invoke('mods_share_member_remove', { code, account }),
  /** Who changes a code's pack: its owner and co-authors. */
  modsShareAuthors: (code: string): Promise<ModsShareAuthors> =>
    invoke<ModsShareAuthors>('mods_share_authors', { code }),
  /** Makes a friend who installed the pack its co-author. */
  modsShareAuthorAdd: (code: string, account: string): Promise<ModsShareAuthorAdded> =>
    invoke<ModsShareAuthorAdded>('mods_share_author_add', { code, account }),
  /** Takes a co-author off the code's pack. */
  modsShareAuthorRemove: (code: string, account: string): Promise<void> =>
    invoke('mods_share_author_remove', { code, account }),
  /** The last versions of a code's pack, newest first. */
  modsShareHistory: (code: string): Promise<ModsShareHistory> =>
    invoke<ModsShareHistory>('mods_share_history', { code }),
  /** Brings an earlier version back for everyone as a new one. */
  modsShareRestore: (code: string, version: string, base: string): Promise<ModsShareRestored> =>
    invoke<ModsShareRestored>('mods_share_restore', { code, version, base }),
  /** What going from one version of a pack to another changes. */
  modsVersionsChanges: (before: string, after: string): Promise<ModsChanges> =>
    invoke<ModsChanges>('mods_versions_changes', { before, after }),
  /** The account's codes: its installations, for another computer. */
  /** The favourites; with `sync`, brought together with the account first. */
  modsFavs: (sync: boolean): Promise<FavsView> => invoke<FavsView>('mods_favs', { sync }),
  modsFavsChange: (ops: FavOp[]): Promise<FavsView> =>
    invoke<FavsView>('mods_favs_change', { ops }),
  modsFavCards: (projects: string[], instanceId: string | null): Promise<FavCards> =>
    invoke<FavCards>('mods_fav_cards', { projects, instanceId }),
  modsFavPlan: (instanceId: string, picks: FavPick[]): Promise<FavPlan> =>
    invoke<FavPlan>('mods_fav_plan', { payload: { instanceId, picks } }),
  /** Takes out what a finished folder's job in "Downloads" put in; how many came out. */
  modsFavUndo: (id: string, withoutCopy = false, requestId?: string): Promise<number> =>
    invoke<number>('mods_fav_undo', {
      request: mutation({ id, withoutCopy }, requestId),
    }),
  /** Shares a folder by a code, or changes whether its notes show. */
  modsFavShare: (folder: string, notes: boolean): Promise<FavsView> =>
    invoke<FavsView>('mods_fav_share', { folder, notes }),
  /** Takes a folder's code back. */
  modsFavUnshare: (code: string): Promise<FavsView> =>
    invoke<FavsView>('mods_fav_unshare', { code }),
  /** The folder a code leads to, as a friend sees it. */
  modsFavShared: (code: string): Promise<FavShared> =>
    invoke<FavShared>('mods_fav_shared', { code }),
  /**
   * The versions waited for that came out: with `fresh` the catalog is asked now; else as
   * last asked, less what the feed hid, and a due round answers on `favs://waits`.
   */
  modsFavWaits: (fresh: boolean): Promise<FavReady[]> =>
    invoke<FavReady[]>('mods_fav_waits', { fresh }),
  /** Hides versions that came out from the feed until newer ones come. */
  modsFavWaitsHide: (versions: string[]): Promise<void> =>
    invoke('mods_fav_waits_hide', { versions }),
  /** What a public Modrinth collection holds of the catalog, by its link. */
  modsFavCollection: (link: string): Promise<FavCollection> =>
    invoke<FavCollection>('mods_fav_collection', { link }),
  /** The best game versions and loaders for a new installation from a folder. */
  modsFavPairs: (projects: string[]): Promise<FavPairs> =>
    invoke<FavPairs>('mods_fav_pairs', { projects }),
  /** A new installation for a folder; its files come through the content queue. */
  modsCreateFavInstance: (
    payload: FavInstancePayload,
    requestId?: string,
  ): Promise<InstanceSummary> =>
    invoke<InstanceSummary>('mods_create_fav_instance', {
      request: mutation(payload, requestId),
    }),
  modsShares: (): Promise<ModsShare[]> => invoke<ModsShare[]>('mods_shares'),
  modsMine: (): Promise<Mine> => invoke<Mine>('mods_mine'),
  /** Takes a code back: it leads nowhere from then on. */
  modsUnshare: (code: string): Promise<void> => invoke('mods_unshare', { code }),
  /** Hides the player's own pack from the catalog, or shows it again; returns its status. */
  modsPackHidden: (project: string, hidden: boolean): Promise<ModsOwnPack['status']> =>
    invoke<ModsOwnPack['status']>('mods_pack_hidden', { project, hidden }),
  /** Reports a player's own pack to the catalog's owner. */
  modsReport: (project: string, reason: ModsReportReason, text: string): Promise<void> =>
    invoke('mods_report', { project, reason, text }),
  modsCancel: (instanceId: string): Promise<boolean> =>
    invoke<boolean>('mods_cancel', { instanceId }),
  modsContent: (instanceId: string): Promise<ContentView> =>
    invoke<ContentView>('mods_content', { instanceId }),
  /**
   * Mods, packs and shaders of every installation (the last played first)
   * whose title or file name has all the words, or that are catalog project
   * `project`; at most 100.
   */
  modsFindInstalled: (text: string, project: string | null): Promise<ModsInstalledMatch[]> =>
    invoke<ModsInstalledMatch[]>('mods_find_installed', { text, project }),
  /** What puts in or updates mod `modId` (a crash's `dependencyId`); null: nothing better. */
  modsFix: (instanceId: string, modId: string): Promise<ModsFix | null> =>
    invoke<ModsFix | null>('mods_fix', { instanceId, modId }),
  /** What the mods' jars say may stop the game now, as asked before Play. */
  modsCheck: (instanceId: string): Promise<ModsSetProblem[]> =>
    invoke<ModsSetProblem[]>('mods_check', { instanceId }),
  /** Files of the installation the catalog holds back as harmful. */
  modsHarmful: (instanceId: string): Promise<string[]> =>
    invoke<string[]>('mods_harmful', { instanceId }),
  modsIdentify: (instanceId: string): Promise<ContentIdentified[]> =>
    invoke<ContentIdentified[]>('mods_identify', { instanceId }),
  /** What the mods' jars say: problems of the set, and the versions of the player's own. */
  modsFolderCheck: (instanceId: string): Promise<ModsFolderCheck | null> =>
    invoke<ModsFolderCheck | null>('mods_folder_check', { instanceId }),
  modsUpdates: (instanceId: string): Promise<ContentUpdate[]> =>
    invoke<ContentUpdate[]>('mods_updates', { instanceId }),
  /** Pins a file so that updates leave it as it is, or unpins it. */
  modsPin: (
    instanceId: string,
    path: string,
    pinned: boolean,
    requestId?: string,
  ): Promise<boolean> =>
    invoke<boolean>('mods_pin', { request: mutation({ instanceId, path, pinned }, requestId) }),
  /** Pins or unpins multiple files in one lock pass. */
  modsPinMany: (
    instanceId: string,
    paths: string[],
    pinned: boolean,
    requestId?: string,
  ): Promise<number> =>
    invoke<number>('mods_pin_many', {
      request: mutation({ instanceId, paths, pinned }, requestId),
    }),
  modsSetEnabled: (
    instanceId: string,
    path: string,
    enabled: boolean,
    requestId?: string,
  ): Promise<void> =>
    invoke('mods_set_enabled', { request: mutation({ instanceId, path, enabled }, requestId) }),
  /** Turns multiple files on or off in one validated batch. */
  modsSetEnabledMany: (
    instanceId: string,
    paths: string[],
    enabled: boolean,
    requestId?: string,
  ): Promise<number> =>
    invoke<number>('mods_set_enabled_many', {
      request: mutation({ instanceId, paths, enabled }, requestId),
    }),
  // "Find the culprit"; `bisect_changed` carries { instanceId, status }.
  bisectStatus: (instanceId: string): Promise<BisectStatus> =>
    invoke<BisectStatus>('bisect_status', { instanceId }),
  /** With `world`, a search in a copy of that world folder. */
  bisectOffer: (instanceId: string, runId: string, world?: string): Promise<BisectOffer | null> =>
    invoke<BisectOffer | null>('bisect_offer', { instanceId, runId, world: world ?? null }),
  /** Follows every installation's search; returns the unsubscribe. */
  onBisectChanged: (handler: (event: BisectChangedEvent) => void): (() => void) =>
    listenTo('bisect_changed', handler),
  bisectStart: (
    instanceId: string,
    runId: string,
    world?: string,
    requestId?: string,
  ): Promise<BisectStatus> =>
    invoke<BisectStatus>('bisect_start', {
      request: mutation(
        world === undefined ? { instanceId, runId } : { instanceId, runId, world },
        requestId,
      ),
    }),
  bisectResume: (instanceId: string, requestId?: string): Promise<BisectStatus> =>
    invoke<BisectStatus>('bisect_resume', { request: mutation({ instanceId }, requestId) }),
  bisectPutBack: (instanceId: string, requestId?: string): Promise<BisectStatus> =>
    invoke<BisectStatus>('bisect_put_back', { request: mutation({ instanceId }, requestId) }),
  bisectStop: (instanceId: string, requestId?: string): Promise<boolean> =>
    invoke<boolean>('bisect_stop', { request: mutation({ instanceId }, requestId) }),
  bisectAnswer: (instanceId: string, opened: boolean, requestId?: string): Promise<boolean> =>
    invoke<boolean>('bisect_answer', { request: mutation({ instanceId, opened }, requestId) }),
  bisectDismiss: (instanceId: string, requestId?: string): Promise<BisectStatus> =>
    invoke<BisectStatus>('bisect_dismiss', { request: mutation({ instanceId }, requestId) }),
  modsNeededBy: (instanceId: string, path: string): Promise<ModsNeededBy> =>
    invoke<ModsNeededBy>('mods_needed_by', { instanceId, path }),
  /** Group dependency check for multiple files about to be disabled or removed. */
  modsNeededByMany: (instanceId: string, paths: string[]): Promise<ModsNeededBy> =>
    invoke<ModsNeededBy>('mods_needed_by_many', { instanceId, paths }),
  /** What a mod needs and what needs it, read from the jars. */
  modsLinks: (instanceId: string, path: string): Promise<ModsLinks> =>
    invoke<ModsLinks>('mods_links', { instanceId, path }),
  /** Deletes a file, after copying the worlds unless `withoutCopy`. */
  modsRemove: (
    instanceId: string,
    path: string,
    withoutCopy = false,
    requestId?: string,
  ): Promise<void> =>
    invoke('mods_remove', { request: mutation({ instanceId, path, withoutCopy }, requestId) }),
  /** Deletes multiple files with a single world snapshot unless `withoutCopy`. */
  modsRemoveMany: (
    instanceId: string,
    paths: string[],
    withoutCopy = false,
    requestId?: string,
  ): Promise<number> =>
    invoke<number>('mods_remove_many', {
      request: mutation({ instanceId, paths, withoutCopy }, requestId),
    }),
  /** Opens an https link in the system browser; ask the player first. */
  modsOpenLink: (url: string): Promise<void> => invoke('mods_open_link', { url }),
  // The start page feed. These reject with a FeedProblem string;
  // `feedProblem` reads it.
  /** `refresh` asks the service again even when it answered a moment ago. */
  /** `early`: the copy on disk at once when there is one (`FeedView.early`). */
  feedGet: (refresh = false, early = false): Promise<FeedView> =>
    invoke<FeedView>('feed_get', { refresh, early }),
  /** The server ads of a place showing now. */
  feedServerAds: (place: AdPlace, refresh = false): Promise<ServerAdsView> =>
    invoke<ServerAdsView>('feed_server_ads', { place, refresh }),
  /** Counts a view or a press in an ad's tile for the statistics, and where. */
  feedServerAdEvent: (ad: string, event: AdEvent, spot: AdSpot | null = null): Promise<void> =>
    invoke('feed_server_ad_event', { ad, event, spot }),
  // The server catalog; these reject with a FeedProblem string too.
  /** A page of the catalog; the first holds the fitting ads while the feed is on. */
  monitorPage: (query: MonitorQuery, refresh = false): Promise<MonitorPage> =>
    invoke<MonitorPage>('monitor_page', { query, refresh }),
  /** A row of the catalog in sight, counted for its owners' statistics. */
  monitorServerShown: (id: string): Promise<void> => invoke('monitor_server_shown', { id }),
  /** The menu, each category with how many servers it holds. */
  monitorCategories: (refresh = false): Promise<MonitorCategory[]> =>
    invoke<MonitorCategory[]>('monitor_categories', { refresh }),
  /** One server opened in full: its text, a day of players and its place. */
  monitorServer: (id: string): Promise<MonitorDetails> =>
    invoke<MonitorDetails>('monitor_server', { id }),
  /**
   * The installation of a catalog server's build `n`, brought to the build's version
   * `accept` is the version the player agreed to. Long while it installs:
   * progress comes as `mods://progress`.
   */
  /** What each build of a catalog server downloads now. */
  monitorBuildFacts: (id: string): Promise<MonitorBuildFacts[]> =>
    invoke<MonitorBuildFacts[]>('monitor_build_facts', { id }),
  monitorBuildInstance: (
    id: string,
    n: number,
    accept?: string,
    /** Where the Play began, for the server's owners: `catalog`, `shortcut`, `friend` or a link's word. */
    from = 'catalog',
  ): Promise<MonitorBuildInstance> =>
    invoke<MonitorBuildInstance>('monitor_build_instance', { id, n, accept: accept ?? null, from }),
  /** A step of a join its owners count: "Join right away from now on" given, or the countdown cancelled. */
  monitorBuildStep: (id: string, step: 'trusted' | 'cancelled'): Promise<void> =>
    invoke('monitor_build_step', { id, step }),
  /** A desktop shortcut that plays server `id` with build `n`: its file name. */
  monitorBuildShortcut: (id: string, n: number): Promise<string> =>
    invoke<string>('monitor_build_shortcut', { id, n }),
  /** A shortcut that starts the installation's game, on the desktop or in the
   * Start or applications menu: its file name. */
  instanceShortcut: (instanceId: string, place: 'desktop' | 'menu'): Promise<string> =>
    invoke<string>('instance_shortcut', { instanceId, place }),
  // What players write to the catalog; these reject with a MonitorProblem word,
  // which `monitorProblem` reads.
  monitorCheck: (address: string): Promise<MonitorCheck> =>
    invoke<MonitorCheck>('monitor_check', { address }),
  monitorClaim: (address: string): Promise<MonitorClaim> =>
    invoke<MonitorClaim>('monitor_claim', { address }),
  monitorVerify: (id: string, method: 'motd' | 'dns'): Promise<MonitorClaim> =>
    invoke<MonitorClaim>('monitor_verify', { id, method }),
  monitorSubmit: (claim: string, form: MonitorForm): Promise<{ id: string; claimed: boolean }> =>
    invoke<{ id: string; claimed: boolean }>('monitor_submit', { claim, form }),
  monitorMine: (): Promise<MyServers> => invoke<MyServers>('monitor_mine'),
  monitorEdit: (id: string, form: MonitorForm): Promise<{ waiting: string[] }> =>
    invoke<{ waiting: string[] }>('monitor_edit', { id, form }),
  /** Opens a file dialog; null when the player closed it. */
  monitorBannerPick: (id: string, title?: string): Promise<{ waiting: string[] } | null> =>
    invoke<{ waiting: string[] } | null>('monitor_banner_pick', { id, title }),
  monitorBannerRemove: (id: string): Promise<{ waiting: string[] }> =>
    invoke<{ waiting: string[] }>('monitor_banner_remove', { id }),
  /** Saves the QR code's picture (PNG base64 without the prefix); null when closed. */
  monitorSaveQr: (data: string, title?: string, share = false): Promise<string | null> =>
    invoke<string | null>('monitor_save_qr', { data, title, share }),
  /** The server's builds and their rules, the whole set. */
  monitorBuildsSave: (
    id: string,
    builds: BuildForm[],
    join: JoinRules,
  ): Promise<{ waiting: string[] }> =>
    invoke<{ waiting: string[] }>('monitor_builds_save', { id, builds, join }),
  /** Opens a file dialog; null when the player closed it. */
  monitorBuildPicturePick: (
    id: string,
    n: number,
    title?: string,
  ): Promise<{ waiting: string[] } | null> =>
    invoke<{ waiting: string[] } | null>('monitor_build_picture_pick', { id, n, title }),
  monitorBuildPictureRemove: (id: string, n: number): Promise<{ waiting: string[] }> =>
    invoke<{ waiting: string[] }>('monitor_build_picture_remove', { id, n }),
  monitorRemove: (id: string): Promise<void> => invoke('monitor_remove', { id }),
  /** A new Fenek Link key for the server, shown this once. */
  monitorLinkKey: (id: string): Promise<string> => invoke<string>('monitor_link_key', { id }),
  /** Takes the server's Fenek Link key away, with its list. */
  monitorLinkKeyDrop: (id: string): Promise<void> => invoke('monitor_link_key_drop', { id }),
  /** Saves the Fenek Link server mod; null when the dialog was closed. */
  monitorLinkModSave: (title?: string, share = false): Promise<string | null> =>
    invoke<string | null>('monitor_link_mod_save', { title, share }),
  /** One of a server's mods the catalog lacks, shared by link as the owner's own;
   * null when the dialog was closed. */
  monitorLinkModUpload: (
    title: string,
    game: string,
    loader: string,
  ): Promise<ModsOwnFileShared | null> =>
    invoke<ModsOwnFileShared | null>('monitor_link_mod_upload', { title, game, loader }),
  monitorSetAlerts: (id: string, webhook: string): Promise<ServerAlerts> =>
    invoke<ServerAlerts>('monitor_set_alerts', { id, webhook }),
  monitorDeleteAlerts: (id: string): Promise<ServerAlerts> =>
    invoke<ServerAlerts>('monitor_delete_alerts', { id }),
  monitorTestAlerts: (id: string): Promise<void> => invoke('monitor_test_alerts', { id }),
  monitorVote: (id: string): Promise<{ votes: number }> =>
    invoke<{ votes: number }>('monitor_vote', { id }),
  /** A whole note; `original` asks for the source text instead of a translation. */
  feedNote: (id: string, original = false): Promise<NoteView> =>
    invoke<NoteView>('feed_note', { id, original }),
  /** Plays a video (`yt`) or stream (`twitch`) where the settings say. */
  feedPlay: (kind: 'yt' | 'twitch', id: string, title?: string): Promise<void> =>
    invoke('feed_play', { kind, id, title }),
  /** Opens a link of the feed in the browser (only addresses the core allows). */
  feedOpenLink: (url: string): Promise<void> => invoke('feed_open_link', { url }),
  /** Opens a link of our card or article `id`: any public https site, in the browser. */
  feedOpenOurLink: (id: string, url: string): Promise<void> =>
    invoke('feed_open_our_link', { id, url }),
  feedChannels: (): Promise<OwnChannel[]> => invoke<OwnChannel[]>('feed_channels'),
  /** Looks a channel up by its link, @handle or id and adds it; the list after. */
  feedAddChannel: (input: string): Promise<OwnChannel[]> =>
    invoke<OwnChannel[]>('feed_add_channel', { input }),
  feedRemoveChannel: (channelId: string): Promise<OwnChannel[]> =>
    invoke<OwnChannel[]>('feed_remove_channel', { channelId }),
  feedOwnVideos: (): Promise<FeedVideo[]> => invoke<FeedVideo[]>('feed_own_videos'),
  feedStreamers: (): Promise<OwnStreamer[]> => invoke<OwnStreamer[]>('feed_streamers'),
  /** Looks a Twitch channel up by its link or name and adds it; the list after. */
  feedAddStreamer: (input: string): Promise<OwnStreamer[]> =>
    invoke<OwnStreamer[]>('feed_add_streamer', { input }),
  feedRemoveStreamer: (login: string): Promise<OwnStreamer[]> =>
    invoke<OwnStreamer[]>('feed_remove_streamer', { login }),
  /** The live streams of the player's own Twitch channels. */
  feedOwnStreams: (): Promise<FeedStream[]> => invoke<FeedStream[]>('feed_own_streams'),
  /** The channels the player hid from the feed and the ones they put first. */
  feedMarks: (): Promise<FeedMarks> => invoke<FeedMarks>('feed_marks'),
  /** The update cards of the player's installations; fresh ones come as `onFeedModUpdates`. */
  feedModUpdates: (): Promise<FeedUpdatesCard[]> => invoke<FeedUpdatesCard[]>('feed_mod_updates'),
  /** Worlds played lately without a recent backup, the one to show first first. */
  feedWorldBackups: (): Promise<WorldReminder[]> => invoke<WorldReminder[]>('feed_world_backups'),
  feedOutages: (refresh = false): Promise<Outage[]> =>
    invoke<Outage[]>('feed_outages', { refresh }),
  feedReminders: (): Promise<string[]> => invoke<string[]>('feed_reminders'),
  feedWeek: (): Promise<WeekSummary | null> => invoke<WeekSummary | null>('feed_week'),
  feedRemind: (id: string, on: boolean): Promise<string[]> =>
    invoke<string[]>('feed_remind', { id, on }),
  /** Hides an installation's update card: the versions offered now, or for good. */
  feedHideModUpdates: (
    payload: { instanceId: string; scope: 'versions' | 'instance' },
    requestId?: string,
  ): Promise<void> => invoke('feed_hide_mod_updates', { request: mutation(payload, requestId) }),
  /** Keeps the files an update is about to replace and copies the worlds first, unless
   * `withoutCopy`: for "Put back as it was". */
  modsKeepOld: (
    payload: { instanceId: string; paths: string[]; withoutCopy?: boolean },
    requestId?: string,
  ): Promise<void> => invoke('mods_keep_old', { request: mutation(payload, requestId) }),
  /** Since when the files before an update are kept (seconds) while the game has not run
   * well since, or null. */
  modsKeptAt: (instanceId: string): Promise<number | null> =>
    invoke<number | null>('mods_kept_at', { instanceId }),
  /** The point "Put back as it was" goes back to while it is offered, or null. */
  modsRestorePoint: (instanceId: string): Promise<ModsRestorePoint | null> =>
    invoke<ModsRestorePoint | null>('mods_restore_point', { instanceId }),
  /** "Put back as it was": the mods as before the change and, with `worlds`, the worlds. */
  modsRestoreOld: (instanceId: string, worlds = false, requestId?: string): Promise<ModsUndone> =>
    invoke<ModsUndone>('mods_restore_old', {
      request: mutation({ instanceId, worlds }, requestId),
    }),
  /** Puts a channel on a list, taking it off the other, or (null) off both; the marks after. */
  feedMark: (channel: ChannelMark, list: MarkList | null): Promise<FeedMarks> =>
    invoke<FeedMarks>('feed_mark', { ...channel, list }),
  /** The newest videos and live streams of the favourite channels. */
  feedFavorites: (): Promise<FavoriteFeed> => invoke<FavoriteFeed>('feed_favorites'),
  /** The videos the player opened from the feed lately, oldest first. */
  feedWatched: (): Promise<string[]> => invoke<string[]>('feed_watched'),
  /**
   * A page of the endless list: one part or all (`null`), or the Shorts alone,
   * after the cursor `before`.
   */
  feedPage: (
    filter: FeedBlock | null,
    before: string | null,
    shortsOnly = false,
  ): Promise<FeedPage> => invoke<FeedPage>('feed_page', { filter, shortsOnly, before }),
  // Worlds with friends. Failures are LauncherErrors; `worldsProblemOf`
  // reads the service's problem from one.
  worldsState: (): Promise<WorldsState> => invoke<WorldsState>('worlds_state'),
  /** The relays' pings and the guest's route; `again` measures the relays anew. */
  worldsConnection: (again: boolean): Promise<WorldsConnection> =>
    invoke<WorldsConnection>('worlds_connection', { again }),
  /**
   * Versions a world can be made for, newest first; snapshots and the versions
   * of our own list too when asked.
   */
  worldsVersions: (snapshots = false, special = false): Promise<WorldsVersionChoice[]> =>
    invoke<WorldsVersionChoice[]>('worlds_versions', { snapshots, special }),
  worldsLocal: (): Promise<LocalWorld[]> => invoke<LocalWorld[]>('worlds_local'),
  worldsRooms: (): Promise<WorldsRoom[]> => invoke<WorldsRoom[]>('worlds_rooms'),
  worldsRoom: (room: string): Promise<WorldsRoomPage> =>
    invoke<WorldsRoomPage>('worlds_room', { room }),
  /** What happened lately in the account's rooms (last 30 days), or in one of them;
   * the game's advancements are named in `language` where the core can. */
  worldsActivity: (room?: string, language?: string): Promise<WorldsActivity[]> =>
    invoke<WorldsActivity[]>('worlds_activity', {
      room: room ?? null,
      language: language ?? null,
    }),
  /** A world on this computer and its room; null while it waits for mods the catalog
   * looks for (`waiting` of the state). */
  worldsCreate: (payload: WorldsCreatePayload): Promise<WorldsRoom | null> =>
    invoke<WorldsRoom | null>('worlds_create', { payload }),
  /** Installations a world with mods can be made from. */
  worldsModSources: (): Promise<WorldsModSources> => invoke<WorldsModSources>('worlds_mod_sources'),
  /** The rooms whose world opening is told in a notification. */
  worldsWatched: (): Promise<string[]> => invoke<string[]>('worlds_watched'),
  /** Tells, or stops telling, when a room's world opens; the rooms watched after. */
  worldsWatch: (room: string, on: boolean): Promise<string[]> =>
    invoke<string[]>('worlds_watch', { room, on }),
  worldsAcceptEula: (world: string): Promise<LocalWorld> =>
    invoke<LocalWorld>('worlds_accept_eula', { world }),
  worldsModerate: (
    room: string,
    account: string,
    action: 'remove' | 'ban' | 'unban',
  ): Promise<void> => invoke('worlds_moderate', { room, account, action }),
  worldsLeaveRoom: (room: string): Promise<void> => invoke('worlds_leave_room', { room }),
  /** Renames or describes a room, if `revision` is still the current one. */
  worldsUpdateRoom: (
    room: string,
    revision: number,
    name: string,
    description: string,
  ): Promise<WorldsRoom> =>
    invoke<WorldsRoom>('worlds_update_room', { room, revision, name, description }),
  /** Sets a room's picture, or with null lets the launcher choose it (its managers). */
  worldsSetIcon: (
    room: string,
    revision: number,
    icon: WorldsRoomIcon | null,
  ): Promise<WorldsRoom> => invoke<WorldsRoom>('worlds_set_icon', { room, revision, icon }),
  /** Deletes a room for everyone, with its world and backups on this computer. */
  /** Deletes a room for everyone; its world here is first kept as a ZIP in the deleted worlds' folder. */
  worldsDeleteRoom: (room: string): Promise<WorldsDeletedRoom> =>
    invoke<WorldsDeletedRoom>('worlds_delete_room', { room }),
  /** Difficulty, game mode, PvP and players of a world kept here; from its next opening. */
  worldsChangeSettings: (world: string, change: WorldsSettingsChange): Promise<LocalWorld> =>
    invoke<LocalWorld>('worlds_change_settings', { world, change }),
  /** Who of the room may use commands in a world kept here; applies at once. */
  worldsSetCommands: (world: string, commands: WorldsCommands): Promise<LocalWorld> =>
    invoke<LocalWorld>('worlds_set_commands', { world, commands }),
  /** The console of the world hosted here for `room`, after line `after`; null when not. */
  worldsConsole: (room: string, after: number): Promise<WorldsConsoleLines | null> =>
    invoke<WorldsConsoleLines | null>('worlds_console', { room, after }),
  worldsConsoleSend: (room: string, command: string): Promise<void> =>
    invoke('worlds_console_send', { room, command }),
  /** Shows a world kept here in the file manager. */
  worldsOpenFolder: async (world: string): Promise<void> => {
    const fallback = await invoke<FolderFallback | null | undefined>('worlds_open_folder', {
      world,
    });
    if (fallback != null) showFolderFallback(fallback);
  },
  /** Opens the folder of the deleted rooms' worlds. */
  worldsOpenDeleted: (): Promise<void> => invoke('worlds_open_deleted'),
  worldsInvite: (room: string, hours: number, uses: number): Promise<WorldsNewInvite> =>
    invoke<WorldsNewInvite>('worlds_invite', { room, hours, uses }),
  worldsPreview: (code: string): Promise<WorldsPreview> =>
    invoke<WorldsPreview>('worlds_preview', { code }),
  worldsRedeem: (code: string): Promise<WorldsRoom> =>
    invoke<WorldsRoom>('worlds_redeem', { code }),
  /** Resolves once friends can join; stages come in `onWorldsState`. */
  worldsHost: (room: string): Promise<void> => invoke('worlds_host', { room }),
  worldsStopHosting: (): Promise<void> => invoke('worlds_stop_hosting'),
  /** Opens the world the game plays for the room's members; the room's ID. */
  worldsSoloOpen: (manualMods?: boolean): Promise<string> =>
    invoke('worlds_solo_open', manualMods === true ? { manualMods: true } : undefined),
  worldsSoloClose: (): Promise<void> => invoke('worlds_solo_close'),
  /** Offers hosting custody of a stopped world room to another active member. */
  worldsHandoffStart: (room: string, targetAccount: string): Promise<WorldsHandoffSummary> =>
    invoke<WorldsHandoffSummary>('worlds_handoff_start', { room, targetAccount }),
  /** Accepts an offered host handoff, transfers and verifies the world, and takes ownership. */
  worldsHandoffAccept: (room: string, handoff: string): Promise<LocalWorld> =>
    invoke<LocalWorld>('worlds_handoff_accept', { room, handoff }),
  /** Cancels an active host handoff (either side). */
  worldsHandoffCancel: (room: string, handoff: string): Promise<void> =>
    invoke('worlds_handoff_cancel', { room, handoff }),
  /** Current local host handoff progress, if any. */
  worldsHandoffState: (): Promise<WorldsHandoffStatus | null> =>
    invoke<WorldsHandoffStatus | null>('worlds_handoff_state'),
  /** The tab the phone's game screen asked for when it brought the launcher back. */
  phoneWantedScreen: (): Promise<PhoneScreen | null> => invoke('phone_wanted_screen'),
  /** Back to the phone's game screen while its game runs; false when there is none. */
  phoneBackToGame: (): Promise<boolean> => invoke('phone_back_to_game'),
  /** The computer's sign-in code the phone was opened with, once. */
  phoneLinkCode: (): Promise<string | null> => invoke('phone_link_code'),
  /** A computer's QR code for an installation this phone was opened with: what
   * follows `#` in its link, asked once; null on a computer and when there was none. */
  phoneTakeLink: (): Promise<string | null> => invoke('phone_take_link'),
  worldsJoin: (room: string): Promise<void> => invoke('worlds_join', { room }),
  /** Wakes a sleeping world kept open, waits until it opens, then joins. */
  worldsWakeJoin: (room: string): Promise<void> => invoke('worlds_wake_join', { room }),
  worldsWakeCancel: (): Promise<void> => invoke('worlds_wake_cancel'),
  worldsDisconnect: (): Promise<void> => invoke('worlds_disconnect'),
  worldsCancel: (): Promise<void> => invoke('worlds_cancel'),
  /**
   * The installation the room plays, made on first use. A guest of a world
   * with mods is asked first; `accept` is the room pack they agreed to.
   */
  worldsInstance: (room: string, accept?: string): Promise<WorldsInstance> =>
    invoke<WorldsInstance>('worlds_instance', { room, accept: accept ?? null }),
  /**
   * Whether the tray asked for the update dialog or the quit question (`hosting`: a world
   * open to friends goes with Quit), taken once: a window the tray made anew takes it as
   * its page starts.
   */
  trayAsked: (what: 'update' | 'quit'): Promise<{ hosting: boolean } | null> =>
    invoke<{ hosting: boolean } | null>('tray_asked', { what }),
  /** What the last click on a system notification opens, taken once. */
  notificationClicked: (): Promise<NotificationTarget | null> =>
    invoke<NotificationTarget | null>('notification_clicked'),
  /** Everything the room plays is on this computer already: Download ahead is done. */
  worldsPrepared: (room: string): Promise<boolean> => invoke<boolean>('worlds_prepared', { room }),
  /** Starts the game into the room as the launcher account's nick. */
  /** Asks about the installation's risky mods as Play does; false when the player stopped. */
  modsSafeToStart: (instanceId: string): Promise<boolean> => safeToStart(instanceId),
  worldsPlay: (room: string, requestId?: string, instanceId?: string): Promise<RunSummary> =>
    invoke<RunSummary>('worlds_play', {
      request: mutation(instanceId === undefined ? { room } : { room, instanceId }, requestId),
    }),
  /** The account's computers for worlds, this one first. */
  worldsDevices: (): Promise<WorldsDevice[]> => invoke<WorldsDevice[]>('worlds_devices'),
  /** Signs another computer out of worlds; the worlds it hosts close. */
  worldsRevokeDevice: (device: string): Promise<void> => invoke('worlds_revoke_device', { device }),
  /** Installations whose single-player worlds can be imported (W9). */
  worldsImportable: (): Promise<WorldsImportable[]> =>
    invoke<WorldsImportable[]>('worlds_importable'),
  /** A save seen from above as a PNG data URL; null when it shows too little. */
  worldsMap: (of: WorldsMapOf): Promise<string | null> =>
    invoke<string | null>('worlds_map', { of }),
  /** A new world from a copy of a single-player world, and its room; null while it waits,
   * as a created one. */
  worldsImport: (payload: WorldsImportPayload): Promise<WorldsRoom | null> =>
    invoke<WorldsRoom | null>('worlds_import', { payload }),
  /** Calls off a world waiting for its mods, or puts away one that was not made. */
  /** Sends the mods nobody has to friends with the world: a waiting one, or the running game's. */
  worldsPassMods: (id: string | null): Promise<void> => invoke('worlds_pass_mods', { id }),
  worldsWaitingDrop: (id: string): Promise<void> => invoke('worlds_waiting_drop', { id }),
  /** The mods of a world on this computer, by name, for its room page. */
  worldsWorldMods: (world: string): Promise<WorldsWorldMod[]> =>
    invoke<WorldsWorldMod[]>('worlds_world_mods', { world }),
  /** A world's backups, newest first. */
  worldsBackups: (world: string): Promise<BackupInfo[]> =>
    invoke<BackupInfo[]>('worlds_backups', { world }),
  worldsBackUp: (world: string): Promise<BackupInfo> =>
    invoke<BackupInfo>('worlds_back_up', { world }),
  /** Puts a backup in place of the stopped world; it is backed up first. */
  worldsRestore: (world: string, backup: string): Promise<void> =>
    invoke('worlds_restore', { world, backup }),
  /** Turns a stopped world's server-only mod off on its server, or on again. */
  worldsServerMod: (world: string, name: string, on: boolean): Promise<void> =>
    invoke('worlds_server_mod', { world, name, on }),
  /** What updating a world's mods from an installation would change (W12). */
  worldsUpdatePreview: (world: string, instanceId: string): Promise<WorldsUpdatePreview> =>
    invoke<WorldsUpdatePreview>('worlds_update_preview', { world, instanceId }),
  /**
   * Updates a stopped world's mods: backed up, tried on a copy, kept with the
   * way back. `choices` answers each changed setting by its path.
   */
  worldsUpdate: (payload: {
    room: string;
    world: string;
    instanceId: string;
    fingerprint: string;
    choices: Record<string, WorldsKeep>;
  }): Promise<void> => invoke('worlds_update', { payload }),
  /** Saves the stopped world as a zip where the player chooses. */
  /** What the server pack window shows. */
  serverPackPreview: (source: ServerPackSource): Promise<ServerPackPreview> =>
    invoke<ServerPackPreview>('server_pack_preview', { source }),
  /** Makes a server pack where the player chooses, or again where the last one went. */
  serverPackExport: (
    request: ServerPackRequest,
    folder: boolean,
    again: string | null,
    title?: string,
  ): Promise<ServerPackResult> =>
    invoke<ServerPackResult>('server_pack_export', {
      payload: { request, folder, again, title: title ?? null },
    }),
  /** Stops the server pack being made. */
  serverPackCancel: (): Promise<void> => invoke('server_pack_cancel'),
  worldsExport: (world: string, title?: string, share = false): Promise<ExportResult> =>
    invoke<ExportResult>('worlds_export', { world, title: title ?? null, share }),
  /** The interface has shown: a new version's start can count as good. */
  interfaceReady: (): Promise<void> => invoke('interface_ready'),
  /** macOS: where the launcher runs from when it should be in «Applications». */
  appPlace: (): Promise<AppPlace | null> => invoke<AppPlace | null>('app_place'),
  /** macOS: moves the launcher into «Applications»; on 'opening' it quits. */
  moveToApplications: (): Promise<MovedToApplications> =>
    invoke<MovedToApplications>('move_to_applications'),
  /** macOS: opens Apple Terminal so an Apple silicon player can install Rosetta 2. */
  installRosetta: (): Promise<void> => invoke('install_rosetta'),
  openSoftwareUpdate: (): Promise<boolean> => invoke('open_software_update'),
  safariVersion: (): Promise<string | null> => invoke('safari_version'),
  /** Linux AppImage: 'ask' when the application menu entry should be offered. */
  appMenu: (): Promise<AppMenuOffer | null> => invoke<AppMenuOffer | null>('app_menu'),
  /** The website link the launcher was opened with, once; null when none waits. */
  siteLinkTake: (): Promise<CoreSiteLink | null> => invoke<CoreSiteLink | null>('site_link_take'),
  /** The game's menu asked for "Invite friends" just now; once. */
  gameInviteTake: (): Promise<boolean> => invoke<boolean>('game_invite_take'),
  /** The screenshot the game's [To a friend] asked the friends window for, once. */
  gameShotTake: (): Promise<GameShot | null> => invoke<GameShot | null>('game_shot_take'),
  /** Linux AppImage: puts the launcher into the application menu. */
  addToAppMenu: (): Promise<AddedToAppMenu> => invoke<AddedToAppMenu>('add_to_app_menu'),
  /** Linux AppImage: this AppImage is not offered the menu entry again. */
  declineAppMenu: (): Promise<void> => invoke('decline_app_menu'),
  /** Steam on this computer and our tiles. */
  steamState: (): Promise<SteamState> => invoke<SteamState>('steam_state'),
  /** What removing the launcher from this computer would erase. */
  leavePreview: (): Promise<LeavePreview> => invoke<LeavePreview>('leave_preview'),
  /** Removes the launcher's things from this computer; its folders go once it quits. */
  leaveComputer: (): Promise<LeaveDone> => invoke<LeaveDone>('leave_computer'),
  leaveQuit: (): Promise<null> => invoke<null>('leave_quit'),
  /** Adds an installation (null: the launcher) to Steam; `close` lets Steam be closed. */
  steamAdd: (
    instanceId: string | null,
    covers: SteamCoversPayload | null,
    close: boolean,
  ): Promise<SteamOutcome> => invoke<SteamOutcome>('steam_add', { instanceId, covers, close }),
  /** Takes an installation's (null: the launcher's) tile out of Steam. */
  steamRemove: (instanceId: string | null, close: boolean): Promise<SteamOutcome> =>
    invoke<SteamOutcome>('steam_remove', { instanceId, close }),
  /** Points the tiles at this launcher after its AppImage moved. */
  steamFix: (close: boolean): Promise<SteamOutcome> => invoke<SteamOutcome>('steam_fix', { close }),
  /** Whether to offer the launcher's own tile once (SteamOS); `decline` stops the offer. */
  steamOffer: (decline: boolean): Promise<boolean> => invoke<boolean>('steam_offer', { decline }),
  /** Works out what is earned now; null before a data folder is chosen. */
  achievementsCheck: (language: string): Promise<AchievementsCheck | null> =>
    invoke<AchievementsCheck | null>('achievements_check', { language }),
  /** The achievements screen in the launcher's language. */
  achievementsView: (language: string): Promise<AchievementsView | null> =>
    invoke<AchievementsView | null>('achievements_view', { language }),
  /** The player opened the achievements: what was new is seen. */
  /** An achievement's drawing the signed book brought, as a `data:` URL. */
  achievementsPicture: (id: string, moving: boolean): Promise<string | null> =>
    invoke<string | null>('achievements_picture', { id, moving }),
  achievementsSeen: (): Promise<null> => invoke<null>('achievements_seen'),
  /** Shows up to three of the account's achievements to its friends by the nick; rejects with a
   * FriendsProblem string. */
  achievementsShow: (ids: string[]): Promise<null> => invoke<null>('achievements_show', { ids }),
  /** A single-player world's advancements; null before 1.12 or before install. */
  worldAdvancements: (
    instanceId: string,
    world: string,
    language: string,
  ): Promise<WorldAdvancements | null> =>
    invoke<WorldAdvancements | null>('world_advancements', { instanceId, world, language }),
  /** A single-player world's FTB Quests; null without a quest book or before install. */
  worldQuests: (
    instanceId: string,
    world: string,
    language: string,
    chosen?: string,
  ): Promise<WorldQuests | null> =>
    invoke<WorldQuests | null>('world_quests', {
      instanceId,
      world,
      language,
      chosen: chosen ?? null,
    }),
  /** The FTB Quests of a room's world kept on this computer, for each of `nicks` and the
   * book for `chosen`; null when this computer does not keep it or it has no book. */
  worldsRoomQuests: (
    of: QuestsOf,
    nicks: string[],
    chosen: string,
    language: string,
  ): Promise<SharedQuests | null> =>
    invoke<SharedQuests | null>('worlds_room_quests', { of, nicks, chosen, language }),
  /** A room's FTB Quests as its host last sent them, for a member without the world. */
  worldsRoomQuestsKept: (
    room: string,
    members: string[],
    chosen: string,
    minecraft: string,
    language: string,
  ): Promise<SharedQuests | null> =>
    invoke<SharedQuests | null>('worlds_room_quests_kept', {
      room,
      members,
      chosen,
      minecraft,
      language,
    }),
  /** The owner shows a room's FTB Quests to its members or keeps them to the host. */
  worldsShareQuests: (room: string, shared: boolean): Promise<void> =>
    invoke('worlds_share_quests', { room, shared }),
  /** Moves a world's advancements from another nick of this launcher, after a backup. */
  worldAdvancementsMove: (
    instanceId: string,
    world: string,
    from: string,
    requestId?: string,
  ): Promise<void> =>
    invoke('world_advancements_move', {
      request: mutation({ instanceId, world, from }, requestId),
    }),
  /** Debug builds only; release builds have no handler for this command. */
  startLifecycleTest: (scenario: LifecycleScenario, requestId?: string): Promise<RunSummary> =>
    invoke<RunSummary>('start_lifecycle_test', { request: mutation(scenario, requestId) }),
  /** Debug builds only. */
  stopLifecycleTest: (runId: string): Promise<boolean> =>
    invoke<boolean>('stop_lifecycle_test', { runId }),
};

/** Commands whose failures are not noted again (they are the noting). */
const UNNOTED = new Set(['note_shown_error', 'report_frontend_error', 'window_alive']);

/**
 * Commands the main window's first screen is drawn without: the rail's extras, offers and
 * links from outside. Asked at the start, they waited in one queue with the screen's own
 * calls and fonts (on a 2-core PC each took 50-160 ms instead of 2-10), so they wait until
 * that screen has been drawn.
 */
const AFTER_FIRST_SCREEN = new Set([
  'achievements_check',
  'app_menu',
  'app_place',
  'earn_view',
  'feed_server_ads',
  'friends_state',
  'game_invite_take',
  'game_shot_take',
  'mc_friends_state',
  'notification_clicked',
  'reviews_mine',
  'site_languages',
  'site_link_take',
  'stats_tab',
  'steam_offer',
  'steam_state',
  'sync_state',
  'voice_calls',
  'voice_state',
]);

/** Longest wait for the first screen: a window that never draws one (the console, a
 * failed start) still gets its answers. */
const FIRST_SCREEN_WAIT_MS = 3000;

let firstScreenOpen: () => void = () => undefined;
let firstScreenShown = false;
const firstScreen = new Promise<void>((resolve) => {
  firstScreenOpen = () => {
    firstScreenShown = true;
    resolve();
  };
});
setTimeout(() => {
  firstScreenOpen();
}, FIRST_SCREEN_WAIT_MS);

/** The main window's first screen has been drawn: the commands held for it go now. */
export function firstScreenDrawn(): void {
  firstScreenOpen();
}

/**
 * Calls a command; a failure's code and diagnostic ID also go to the
 * launcher log, so a report shows what the player saw.
 */
function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!firstScreenShown && AFTER_FIRST_SCREEN.has(command)) {
    return firstScreen.then(() => invoke<T>(command, args));
  }
  return tauriInvoke<T>(command, args).catch((error: unknown) => {
    if (!UNNOTED.has(command) && isLauncherError(error)) {
      noteCommand(error.diagnosticId, command);
      void tauriInvoke('note_shown_error', {
        command,
        code: error.code,
        diagnosticId: error.diagnosticId,
        message: error.message,
        details: error.safeDetails ?? null,
      }).catch(() => undefined);
    }
    // A full disk opens "Not enough space" wherever it stopped the player.
    if (isLauncherError(error) && error.code === 'DISK_FULL') {
      diskStopped(command, args, error, (again, withArgs) => invoke(again, withArgs));
    }
    throw error;
  });
}

/**
 * Records an error in the window's code in the launcher's failure records;
 * resolves to the record's ID (null when nothing was recorded).
 */
export function reportFrontendError(message: string, stack?: string): Promise<string | null> {
  return tauriInvoke<string | null>('report_frontend_error', {
    message,
    stack: stack ?? null,
  }).catch(() => null);
}

/** The window works; `visible` is its page's visibility (watchdog). */
export function windowAlive(visible: boolean): Promise<void> {
  return tauriInvoke<null>('window_alive', { visible }).then(
    () => undefined,
    () => undefined,
  );
}

/** True when a rejected IPC value is the backend's typed error envelope. */
export function isLauncherError(error: unknown): error is LauncherError {
  return (
    typeof error === 'object' &&
    error !== null &&
    typeof (error as { code?: unknown }).code === 'string' &&
    typeof (error as { message?: unknown }).message === 'string'
  );
}

/** A command Tauri itself refused: not granted to the window, or not registered. */
const TAURI_REFUSAL = /^(?:Command \S+ not (?:allowed by ACL|found)|\S+ not allowed\b)/;

/** Converts an unknown IPC rejection into a message that is safe to show. */
/**
 * A screen's own words for a failure, `text`, in place of the core's: the report under
 * them still names the error behind.
 */
export function saidAs(text: string, error: unknown): string {
  if (isLauncherError(error)) noteShown(text, error);
  return text;
}

export function describeIpcError(error: unknown): string {
  if (isLauncherError(error) && error.message.length > 0) {
    return localizeError(error);
  }
  if (typeof error === 'string' && error.length > 0) {
    // Tauri's own refusals ("Command … not allowed by ACL", "… not found") are not
    // the core's errors and are not for players: they mean the launcher is broken.
    return TAURI_REFUSAL.test(error) ? strings.bootstrap.refused : error;
  }
  if (error instanceof Error && error.message.length > 0) {
    return error.message;
  }
  return strings.bootstrap.noResponse;
}

type EventHandler = (event: BackendEvent) => void;

const handlers = new Set<EventHandler>();
let registration: Promise<UnlistenFn[]> | null = null;

function dispatch(event: BackendEvent): void {
  for (const handler of handlers) {
    handler(event);
  }
}

/**
 * Subscribes to all backend events. However many components subscribe (including
 * React development double-mounts), exactly one Tauri listener exists per event
 * name; it is removed when the last subscriber unsubscribes. Returns the
 * unsubscribe function and a promise that resolves once listening has started.
 */
export function subscribeBackendEvents(handler: EventHandler): {
  unsubscribe: () => void;
  ready: Promise<void>;
} {
  handlers.add(handler);
  registration ??= Promise.all(
    BACKEND_EVENT_NAMES.map((name) =>
      listen(name, (event) => {
        dispatch({ name, payload: event.payload } as BackendEvent);
      }),
    ),
  );
  const current = registration;
  // A registration that failed is not kept: the next subscriber tries again.
  current.catch(() => {
    if (registration === current) registration = null;
  });
  let active = true;
  return {
    ready: current.then(() => undefined),
    unsubscribe: () => {
      if (!active) return;
      active = false;
      handlers.delete(handler);
      if (handlers.size === 0 && registration === current) {
        registration = null;
        void current
          .then((unlisteners) => {
            for (const unlisten of unlisteners) {
              // UnlistenFn returns a promise in Tauri 2. It rejects when the webview
              // is being torn down, in which case its listeners are gone already.
              void Promise.resolve()
                .then(unlisten)
                .catch(() => undefined);
            }
          })
          .catch(() => undefined);
      }
    },
  };
}

/** Listens to one event; returns the function that stops listening. */
// The payload's type is the event's, which the caller names.
// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-parameters
function listenTo<T>(name: string, handler: (payload: T) => void): () => void {
  const pending = listen<T>(name, (event) => {
    handler(event.payload);
  });
  return () => {
    void pending.then((unlisten) => Promise.resolve().then(unlisten)).catch(() => undefined);
  };
}

/** Something may have been earned: a word the achievements count was noted. */
export function onAchievementsChanged(handler: () => void): () => void {
  return listenTo<null>('achievements://changed', () => {
    handler();
  });
}

/** Somebody came by the player's invite link or brought a reward. */
export function onInviteChanged(handler: () => void): () => void {
  return listenTo<null>('friends://invite', () => {
    handler();
  });
}

/** How far the server pack being made is. */
export function onServerPackStage(handler: (stage: ServerPackStage) => void): () => void {
  return listenTo<ServerPackStage>('server-pack://stage', handler);
}

/** A website link waits: `ipc.siteLinkTake` gives it. */
/** Projects the player sent from the website through their account. */
export function onSiteLinksSent(handler: (links: unknown[]) => void): () => void {
  return listenTo<unknown>('friends://site-links', (links) => {
    if (Array.isArray(links)) handler(links);
  });
}

/** How far a move to a safe folder is. */
export function onDataMoveProgress(handler: (progress: DataMoveProgress) => void): () => void {
  return listenTo<DataMoveProgress>('data-place://progress', handler);
}

/** The game's [To a friend] asked for the friends window: `ipc.gameShotTake` gives the shot. */
export function onGameShot(handler: () => void): () => void {
  return listenTo<null>('gallery://to-friend', () => {
    handler();
  });
}

/** "Invite friends" was pressed in the game's menu: `ipc.gameInviteTake`. */
export function onGameInvite(handler: () => void): () => void {
  return listenTo<null>('worlds://invite', () => {
    handler();
  });
}

export function onSiteLink(handler: () => void): () => void {
  return listenTo<null>('site-link://ready', () => {
    handler();
  });
}

/** The tray menu's update item asked to open the update dialog. */
export function onOpenUpdate(handler: () => void): () => void {
  return listenTo<null>('launcher://open-update', () => {
    handler();
  });
}

/** The OS or the app menu asked to quit while the core supervises something. */
export function onQuitRequested(handler: (hosting: boolean) => void): () => void {
  return listenTo<{ hosting?: boolean } | null>('quit_requested', (payload) => {
    handler(payload?.hosting === true);
  });
}

/**
 * Closing the main window would drop settings not saved yet; `quit` when it was
 * the tray's Quit.
 */
export function onUnsavedClose(handler: (quit: boolean) => void): () => void {
  return listenTo<{ quit?: boolean } | null>('unsaved_close', (payload) => {
    handler(payload?.quit === true);
  });
}

/** Closing the main window asks first: the first time, or a world open to friends. */
export function onCloseRequested(handler: (hosting: boolean) => void): () => void {
  return listenTo<{ hosting?: boolean } | null>('close_requested', (payload) => {
    handler(payload?.hosting === true);
  });
}

/** Something dragged over the main window: where and how many, never paths. */
export function onFileDrop(handler: (signal: FileDropSignal) => void): () => void {
  return listenTo('file-drop', handler);
}

/** The FriendsProblem a friends command rejected with (anything else: `server`). */
/** What a launcher account command rejected with; `server` for anything else. */
export function accountProblem(error: unknown): LauncherAccountProblem {
  return typeof error === 'string' &&
    (LAUNCHER_ACCOUNT_PROBLEMS as readonly string[]).includes(error)
    ? (error as LauncherAccountProblem)
    : 'server';
}

/** The FenekProblem a Fenek command rejected with (anything else: `server`). */
export function fenekProblem(error: unknown): FenekProblem {
  return typeof error === 'string' && (FENEK_PROBLEMS as readonly string[]).includes(error)
    ? (error as FenekProblem)
    : 'server';
}

export function friendsProblem(error: unknown): FriendsProblem {
  return typeof error === 'string' && (FRIENDS_PROBLEMS as readonly string[]).includes(error)
    ? (error as FriendsProblem)
    : 'server';
}

/** Whether a service refused because the account's email is not confirmed yet
 * a problem word of friends, monitor or voice, or
 * a core error that names the refusal. The screen then shows the confirm block. */
export function emailNotConfirmed(error: unknown): boolean {
  if (error === 'email_not_confirmed') return true;
  return isLauncherError(error) && error.safeDetails?.refusal === 'email_not_confirmed';
}

/** The ShotProblem a screenshot command rejected with (anything else: `server`). */
export function shotProblem(error: unknown): ShotProblem {
  return typeof error === 'string' && (SHOT_PROBLEMS as readonly string[]).includes(error)
    ? (error as ShotProblem)
    : 'server';
}

/** The VoiceProblem a voice command rejected with (anything else: `server`). */
export function voiceProblem(error: unknown): VoiceProblem {
  return typeof error === 'string' && (VOICE_PROBLEMS as readonly string[]).includes(error)
    ? (error as VoiceProblem)
    : 'server';
}

export function skinsProblem(error: unknown): SkinsProblem {
  return typeof error === 'string' && (SKINS_PROBLEMS as readonly string[]).includes(error)
    ? (error as SkinsProblem)
    : 'server';
}

/** The FeedProblem a feed command rejected with (anything else: `server`). */
export function feedProblem(error: unknown): FeedProblem {
  return typeof error === 'string' && (FEED_PROBLEMS as readonly string[]).includes(error)
    ? (error as FeedProblem)
    : 'server';
}

/** The word a catalog write was refused with; `server` for anything else. */
export function monitorProblem(error: unknown): MonitorProblem {
  return typeof error === 'string' && (MONITOR_PROBLEMS as readonly string[]).includes(error)
    ? (error as MonitorProblem)
    : 'server';
}

/** Friends and chats changed (lists, rooms, unread counts, connection). */
/** Sync's view changed. */
export function onSyncState(handler: (view: SyncView) => void): () => void {
  return listenTo('account-sync://state', handler);
}

/** A move of the worlds between clouds went a step further. */
export function onSyncMove(handler: (step: SyncMoveStep) => void): () => void {
  return listenTo('account-sync://move', handler);
}

/** A world goes to or comes from the cloud; `null` once none does. */
export function onSyncTransfer(handler: (transfer: SyncTransfer | null) => void): () => void {
  return listenTo('account-sync://transfer', handler);
}

/** Minecraft's own friends changed. */
export function onMcFriendsState(handler: (view: McFriendsView) => void): () => void {
  return listenTo('mc-friends://state', handler);
}

/** The McActProblem a Minecraft friends command rejected with (anything else: `unreachable`). */
export function mcActProblem(error: unknown): McActProblem {
  return typeof error === 'string' && (MC_ACT_PROBLEMS as readonly string[]).includes(error)
    ? (error as McActProblem)
    : 'unreachable';
}

export function onFriendsState(handler: (view: FriendsView) => void): () => void {
  return listenTo('friends://state', handler);
}

/** A system notification was clicked: what it opens waits in `notificationClicked`. */
export function onNotificationClicked(handler: () => void): () => void {
  return listenTo<null>('notification://clicked', () => {
    handler();
  });
}

/** Background polling found an updated count of unread developer replies to reviews. */
export function onReviewsUnseen(handler: (unseen: number) => void): () => void {
  return listenTo<number>('reviews://unseen', handler);
}

/** A new message in one of the account's rooms (its own included). */
export function onFriendsMessage(handler: (message: ChatMessage) => void): () => void {
  return listenTo('friends://message', handler);
}

/** A moderator removed a message. */
export function onFriendsRemoved(
  handler: (removed: { room: string; message: number }) => void,
): () => void {
  return listenTo('friends://removed', handler);
}

/** A friend's screenshot that waited for its sender came. */
export function onShotReady(handler: (ready: { message: number }) => void): () => void {
  return listenTo('shots://ready', handler);
}

/** Someone in a room fetched a screenshot sent there. */
export function onShotGot(
  handler: (got: { room: string; message: number; account: string }) => void,
): () => void {
  return listenTo('friends://shot-got', handler);
}

/** A member added or removed a reaction on a chat message. */
export function onFriendsReaction(
  handler: (reaction: {
    room: string;
    message: number;
    account: string;
    emoji: string;
    added: boolean;
  }) => void,
): () => void {
  return listenTo('friends://reaction', handler);
}

/** A message in a chat was edited by its author. */
export function onFriendsEdited(handler: (edited: EditedMessage) => void): () => void {
  return listenTo('friends://edited', handler);
}

/** Messages of a room whose sender spread one site to many rooms. */
export function onFriendsSuspect(
  handler: (suspect: { room: string; messages: number[] }) => void,
): () => void {
  return listenTo('friends://suspect', handler);
}

/** A room's call changed; `call` is null when it ended. */
export function onFriendsCall(
  handler: (change: { room: string; call: CallView | null }) => void,
): () => void {
  return listenTo('friends://call', handler);
}

/** How the call or the microphone check sounds now. */
export function onVoiceState(handler: (state: VoiceState) => void): () => void {
  return listenTo('voice://state', handler);
}

/** What this computer does for a room of worlds with friends changed. */
export function onWorldsState(handler: (state: WorldsState) => void): () => void {
  return listenTo('worlds://state', handler);
}

/** The worlds.lapi.sh problem a worlds command failed with, if it was one. */
export function worldsProblemOf(error: unknown): WorldsProblem | null {
  if (!isLauncherError(error)) return null;
  const name = error.safeDetails?.worldsProblem;
  return typeof name === 'string' && (WORLDS_PROBLEMS as readonly string[]).includes(name)
    ? (name as WorldsProblem)
    : null;
}

/** Progress of duplicating an installation. */
export function onDuplicateProgress(handler: (progress: DuplicateProgress) => void): () => void {
  return listenTo('instances://duplicate', handler);
}

/** Where the computer's code for the phone is. */
export function onTransferGive(handler: (event: GiveEvent) => void): () => void {
  return listenTo('transfer://give', handler);
}

/** The phone's bar while it takes an installation. */
export function onTransferTake(handler: (event: TakeEvent) => void): () => void {
  return listenTo('transfer://take', handler);
}

/** `transfer://home`: what moves between a remembered phone and its computer. */
export function onTransferHome(handler: (event: HomeEvent) => void): () => void {
  return listenTo('transfer://home', handler);
}

/** `transfer://back-ask`: a phone gives a world back; the computer's player answers. */
export function onTransferBackAsk(handler: (event: BackAsk) => void): () => void {
  return listenTo('transfer://back-ask', handler);
}

/** Progress of an install from the catalog of mods. */
export function onModsProgress(handler: (progress: ModsProgress) => void): () => void {
  return listenTo('mods://progress', handler);
}

/** Overall progress of a mood's set going into its installation. */
/** The favourites changed by themselves: a sync behind a change came back. */
export function onModsFavs(handler: (view: unknown) => void): () => void {
  return listenTo<unknown>('mods://favs', handler);
}

/** A round in the background found which waited versions came out. */
export function onFavWaits(handler: (ready: unknown) => void): () => void {
  return listenTo<unknown>('favs://waits', handler);
}

export function onModsMoodProgress(handler: (progress: ModsMoodProgress) => void): () => void {
  return listenTo('mods://mood', handler);
}

/** The update cards after a round of checks in the background. */
export function onFeedModUpdates(handler: (cards: FeedUpdatesCard[]) => void): () => void {
  return listenTo('feed://mod-updates', handler);
}
