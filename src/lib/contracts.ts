// Frontend mirror of the Rust types the core sends: most live in
// src-tauri/src/state/dto.rs and error.rs, the rest beside their feature (update.rs,
// friends.rs, traffic.rs, gallery/, launch/crash.rs, storage/models.rs, ...). Field
// names use camelCase because the Rust structs are serialized with
// `rename_all = "camelCase"`. Keep both sides in sync and bump API_SCHEMA_VERSION here
// and in dto.rs on incompatible changes; the two ship in one binary, so it records
// the version rather than being checked at run time.

import type { GuideRing, GuideStep } from '../app/guideWords';
import type { Understood } from './understood';

export const API_SCHEMA_VERSION = 1;

/** Whether a project-owned Microsoft public-client ID was supplied at build time. */
export type MicrosoftClientIdStatus = 'not_configured' | 'invalid' | 'configured_unverified';

export type BuildProfile = 'debug' | 'release';

/** Non-secret facts about the running Rust core, returned by `get_app_info`. */
export interface AppInfo {
  productName: string;
  appVersion: string;
  tauriVersion: string;
  os: string;
  arch: string;
  buildProfile: BuildProfile;
  microsoftClientId: MicrosoftClientIdStatus;
  /** Debug builds only: the no-token test profile that authorizes launches. */
  testProfile: string | null;
}

/** The licences of the game's libraries a phone build carries (`game_licenses`). */
export interface GameLicenses {
  /** Each part, its version and its commit, one per line. */
  versions: string;
  parts: { name: string; files: { name: string; text: string }[] }[];
}

export type ErrorCode =
  | 'AUTH_CANCELLED'
  | 'AUTH_TIMEOUT'
  | 'AUTH_STATE_MISMATCH'
  | 'AUTH_REAUTH_REQUIRED'
  | 'AUTH_APP_NOT_APPROVED'
  | 'AUTH_ACCOUNT_RESTRICTED'
  | 'AUTH_FORBIDDEN'
  | 'AUTH_PROTOCOL_ERROR'
  | 'AUTH_NOT_CONFIGURED'
  | 'NO_GAME_ACCESS'
  | 'NOTOKEN_UNAVAILABLE'
  | 'PROFILE_SETUP_REQUIRED'
  | 'SERVICE_UNAVAILABLE'
  | 'SECRET_STORE_UNAVAILABLE'
  | 'SECRET_STORE_DELETE_FAILED'
  | 'UNSUPPORTED_PLATFORM'
  | 'UNSUPPORTED_VERSION_METADATA'
  | 'UNSUPPORTED_SCHEMA'
  | 'UNSUPPORTED_PATH_ENCODING'
  | 'UNSUPPORTED_DATA_PATH'
  | 'NETWORK_ERROR'
  | 'RATE_LIMITED'
  | 'DISK_FULL'
  | 'PERMISSION_DENIED'
  | 'HASH_MISMATCH'
  | 'METADATA_CONFLICT'
  | 'UNSAFE_ARCHIVE'
  | 'RUNTIME_UNAVAILABLE'
  | 'RUNTIME_MISMATCH'
  | 'INSTANCE_BUSY'
  | 'INSTANCE_NOT_FOUND'
  | 'GAME_ALREADY_RUNNING'
  | 'GAME_SPAWN_FAILED'
  | 'GAME_EXITED_WITH_ERROR'
  | 'OPERATION_CANCELLED'
  | 'OPERATION_INTERRUPTED'
  | 'OPERATION_NOT_FOUND'
  | 'APP_BUSY'
  | 'REPAIR_REQUIRED'
  | 'LOADER_INSTALL_FAILED'
  | 'REQUEST_ID_CONFLICT'
  | 'INVALID_INPUT'
  | 'INSUFFICIENT_MEMORY'
  | 'DATA_ROOT_LOCKED'
  | 'STORAGE_UNAVAILABLE'
  | 'STORAGE_ERROR'
  | 'INTERNAL';

export interface LauncherError {
  code: ErrorCode;
  message: string;
  retryable: boolean;
  operationId?: string;
  diagnosticId: string;
  safeDetails?: Record<string, string | number | boolean>;
  /** Source template of `message` with `{name}` values. */
  template?: string;
  params?: Record<string, string | number | boolean>;
}

export type Theme = 'system' | 'light' | 'dark';

/** The ready themes of "More → Themes"; each has a light and a dark look. */
export type PresetName =
  'verstak' | 'almaz' | 'ametist' | 'pustynya' | 'nezer' | 'end' | 'glubiny' | 'tundra';
export type RailKind = 'base' | 'accent' | 'graphite' | 'ground';
export type GroundKind = 'base' | 'neutral' | 'warm' | 'cold';
export type Corners = 'soft' | 'sharp' | 'pixel';
export type TextSize = 'small' | 'normal' | 'large';
export type Density = 'normal' | 'compact';

/** A theme the player made or added from a code. */
export interface OwnTheme {
  id: string;
  name: string;
  base: PresetName;
  /** `#rrggbb` of the accent in the light look. */
  accentLight: string;
  /** `#rrggbb` of the accent in the dark look. */
  accentDark: string;
  rail: RailKind;
  ground: GroundKind;
  corners: Corners;
}

/** How the launcher looks: the theme and what holds for every theme. */
export interface Appearance {
  /** A ready theme's name, or `own:<id>`. */
  palette: string;
  themes: OwnTheme[];
  textSize: TextSize;
  density: Density;
  highContrast: boolean;
  motion: boolean;
  /** Snow on the Feed cards and the launch bar from December to February. */
  snow: boolean;
}

/** Fields omitted stay as they are; `themes` replaces the whole list. */
export type AppearancePatch = Partial<Appearance>;
export type DuringGameMode = 'unload_and_return' | 'keep_open' | 'close_launcher';
/** Interface language as a BCP 47 tag, e.g. `en` or `pt-BR`. */
export type Language = string;
/** Where private Java runtimes come from. */
export type JavaProvider = 'mojang' | 'temurin';

/** The private Java runtime an installation uses. */
export interface InstalledJava {
  provider: JavaProvider;
  major: number;
  release: string;
  /** One of the phone's own Javas; `provider` then means nothing. */
  phone?: boolean;
}

/** Where one of the phone's four Javas is. */
export type PhoneJavaState = 'builtin' | 'downloaded' | 'offered' | 'unavailable';

/** One of the phone's Javas, for Settings → Java (`phone_javas`). */
export interface PhoneJava {
  major: number;
  state: PhoneJavaState;
  javaVersion: string | null;
  /** Bytes on the phone when downloaded, else the download's size. */
  bytes: number | null;
  /** How many installations run on it now. */
  installations: number;
}

/** "Java on the phone" of one installation (`phone_java_choice`). */
export interface PhoneJavaChoice {
  /** The Java the version asks for. */
  asks: number;
  /** What Auto takes; null when the phone has no Java new enough. */
  auto: number | null;
  /** The ones that may be chosen instead: newer than the one asked for. */
  newer: number[];
}
export type InstallationHealth =
  'not_installed' | 'ready' | 'needs_verification' | 'repair_required' | 'unsupported';
export type OperationKind =
  'install' | 'repair' | 'launch' | 'relocate' | 'backup' | 'restore' | 'duplicate';

/** How the data folder was chosen. */
export type LocationMode = 'default' | 'custom' | 'portable';

/** The data folder in use. */
export interface DataLocation {
  mode: LocationMode;
  path: string;
  defaultPath: string;
  /** The default folder is the player's own one under ProgramData: Java can't read the
   * user folder's path (Windows). */
  defaultForJava: boolean;
  /** Where portable mode keeps data, beside the launcher. */
  portablePath: string | null;
  /** A move made this session; used from the next start. */
  pendingPath: string | null;
  /** The pending folder already held launcher data and is used as it is. */
  pendingReused: boolean;
}

export type LocationTarget = 'default' | 'custom' | 'portable';

/** A cloud the player may know by name; `other` for the rest. */
export type CloudName =
  'oneDrive' | 'dropbox' | 'iCloud' | 'googleDrive' | 'yandexDisk' | 'box' | 'other';

/** Why the data folder is a poor place for the launcher's data. */
export interface DataRisk {
  kind: 'cloud' | 'network' | 'readOnly';
  /** Set for `cloud`. */
  cloud: CloudName | null;
  /** The player chose "Keep" for this folder: the home screen stays quiet. */
  kept: boolean;
}

/** The data folder's place, and an old copy left after a move out of a cloud. */
export interface DataPlace {
  risk: DataRisk | null;
  /**
   * The copy in the old folder, which "Free" deletes. `auto`: the move was to make room
   * on a full disk, so it goes without asking.
   */
  leftover: { bytes: number; cloud: CloudName | null; auto: boolean } | null;
}

/** "Not enough space": the data folder's disk and what can make room. */
/** About how much an install would add, and what is free now. */
export interface InstallSize {
  /** The bytes the installation adds; null when its plan couldn't be read. */
  bytes: number | null;
  /** What the download asks to be free: the files and the room kept besides them. */
  need: number | null;
  free: number | null;
}

/** The home screen's word on a nearly full disk. */
export interface SpaceHint {
  /** Free bytes on the data folder's disk. */
  free: number;
  /** The disk as a person names it (`C:`), on Windows. */
  disk: string | null;
  /** A disk with much more room to move the data to, when there is one. */
  other: { mount: string; name: string; free: number } | null;
}

export interface SpaceView {
  /** Free bytes on the data folder's disk; null when the system did not say. */
  free: number | null;
  /** The disk as a person names it (`C:`), on Windows. */
  disk: string | null;
  /** What "Clear" frees: files no installation uses. */
  spare: { bytes: number; files: number };
  /** Other disks with room, the freest first. */
  disks: { mount: string; name: string; free: number }[];
  /** The Recycle Bin's bytes, on Windows. */
  bin: number | null;
  /** Whether the system has its own cleaning screen. */
  system: boolean;
}

/** How far a move to a safe folder is: files and bytes copied of all. */
export interface DataMoveProgress {
  bytes: number;
  total: number;
}
export type Outcome = 'succeeded' | 'failed' | 'cancelled' | 'interrupted';

export type AccountState =
  | 'signed_out'
  | 'signing_in'
  | 'refreshing'
  | 'verified_access'
  | 'no_access'
  | 'profile_setup_required'
  | 'reauth_required'
  | 'service_unavailable'
  | 'app_not_approved'
  | 'restricted'
  | 'protocol_error'
  | 'sign_out_pending';

export interface Resolution {
  width: number;
  height: number;
}

export interface LastResult {
  kind: OperationKind;
  outcome: Outcome;
  finishedAt: string;
  errorCode?: ErrorCode;
  exitCode?: number;
  /** Advancements the game took. */
  advancements?: number;
}

/** A part of an installation's jar that comes with its loader. */
export interface JarModFixedPart {
  kind: LoaderKind;
  version: string;
}

/** One of the player's own jar mods. */
export interface OwnJarMod {
  sha1: string;
  /** The file's name as it was added. */
  name: string;
  size: number;
  /** The pinned build it is, by its checksum ("ModLoader b1.7.3"). */
  known: string | null;
}

/** An installation's jar mods in their order: the loader's, then the player's. */
export interface JarModsView {
  fixed: JarModFixedPart[];
  own: OwnJarMod[];
  /** A game of the time of jar mods (up to 1.6), or one that has some. */
  offered: boolean;
  /** Pending safety prompt when a picked jar mod is unverified, risky, or blocked. */
  pendingSafety?: SafetyPrompt;
}

export interface InstanceSummary {
  id: string;
  displayName: string;
  versionId: string;
  manifestSha1: string | null;
  createdAt: string;
  lastPlayedAt: string | null;
  maxHeapMib: number;
  /** The memory is chosen before each launch from this computer and the mods. */
  memoryAuto: boolean;
  resolution: Resolution;
  health: InstallationHealth;
  lastResult: LastResult | null;
  busy: boolean;
  java: InstalledJava | null;
  /** The mod loader on top of the game; null for vanilla. */
  loader: LoaderChoice | null;
  /** The user's own notes; empty when none. */
  notes: string;
  /** A provider the next repair switches the private runtime to. */
  javaProvider: JavaProvider | null;
  /** The user's own Java, used instead of the private runtime. */
  customJava: CustomJava | null;
  /** A newer Java chosen for the installation's mods; null keeps the version's own. */
  javaMajor: number | null;
  /** What "Smooth play" changed; null while it is off. */
  smooth: SmoothRecord | null;
  /** What "Gamepad" added; null while it is off. */
  gamepad: GamepadRecord | null;
  /** A phone's game no controller mod starts in: nothing to turn on. */
  gamepadNone?: boolean;
  /** An installation made for NVIDIA's RTX Remix; null for any other. */
  rtx: RtxRecord | null;
  /** How the last counted game ran, on this computer only. */
  frames: FrameSample | null;
  /** The percent of a phone's screen that game was drawn at; null on a computer. */
  framesResolution: number | null;
  /** Minutes this installation's games were open, all days together. */
  playedMinutes: number;
  /** OpenGL or Vulkan for 26.2+. */
  graphics: GraphicsRecord;
  /** Zink on an Adreno phone (stage 8): whether it is chosen; absent where not offered. */
  zink?: boolean | null;
  /** Built-in OpenGL renderer override on a phone; absent on desktop or on 26.2+. */
  phoneRenderer?: PhoneRendererChoice | null;
  /** "Retina sharpness" on a Mac, "Full screen sharpness" on a scaled Windows screen
   * whether the game draws at the screen's full pixels, the player's choice and
   * Smooth play's together; absent or null where neither is offered. */
  retina?: boolean | null;
  /** The Windows screen's scale in percent, with `retina` on Windows; absent or null on a
   * Mac, which draws two by two. */
  retinaScale?: number | null;
  /** Compatibility mode; null where this computer cannot take it. */
  compat?: CompatRecord | null;
  /** The mod sandbox; null on a phone, left out by a core before it. */
  sandbox?: SandboxRecord | null;
  /** Extra JVM options as typed; empty when none. */
  jvmArguments: string;
  /** Who plays this installation; null plays as the default profile. */
  profile: ProfileRef | null;
  /** Extra Minecraft arguments as typed; empty when none. */
  gameArguments: string;
  /** Starts the game in fullscreen. */
  fullscreen: boolean;
  /** Opens the console window when the game starts. */
  openConsole: boolean;
  /** The game's resolution on a phone: chosen by the phone, or a percent of each side. */
  phoneResolution: PhoneResolution;
  /** Fenek Skins is added to the game where a jar exists for it. */
  launcherSkins: boolean;
  /** The launcher leaves the mod out after its crash, though it is on. */
  skinsAway?: boolean;
  /** "Stop the broken thing" (variant C): the guard is on for this installation. */
  guard: boolean;
  /** Whether this game and loader can have the guard now. */
  guardOffered: boolean;
  /** What the guard stopped in the last game that stopped anything; null when nothing. */
  guarded: Guarded | null;
  /** The LiteLoader build kept next to Forge; null without it. */
  liteloader?: string | null;
  /** The picture it shows in lists; null lets the launcher choose. */
  icon: InstanceIcon | null;
  /** The catalog server's build it plays, when Play of a server made it. */
  serverBuild: ServerBuildLink | null;
  /** The room it was made for: it plays only that room. */
  worldRoom?: string | null;
  /** Keeps its own game settings instead of the shared ones. */
  ownGameSettings: boolean;
  /** The group the list shows it in; empty is none. */
  group: string;
  /** The ids of the player's labels it carries, at most three. */
  labels: string[];
  /** Which of memory, window size and fullscreen follow "Shared for installations";
   * absent from a core before it. */
  shared?: SharedSettings;
}

/** A label's colour: a tone pair of tokens.css by name. */
export type LabelColor = 'green' | 'blue' | 'yellow' | 'red' | 'grey' | 'violet';

/** One of the player's labels for installations. */
export interface InstanceLabel {
  id: string;
  name: string;
  color: LabelColor;
}

/** A label as the player asks it to be; no id for a new one. */
export interface LabelDraft {
  id?: string;
  name: string;
  color: LabelColor;
}

export interface SetInstanceShelfPayload {
  instanceId: string;
  /** Empty is no group. */
  group: string;
  labels: string[];
}

/** A catalog server's build an installation plays. */
export interface ServerBuildLink {
  /** The server's number in the catalog of servers. */
  server: string;
  /** The build's number on its card, 1 to 4. */
  build: number;
  /** The version the player last agreed to install, and what it brought. */
  agreed?: { version: string; mods: number; bytes: number };
}

/** An installation's own picture. */
export type InstanceIcon =
  { kind: 'art'; key: string; ground: string } | { kind: 'picture'; sha256: string };

/** What the player chose as an installation's picture. */
export type IconChoice =
  | { kind: 'auto' }
  | { kind: 'art'; key: string; ground: string }
  /** A square PNG of 16 to 256 pixels as base64. */
  | { kind: 'picture'; png: string };

/** Pictures an installation can show besides the snapshot's. */
export interface InstanceIconExtras {
  instanceId: string;
  /** The catalog's icon of the modpack it was made from. */
  pack: string | null;
  /** That modpack's project in the catalog, to open it there. */
  packProject: string | null;
  /** Its own picture as a `data:image/png` URL. */
  picture: string | null;
}

/** Why a Java may not suit a game version. */
export type JavaIssue = 'older' | 'newer' | 'architecture';

export interface CustomJava {
  path: string;
  javaVersion: string;
  major: number;
  /** Compatibility warnings the user accepted. */
  accepted: JavaIssue[];
}

/** What a chosen Java reported, and how it suits the game. */
export interface JavaCheck {
  path: string;
  javaVersion: string;
  major: number;
  vendor: string | null;
  arch: string;
  requiredMajor: number;
  issues: JavaIssue[];
}

export type JavaChoice =
  { kind: 'managed'; provider: JavaProvider } | { kind: 'custom'; path: string };

/** The launcher's own Java again, of a newer major for the mods (a crash fix). */
/** How strong this computer is, for "Smooth play". */
export type SmoothTier = 'light' | 'middle' | 'strong';

/** A file "Smooth play" put in the game folder. */
export interface SmoothMod {
  path: string;
  title: string;
  number: string;
}

/** One line of options.txt "Smooth play" lowered. */
export interface SmoothOption {
  key: string;
  /** As written before; null when the line was not there. */
  was: string | null;
  set: string;
}

/** A part left out, and why. */
export interface SmoothSkipped {
  /** The plan's name of the part (`renderer`, `c2me`, `video`...). */
  part: string;
  /**
   * `there`, `no_version`, `not_on_phone`, `in_the_way`, `no_loader`, `offline`,
   * `light_already`, `no_copy` (the worlds could not be copied first) or `unknown`.
   */
  reason: string;
}

/** What slows a computer's game down the most. */
export type SmoothNeed = 'cpu' | 'gpu' | 'nodriver' | 'memory';

/** One part of the plan a step of "Smooth play" put in. */
export interface SmoothPart {
  name: string;
  step: number;
  mods?: SmoothMod[];
  options?: SmoothOption[];
  /** The game's window without Retina on a Mac. */
  retina?: boolean;
}

/** A part that made the game slower and went out again. */
export interface SmoothRemoved {
  part: string;
  mods?: string[];
  /** Its mods left in, as the player's mods need them. */
  kept?: string[];
  /** Frames a second fewer than before its step, in percent. */
  percent: number;
  /** The game crashed with its step in, while the step was being checked. */
  crashed?: boolean;
}

/** The games counted toward the check of a step. */
export interface SmoothTrial {
  step: number;
  /** Counted seconds so far, and the seconds the check needs. */
  seconds: number;
  need: number;
}

/** What "Smooth play" would find and put in first, while it is off. */
export interface SmoothPreview {
  need: SmoothNeed;
  /** The last game drew under the server's slow frame rate. */
  slow: boolean;
  first: string[];
}

/** A graphics card maker with a driver page ("Install the driver"). */
export type DriverMaker = 'intel' | 'amd' | 'nvidia';

/** "Install the driver": a card on Windows' basic driver (`install`), or an old card
 * whose maker has no newer driver. The maker's page opens, or Windows Update. */
export interface DriverOffer {
  install: boolean;
  maker: DriverMaker | null;
}

/** Before Play on Windows: this computer's graphics driver, which the game is known to
 * crash in; `fix` the version that puts it right, when one is known. */
export interface BrokenDriver {
  maker: 'intel' | 'amd' | 'nvidia';
  version: string;
  fix: string | null;
}

/** How a game ran, counted on this computer. */
export interface FrameSample {
  at: string;
  /** Counted play after the warm-up. */
  seconds: number;
  /** Frames a second, as most frames came. */
  fps: number;
  /** The slowest 1% of frames, as frames a second. */
  low: number;
  /** Frames of 50 ms and longer. */
  stutters: number;
  /** Whether "Smooth play" was on in that game. */
  smooth: boolean;
  /** How far the world's own work fell behind, in ms a minute of play. */
  behind?: number;
}

/** Mesa's driver of compatibility mode: Direct3D 12 or Zink, or LLVMpipe. */
export type CompatDriver = 'fast' | 'software';

/** An installation's compatibility mode; empty while it is off. */
export interface CompatRecord {
  on?: boolean;
  /** Left out for the fast driver. */
  driver?: CompatDriver;
  /** `check`: the launcher turned it on before the first game. */
  by?: 'player' | 'check';
  /** The player set the switch themselves. */
  chosen?: boolean;
}

/** What this computer's sandbox closes: files and network, files only, or nothing. */
export type SandboxSupport = 'full' | 'files' | 'none';

/** An installation's mod sandbox. */
export interface SandboxRecord {
  /** On by default; only the player turns it off. */
  on: boolean;
  /** "No network", for single-player; applies only inside the sandbox. */
  offline: boolean;
  /** What this computer can close. */
  support: SandboxSupport;
}

/** A graphics backend of 26.2+. */
export type GraphicsBackend = 'opengl' | 'vulkan';

/** What an installation asks for: "As in the game", OpenGL or Vulkan. */
export type GraphicsChoice = 'game' | GraphicsBackend;

/** Built-in OpenGL renderer override on Android (`auto` follows the game version). */
export type PhoneRendererChoice = 'auto' | 'mobileglues' | 'gl4es' | 'zink';

/** An installation's graphics; fields with nothing known are left out. */
export interface GraphicsRecord {
  /** Left out for "As in the game". */
  choice?: GraphicsChoice;
  /** The backend the game last ran on. */
  last?: GraphicsBackend;
  /** The game on this computer has the choice (26.2 and later). */
  offered?: boolean;
  /** A phone's game that can draw with Vulkan; the launcher picks there. */
  phone?: boolean;
  /** `choice` came from the installation's modpack, not from the player. */
  byPack?: boolean;
  /** The player chose by hand: packs no longer change it. */
  hand?: boolean;
  /** What the pack's author set for the other kind of device (phones on a computer). */
  forOther?: GraphicsBackend;
  /** The game crashed in its graphics on Vulkan here. */
  vulkanCrashed?: boolean;
  /** The phone's Vulkan driver lacks what this game needs: no Vulkan offered. */
  phoneUnfit?: boolean;
  /** How the last counted game ran on each backend. */
  opengl?: FrameSample;
  vulkan?: FrameSample;
}

/** What "Smooth play" changed in an installation. */
export interface SmoothRecord {
  since: string;
  tier: SmoothTier;
  need: SmoothNeed;
  /** The last game before it drew slowly: only then is drawing named the bottleneck. */
  slow?: boolean;
  /** The parts put in, in order. */
  parts?: SmoothPart[];
  /** The next step of the plan, and the parts it puts in. */
  next: number;
  upcoming?: string[];
  /** The check of the last step, while it counts. */
  trial?: SmoothTrial;
  skipped?: SmoothSkipped[];
  removed?: SmoothRemoved[];
  /** The last counted game before it was turned on. */
  before?: FrameSample;
  /** How the games ran with the steps it kept. */
  after?: FrameSample;
  /** It turned itself on after a slow game. */
  auto?: boolean;
  /** The player answered the window that says so. */
  told?: boolean;
}

export interface SmoothPayload {
  instanceId: string;
}

/** What "Gamepad" added to an installation. */
/** NVIDIA's RTX Remix on an installation. */
export interface RtxRecord {
  /** The release installed, like `0.1.0`. */
  version: string;
  jarSha256: string;
  /** The player let the runtime send NVIDIA usage data and crash reports. */
  reports: boolean;
  /** NVIDIA's resource pack is in and turned on. */
  materials: boolean;
  /** NVIDIA's showcase world goes in (it is never taken out). */
  world: boolean;
}

/** Whether this computer runs RTX Remix. */
export type RtxFit = 'ready' | 'old_driver' | 'no_card' | 'not_windows';

export interface RtxCardCheck {
  fit: RtxFit;
  /** The card's name as Windows has it. */
  card: string | null;
  /** Its driver and the lowest the runtime starts on, like `616.92`. */
  driver: string | null;
  needs: string | null;
}

/** One pinned RTX Remix release. */
export interface RtxVersion {
  /** Like `0.1.1`; its game and lowest Fabric Loader. */
  version: string;
  game: string;
  fabricLoader: string;
  /** What the install downloads for the mod, bytes. */
  downloadBytes: number;
  /** The jar is here already. */
  downloaded: boolean;
  /** NVIDIA's resource pack and showcase world, bytes; null when the release has none. */
  materialsBytes: number | null;
  worldBytes: number | null;
}

export interface RtxOffer {
  card: RtxCardCheck;
  /** The pinned releases, newest first. */
  versions: RtxVersion[];
  /** Free bytes on the disk of the launcher's data; null when unknown. */
  freeBytes: number | null;
}

export interface RtxSetUpPayload {
  instanceId: string;
  version: string;
  materials: boolean;
  world: boolean;
}

/** Moves an RTX Remix installation to a release, with the pack and the world on or off. */
export interface RtxSwitchPayload {
  instanceId: string;
  version: string;
  materials: boolean;
  world: boolean;
}

export interface RtxReportsPayload {
  instanceId: string;
  reports: boolean;
}

export interface GamepadRecord {
  since: string;
  /** `controlify`, `midnightcontrols`, `controllable`, or the mod ID of the one the
   * installation had already. */
  part: string;
  /** The installation had a controller mod already; nothing was added. */
  there?: boolean;
  mods?: SmoothMod[];
  /** Fabric was put in by the switch and goes with it. */
  loaderAdded?: boolean;
}

export interface GamepadPayload {
  instanceId: string;
  /** Turned on from the question at Play (counted apart). */
  asked?: boolean;
}

/** The ready touch layouts on a phone (stage 5), as the core names them, in the
 * game screen's order. */
export const TOUCH_PRESETS = [
  'usual',
  'bedrock',
  'fight',
  'build',
  'large',
  'minimal',
  'left',
] as const;
export type TouchPreset = (typeof TOUCH_PRESETS)[number];
export type TouchScheme = 'pad' | 'joystick' | 'crosshair';

/** A server of the game's shared list, as "Favourites" show it. */
export interface GameServer {
  /** As the game keeps it: control characters are refused by the core, `§` codes not. */
  name: string;
  /** Whole, with a 26.4 code. */
  address: string;
  /** A 64×64 PNG in Base64, checked by the core. */
  icon?: string;
}

/** A game server's live status, asked from this computer (`game_server_status`). */
export type GameServerStatus =
  | {
      state: 'up';
      version?: string;
      online?: number;
      max?: number;
      pingMs?: number;
      /** The server's description as plain text. */
      motd?: string;
    }
  | { state: 'down' }
  /** No answer at an address without a port: it may live behind an SRV record. */
  | { state: 'unknown' };

/** The game's shared server list (`game_servers`, `edit_game_servers`). */
export interface GameServersView {
  /** Settings → Game shares the list; without it `servers` is empty. */
  on: boolean;
  servers: GameServer[];
  /** The last change found the list full (500): nothing was added. */
  full: boolean;
}

/** One server to add at the end, or the address of one to take out. */
/** An installation's own server list (stage 5): `own` when it does not take the
 * shared list; `running` while its game runs and the list is not changed. */
export interface InstanceServersView {
  own: boolean;
  running: boolean;
  servers: GameServer[];
  full: boolean;
}

/** An action on a key: its name and mod from the mod's own files. */
export interface KeyAction {
  /** The game's ID of the action: `key.jei.showRecipe`. */
  id: string;
  name: string | null;
  owner: string | null;
  /** The game's own action, named by the launcher. */
  vanilla: boolean;
}

/** Two actions or more on one key with one modifier. */
export interface KeyConflict {
  /** The game's key name: `key.keyboard.r`. */
  key: string;
  modifier: 'CONTROL' | 'SHIFT' | 'ALT' | null;
  actions: KeyAction[];
}

/** An installation's key conflicts (`key_conflicts`). */
export interface KeyConflictsView {
  /** Its game runs: nothing can be changed now. */
  running: boolean;
  /** Forge, NeoForge and Cleanroom keep a modifier with a key. */
  modifiers: boolean;
  /** A file whose keys cannot be written (1.13's snapshots). */
  locked: boolean;
  conflicts: KeyConflict[];
  /** Conflicts marked "Not in the way". */
  fine: number;
}

/** What `key_set` answers: who has the key already (nothing written), or the list. */
export interface KeySetAnswer {
  taken: KeyAction[];
  view: KeyConflictsView | null;
}

/** One change of a server list; `move.to` counts the list's servers from 0.
 * `row`: the row picked, counted the same way, as one address can be listed twice. */
export type GameServersPayload =
  | { add: { name: string; address: string } }
  | { remove: string; row?: number }
  | { rename: { address: string; name: string }; row?: number }
  | { move: { address: string; to: number }; row?: number };

/** An installation's touch controls on a phone (`touch_layout`). */
export interface TouchLayoutView {
  /** `none`: the layout for every installation without its own, or the usual one;
   * `preset`: a ready layout untouched; `own`: changed in the game's editor; `broken`: a
   * file the game will not read, so it plays with the usual one. */
  state: 'none' | 'preset' | 'own' | 'broken';
  preset: TouchPreset | null;
  scheme: TouchScheme | null;
  /** The layout the game plays with. */
  layout: TouchLayoutFile;
  /** The last change of a layout while it can be undone: not once the game wrote it. */
  undo: number | null;
}

/** A control of a layout: its middle as a share of the screen's safe area (where the game
 * puts it without one), its size against the usual one, how well it is seen. */
export interface TouchPlaceFile {
  x?: number;
  y?: number;
  size?: number;
  hidden?: boolean;
  opacity?: number;
}

/** A button of the player's own: the key it presses, those pressed with it, its word. */
export interface TouchKeyFile extends TouchPlaceFile {
  key: number;
  with?: number[];
  label?: string;
}

/** A layout as its file has it, cleaned by the core (`touch_layout::clean`): only what its
 * picture needs is named here. */
export interface TouchLayoutFile {
  version: number;
  preset?: number;
  scheme?: TouchScheme;
  opacity?: number;
  leftHanded?: boolean;
  /** The mods it does not name go where the game puts them. */
  autoMods?: boolean;
  controls?: Readonly<Record<string, TouchPlaceFile>>;
  keys?: readonly TouchKeyFile[];
}

/** A layout from a file, a code or a friend's message. */
export interface TouchFound {
  layout: TouchLayoutFile;
  scheme: TouchScheme;
  preset: TouchPreset | null;
  /** How many buttons of the player's own it has. */
  keys: number;
}

/** What "Load a layout" read (`load_touch_layout`). */
export type TouchLoaded =
  | { kind: 'nothing' }
  | { kind: 'not_a_layout' }
  | { kind: 'newer'; launcher: string }
  | (TouchFound & {
      kind: 'found';
      launcher: string;
      /** The words on the buttons that have nothing like them here. */
      lost: string[];
    });

/** A control in a layout's picture, in shares of the phone's screen (`GamePreview.Item`). */
export interface TouchItem {
  kind: 'key' | 'base' | 'cross';
  x: number;
  y: number;
  w: number;
  h: number;
  seen: number;
  /** An icon of `TouchIcons.kt`, or the word on the button. */
  icon?: string;
  word?: string;
}

/** Pictures of layouts as the phone's game screen places them, its size in dp. */
export interface TouchPictures {
  width: number;
  height: number;
  pictures: TouchItem[][];
}

export interface PutTouchLayoutPayload {
  /** null: every installation. */
  instanceId: string | null;
  layout: TouchLayoutFile;
}

/** A change of a layout: the number its "Undo" gives back. */
export interface TouchChanged {
  undo: number;
}

export interface TouchLayoutPayload {
  instanceId: string;
  /** A ready layout, or null to take the installation's own away. */
  preset: TouchPreset | null;
}

export interface UseLauncherJavaPayload {
  instanceId: string;
  /** null: the Java the version asks for. */
  major: number | null;
}

export interface SetInstanceJavaPayload {
  instanceId: string;
  java: JavaChoice;
  jvmArguments: string;
  /** The user saw the warnings of a custom Java and chose it anyway. */
  acceptIssues: boolean;
}

/** Another version of the installation's mod loader. */
export interface SetInstanceLoaderPayload {
  instanceId: string;
  version: string;
  /** Another loader in its place: only Forge and Cleanroom on 1.12.2 trade places. */
  kind?: LoaderKind;
  /** The change goes on without copying the worlds first. */
  withoutCopy?: boolean;
}

/** Mod loaders the launcher installs. */
export type LoaderKind =
  | 'fabric'
  | 'quilt'
  | 'legacyfabric'
  | 'forge'
  | 'neoforge'
  | 'optifine'
  | 'liteloader'
  | 'cleanroom'
  | 'ornithe'
  | 'ornithequilt'
  | 'babric'
  | 'modloader'
  /** Forge 1.7.10 on LWJGL 3 and a current Java (GT New Horizons). */
  | 'lwjgl3ify'
  /** LabyMod 4's client, from the reviewed builds of `shared/labymod.json`. */
  | 'labymod';

/** A loader and its exact version. */
export interface LoaderChoice {
  kind: LoaderKind;
  /** The loader's own id, e.g. `0.16.14`, `1.21.1-52.1.0` (Forge) or `21.1.262`. */
  version: string;
}

/** One loader version for the picker, newest first. */
export interface LoaderVersion {
  id: string;
  /** What people call it, e.g. Forge `52.1.0`. */
  label: string;
  stable: boolean;
  recommended: boolean;
}

export interface SettingsView {
  theme: Theme;
  duringGameMode: DuringGameMode;
  selectedInstanceId: string | null;
  defaultMaxHeapMib: number | null;
  defaultResolution: Resolution;
  /** New installations start the game in fullscreen. */
  defaultFullscreen: boolean;
  /** Installations open the console when the game starts. */
  defaultOpenConsole: boolean;
  /** Compatibility mode shared by installations; null where this computer
   * cannot take it. */
  defaultCompat?: boolean | null;
  /** The game's resolution on a phone shared by installations; left out by a
   * core before it. */
  defaultPhoneResolution?: PhoneResolution;
  javaProvider: JavaProvider;
  language: Language;
  /** Back up the worlds a game session changed, after it ends. */
  backupAfterPlay: boolean;
  /** Automatic backups kept per world. */
  backupKeep: number;
  /** The connection is metered: big downloads ask first. */
  metered: boolean;
  /** Downloads of at least this many MiB ask first; 0 asks before every download. */
  meteredWarnMib: number;
  /** Monthly traffic limit in MiB; 0 is no limit. */
  monthlyLimitMib: number;
  /** Anonymous statistics without IDs, with the counts of crashes; on
   * unless the player turns them off. */
  stats: boolean;
  /** The line about the statistics was read. */
  statsNoticeSeen: boolean;
  /** A short sound for a new chat message or friend request. */
  chatSound: boolean;
  /** A system notification for one while the launcher is not in front. */
  chatNotifications: boolean;
  /** Share the public multiplayer server address in friends presence (opt-in, default false). */
  friendsShareServer: boolean;
  /** A system notification to the owner when a friend wakes a world kept open. */
  wakeNotifications: boolean;
  /** The launcher account plays offline in the full game instead of the demo
   * (only while a Microsoft account that owns Minecraft is signed in). */
  launcherAccountOffline: boolean;
  /** The same for the profiles without an account. */
  notokenOffline: boolean;
  /** Random ID sent with crash reports only; null until the first report. */
  installId: string | null;
  /** Where downloads come from. */
  downloadSource: DownloadSource;
  /** Public mirrors of game files may serve files with a known hash. */
  publicMirrors: boolean;
  /** The way to our servers: `automatic`, `cloudflare` or an edge's id. */
  serverRoute: string;
  /** Launcher updates: install on close, only tell, or never check. */
  updateMode: UpdateMode;
  /** Stable versions, or beta ones first. */
  updateChannel: UpdateChannel;
  /** The screen opened at start. */
  startView: StartView;
  /** The last start screen opened, for `startView: 'last'`. */
  lastView: RememberedView;
  /** The start page feed. */
  feed: FeedSettings;
  /** Worlds connect through the relay only, never directly (W10). */
  worldsRelayOnly: boolean;
  /** The theme and what holds for every theme. */
  appearance: Appearance;
  /** The first start: welcome, «Where to start» and hints. */
  onboarding: Onboarding;
  /** What closing the main window does: asks the first time, then the tray or quit. */
  closeWindow: CloseWindow;
  /** Closing the window while a world is open to friends asks first. */
  askWhenHosting: boolean;
  /** The launcher starts with the system, into the tray. */
  startWithSystem: boolean;
  /** The running game shows in the player's Discord status. */
  discordPresence: boolean;
  /** The status also names the installation. */
  discordBuildName: boolean;
  /** The status also names a public server. */
  discordServer: boolean;
  /** The status also shows the last advancement for 10 minutes. */
  discordAdvancement: boolean;
  /** This build has the Discord application's ID: without it nothing is shown. */
  discordAvailable: boolean;
  /** Minecraft's first-start accessibility screen is skipped when no screen reader is on. */
  skipAccessibilityScreen: boolean;
  /** Game settings shared by every installation. */
  gameSettings: GameSettingsChoice;
  /** This system shows the launcher's tray icon. */
  tray: boolean;
  /** Voice calls with friends. */
  voice: VoiceSettings;
  /** The player's labels for installations. */
  instanceLabels: InstanceLabel[];
  /** The groups folded in the list of installations; '' is the one without a group. */
  collapsedGroups: string[];
  writable: boolean;
}

/** When the microphone is open in a call. */
export type VoiceActivation = 'voice' | 'push' | 'always';

/** Settings → Voice. */
export interface VoiceSettings {
  /** Device IDs; null for the system's default. */
  input: string | null;
  output: string | null;
  activation: VoiceActivation;
  /** The level that opens the microphone by voice, in dBFS (−80 to 0). */
  thresholdDb: number;
  noiseSuppression: boolean;
  /** Automatic gain control: levels quiet and loud microphones. */
  autoGain: boolean;
  /** Percent, 0 to 200. */
  inputVolume: number;
  outputVolume: number;
  /** Calls through the relay only, never directly. */
  relayOnly: boolean;
  /** The push-to-talk key's name (voice::key in the core); null until one is chosen. */
  pushKey: string | null;
  /** Global hotkey to toggle microphone mute during a call; null until chosen. */
  muteKey: string | null;
  /** Global hotkey to toggle deafen during a call; null until chosen. */
  deafenKey: string | null;
}

/** Changes to the voice settings; `''` for a device or a key clears it. */
export type VoiceSettingsPatch = Partial<
  Omit<VoiceSettings, 'input' | 'output' | 'pushKey' | 'muteKey' | 'deafenKey'>
> & {
  input?: string;
  output?: string;
  pushKey?: string;
  muteKey?: string;
  deafenKey?: string;
};

/** A microphone or speakers the system has. */
export interface VoiceDevice {
  id: string;
  name: string;
  default: boolean;
}

export interface VoiceDevices {
  inputs: VoiceDevice[];
  outputs: VoiceDevice[];
}

/** Why a call or the microphone check failed. */
export type VoiceProblem =
  | 'signed_out'
  | 'email_not_confirmed'
  | 'network'
  | 'not_friends'
  | 'muted'
  | 'full'
  | 'too_many'
  | 'invalid'
  | 'server'
  | 'no_microphone'
  | 'no_speakers'
  | 'microphone_denied'
  | 'device_busy'
  | 'device_gone'
  | 'device_failed';

export const VOICE_PROBLEMS: readonly VoiceProblem[] = [
  'signed_out',
  'email_not_confirmed',
  'network',
  'not_friends',
  'muted',
  'full',
  'too_many',
  'invalid',
  'server',
  'no_microphone',
  'no_speakers',
  'microphone_denied',
  'device_busy',
  'device_gone',
  'device_failed',
];

/** How the call (or the microphone check) stands, in `voice://state`. */
export interface VoiceState {
  /** The room whose call the player sits in. */
  room: string | null;
  testing: boolean;
  muted: boolean;
  deafened: boolean;
  /** The microphone's level, dBFS. */
  levelDb: number;
  /** The player's sound goes out now. */
  speaking: boolean;
  /** Friends heard now, by account. */
  speakers: string[];
  /** Friends whose microphone is off. */
  mutedPeers: string[];
  /** How each connected friend is reached. */
  paths: Record<string, 'direct' | 'relay'>;
  problem: VoiceProblem | null;
  /** The push-to-talk key is heard only in the launcher's window. */
  keyWindowOnly: boolean;
}

/** One seat of a call, as the server shows it to this account. */
export interface CallSeat {
  id: string;
  /** Unix seconds. */
  joined: number;
  /** Only for those sitting in the call. */
  endpoint?: string;
}

/** A room's call, as the server shows it to this account. */
export interface CallView {
  id: string;
  room: string;
  /** Between two friends (it rings), or a group's. */
  direct: boolean;
  caller: string;
  started: number;
  ringing: boolean;
  talkingSince: number | null;
  seats: CallSeat[];
  seatsMax: number;
}

/** A step of «Where to start» marked when done; the name and the first
 * installation are read from the players and the installations. */
export type OnboardingTask = 'mod' | 'skin' | 'world' | 'theme';

/** A screen with a hint the first time it opens. */
/** `phone_move`: the home card of a move from another phone launcher. */
export type HintScreen = 'mods' | 'skins' | 'phone_move' | 'sandbox';

/** The first start. */
export interface Onboarding {
  /** The welcome was gone through. */
  welcomeDone: boolean;
  /** «Where to start» shows on the feed. */
  checklist: boolean;
  done: OnboardingTask[];
  hintsSeen: HintScreen[];
}

/** One change of the first start; a step or a hint is only ever added. */
export interface OnboardingPatch {
  welcomeDone?: boolean;
  checklist?: boolean;
  done?: OnboardingTask;
  hintSeen?: HintScreen;
}

/** Screens the launcher can open at start; `last` is the one open last time.
 * The core checks the value against this closed set. */
export type StartView = 'feed' | 'home' | 'mods' | 'skins' | 'account' | 'last';
/** A start screen that can be remembered as the last one opened. */
export type RememberedView = Exclude<StartView, 'last'>;

export type UpdateMode = 'auto' | 'notify' | 'off';
export type UpdateChannel = 'stable' | 'beta';

/** Where a launcher update stands. */
/** Where a macOS launcher runs from when it should be in «Applications». */
export type AppPlace = 'diskImage' | 'translocated';

/** What "Move and open" did. */
export type MovedToApplications =
  'opening' | 'busy' | 'otherApp' | 'copyFailed' | 'checkFailed' | 'notMisplaced';

/** Linux AppImage: whether to offer the application menu entry. */
export type AppMenuOffer = 'ask';

/** What "Add to the menu" did. */
export type AddedToAppMenu = 'added' | 'notOurs' | 'failed';

/** How the application itself goes after "Remove the launcher" (`leave::AppPlace`). */
export type LeaveAppPlace =
  | { kind: 'macApp'; path: string }
  | { kind: 'package'; command: string }
  | { kind: 'appImage'; path: string }
  | { kind: 'uninstaller' }
  | { kind: 'folder'; path: string };

/** What "Remove the launcher" did (`leave::Done`). */
export interface LeaveDone {
  place: LeaveAppPlace;
  /** The data and the launcher's own folders are erased once it quits. */
  erasing: boolean;
}

/** What "Remove the launcher from this computer" would erase (`leave::Preview`). */
export interface LeavePreview {
  place: LeaveAppPlace;
  dataPath: string;
  dataBytes: number;
  /** The data folder is the launcher's own and is erased. */
  dataErasable: boolean;
}

/** Steam on this computer and our tiles in it (src-tauri/src/steam/mod.rs `State`). */
export interface SteamState {
  found: boolean;
  running: boolean;
  /** The launcher can close Steam itself; on macOS the player quits it. */
  canClose: boolean;
  /** Installations with a tile. */
  instances: string[];
  launcher: boolean;
  /** Tiles that run a launcher AppImage no longer there. */
  stale: number;
  steamos: boolean;
  /** Steam's file is not one the launcher understands: nothing is written. */
  unreadable: boolean;
}

/** A tile's covers as the core takes them: PNG files in base64. */
export interface SteamCoversPayload {
  portrait?: string;
  wide?: string;
  hero?: string;
  logo?: string;
  icon?: string;
}

/** How adding or removing a tile went. */
export type SteamOutcome = 'done' | 'steamOpen' | 'notFound' | 'unreadable' | 'failed';

export type UpdatePhase = 'idle' | 'available' | 'downloading' | 'ready' | 'notice' | 'failed';

/** How this copy of the launcher receives updates (`update::InstallKind`). */
export type UpdateInstallKind =
  'self' | 'deb' | 'rpm' | 'zypper' | 'flatpak' | 'external' | 'store';

/** The room an update waits for, on the disk that is short of it. */
export interface UpdateSpace {
  need: number;
  free: number;
  /** The launcher's data is on that disk: clearing or moving it makes room. */
  dataDisk: boolean;
  /** The disk's name on Windows ("C:"). */
  disk: string | null;
}

export interface UpdateView {
  /** This build has the update key and looks for updates. */
  configured: boolean;
  phase: UpdatePhase;
  version: string | null;
  /** Release notes by language tag; `en` is the fallback. */
  notes: Record<string, string>;
  mandatory: boolean;
  /** Where to get the version by hand. */
  downloadUrl: string | null;
  downloaded: number;
  total: number | null;
  /** Why the last step failed. */
  error: 'network' | 'signature' | 'install' | 'storage' | 'blocked' | 'conflict' | null;
  /** Why there is no room (`storage`), when the launcher measured it; the update goes on by
   * itself once there is. */
  space: UpdateSpace | null;
  /** Notes of the version now running, shown once after an update. */
  whatsNew: { version: string; notes: Record<string, string> } | null;
  /** The launcher went back to `version`: `failed` did not start. */
  rolledBack: { failed: string; version: string } | null;
  /** A phone may not install apps from the launcher yet: show how to allow it. */
  needsPermission: boolean;
  /** How this install receives updates (self-updating vs .deb/.rpm/Flatpak/external). */
  installKind: UpdateInstallKind;
  /** macOS: running from a read-only disk image or App Translocation, so self-updates wait. */
  misplaced: AppPlace | null;
  /** A copy moved out of its installed folder: it installs only with Restart now. */
  restartOnly: boolean;
}

/** Origins with the mirror as fallback, the mirror first, or never the mirror. */
export type DownloadSource = 'automatic' | 'mirror_first' | 'origin_only';

/** Why the way to our servers in use is the one in use. */
export type RouteWhy =
  | 'not_measured'
  | 'kept'
  | 'cloudflare_works'
  | 'cloudflare_failed'
  | 'edge_faster'
  | 'nothing_answered'
  | 'no_edges'
  | 'picked'
  | 'picked_unlisted';

/** An edge of the signed list: its id and the catalog key of its name. */
export interface RouteEdge {
  id: string;
  label: string;
}

/** The ways to our servers and the one in use. */
export interface RouteView {
  /** The edge in use, null for Cloudflare. */
  current: string | null;
  why: RouteWhy;
  edges: RouteEdge[];
}

/** Who plays: a Microsoft account (Minecraft profile ID), a no-token profile
 * or the launcher account. */
export type ProfileRef =
  | { kind: 'microsoft'; id: string }
  | { kind: 'notoken'; id: string }
  | { kind: 'launcher'; id: string };

/** What went wrong with the launcher account. */
export type LauncherAccountProblem =
  | 'network'
  | 'sign_in_again'
  | 'nick_taken'
  | 'nick_reserved'
  | 'nick_invalid'
  | 'too_many'
  | 'vault'
  | 'not_saved'
  | 'declined'
  | 'code_expired'
  | 'email_invalid'
  | 'email_no_mail'
  | 'adult_own_email'
  | 'adult_kept'
  | 'wrong_password'
  | 'email_taken'
  | 'password_needed'
  | 'held'
  | 'second_factor'
  | 'email_not_confirmed'
  | 'server';

export const LAUNCHER_ACCOUNT_PROBLEMS: readonly LauncherAccountProblem[] = [
  'network',
  'sign_in_again',
  'nick_taken',
  'nick_reserved',
  'nick_invalid',
  'too_many',
  'vault',
  'not_saved',
  'declined',
  'code_expired',
  'email_invalid',
  'email_no_mail',
  'adult_own_email',
  'adult_kept',
  'wrong_password',
  'email_taken',
  'password_needed',
  'held',
  'second_factor',
  'email_not_confirmed',
  'server',
];

/** The launcher account's address as the service has it; never kept by the launcher. */
export interface LauncherAccountEmail {
  email: string;
  /** A letter to it came back: no such mailbox. */
  bounced: boolean;
  /** The last letter did not fit: the mailbox is full. */
  full: boolean;
  /** Letters take hours right now. */
  late: boolean;
}

/** The launcher account at oauth.lapi.sh. Never contains tokens. */
export interface LauncherAccountView {
  /** Signed in on this computer. */
  id: string | null;
  nick: string | null;
  emailVerified: boolean;
  /** The sign-in window is open. */
  signingIn: boolean;
  /** The saved sign-in no longer works. */
  needsSignIn: boolean;
  problem: LauncherAccountProblem | null;
  /** A sign-in from a phone waits for its code; the code itself is never here. */
  phoneOperationId: string | null;
}

/** How the launcher account gets back in without its email: what the account
 * service keeps for it, never an address in full. */
export interface AccountSafetyView {
  hasPassword: boolean;
  /** A grown-up's email for recovery, masked (`m•••@mail.ru`). */
  adultEmail: {
    masked: string;
    confirmed: boolean;
    /** When it goes (RFC 3339), if its removal was asked: a week, so a thief cannot. */
    leaves: string | null;
  } | null;
  /** When the recovery code was made (RFC 3339); the code itself is shown once. */
  codeMade: string | null;
  /** Devices whose launcher keeps a key for this account, newest use first. */
  devices: AccountDevice[];
  /** A recovery from a known device waiting to finish, which the owner can stop. */
  recovery: AccountRecoveryAsk | null;
  /** Two-factor authenticator app state. */
  totp: {
    enabled: boolean;
    added: string | null;
    backupCodesLeft: number;
  };
  /** Registered passkeys. */
  passkeys: {
    id: string;
    name: string;
    synced: boolean;
    created: string | null;
    lastUsed: string | null;
  }[];
  /** Connected third-party sign-in providers. */
  social: {
    provider: string;
    maskedEmail: string;
    linked: string | null;
    lastUsed: string | null;
  }[];
}

export interface AccountDevice {
  id: string;
  /** What the device calls itself, such as `Windows (x86_64)`; shown as text. */
  name: string;
  kind: 'computer' | 'phone';
  /** RFC 3339. */
  lastUsed: string | null;
  /** This launcher's own key. */
  current: boolean;
}

export interface AccountRecoveryAsk {
  id: string;
  /** Two letters, `XX` unknown. */
  country: string;
  device: string;
  /** When it finishes unless stopped (RFC 3339). */
  ends: string;
}

/** Which computer a sign-in code asks for, for the phone's confirmation. */
export interface ComputerAsking {
  /** Such as `Windows (x86_64)`; shown as text. */
  device: string;
  /** RFC 3339. */
  askedAt: string;
  /** Where it asked from and where this phone is: two letters, `XX` unknown. */
  country: string;
  here: string;
  /** They differ: confirming takes "Sign in anyway". */
  otherCountry: boolean;
}

/** A launcher account sign-in from a phone (`launcher_account_phone_begin`):
 * only for the window that asked; never stored or sent anywhere. */
export interface LauncherPhoneCode {
  operationId: string;
  userCode: string;
  verificationUri: string;
  qr: Qr | null;
  /** RFC 3339. */
  expiresAt: string;
}

/** Why a friends action failed. */
export type FriendsProblem =
  | 'signed_out'
  | 'network'
  | 'no_such_nick'
  | 'no_such_invite'
  | 'yourself'
  | 'you_blocked'
  | 'limit'
  | 'too_many'
  | 'not_friends'
  | 'not_owner'
  | 'muted'
  | 'banned'
  | 'email_not_confirmed'
  | 'links_paused'
  | 'invalid'
  | 'server';

export const FRIENDS_PROBLEMS: readonly FriendsProblem[] = [
  'signed_out',
  'network',
  'no_such_nick',
  'no_such_invite',
  'yourself',
  'you_blocked',
  'limit',
  'too_many',
  'not_friends',
  'not_owner',
  'muted',
  'banned',
  'email_not_confirmed',
  'links_paused',
  'invalid',
  'server',
];

/** The messengers an invite goes through (`src-tauri/src/friends/invite.rs` `Place`). */
export type InvitePlace =
  | 'vk'
  | 'telegram'
  | 'whatsapp'
  | 'line'
  | 'viber'
  | 'messenger'
  | 'kakaotalk'
  | 'zalo'
  | 'wechat'
  | 'qq';

/** The player's own invite link. */
export interface FriendInvite {
  code: string;
  link: string;
  /** How often its page opened, and how many who came by it are friends now. */
  opened: number;
  joined: number;
  /** How many of them count for the rewards so far. */
  played: number;
  /** The achievements they bring, and how many friends each takes. */
  rewards: { id: string; need: number }[];
  /** Who came by it, the newest first: counted for the rewards, yet to play, or not new
   * to Fenek. */
  guests: { nick: string; state: 'counted' | 'waits' | 'known' }[];
  /** The messengers of the player's country; `opens`: with the message written, else the
   * invite is copied to paste there. */
  places: { place: InvitePlace; opens: boolean }[];
}

/** Who invites the player by the link they came with. */
export interface InviteHost {
  id: string;
  nick: string;
  friends: boolean;
}

/** What went wrong asking Fenek, the AI helper in Friends. */
export type FenekProblem =
  | 'signed_out'
  | 'network'
  | 'away'
  | 'waiting'
  | 'limit'
  | 'busy'
  | 'slow'
  | 'muted'
  | 'banned'
  | 'email_not_confirmed'
  | 'invalid'
  | 'server';

export const FENEK_PROBLEMS: readonly FenekProblem[] = [
  'signed_out',
  'network',
  'away',
  'waiting',
  'limit',
  'busy',
  'slow',
  'muted',
  'banned',
  'email_not_confirmed',
  'invalid',
  'server',
];

/** The launcher's buttons one of Fenek's answers may carry. */
export type FenekAction =
  | 'open_mods'
  | 'open_installations'
  | 'open_friends'
  | 'open_settings'
  | 'open_accounts'
  | 'ask_team';

/** A turn of the conversation with Fenek that a question takes with it. */
export interface FenekTurn {
  who: 'player' | 'fenek';
  text: string;
  /** The friends service's mark on Fenek's words; empty for the player's. */
  mark: string;
}

/** Fenek's answer, checked by the core. */
/** What a player says was wrong with an answer they send to the team. */
export type FenekReason = 'off_topic' | 'not_worked' | 'unclear';

export interface FenekAnswer {
  /** Words, or one of the catalog's fixed texts. */
  kind: 'words' | 'fallback' | 'safety' | 'off';
  text: string;
  /** A help page of the site (`/<tag>/help/mods/`) and its title, or empty. */
  link: string;
  title: string;
  action: FenekAction | '';
  mark: string;
  /** The launcher's screen and part a step of the answer's help page shows ("Show me"),
   * only one the core shows. */
  show?: FenekShot | null;
  /** The catalog project the player asked about, shown as a card. */
  project?: FenekProject | null;
  /** The projects Fenek recommends when the player named none, at most three. */
  cards?: FenekProject[];
  /** What the launcher may do on the player's press (`shared/fenek-actions.json`). */
  act?: FenekAct | null;
}

/** What one of Fenek's answers offers to do in the launcher, the player pressing first. */
export interface FenekAct {
  kind: FenekActKind;
  /** A launcher language's tag, a theme, `on` or `off`, memory in MiB or `auto`, a Java
   * version, a mod's name, a game folder, a way to draw or a game for a new installation
   * (`<version>` or `<version> <loader>`); empty for an action that takes none. */
  value: string;
  /** The installation the player named for it; left out for the one chosen. */
  place?: string;
}

export type FenekActKind =
  | 'language'
  | 'theme'
  | 'smooth_play'
  | 'install'
  | 'memory'
  | 'gamepad'
  | 'compat_mode'
  | 'java'
  | 'disable_mod'
  | 'enable_mod'
  | 'repair'
  | 'open_folder'
  | 'new_installation'
  | 'graphics'
  | 'update_mods'
  | 'copy_installation'
  | 'chat_sound'
  | 'notifications'
  | 'launcher_gamepad'
  | 'crash_window'
  | 'fullscreen'
  | 'window_size'
  | 'console'
  | 'own_game_settings'
  | 'rename_installation'
  | 'during_game'
  | 'start_with_system'
  | 'discord_status'
  | 'metered'
  | 'launcher_update'
  | 'backup_installation'
  | 'invite_friends'
  | 'pack_code'
  | 'bring_in'
  | 'diagnostics'
  | 'wear_cosmetic'
  | 'wear_cape'
  | 'backup_world';

/** A catalog project one of Fenek's answers offers. */
export interface FenekProject {
  kind: ModsKind;
  slug: string;
  title: string;
}

/** A guide's screen and the part of it to ring (shared/help-guide.json). */
export interface FenekShot {
  screen: string;
  ring: string;
}

/** The way to a screen Fenek shows, as the core keeps it: only steps that open things. */
export interface FenekWay {
  launcher: string;
  open: GuideStep[];
  ring: GuideRing;
}

/** The signed-in player's chosen presence mode. */
export type PresenceMode = 'online' | 'dnd' | 'invisible';

/** Presence state visible to friends (invisible appears as offline). */
export type FriendStatus = 'online' | 'dnd' | 'offline';

/** Structured rich presence for what a friend is currently playing. */
export interface FriendActivity {
  kind: 'game' | 'world' | 'server';
  version?: string | null;
  loader?: LoaderKind | null;
  worldRoom?: string | null;
  worldName?: string | null;
  server?: string | null;
}

/** Someone in a friends list; `at` is when (Unix seconds) they became one. */
export interface FriendPerson {
  id: string;
  nick: string;
  at: number;
  /** A friend with the launcher open (unless they hide it). */
  online: boolean;
  /** Online, do-not-disturb, or offline; older servers omit it. */
  status?: FriendStatus;
  /** What a friend plays now, as their launcher names it. */
  playing: string | null;
  /** Structured activity (world UUID, version/loader, or opted-in public server). */
  activity?: FriendActivity | null;
  /** The achievements a friend shows by the nick, by id. */
  badges?: string[];
}

/** A mute or ban a moderator put on the account; `until` 0 is for good. */
export interface FriendsSanction {
  kind: 'mute' | 'ban';
  until: number;
}

export interface RoomMember {
  id: string;
  nick: string;
}

/** One reaction chip on a chat message: the emoji or emote ID and who added it. */
/** What a reaction press did (`friends_react`): `replaced` is the player's own oldest
 * reaction that gave way, when the message already had the most one player may add. */
export interface Reacted {
  added: boolean;
  replaced: string | null;
}

export interface MessageReaction {
  emoji: string;
  users: string[];
}

/** A chat message as the friends server stored it; `body` is plain text. */
export interface ChatMessage {
  id: number;
  room: string;
  sender: string;
  body: string;
  /** Unix seconds. */
  created: number;
  /** `call` for the line an ended call leaves: `body` is `missed` or
   * the seconds talked, `sender` who started it. `shot` for a screenshot sent to
   * friends: `body` is its JSON (size, sha256, width, height, endpoint). `pack` for a
   * modpack shared by code: `body` is `{"code":"K7QM3XRP"}` and nothing else.
   * `emote` for a built-in Fenek sticker (`shared/chat-emotes.json`): `body` is its ID.
   * Absent for what people wrote. */
  kind?: 'call' | 'shot' | 'pack' | 'emote';
  /** Its sender spread one site to many rooms in a few minutes, as a taken-over
   * account does (the friends service decides). */
  suspect?: boolean;
  /** It names a Microsoft sign-in page next to a code (the friends service
   * decides): its reader and its sender are warned, nothing is blocked. */
  deviceCode?: boolean;
  /** A screenshot's (`shot`): the accounts that have fetched it so far. */
  fetchedBy?: string[];
  /** Reactions on this message, grouped by emoji or emote ID. */
  reactions?: MessageReaction[];
  /** Unix seconds when the author last edited this message (`0` or absent if never edited). */
  editedAt?: number;
  /** ID of the message this message replies to, if any. */
  replyTo?: number;
  /** Snapshot preview of the replied-to message (or null when deleted/unavailable). */
  reply?: ReplyPreview | null;
}

/** A message its author edited, as the friends service says it. */
export interface EditedMessage {
  room: string;
  message: number;
  body: string;
  editedAt: number;
  /** Both warnings always come, so an edit clears one as well as sets it. */
  deviceCode: boolean;
  suspect: boolean;
}

/** Compact preview of a message referenced by `replyTo`. */
export interface ReplyPreview {
  id: number;
  sender: string;
  body: string;
  kind?: 'call' | 'shot' | 'pack' | 'emote';
}

/** Why a screenshot could not be sent or fetched ("Screenshot to a friend"). */
export type ShotProblem =
  | 'signedOut'
  | 'emailNotConfirmed'
  | 'network'
  | 'notFriends'
  | 'muted'
  | 'tooMany'
  | 'unreadable'
  | 'mismatch'
  | 'expired'
  | 'invalid'
  | 'server';

export const SHOT_PROBLEMS: readonly ShotProblem[] = [
  'signedOut',
  'emailNotConfirmed',
  'network',
  'notFriends',
  'muted',
  'tooMany',
  'unreadable',
  'mismatch',
  'expired',
  'invalid',
  'server',
];

/** A friend's screenshot is here (`ready`), or its sender's launcher is away and it
 * is tried again until `shots://ready` says it came (`waiting`). */
export type ShotFetched = 'ready' | 'waiting';

export interface ChatRoom {
  id: string;
  /** Two friends, or a group of three or more. */
  kind: 'direct' | 'group';
  name: string;
  owner: string;
  members: RoomMember[];
  last: ChatMessage | null;
  unread: number;
  /** Per-room mute state for this player: `0`/absent = unmuted, `-1` = muted forever, `>0` = Unix seconds. */
  mutedUntil?: number;
}

/** A friend's status in Minecraft's own friends list. */
export type McStatus =
  | 'online'
  | 'playingOffline'
  | 'playingRealms'
  | 'playingServer'
  | 'playingHostedServer'
  | 'offline';

/** A player in Minecraft's friends list: 32 hex digits and a Minecraft name. */
export interface McPerson {
  id: string;
  name: string;
}

export interface McFriend extends McPerson {
  status: McStatus;
  /** When the status last changed, in seconds since 1970. */
  since: number | null;
}

/** A sign-in that needs one more step before its account can play: a nick in
 * Minecraft, or first an Xbox profile made once at xbox.com. */
export type NickSetup = 'nick' | 'xbox';

/** What Minecraft says of a nick (`nick_check`). */
export type NickStatus = 'available' | 'taken' | 'not_allowed';

export interface NickCheck {
  name: string;
  status: NickStatus;
  /** It looks like a real name with an age or a year: a quiet hint, never a refusal. */
  personal: boolean;
}

/** Why a nick could not be checked, made or changed. */
export type NickProblem =
  | 'no_account'
  | 'sign_in'
  | 'network'
  | 'rate_limited'
  | 'taken'
  | 'not_allowed'
  | 'too_soon'
  | 'refused'
  | 'server';

/** The nick window's account (`nick_view`). */
export interface NickView {
  /** Null: the account just signed in, without a nick yet. */
  profileId: string | null;
  /** The nick now; null while there is none. */
  current: string | null;
  /** Minecraft allows a new nick now (always true without one). */
  changeAllowed: boolean;
  /** When it can change again (ISO 8601), while it cannot now and Minecraft says when. */
  nextChange: string | null;
  /** Nicks this account had, kept on this device, newest first. */
  earlier: string[];
}

/** What the "Minecraft" tab shows (`mc-friends://state`). */
/** Why a change of the Minecraft skin or cape did not go. */
export type McSkinProblem =
  | 'no_account'
  | 'sign_in'
  | 'network'
  | 'no_minecraft'
  | 'rate_limited'
  | 'refused'
  | 'not_a_skin'
  | 'gone'
  | 'server';

/** What a Microsoft account wears in Minecraft itself (`mc_skin_state`). */
export interface McSkinView {
  accounts: McPerson[];
  account: McPerson;
  /** Null while Minecraft draws a default skin. */
  skin: { src: string | null; slim: boolean } | null;
  capes: { id: string; name: string; src: string | null; worn: boolean }[];
  /** Skins worn before, kept on this computer, newest first; `at` in seconds. */
  history: { key: string; src: string; slim: boolean; at: number }[];
  /** Changed on minecraft.net (or elsewhere) since the launcher last put one on. */
  changedElsewhere: boolean;
}

/** What `mc_skin_wear` puts on: the core's picked skin, or a texture of ours by hash. */
export type McSkinSource =
  { from: 'picked'; slim: boolean } | { from: 'texture'; hash: string; slim: boolean };

export interface McFriendsView {
  shown: 'off' | 'noAccount' | 'listOff' | 'playing' | 'loading' | 'ready';
  problem: 'signIn' | 'notAllowed' | 'unreachable' | null;
  account: McPerson | null;
  accounts: McPerson[];
  friends: McFriend[];
  incoming: McPerson[];
  outgoing: McPerson[];
  prefs: { friends: boolean; acceptInvites: boolean } | null;
  updated: number | null;
}

export type McFriendsAction = 'request' | 'accept' | 'decline' | 'cancel' | 'remove';

export const MC_ACT_PROBLEMS = [
  'off',
  'playing',
  'noAccount',
  'badTarget',
  'unknownPlayer',
  'cannotAddSelf',
  'refused',
  'signIn',
  'notAllowed',
  'unreachable',
] as const;
export type McActProblem = (typeof MC_ACT_PROBLEMS)[number];

/** Friends and chats of the launcher account (friends.lapi.sh). */
export interface FriendsView {
  signedIn: boolean;
  /** The live connection is open. */
  connected: boolean;
  me: RoomMember | null;
  friends: FriendPerson[];
  incoming: FriendPerson[];
  outgoing: FriendPerson[];
  blocked: FriendPerson[];
  rooms: ChatRoom[];
  unread: number;
  /** Friends see that this account is online. */
  visible: boolean;
  /** Chosen presence mode (online, dnd, invisible); older cores omit it. */
  status?: PresenceMode;
  sanction: FriendsSanction | null;
  problem: FriendsProblem | null;
  /** The achievements this account shows its friends by the nick; older cores omit it. */
  badges?: string[];
  /** What the team wrote to this account in Fenek's chat, oldest first; the unread ones are
   * counted in `unread`. */
  fenekReplies?: FenekReply[];
}

/** The team's reply to a complaint about one of Fenek's answers, or a message the
 * team sent first. */
export interface FenekReply {
  id: number;
  /** It answers a complaint. */
  report: boolean;
  /** The player's question the answer was for, or empty. */
  question: string;
  text: string;
  /** The place its "Show me" button opens, or null. */
  show: FenekShot | null;
  /** When it was written (Unix seconds). */
  at: number;
  seen: boolean;
}

export type FriendAction = 'accept' | 'decline' | 'cancel' | 'remove' | 'block' | 'unblock';

/** The launcher account's skin or cape (skins.lapi.sh). */
export type SkinKind = 'skin' | 'cape';

/** Why a skins action failed; the service's refusals keep its codes. */
export type SkinsProblem =
  | 'signed_out'
  | 'network'
  | 'unreadable'
  | 'bad_png'
  | 'bad_size'
  | 'bad_frames'
  | 'bad_frame_ms'
  | 'bad_model'
  | 'too_large'
  | 'too_many_frames'
  | 'rate_limited'
  | 'uploads_blocked'
  /** The moderators removed this very picture. */
  | 'banned'
  | 'invalid'
  | 'not_saved'
  | 'not_found'
  | 'wardrobe_full'
  | 'nothing_worn'
  | 'bad_name'
  | 'gone'
  | 'already_sent'
  | 'too_many_waiting'
  | 'not_own'
  /** A cosmetic that is a reward or a gift the account has not got yet. */
  | 'locked'
  /** The page's own (fixFile.ts), never the core's: a cape given as a skin, and the
   * other way round. */
  | 'looks_like_cape'
  | 'looks_like_skin'
  | 'server';

export const SKINS_PROBLEMS: readonly SkinsProblem[] = [
  'signed_out',
  'network',
  'unreadable',
  'bad_png',
  'bad_size',
  'bad_frames',
  'bad_frame_ms',
  'bad_model',
  'too_large',
  'too_many_frames',
  'rate_limited',
  'uploads_blocked',
  'banned',
  'invalid',
  'not_saved',
  'not_found',
  'wardrobe_full',
  'nothing_worn',
  'bad_name',
  'gone',
  'already_sent',
  'too_many_waiting',
  'not_own',
  'locked',
  'looks_like_cape',
  'looks_like_skin',
  'server',
];

/** Where a 3D cosmetic sits. */
export type DecorSlot =
  'head' | 'face' | 'neck' | 'shoulder' | 'chest' | 'back' | 'waist' | 'arm' | 'tail';

/** One item of the cosmetics' catalog; files are named by their SHA-256. */
export interface DecorItem {
  id: string;
  slot: DecorSlot;
  /** Free for all, a reward for playing, given by hand, or a trophy's own shape. */
  unlock: 'free' | 'reward' | 'special' | 'trophy';
  /** What opens it: a launcher achievement, an advancement or a whole tab
   * (`tab:` and its root advancement). */
  achievement: string | null;
  /** Whether it takes the skin's colours, or keeps its own. */
  autoColour: boolean;
  preview: string;
  model: string;
  /** The model for slim (3-pixel) arms, for an arm or shoulder item that has one. */
  slim: string | null;
  texture: {
    hash: string;
    width: number;
    height: number;
    frames: number;
    frameMs: number[];
  };
  slots: string | null;
  /** A trophy item's place. */
  place: 'head' | 'chest' | 'back' | 'hip' | null;
  /** A hip trophy item's model for the other hip; `left`: the item as drawn (`model`)
   * hangs on the left hip. */
  otherHip: { model: string; left: boolean } | null;
}

export interface DecorCatalog {
  /** What a player picks to wear. */
  items: DecorItem[];
  /** The trophies' own shapes, worn only as a trophy. */
  trophyItems: DecorItem[];
  /** What a trophy looks like by its game's item: `items` by ID, then the first of
   * `rules` whose ending ends the item's path (or is all of it, without the `_`), then
   * `default`. A shape is `back`, `charm` or a trophy item's ID. */
  trophyForms: TrophyForms;
}

export interface TrophyForms {
  items: Record<string, string>;
  rules: [string, string][];
  default: string;
}

/** The cosmetics the account wears, and the reward and special ones opened for it. */
export interface DecorMine {
  worn: string[];
  open: string[];
  trophies: Trophy[];
}

/** Where a trophy sits, one in each; its shape decides where. */
export type TrophyPlace = 'head' | 'chest' | 'back' | 'hip_right' | 'hip_left';
export const TROPHY_PLACES: readonly TrophyPlace[] = [
  'head',
  'chest',
  'back',
  'hip_right',
  'hip_left',
];
/** The most trophies worn at once. */
export const MAX_TROPHIES = 3;

/** A worn trophy: a game's item in small 3D, for an achievement or advancement held. */
export interface Trophy {
  /** The launcher achievement or the advancement it is for. */
  of: string;
  /** The game's item it shows (`minecraft:diamond`). */
  item: string;
  place: TrophyPlace;
}

/** A worn texture: a vertical strip of `frames` frames. */
export interface WornTexture {
  /** SHA-256 of the PNG; `skinsTexture` fetches it. */
  hash: string;
  /** Skins only: the slim (3-pixel) arms. */
  slim: boolean;
  width: number;
  height: number;
  frames: number;
  /** One per frame; empty for a single frame. */
  frameMs: number[];
  /** The account's own, while the skin check is on: others do not see it
   * yet. Null (or absent) once it passed, or for anyone else's. */
  check?: SkinCheck | null;
}

/** Where the skin check is with a worn picture: not looked at yet, or held for a
 * moderator. */
export type SkinCheck = 'waiting' | 'held';

/** What the account wears, and its uploads left this hour (null when the
 * service did not say). */
export interface Wardrobe {
  skin: WornTexture | null;
  cape: WornTexture | null;
  uploads: SkinUploads | null;
}

/** Uploads left of the hour's ten, and in how many seconds the count starts
 * over (0 when none was made this hour). */
export interface SkinUploads {
  left: number;
  resetSeconds: number;
  /** Uploads stopped after a banned picture: until when, in seconds since
   * 1970, or null until the launcher's owner lifts it. */
  blocked?: { until: number | null } | null;
}

/** A skin or cape kept in the wardrobe. Times are seconds since 1970; `worn` is
 * 0 for one never worn. An empty name is the interface's to fill. */
export interface WardrobeItem {
  /** 32 hex digits. */
  id: string;
  kind: SkinKind;
  name: string;
  favourite: boolean;
  created: number;
  worn: number;
  texture: WornTexture;
  /** The shown catalog entry the editor made it from (a remix); its ID and title. */
  basedOn: BasedOn | null;
  /** The recipe "Create" drew it from (skin or cape), for "Similar". */
  recipe?: OwnSkinRecipe | OwnCapeRecipe | null;
}

/** A shown catalog entry a remix was made from (stage 4). The wardrobe names
 * its ID and title; the catalog names its author, credit and licence too. */
export interface BasedOn {
  /** 12 lowercase hex digits. */
  id: string;
  title: string;
  author: string | null;
  credit: string | null;
  license: string | null;
}

/** A skin and a cape (or one of them) kept to be worn together. */
export interface WardrobeSet {
  id: string;
  name: string;
  favourite: boolean;
  created: number;
  worn: number;
  skin: WornTexture | null;
  cape: WornTexture | null;
}

/** The account's wardrobe, the same on every computer: what it wears, what it
 * keeps (newest first) and how much it may keep. */
export interface Closet {
  worn: Wardrobe;
  items: WardrobeItem[];
  sets: WardrobeSet[];
  limits: { skins: number; capes: number; sets: number };
}

/** The longest wardrobe name, in characters. */
export const WARDROBE_NAME_CHARS = 32;

/** A change to the wardrobe. Keeping what is worn and putting on what is kept
 * are never uploads. */
export type WardrobeChange =
  | { action: 'keepWorn'; kind: SkinKind; name: string }
  | { action: 'keepSet'; name: string; skinId?: string; capeId?: string }
  | { action: 'rename'; of: 'item' | 'set'; id: string; name: string }
  | { action: 'favourite'; of: 'item' | 'set'; id: string; favourite: boolean }
  | { action: 'delete'; of: 'item' | 'set'; id: string }
  | { action: 'wear'; of: 'item' | 'set'; id: string }
  /** A skin or cape of the catalog: worn or kept, never an upload. */
  | { action: 'catalogWear'; id: string }
  | { action: 'catalogKeep'; id: string; name: string };

/** The catalog's styles, as the service and the site name them. */
/** The catalog's styles, in the order the launcher shows them (catalog.rs CATEGORIES). */
export const CATALOG_CATEGORIES = [
  'girls',
  'hoodies',
  'anime',
  'animals',
  'cats',
  'warriors',
  'military',
  'mages',
  'fantasy',
  'robots',
  'mobs',
  'holidays',
  'simple',
] as const;
export type CatalogCategory = (typeof CATALOG_CATEGORIES)[number];

/** What the catalog is asked for: newest first, 48 a page. */
export interface CatalogQuery {
  kind: SkinKind;
  category?: CatalogCategory | null;
  query?: string;
  page?: number;
  /** The interface's language: an imported one comes titled in it. */
  lang?: string;
}

/** One shown skin or cape of the catalog. */
export interface CatalogEntry {
  /** 12 lowercase hex digits. */
  id: string;
  kind: SkinKind;
  category: CatalogCategory;
  /** A player's title, or an imported one's in the asked language (else the source one),
   * from its description. */
  title: string;
  /** The player who sent it, when they asked to be named. */
  author: string | null;
  /** An imported one's author, as its source names them. */
  credit: string | null;
  /** An imported one's licence (`CC-BY-SA-3.0`, …). */
  license: string | null;
  texture: WornTexture;
  /** A remix's base: both authors are named. */
  basedOn: BasedOn | null;
}

export interface CatalogPage {
  entries: CatalogEntry[];
  total: number;
  more: boolean;
}

/** The licence a player gives what they send to the catalog. */
export const CATALOG_LICENSE = 'CC-BY-SA-4.0';

/** Why a player reports a catalog entry: someone else's work, or a picture not fit
 * to show (it counts for the skin check too). */
export const CATALOG_REPORT_REASONS = ['rights', 'picture'] as const;
export type CatalogReportReason = (typeof CATALOG_REPORT_REASONS)[number];

/** Where something sent to the catalog stands. */
export type SentState = 'waiting' | 'shown' | 'refused' | 'removed';

/** A skin, cape or set the account sent to the catalog. */
export interface SentEntry {
  /** 12 lowercase hex digits. */
  id: string;
  kind: SkinKind | 'set';
  title: string;
  category: CatalogCategory;
  byNick: boolean;
  license: string | null;
  state: SentState;
  /** Seconds since 1970. */
  created: number;
  skin: WornTexture | null;
  cape: WornTexture | null;
}

/** A change to what the account sent: a wardrobe item or set sent under the licence,
 * or one taken back. */
export type CatalogMineChange =
  | {
      action: 'send';
      from: 'item' | 'set';
      id: string;
      title: string;
      category: CatalogCategory;
      byNick: boolean;
      license: typeof CATALOG_LICENSE;
    }
  | { action: 'withdraw'; id: string };

/** What importing a GIF or APNG changed: identical frames in a row joined, every
 * n-th of more than 32 frames kept, a duration brought within 50–10 000 ms
 * (`frame` counts from 0). */
export type ImportNote =
  | { kind: 'merged'; from: number; to: number }
  | { kind: 'everyNth'; from: number; to: number; step: number }
  | { kind: 'clamped'; frame: number; was: number; now: number }
  // What the page fixed before the core saw the file (fixFile.ts); never the core's.
  | { kind: 'converted'; format: 'jpeg' | 'webp' | 'bmp' }
  | { kind: 'cropped' | 'scaled' | 'capeCanvas' | 'leftover'; from: string; to: string }
  | { kind: 'holes'; count: number }
  | { kind: 'solidLayer' }
  | { kind: 'glowLost' }
  | { kind: 'compressed' };

/** A file picked in the native dialog as it is: its name and its bytes as base64. */
/** What a file another app opened on a phone is, by its content. */
export type OpenedKind =
  'pack' | 'world' | 'mod' | 'shaderPack' | 'resourcePack' | 'skin' | 'unknown';

/** A file another app opened in the launcher on a phone, for its sheet. */
export interface OpenedView {
  name: string;
  bytes: number;
  kind: OpenedKind;
  loader: 'fabric' | 'quilt' | 'forge' | 'neoforge' | null;
  sha1: string;
  /** A modpack the catalog knows by the file's hash. */
  pack: { projectId: string; title: string | null } | null;
  /** A mod the catalog knows. */
  inCatalog: boolean;
  /** Unified safety report (blocklist + structural archive check) for mods and packs. */
  safety?: SafetyFileReport;
}

/** Result of picking a .jar mod from the Android file picker. */
/** The game folder a file picked on the phone goes into. */
export type PhonePickFolder = 'mods' | 'resourcepacks' | 'shaderpacks';

/** The launcher's screen the phone's game screen asks for (`SCREENS` in
 * src-tauri/src/launch/phone.rs): "Invite friends" and the buttons of the game's link
 * windows, for the game that runs. */
export type PhoneScreen =
  'worlds' | 'gallery' | `${'catalog' | 'add' | 'files'}-${PhonePickFolder}`;

export interface PhonePickResult {
  added?: string;
  pending?: SafetyPrompt;
}

/** A file opened in the launcher, or why none is shown. */
export type OpenedAnswer =
  | ({ problem: 'file' } & OpenedView)
  | { problem: 'noSpace' | 'tooLarge' | 'unreadable' | 'notOpened' | 'bedrockWorld' };

export interface PickedFile {
  name: string;
  data: string;
}

/** A skin's recipe (shared/skin-recipe): our parts by name, eight
 * `#rrggbb` colours and a seed. The core checks it again before drawing. */
export interface SkinRecipe {
  body: string;
  arms: string;
  style: string;
  eyes: string;
  mouth: string;
  brows: string;
  face: string;
  hair: string;
  headwear: string;
  top: string;
  pattern: string;
  bottom: string;
  shoes: string;
  gloves: string;
  extra: string;
  colors: {
    skin: string;
    hair: string;
    eyes: string;
    top: string;
    top2: string;
    bottom: string;
    shoes: string;
    accent: string;
  };
  seed: number;
  /** Parts that came later, left out (none) of older recipes. */
  ears?: string;
  wings?: string;
  tail?: string;
  odd?: string;
  /** A chest print the model drew: eight rows of eight inks (`.abwk`). */
  emblem?: string[];
  /** How it is drawn: left out for the oldest recipes (shared/skin-recipe vary.rs). */
  v?: number;
}

/** A figure layer on a cape (shared/skin-recipe cape.rs). */
export interface CapeFigure {
  shape: string;
  color: string;
}

/** A cape's recipe (shared/skin-recipe cape.rs). */
export interface CapeRecipe {
  background: string;
  layers: CapeFigure[];
  border: string;
  emblem: string;
  place: string;
  main: string;
  second: string;
  trim: string;
  mark: string;
  outline: boolean;
  light: number;
  animation: string;
  seed: number;
}

export type CreateKind = 'skin' | 'cape' | 'set';

export type CapeAnimation = 'none' | 'twinkle' | 'shine' | 'flame' | 'wave' | 'pulse';

/** How large "Create" draws a cape and how it moves. */
export interface CapeFinish {
  size: 64 | 128 | 256;
  animation: CapeAnimation;
}

/** A cape recipe drawn by the core. */
export interface DrawnCape {
  preview: string;
  size: number;
  frames: number;
  frameMs: number[];
}

export interface OwnSkinRecipe {
  recipe: SkinRecipe;
  finish?: SkinFinish;
}

export interface OwnCapeRecipe {
  cape: CapeRecipe;
  size?: 64 | 128 | 256;
}

/** "Come up with 4 variants": the player's words and choices. */
export interface SkinWords {
  text: string;
  /** What to generate (defaults to 'skin'). */
  kind?: CreateKind;
  /** One of the catalog's styles, or empty for any. */
  style: string;
  arms: 'classic' | 'slim';
  freedom: 'close' | 'bold';
  /** Up to three main colours by name, none for the model's choice. */
  colors: string[];
}

/** Whether words are taken now and from this account. */
export interface SkinCreateState {
  /** The owner turned it on. */
  available: boolean;
  /** Not a new account: a day old, or its email confirmed. */
  allowed: boolean;
  left: number;
  day: number;
  /** The account's ask being made now. */
  waiting: string | null;
  /** Kinds accepted by the skins service (defaults to ['skin'] on older servers). */
  kinds?: CreateKind[];
}

export type SkinCreateAsked =
  | { state: 'asked'; id: string; left: number }
  | {
      state: 'refused';
      reason: 'unavailable' | 'new_account' | 'limit' | 'rate_limited' | 'waiting' | 'busy';
    };

export interface SkinCreateMade {
  recipe?: SkinRecipe;
  cape?: CapeRecipe;
  title: string;
}

export type SkinCreateOutcome =
  | { state: 'waiting' }
  | { state: 'done'; kind?: CreateKind; skins: SkinCreateMade[] }
  | { state: 'failed'; reason: 'refused' | 'failed' | 'gone' };

/** A recipe drawn by the core. */
export interface DrawnSkin {
  /** The PNG as a `data:` URL. */
  preview: string;
  slim: boolean;
}

/** How large "Create" draws a skin and how it moves (stage 5). */
export interface SkinFinish {
  size: 64 | 128 | 256;
  animation: 'none' | 'blink' | 'glow';
}

/** A recipe drawn at its finish: the frames one under another. */
export interface FinishedSkin {
  preview: string;
  slim: boolean;
  size: number;
  frames: number;
  /** One per frame; empty for a still skin. */
  frameMs: number[];
}

/** One choice of a part, drawn into the recipe; null when it does not fit. */
export interface SkinPartChoice {
  value: string;
  preview: string | null;
  /** Hair drawn without what is on the head, for its tile. */
  tile?: string;
  /** A cape's choice: the recipe its preview is drawn from. */
  recipe?: CapeRecipe;
}

/** A file the player picked or dropped and has not uploaded yet, checked by the
 * core; a GIF or APNG is already a strip of frames. */
export interface PickedTexture {
  kind: SkinKind;
  /** The file's name, plain text. */
  name: string;
  width: number;
  height: number;
  frames: number;
  /** The file's own durations, one per frame; empty when it has none. */
  frameMs: number[];
  source: 'png' | 'apng' | 'gif';
  notes: ImportNote[];
  /** Size of the PNG that will be uploaded. */
  bytes: number;
  /** That PNG as a `data:` URL. */
  preview: string;
  /** A skin taken by nick: whether its owner wears it with slim arms; null for a
   * file, whose arms the player chooses. */
  slim: boolean | null;
}

/** A request was sent, or it met theirs and you are friends now. */
export type FriendRequestResult = 'sent' | 'friends';

/** One Microsoft account. Never contains tokens. */
export interface MicrosoftAccount {
  profileId: string;
  profileName: string;
  state: AccountState;
  error: LauncherError | null;
  /** What the account's Microsoft family settings turn off; null until read. */
  family?: FamilyView | null;
}

/** An account whose saved credential could not be deleted yet. */
export interface PendingSignOut {
  profileId: string;
  profileName: string;
}

/** A QR code as one path of unit squares, quiet zone included. */
export interface Qr {
  size: number;
  path: string;
}

/**
 * A Microsoft sign-in from another device (`begin_phone_login`): only for the
 * window that asked; never stored or sent anywhere.
 */
export interface PhoneLogin {
  operationId: string;
  userCode: string;
  verificationUri: string;
  qrTarget: string | null;
  qr: Qr | null;
  /** RFC 3339. */
  expiresAt: string;
}

/** A local player name for Minecraft's demo. */
export interface NoTokenProfile {
  id: string;
  name: string;
}

/** Accounts and profiles. */
export interface AccountSummary {
  accounts: MicrosoftAccount[];
  /** The active browser sign-in, cancellable with `cancel_login`. */
  loginOperationId: string | null;
  /** `signing_in`, the state of the last failed sign-in, or `signed_out`. */
  loginState: AccountState;
  loginError: LauncherError | null;
  /** Why the sign-in from a phone ended while the browser one still runs. */
  loginPhoneError: LauncherError | null;
  /** Credentials are kept in memory only (no usable OS vault). */
  sessionOnly: boolean;
  pendingSignOuts: PendingSignOut[];
  notokenProfiles: NoTokenProfile[];
  /** Who installations play as unless they name another profile. */
  defaultProfile: ProfileRef | null;
  launcherAccount: LauncherAccountView;
  /** A Microsoft account that owns Minecraft is signed in: players without a
   * token may play offline in the full game. */
  fullGameAllowed: boolean;
  /** The last sign-in owns Minecraft and waits for a nick or an Xbox profile. */
  nickSetup: NickSetup | null;
}

export type ExternalLink =
  | 'buy_minecraft'
  | 'create_profile'
  | 'xbox_profile'
  | 'family_settings'
  | 'minecraft_skin'
  | 'minecraft_help'
  | 'minecraft_eula'
  | 'source_code'
  | 'terms'
  | 'privacy'
  | 'public_mirror'
  | 'discord'
  | 'reddit'
  | 'contact';

/** Result of `export_diagnostics`. */
export interface ExportResult {
  /** False when the save dialog was closed. */
  saved: boolean;
  fileName: string | null;
}

export interface DataRootInfo {
  status: 'ready' | 'unavailable';
  path: string | null;
  error: LauncherError | null;
}

export interface MemoryPolicy {
  physicalMib: number;
  minHeapMib: number;
  maxHeapMib: number;
  recommendedHeapMib: number;
  lowMemory: boolean;
}

/** What an installation runs, for its recommended memory. */
export type Workload = { kind: 'legacy' } | { kind: 'vanilla' } | { kind: 'modded'; mods: number };

export interface MemoryRecommendation {
  mib: number;
  workload: Workload;
  /** What the workload asks for, when this computer cannot give that much. */
  wantedMib: number | null;
}

export interface ResolutionBounds {
  minWidth: number;
  maxWidth: number;
  minHeight: number;
  maxHeight: number;
}

export interface MemoryLimits {
  policy: MemoryPolicy | null;
  error: LauncherError | null;
  resolution: ResolutionBounds;
  /** The percent "auto" picks for the game's resolution on this phone. */
  phoneResolutionAuto: number;
}

export interface SupportedVersion {
  id: string;
  status: 'pending_verification' | 'qualified';
  expectedJavaMajor: number;
  acceptedDescriptorSha1: string[];
}

/** Mirrors `catalog::source::Availability`. */
export type VersionAvailability = 'available' | 'not_in_catalog' | 'catalog_unavailable';

/** Mojang's vanilla version types. */
export type VersionType = 'release' | 'snapshot' | 'old_beta' | 'old_alpha';

/** The groups of the versions Mojang's list does not have. */
export type SpecialGroup =
  | 'joke'
  | 'unobfuscated'
  | 'experimental'
  | 'combat'
  | 'first-build'
  | 'early-release'
  | 'beta'
  | 'alpha'
  | 'infdev'
  | 'indev'
  | 'classic';

/** A version of the launcher's own list, not Mojang's. */
export interface SpecialVersion {
  /** How it is shown: `2.0 Blue`, `Combat Test 8c`, `20w14∞`. */
  name: string;
  /** The update's name, for April Fools versions: `Craftmine Update`. */
  title: string | null;
  group: SpecialGroup;
  /** `first-build`: an earlier build of a version, replaced under its name. */
  variant: 'first-build' | null;
  /** `crashes-at-start`: the build ends with an error before its title screen, in
   * the game itself. */
  note: 'crashes-at-start' | null;
  /** Has a server. */
  server: boolean;
}

export interface VersionView {
  id: string;
  versionType: VersionType;
  releaseTime: string | null;
  availability: VersionAvailability;
  /** Set for the versions of the launcher's own list, shown on a tab of their own. */
  special: SpecialVersion | null;
}

/** Returned by `list_supported_versions`: every vanilla version, newest first,
 * then the versions of the launcher's own list in its order.
 * `latestRelease` and `latestSnapshot` are informational only. */
export interface CatalogView {
  versions: VersionView[];
  fetchedAt: string | null;
  stale: boolean;
  error: LauncherError | null;
  latestRelease: string | null;
  latestSnapshot: string | null;
  labymodGames?: readonly string[];
}

/** Returned by `preview_install_plan`; nothing is downloaded to produce it. */
export interface PlanSummary {
  versionId: string;
  descriptorSha1: string;
  javaMajor: number;
  libraries: number;
  assetObjects: number;
  gameArtifacts: number;
  gameBytes: number;
  missingGameBytes: number;
  /** Unknown until the Java runtime is resolved. */
  runtimeBytes: number | null;
}

export interface ActiveActivity {
  kind: OperationKind;
  instanceId: string | null;
  operationId: string;
}

export type RunState =
  'preflight' | 'spawning' | 'running' | 'stopping' | 'exited' | 'failed' | 'cancelled' | 'stopped';

export type RunKind = 'lifecycle_test' | 'game';

export interface RunSummary {
  runId: string;
  kind: RunKind;
  instanceId: string | null;
  state: RunState;
  startedAt: string;
  endedAt: string | null;
  exitCode: number | null;
  durationMs: number | null;
  drainTimedOut: boolean;
  outputTail: string[];
  outputLinesDropped: number;
  error: LauncherError | null;
  /** The run's output log could not be written; output was kept in memory. */
  loggingDegraded: boolean;
  /** The Unix signal that ended the game, if any. */
  signal: number | null;
  /** Why the game stopped, when it crashed. */
  diagnosis: CrashDiagnosis | null;
  /** The server the game last joined (`host:port`): friends can be invited to it. */
  server: string | null;
  /** A snapshot of the game's threads was taken when the player stopped it. */
  threadSnapshot?: boolean;
  /** A run of "Find the culprit": to the menu only. */
  probe?: { armed: boolean; menu: boolean };
  /** The installation's command before the launch runs now. */
  runningCommand?: boolean;
  /** Asked to close with a save, the game has been quiet too long: ask the player. */
  stopOverdue?: boolean;
  /** Java could not check a site's certificate in this game: an antivirus or a
   * network filter replaces its secure connections. */
  untrusted?: boolean;
  /** A phone's game on Vulkan crashed or stayed black: it starts again on OpenGL. */
  graphicsRetry?: boolean;
  /** This run started again after `graphicsRetry`. */
  graphicsRestarted?: boolean;
  /** A Mac's game on LWJGL 2 crashed in macOS's window code before its window opened: it
   * starts once more by itself. */
  windowRetry?: boolean;
  /** This run started again after `windowRetry`. */
  windowRestarted?: boolean;
  /** True once the game's window has appeared on screen. */
  windowOpened?: boolean;
  /** How the start goes until the window opens. */
  startup?: StartupProgress;
}

/**
 * A start until its window opens, from the launcher's own steps and the game's
 * output. Times are milliseconds since Play (`RunSummary.startedAt`).
 */
export interface StartupProgress {
  /** The checks were done and the game's process started. */
  spawnedMs?: number;
  /** The game's first line: Java runs. */
  firstLineMs?: number;
  /** The mods the loader said it loads ("Loading 150 mods"), and when. */
  mods?: number;
  modsMs?: number;
  /** The loader prepares its files on the installation's first start (Fabric). */
  firstStart?: boolean;
  /** Lines the game printed so far, and when the last came. */
  lines: number;
  lastLineMs?: number;
  /** The installation's last start that opened its window. */
  before?: { ms: number; lines: number };
}

/** "Advanced launch": the game's priority, on Windows. */
export type LaunchPriority = 'normal' | 'aboveNormal' | 'high';

export interface LaunchEnvVar {
  name: string;
  value: string;
}

/** One installation's "Advanced launch", kept on this computer only. */
export interface AdvancedLaunchOptions {
  priority: LaunchPriority;
  gamemode: boolean;
  discreteGpu: boolean;
  env: LaunchEnvVar[];
  preLaunch: string;
  postExit: string;
  wrapper: string;
}

/** What waits for the player's yes: a command, the wrapper or the variables. */
export type LaunchCommandKind = 'preLaunch' | 'postExit' | 'wrapper' | 'env';

export interface AdvancedLaunchView {
  options: AdvancedLaunchOptions;
  /** What waits for the player's yes, given only in the launcher's own dialog. */
  unconfirmed: LaunchCommandKind[];
  /** What this computer offers. */
  offered: { priority: boolean; gamemode: boolean; discreteGpu: boolean; wrapper: boolean };
}

export interface SetAdvancedLaunchPayload {
  instanceId: string;
  options: AdvancedLaunchOptions;
}

/** How "Stop game" stops the game. */
export type StopHow = 'save' | 'now' | 'wait';
/** What a stop did: `ask` means the game cannot close with a save here, so ask first. */
export type StopAnswer = 'saving' | 'ask' | 'stopped' | 'none';

/** Why a crash search ended early. */
export type BisectWhy = 'player' | 'limit' | 'unclear' | 'changed' | 'failed';

/** A mod a crash search found. */
export interface BisectCulprit {
  file: string;
  title?: string;
  project?: string;
  /** The mod's own id. */
  id?: string;
}

/** What putting the files back after a search found. */
export interface BisectRestored {
  missing: string[];
  changed: string[];
  stuck: string[];
}

export type BisectEnd =
  | { end: 'found'; mods: BisectCulprit[] }
  | { end: 'notMods' }
  | { end: 'notAgain' }
  | { end: 'stopped'; why: BisectWhy };

export type BisectOutcome = BisectEnd & {
  runs: number;
  restored: BisectRestored;
  /** The run whose crash was searched for, so its report can be sent. */
  crashRun?: string;
};

/** What a crash search would take: the jars it looks at, about how many runs and minutes. */
export interface BisectOffer {
  mods: number;
  runs: number;
  minutes: number;
}

/** The core's word that a search changed (`bisect_changed`). */
export interface BisectChangedEvent {
  instanceId: string;
  status: BisectStatus;
}

/** Where the crash search of an installation is. */
export type BisectStatus =
  | { state: 'idle' }
  | { state: 'reading' }
  | {
      state: 'running';
      run: number;
      about: number;
      suspects: number;
      asking: boolean;
      /** Each run plays a copy of a world. */
      world?: boolean;
    }
  | { state: 'unfinished'; runs: number }
  | { state: 'damaged' }
  | ({ state: 'done' } & BisectOutcome);

/** Known causes of a crash, most specific first. */
export type CrashKind =
  | 'jvm_option'
  | 'heap_unavailable'
  | 'java_too_old'
  | 'java_too_new'
  | 'missing_dependency'
  | 'wrong_dependency_version'
  | 'wrong_minecraft_version'
  | 'loader_too_old'
  | 'incompatible_mods'
  | 'duplicate_mods'
  | 'mod_for_other_loader'
  | 'corrupt_mod_file'
  | 'corrupt_config'
  | 'mixin_failed'
  | 'mod_failed_to_load'
  | 'optifine_conflict'
  | 'out_of_memory'
  | 'pack_needs_memory'
  | 'system_memory'
  | 'killed'
  | 'opengl_unsupported'
  | 'graphics_driver'
  | 'overlay'
  | 'native_crash'
  | 'missing_native_library'
  | 'broken_installation'
  | 'disk_full'
  | 'file_access'
  | 'world_load_failed'
  | 'ticking_entity'
  | 'ticking_block_entity'
  | 'server_hang'
  | 'debug_crash'
  | 'game_crash'
  | 'not_responding'
  | 'terminated'
  | 'console_question'
  | 'phone_memory'
  | 'phone_graphics'
  | 'phone_crash'
  | 'sandbox_denied'
  | 'unknown';

/** What the player can do about a crash from the launcher. */
export type CrashAction =
  /** Put in or update the mod `dependencyId` from the catalog, when it has one (`modsFix`). */
  | 'update_mod'
  | 'open_mods'
  | 'open_config'
  | 'open_crash_reports'
  | 'open_game_folder'
  | 'memory_settings'
  | 'java_settings'
  | 'loader_settings'
  | 'repair'
  | 'backups'
  /** Turn off the jar `fix.disable` in the mods folder. */
  | 'disable_mod'
  /** Give the game `fix.memoryMib`. */
  | 'raise_memory'
  /** Put in the mod `fix.memoryMod`, with which the game's Java needs less memory. */
  | 'save_memory'
  /** The launcher's Java `fix.javaMajor`, put in by a repair. */
  | 'install_java'
  /** Start the game again on the other graphics backend `fix.graphics`. */
  | 'switch_graphics'
  /** The graphics card maker's driver page, from a window that says why. */
  | 'update_driver'
  /** Turn compatibility mode on and start the game again. */
  | 'compat_mode'
  /** Turn the installation's sandbox off and start the game again. */
  | 'without_sandbox'
  /** Move the launcher's data out of a cloud, network or read-only folder. */
  | 'move_data';

/** What the one-click fixes among a diagnosis's actions change. */
export interface CrashFix {
  disable?: string;
  memoryMib?: number;
  /** The ID of the mod `save_memory` puts in. */
  memoryMod?: string;
  javaMajor?: number;
  graphics?: GraphicsBackend;
  /** The driver `compat_mode` starts the game on. */
  compat?: CompatDriver;
  /** Direct3D 12 did not open the game: the launcher starts it again on LLVMpipe. */
  compatRetry?: boolean;
}

export interface CrashNote {
  kind: CrashKind;
  details: Record<string, string>;
}

export interface CrashDiagnosis {
  kind: CrashKind;
  /** Values for the explanation: mods, versions, files, Java versions. */
  details: Record<string, string>;
  /** The lines that show the cause, as the game printed them. */
  evidence: string[];
  /** Mods the crash report or stack trace points at. */
  suspects: string[];
  /** The crash report or JVM error file of this run, by file name. */
  report: string | null;
  actions: CrashAction[];
  notes: CrashNote[];
  /** Groups the same crash across players; empty for older runs. */
  signature?: string;
  /** Absent when no one-click fix applies. */
  fix?: CrashFix;
  /** Our own code is in the failure (the skins mod, its agents, the frames counter). */
  ours?: boolean;
  /** Our skins mod broke the game and the launcher has already eased it for the next start
   * without its cape, glow and cosmetics, or without the mod. */
  skinsEased?: 'looks' | 'all';
  /** What changed since the installation's last good game; absent without a
   *  record of both launches, empty items when nothing changed. */
  changes?: RunChanges;
  /** A crash in the world: the world and the mod it points at. */
  inWorld?: InWorld;
}

/** What one change since the last good game is about. */
export type ChangeKind =
  | 'modAdded'
  | 'modRemoved'
  | 'modUpdated'
  | 'modReplaced'
  | 'modOn'
  | 'modOff'
  | 'loader'
  | 'liteloader'
  | 'game'
  | 'java'
  | 'memory'
  | 'jvmArgs'
  | 'gameArgs'
  | 'switch'
  | 'packAdded'
  | 'packRemoved'
  | 'packChanged'
  | 'configAdded'
  | 'configRemoved'
  | 'configChanged'
  | 'launcher';

export interface RunChange {
  kind: ChangeKind;
  /** The mod, pack, config path or switch. */
  name?: string;
  modId?: string;
  from?: string;
  to?: string;
  /** The mod's file as it is now (`mods/…`, as when on). */
  file?: string;
  /** The catalog version it was before, for "Put back". */
  back?: { project: string; version: string };
}

/** A step of "What changed" counted in the anonymous statistics (`usage::CRASH_CHANGES`). */
export type CrashChangesStep =
  | 'changed'
  | 'same'
  | 'world_mod'
  | 'put_back'
  | 'turn_off'
  | 'turn_on'
  | 'memory'
  | 'java'
  | 'update_mod'
  | 'restore_world';

export interface RunChanges {
  /** When the last good game was started. */
  since: string;
  items: RunChange[];
  /** Changes left out past the list's limit. */
  more?: number;
}

export interface WorldMod {
  id: string;
  name: string;
  file?: string;
  version?: string;
  project?: string;
  by: 'thing' | 'stack' | 'mixin' | 'suspect';
}

export interface InWorld {
  /** The world's name; absent on a server or when unknown. */
  world?: string;
  /** Its folder in `saves/`. */
  folder?: string;
  mod?: WorldMod;
}

/** The owner's known solution of a crash, found in the list the
 *  launcher downloads whole: plain words and at most one of the window's buttons. */
export interface KnownSolution {
  text: string;
  /** The language the words are in: one of the service's tags. */
  lang: string;
  action?: CrashAction;
  /** The jar `disable_mod` turns off, found in the mods folder by `mod`. */
  disable?: string;
  mod?: string;
}

/** What the crash window is told about its crash. */
export interface CrashSolution {
  known?: KnownSolution;
  /** The launcher version the crash is fixed in, when the update offered reaches it. */
  fixedIn?: string;
  /** The developers have enough reports of it: the window does not ask for one more. */
  enough?: boolean;
}

/** The crash helper's answer, checked by the core. */
export type HelperOutcome =
  | {
      outcome: 'answer';
      cause: string;
      /** The language the words are in: one of the service's tags. */
      lang: string;
      action?: CrashAction;
      /** The jar `disable_mod` turns off. */
      disable?: string;
      mod?: string;
    }
  /** The helper did not take this crash: a report is the way. */
  | { outcome: 'report' }
  /** The day's questions are spent. */
  | { outcome: 'limit'; signedIn: boolean }
  | { outcome: 'busy' };

/** A folder inside an installation's game folder that the launcher opens. */
export type GameFolder =
  | 'mods'
  | 'config'
  | 'crash-reports'
  | 'logs'
  | 'saves'
  | 'resourcepacks'
  | 'shaderpacks'
  | 'screenshots';

/** Returned only on Android when firmware blocks launching the system file manager directly. */
export interface FolderFallback {
  instanceId: string | null;
  worldId: string | null;
  targetName: string;
  folder: GameFolder | null;
  subpath: string;
}

export type LifecycleScenario =
  'immediate_exit' | 'short' | 'long' | 'crash' | 'inherited_pipe' | 'noisy';

export type QuitAction = 'quit' | 'keep_in_background' | 'stop_and_quit';

export type QuitResult =
  | { status: 'quitting' }
  | { status: 'in_background' }
  | { status: 'choice_required'; operationId: string; hosting: boolean };

export interface StorageIssue {
  code: ErrorCode;
  message: string;
  document: string;
  template?: string;
  params?: Record<string, string>;
}

export interface AppSnapshot {
  apiSchemaVersion: number;
  sessionEpoch: string;
  revision: number;
  appVersion: string;
  dataRoot: DataRootInfo;
  settings: SettingsView;
  account: AccountSummary;
  microsoftClientId: MicrosoftClientIdStatus;
  instances: InstanceSummary[];
  activeOperation: ActiveActivity | null;
  /** Installs and repairs waiting their turn, first first. */
  queue: QueuedOperation[];
  /** Modpacks waiting in the background while the catalog prepares their files. */
  preparingPacks?: PreparingPackView[];
  /** Content work on installations: waiting, running and the last ones over. */
  contentJobs?: ContentJobView[];
  /** Whether the internet can be reached. */
  network: NetworkStatus;
  /** Download hosts served by the mirror now. */
  mirroredHosts: string[];
  /** A public mirror of game files served files lately. */
  publicMirror: boolean;
  /** Our community Discord server is open: its card and button show. */
  discordCommunity: boolean;
  /** Downloads go quieter while the game runs. */
  quiet: QuietView;
  /** The ways to our servers and the one in use. */
  route: RouteView;
  /** A launcher update and where it stands. */
  update: UpdateView;
  currentRun: RunSummary | null;
  lastRun: RunSummary | null;
  /** Parental control: its rules and where today stands. */
  parental: ParentalView;
  lifecycleHarnessAvailable: boolean;
  supportedVersions: SupportedVersion[];
  memory: MemoryLimits;
  storageIssues: StorageIssue[];
  operationProgress: OperationProgress | null;
  recentOperations: OperationResult[];
}

/** A modpack waiting in the background while the catalog prepares its files. */
export interface PreparingPackView {
  id: string;
  version: string;
  title: string;
  displayName: string;
  kept: number;
  total: number;
  state: 'preparing' | 'failed';
  error: string | null;
}

/** A newer version for one file of an installation, as "Update all" takes it. */
export interface ContentUpdateStep {
  /** The file now, relative to the game folder. */
  path: string;
  toVersionId: string;
}

/** What one job of the content queue does to its installation. */
export type ContentWork =
  | {
      kind: 'mods';
      version: string;
      world?: string | null;
      replaces?: string | null;
      withoutCopy?: boolean;
    }
  | { kind: 'world'; version: string }
  | { kind: 'update_all'; steps: ContentUpdateStep[] }
  | { kind: 'mood_update'; withoutCopy?: boolean }
  | { kind: 'mood_add'; block: string; withoutCopy?: boolean }
  /** A favourites folder's fitting versions. */
  | { kind: 'fav_install'; picks: FavPick[] };

/** A job of the content queue as "Downloads" shows it. */
export interface ContentJobView {
  id: string;
  instanceId: string;
  kind: ContentWork['kind'];
  /** What it adds or updates, as the player saw it. */
  title: string;
  state: 'waiting' | 'running' | 'done' | 'failed';
  /** While running: what the catalog's files are doing. */
  phase: 'fetching' | 'downloading' | 'unpacking' | null;
  bytes: number;
  totalBytes: number;
  /** Steps of "Update all" or versions of a mood: done, of how many, and how many could not go. */
  done: number;
  total: number;
  failed: number;
  /** A map's world folder once it is in. */
  world: string | null;
  /** Why it failed; a failed copy of the worlds may go on without it. */
  error: LauncherError | null;
  /** The files a folder's job put in, for "Take out what went in". */
  paths?: string[];
  /** How many of them came out again, once taken out. */
  undone?: number | null;
}

/** Phase of a running install or repair (doc 06 `InstallState`). */
export type InstallState =
  | 'resolving'
  | 'preparing_pack'
  | 'backing_up'
  | 'downloading_mods'
  | 'unpacking_pack'
  | 'checking_files'
  | 'downloading'
  | 'extracting_runtime'
  | 'preparing_loader'
  | 'finalizing'
  | 'cancel_requested'
  | 'awaiting_approval';

/** A download that waits for the user's answer on a metered connection. */
export interface ApprovalRequest {
  bytes: number;
  files: number;
  reason: 'large' | 'over_limit';
  /** Downloaded this month before this download. */
  monthBytes: number;
  /** 0 is no limit. */
  monthlyLimitMib: number;
}

/** Coalesced progress; does not advance the state revision. */
export interface OperationProgress {
  sessionEpoch: string;
  operationId: string;
  instanceId: string | null;
  kind: OperationKind;
  sequence: number;
  revision: number;
  phase: InstallState;
  downloadedBytes: number;
  totalDownloadBytes: number | null;
  verifiedFiles: number;
  totalFiles: number | null;
  bytesPerSecond: number | null;
  /** Names of the files being downloaded right now. */
  currentFiles: string[];
  /** Set while the operation waits for the user's answer. */
  approval: ApprovalRequest | null;
  timestamp: string;
}

/** An install or repair waiting its turn. */
export interface QueuedOperation {
  queueId: string;
  instanceId: string;
  kind: OperationKind;
  queuedAt: string;
}

/** Extra summary attached to `OperationResult` when a modpack was installed or updated. */
export interface PackOutcome {
  leftOut: number;
  keptYours: number;
  removedByYou: number;
  pinned: number;
  updated: boolean;
}

/** The one terminal outcome of an install or repair. */
export interface OperationResult {
  operationId: string;
  instanceId: string | null;
  kind: OperationKind;
  outcome: Outcome;
  error: LauncherError | null;
  finishedAt: string;
  downloadedFiles: number;
  networkBytes: number;
  reusedFiles: number;
  pack?: PackOutcome | null;
}

/** A place to film in: the land is a word of `filming.lands`. */
export interface FilmingPlace {
  id: string;
  land: string;
}

/** A Studio mod with filming worlds (`src-tauri/src/filming.rs`). */
export interface FilmedMod {
  title: string;
  game: string;
  loader: 'fabric' | 'neoforge';
  scenes: number;
  places: FilmingPlace[];
}

export interface ModsPackQueued {
  instance: InstanceSummary;
  operation: OperationStarted;
}

export interface ModsImportQueued {
  instances: InstanceSummary[];
  operations: OperationStarted[];
  /** Builds left out because one failed after others were brought in: their keys, and why. */
  left: number[];
  error: LauncherError | null;
}

export interface OperationStarted {
  /** The operation ID, or the queue ID when `queued`. */
  operationId: string;
  queued?: boolean;
}

export interface CancelAck {
  /** `cancel_requested` while running, otherwise the recorded outcome. */
  state: string;
}

/** Envelope for every mutating command. */
export interface MutationRequest<T> {
  requestId: string;
  payload: T;
}

export interface CreateInstancePayload {
  displayName: string;
  versionId: string;
  loader?: LoaderChoice | null;
  /** LiteLoader next to Forge. */
  liteloader?: boolean;
}

export interface SetInstanceIconPayload {
  instanceId: string;
  icon: IconChoice;
}

export interface SetInstanceNotesPayload {
  instanceId: string;
  notes: string;
}

export interface RenameInstancePayload {
  instanceId: string;
  displayName: string;
}

/** True: the setting follows the shared one; false: the installation's own. */
export interface SharedSettings {
  memory: boolean;
  resolution: boolean;
  fullscreen: boolean;
  /** "Open the console when the game starts". */
  console: boolean;
  /** Compatibility mode; left out by a core before it. */
  compat?: boolean;
  /** The game's resolution on a phone; left out by a core before it. */
  phoneResolution?: boolean;
}

/** "auto" by the phone's power, or 50 to 100 in steps of 5. */
export type PhoneResolution = 'auto' | number;

export type SharedSetting =
  'memory' | 'resolution' | 'fullscreen' | 'console' | 'compat' | 'phoneResolution';

/** What "Make shared" did: installations changed, busy ones left as they were. */
export interface MakeSharedResult {
  changed: number;
  busy: number;
}

export interface UpdateInstanceSettingsPayload {
  instanceId: string;
  maxHeapMib: number;
  resolution: Resolution;
  /** Choose the memory before each launch; left unchanged when omitted. */
  memoryAuto?: boolean;
  /** Left unchanged when omitted. */
  fullscreen?: boolean;
  /** Open the console when the game starts; left unchanged when omitted. */
  openConsole?: boolean;
  gameArguments?: string;
  /** Fenek Skins in the game; left unchanged when omitted. */
  launcherSkins?: boolean;
  /** LiteLoader next to Forge; left unchanged when omitted. */
  liteloader?: boolean;
  /** Keeps the installation's own game settings; left unchanged when omitted. */
  ownGameSettings?: boolean;
  /** OpenGL or Vulkan for 26.2+; left unchanged when omitted. */
  graphics?: GraphicsChoice;
  /** Compatibility mode; left unchanged when omitted. */
  compat?: boolean;
  /** Zink on an Adreno phone (stage 8); left unchanged when omitted. */
  zink?: boolean;
  /** Built-in OpenGL renderer on Android; left unchanged when omitted. */
  phoneRenderer?: PhoneRendererChoice;
  /** "Retina sharpness" on a Mac; left unchanged when omitted. */
  retina?: boolean;
  /** The game's resolution on a phone; left unchanged when omitted. */
  phoneResolution?: PhoneResolution;
  /** The mod sandbox; left unchanged when omitted. */
  sandbox?: boolean;
  /** "No network" inside the sandbox; left unchanged when omitted. */
  offline?: boolean;
}

export interface SettingsPatch {
  theme?: Theme;
  duringGameMode?: DuringGameMode;
  selectedInstanceId?: string;
  defaultMaxHeapMib?: number;
  defaultResolution?: Resolution;
  defaultFullscreen?: boolean;
  defaultOpenConsole?: boolean;
  defaultCompat?: boolean;
  /** "auto" or 50 to 100 in steps of 5. */
  defaultPhoneResolution?: PhoneResolution;
  javaProvider?: JavaProvider;
  language?: Language;
  backupAfterPlay?: boolean;
  backupKeep?: number;
  metered?: boolean;
  meteredWarnMib?: number;
  monthlyLimitMib?: number;
  /** False also erases what waits to go. */
  stats?: boolean;
  statsNoticeSeen?: boolean;
  chatSound?: boolean;
  chatNotifications?: boolean;
  friendsShareServer?: boolean;
  wakeNotifications?: boolean;
  launcherAccountOffline?: boolean;
  notokenOffline?: boolean;
  /** Replace the install ID with a new random one. */
  newInstallId?: boolean;
  downloadSource?: DownloadSource;
  publicMirrors?: boolean;
  serverRoute?: string;
  updateMode?: UpdateMode;
  updateChannel?: UpdateChannel;
  startView?: StartView;
  lastView?: RememberedView;
  /** Fields omitted stay as they are. */
  feed?: Partial<FeedSettings>;
  worldsRelayOnly?: boolean;
  appearance?: AppearancePatch;
  onboarding?: OnboardingPatch;
  voice?: VoiceSettingsPatch;
  closeWindow?: CloseWindow;
  askWhenHosting?: boolean;
  startWithSystem?: boolean;
  discordPresence?: boolean;
  discordBuildName?: boolean;
  discordServer?: boolean;
  discordAdvancement?: boolean;
  skipAccessibilityScreen?: boolean;
  /** Fields omitted stay as they are; `from` takes every shared value from that
   * installation now. */
  gameSettings?: Partial<GameSettingsChoice>;
}

/** An installation a single-player world can be played in. */
export interface WorldTarget {
  instanceId: string;
  /** The world was last played in a newer game than this installation's. */
  newer: boolean;
}

/** How a single-player world is played. */
export type SaveMode = 'survival' | 'creative' | 'adventure' | 'spectator' | 'hardcore';
export type SaveDifficulty = 'peaceful' | 'easy' | 'normal' | 'hard';

/** A world of an installation's saves, as its `level.dat` says. */
export interface SaveSummary {
  /** Its folder in `saves`: what the game and the launcher go by. */
  folder: string;
  /** Its name in the game, or the folder. */
  name: string;
  mode: SaveMode | null;
  /** Game ticks it was open, 20 a second. */
  playedTicks: number | null;
  /** When it was last played, milliseconds since 1970. */
  lastPlayed: number | null;
  /** Its icon as a `data:image/png` URL. */
  icon: string | null;
}

/** Where a world stands with the player's cloud. */
export interface SaveSync {
  state: 'cloud' | 'sending' | 'waiting' | 'hereOnly' | 'copy' | 'openElsewhere';
  /** The device a copy came from or the device holding the world open. */
  device: string | null;
}

/** The details of a world. */
export interface SaveDetails extends SaveSummary {
  /** As text: a 64-bit number. */
  seed: string | null;
  difficulty: SaveDifficulty | null;
  cheats: boolean | null;
  version: string | null;
  dataVersion: number | null;
  bytes: number | null;
  /** Its difficulty, lock and cheats as the details change them; null when
   * the launcher does not change this world's file (before 1.8, an unknown layout). */
  rules: WorldRules | null;
}

/** The player's game mode in a world. */
export type GameMode = 'survival' | 'creative' | 'adventure' | 'spectator';

/** Game rules the details change; null for one the world's files lack. */
export interface WorldGameRules {
  keepInventory: boolean | null;
  daylightCycle: boolean | null;
  weatherCycle: boolean | null;
  mobGriefing: boolean | null;
  /** 26.1+ keeps a radius around players: off is 0, on is a new world's 128. */
  fireSpread: boolean | null;
  immediateRespawn: boolean | null;
}

export type GameRuleName = keyof WorldGameRules;

/** The values of a world's rules. */
export interface WorldRulesValues {
  difficulty: SaveDifficulty;
  /** Null when the world has no lock to change. */
  locked: boolean | null;
  /** The game keeps a hardcore world on Hard and locked by itself. */
  hardcore: boolean;
  /** Null when the file has no cheats flag. */
  cheats: boolean | null;
  /** The mode of whoever plays the world on this computer; null when unknown. */
  mode: GameMode | null;
  gameRules: WorldGameRules;
}

/** A world's rules in its files. */
export interface WorldRules extends WorldRulesValues {
  /** `classic` up to 25.x, `settings` from 26.1 (`difficulty_settings`), `options`
   * before 1.8 (the installation's difficulty in `options.txt`). */
  layout: 'classic' | 'settings' | 'options';
  /** Another program has the world open (its `session.lock` is held). */
  inUse: boolean;
  /** The rules before the launcher's first change of the last 7 days. */
  earlier: (WorldRulesValues & { at: number }) | null;
}

/** What to change of a world's rules; what is left out stays. */
export interface WorldRulesChange {
  difficulty?: SaveDifficulty;
  locked?: boolean;
  cheats?: boolean;
  mode?: GameMode;
  /** False makes a hardcore world normal; true makes it hardcore (on Hard). */
  hardcore?: boolean;
  gameRules?: Partial<Record<GameRuleName, boolean>>;
}

/** The worlds of an installation, played last first. */
export interface InstanceSaves {
  worlds: SaveSummary[];
  /** All worlds in its saves; more than listed past a few hundred. */
  total: number;
  /** Its game opens a world at once (1.20 and later). */
  quickPlay: boolean;
  /** Where each listed world stands with the player's cloud, by folder; empty while
   * its worlds do not sync. */
  sync: Record<string, SaveSync>;
}

/** What deleting a world did. */
/** A data pack of a world: on in its `datapacks` folder, off in `datapacks-off`. */
export interface SaveDatapack {
  /** Its file or folder name, the same on and off. */
  file: string;
  /** Its name to show: the file without `.zip`. */
  name: string;
  /** Its description from `pack.mcmeta`, cleaned and short, where it reads. */
  description: string | null;
  on: boolean;
  /** A folder rather than a zip. */
  folder: boolean;
}

export interface SaveDeleted {
  deleted: boolean;
  /** The backup "Bring back" brings it back from, kept 7 days. */
  backupId: string | null;
  /** Its backup failed: it is still there, and the player is asked again. */
  copyFailed: string | null;
  /** Another program holds some of its files: the launcher removes them later. */
  leftFiles?: boolean;
}

/** Settings → Game: which of the game's own settings every installation
 * shares. Graphics and worlds stay each installation's own. */
export interface GameSettingsChoice {
  on: boolean;
  controls: boolean;
  sound: boolean;
  /** Language and chat. */
  language: boolean;
  interface: boolean;
  /** The multiplayer server list. */
  servers: boolean;
  /** The gamepad mod's own settings, between installations with the same mod. */
  gamepad: boolean;
  /** The installation the shared values were taken from. */
  from: string | null;
  /**
   * The game's language: '' for the launcher's own, else a game code such as
   * `xx_xx`; missing in settings from before it, which mean the launcher's.
   */
  lang?: string;
}

/** One of the game's languages, by its own name. */
export interface GameLanguage {
  code: string;
  name: string;
  region: string;
}

/** The game's languages and the one the launcher's language means. */
export interface GameLanguages {
  languages: GameLanguage[];
  launcher: string | null;
}

/** What closing the main window does. */
export type CloseWindow = 'ask' | 'tray' | 'quit';

interface EventEnvelope {
  sessionEpoch: string;
  revision: number;
  timestamp: string;
}

export interface InstanceChangedEvent extends EventEnvelope {
  instance: InstanceSummary;
}

/** An installation was deleted. */
export interface InstanceRemovedEvent extends EventEnvelope {
  instanceId: string;
}

export interface SettingsChangedEvent extends EventEnvelope {
  settings: SettingsView;
}

export interface GameStateChangedEvent extends EventEnvelope {
  currentRun: RunSummary | null;
  lastRun: RunSummary | null;
  activeOperation: ActiveActivity | null;
  /** Every installation kept busy, also beside the active operation. */
  busyInstances: string[];
  queue: QueuedOperation[];
  preparingPacks?: PreparingPackView[];
  contentJobs?: ContentJobView[];
  network: NetworkStatus;
  mirroredHosts: string[];
  publicMirror: boolean;
  quiet: QuietView;
  route: RouteView;
  update: UpdateView;
  /** Parental control: today's time and whether play is closed. */
  parental: ParentalView;
}

/** Downloads while the game runs. */
export interface QuietView {
  /** Something downloads slower now because the game runs or a world is open. */
  slowed: boolean;
}

/** Whether the launcher can reach the internet; `unknown` until the first check. */
export type NetworkStatus = 'unknown' | 'online' | 'offline';

export interface AccountStateChangedEvent extends EventEnvelope {
  account: AccountSummary;
}

export interface OperationFinishedEvent extends EventEnvelope {
  result: OperationResult;
  activeOperation: ActiveActivity | null;
  /** Every installation kept busy, also beside the active operation. */
  busyInstances: string[];
}

export type BackendEvent =
  | { name: 'instance_changed'; payload: InstanceChangedEvent }
  | { name: 'instance_removed'; payload: InstanceRemovedEvent }
  | { name: 'settings_changed'; payload: SettingsChangedEvent }
  | { name: 'game_state_changed'; payload: GameStateChangedEvent }
  | { name: 'operation_progress'; payload: OperationProgress }
  | { name: 'operation_finished'; payload: OperationFinishedEvent }
  | { name: 'account_state_changed'; payload: AccountStateChangedEvent };

export type BackendEventName = BackendEvent['name'];

export const BACKEND_EVENT_NAMES: readonly BackendEventName[] = [
  'instance_changed',
  'instance_removed',
  'settings_changed',
  'game_state_changed',
  'account_state_changed',
  'operation_progress',
  'operation_finished',
];

/** One console journal entry. Game lines are already redacted. */
export interface ConsoleEntry {
  seq: number;
  at: string;
  source: 'launcher' | 'game';
  level: 'info' | 'warn' | 'error';
  stderr?: boolean;
  text: string;
  said?: ConsoleSaid;
}

/** What a launcher's entry says, in parts, for the player's language. */
export type ConsoleSaid =
  | { what: 'starting'; name: string; mods: number; heapMib: number }
  | { what: 'arguments' }
  | { what: 'crash'; kind: CrashKind; details: Record<string, string> }
  | { what: 'ended'; state: RunState; ms: number | null }
  | { what: 'created'; name: string }
  | { what: 'phase'; kind: OperationKind; phase: InstallState }
  | {
      what: 'finished';
      kind: OperationKind;
      outcome: Outcome;
      name: string;
      files: number;
      bytes: number;
    };

/** The game the launcher runs now, for the console's status line. */
export interface ConsoleRun {
  state: RunState;
  /** Since the game started, by the core's steady clock; absent before it runs or when not known. */
  runningMs?: number;
  /** A crash search's run: no Stop for it. */
  probe?: boolean;
  /** See `RunSummary.stopOverdue`. */
  stopOverdue?: boolean;
}

export interface ConsolePage {
  entries: ConsoleEntry[];
  lastSeq: number;
  /** Entries dropped from the journal before this reader saw them. */
  missed: number;
  /** Absent while no game runs. */
  run?: ConsoleRun;
}

/** The steps of an installation or a repair, in the order they go. */
export type ConsoleStepId = 'catalog' | 'backup' | 'mods' | 'game' | 'loader';

export interface ConsoleFile {
  id: number;
  name: string;
  size: number;
  state: 'now' | 'again' | 'done' | 'failed';
}

export interface ConsoleStep {
  id: ConsoleStepId;
  state: 'later' | 'now' | 'done' | 'failed';
  startedAt: string | null;
  endedAt: string | null;
  counts: {
    files: number;
    totalFiles: number;
    bytes: number;
    totalBytes: number;
    bytesPerSecond?: number;
  };
  /** The newest files, those not in yet first; all kept ones when asked for. */
  files?: ConsoleFile[];
  /** Files the core's list holds. */
  listed: number;
}

/** An installation, a repair or a start of the game in the console's "Steps". */
export interface ConsoleTask {
  id: number;
  kind: 'install' | 'repair' | 'start';
  instanceId: string | null;
  name: string;
  versionId: string | null;
  loader: LoaderChoice | null;
  state: 'running' | 'done' | 'failed' | 'cancelled';
  startedAt: string;
  endedAt: string | null;
  java: number | null;
  /** Empty for a start: its steps come from `run`. */
  steps: ConsoleStep[];
  error: LauncherError | null;
  /** Why the catalog could not prepare the modpack: its word or a sentence. */
  reason: string | null;
  files: number;
  bytes: number;
  run: RunSummary | null;
  /** When the game's window opened. */
  openedAt: string | null;
  /** Errors the game printed. */
  errors: number;
}

export interface ConsoleStepsPage {
  revision: number;
  /** Newest first. */
  tasks: ConsoleTask[];
}

/** What a backup holds. */
export type BackupScope = { kind: 'world'; name: string } | { kind: 'installation' };

export type BackupReason =
  | 'manual'
  | 'after_play'
  | 'after_crash'
  | 'before_restore'
  | 'before_delete'
  | 'before_update'
  | 'before_guests'
  | 'while_playing'
  | 'before_nick_move'
  | 'before_phone_world'
  | 'before_sync'
  | 'before_handoff';

export interface BackupInfo {
  id: string;
  instanceId: string;
  instanceName: string;
  versionLabel: string;
  /** Game version and loader, to bring back a deleted installation. */
  versionId?: string;
  loader?: LoaderChoice;
  scope: BackupScope;
  reason: BackupReason;
  createdAt: string;
  fileCount: number;
  totalBytes: number;
  /** Bytes this backup added; files shared with other backups count once. */
  newBytes: number;
}

export interface BackupOverview {
  /** Newest first. */
  backups: BackupInfo[];
  worlds: { instanceId: string; worlds: string[] }[];
  storeBytes: number;
  /**
   * Per deleted installation with backups, newest backup first: the bytes only its
   * backups use, which deleting them all frees.
   */
  deletedBytes: { instanceId: string; bytes: number }[];
  /** The bytes only deleted installations' backups use, together. */
  deletedTotalBytes: number;
}

/** What deleting an installation would lose. */
export interface UserData {
  worlds: string[];
  mods: number;
  resourcePacks: number;
  shaderPacks: number;
  screenshots: number;
  /** Every file of the game folder. */
  bytes: number;
}

/** What duplicating an installation takes. */
/** Where a restore wrote to (`backup::RestoreResult`). */
export interface RestoreResult {
  /** The world folder (a new one for a copy); null for an installation. */
  world: string | null;
  /** The new installation a whole-installation backup became. */
  instanceId?: string;
}

export interface DuplicatePreview {
  worlds: number;
  worldBytes: number;
  screenshots: number;
  screenshotBytes: number;
  /** Bytes copied whatever is ticked: settings, configs and the player's own files. */
  otherBytes: number;
  /** Bytes of catalog files that are linked instead of copied. */
  linkedBytes: number;
  /** Free bytes on the disk of the launcher's data; null when unknown. */
  freeBytes: number | null;
}

/** The computer's code for the phone (`transfer_give_start`). */
export interface GiveCode {
  qr: Qr;
  /** RFC 3339. */
  expiresAt: string;
}

/** `transfer://give`: where the computer's code is. */
export interface GiveEvent {
  phase:
    | 'waiting'
    | 'asking'
    | 'sending'
    | 'done'
    | 'declined'
    | 'expired'
    | 'wrong_secrets'
    | 'dropped'
    | 'stopped';
  /** The phone's name while the player is asked. */
  phone: string | null;
  bytes: number;
  totalBytes: number;
}

/** What the phone shows before "Take" (`transfer_take_open`). */
export interface TakeOffer {
  name: string;
  computer: string | null;
  game: string;
  loader: { kind: LoaderKind; version: string } | null;
  mods: number;
  /** Bytes of everything but the worlds. */
  bytes: number;
  worlds: { folder: string; bytes: number }[];
  lastWorld: string | null;
  /** Bytes already on the phone from an earlier try. */
  heldBytes: number;
  freeBytes: number | null;
  /** Mods with no phone-lab mark for this game and loader; null when unknown. */
  unchecked: number | null;
  /** The catalog's mods whose native libraries are only for computers, by title
   * (stage 7): they will not start on the phone. */
  pcOnly: string[];
  /** The files come through the relay: worlds past `relayLimit` wait for the
   * home network (stage 7). */
  relay: boolean;
  /** Bytes of worlds through the relay at most. */
  relayLimit: number;
}

/** A world that waits for the home network (stage 7). */
export interface WaitingWorld {
  folder: string;
  bytes: number;
}

/** `transfer://home`: what moves between a remembered phone and its computer. */
export interface HomeEvent {
  instanceId: string;
  /** `giving`: the computer gives changes or a world; `back`: the computer
   * takes a world from the phone; `taking`: the phone takes a waiting world. */
  role: 'giving' | 'back' | 'taking';
  /** The other device's name. */
  device: string;
  world: string | null;
  phase: 'running' | 'done' | 'failed';
  bytes: number;
  totalBytes: number;
}

/** What the phone's page shows of an installation from a computer
 * (`transfer_home_state`). */
export interface HomeState {
  /** The computer's name; null when the installation did not come from one. */
  computer: string | null;
  waiting: WaitingWorld[];
  now: HomeEvent | null;
}

/** `transfer://back-ask`: "Take the world from the phone?" on the computer. */
export interface BackAsk {
  instanceId: string;
  phone: string;
  world: string;
  /** The installation's name. */
  name: string;
  bytes: number;
}

/** What "Update from the computer" brings (`transfer_update_open`). */
export interface UpdateOffer {
  computer: string;
  mods: number;
  configs: number;
  others: number;
  bytes: number;
  nothing: boolean;
}

/** A phone the computer remembers (`transfer_phones`). */
export interface RememberedPhone {
  id: string;
  phone: string;
}

/** A world of the phone for "Give a world to the computer" (`transfer_back_worlds`). */
export interface BackWorld {
  folder: string;
  bytes: number;
  /** Milliseconds since 1970 of its last change. */
  changed: number | null;
}

/** `transfer://take`: the phone's bar. */
export interface TakeEvent {
  bytes: number;
  totalBytes: number;
}

/** `instances://duplicate` while an installation is duplicated. */
export interface DuplicateProgress {
  /** The original installation. */
  instanceId: string;
  phase: 'copying' | 'done' | 'cancelled' | 'failed';
  bytes: number;
  totalBytes: number;
  files: number;
  totalFiles: number;
}

/** One installation and what the user made in it. */
export interface InstallationData {
  instanceId: string;
  displayName: string;
  versionLabel: string;
  data: UserData;
}

/** What each part of a reset would remove. */
export interface ResetPreview {
  installations: InstallationData[];
  gameFilesBytes: number;
  backupCount: number;
  backupBytes: number;
  microsoftAccounts: number;
  notokenProfiles: number;
  temporaryBytes: number;
}

/** The parts of the launcher to reset. */
export interface ResetChoice {
  settings: boolean;
  installations: boolean;
  /** Back up installations holding worlds, mods, packs or screenshots first. */
  backUpInstallations: boolean;
  gameFiles: boolean;
  accounts: boolean;
  backups: boolean;
  traffic: boolean;
  temporary: boolean;
}

export interface ResetReport {
  backedUp: number;
  deletedInstallations: number;
  deletedBackups: number;
  freedBytes: number;
  signedOut: number;
}

/** One screenshot file of an installation. */
export interface Screenshot {
  file: string;
  takenAt: string;
  bytes: number;
  width: number | null;
  height: number | null;
}

export interface Gallery {
  /** Installations with screenshots, the one with the newest first; each newest first. */
  installations: { instanceId: string; screenshots: Screenshot[] }[];
  totalBytes: number;
}

/** Bytes the launcher downloaded, by source. */
export interface TrafficUsage {
  /** Game files and Mojang's Java. */
  game: number;
  /** Java from Adoptium. */
  java: number;
  loaders: number;
  /** Version lists and other metadata. */
  metadata: number;
  /** Files from the catalog of mods. */
  mods: number;
}

export interface TrafficSummary {
  /** `YYYY-MM`. */
  month: string;
  thisMonth: TrafficUsage;
  /** Newest first. */
  earlier: { month: string; bytes: number }[];
}

// ---------------------------------------------------------------- crash reports

/** What a report is about: a crashed game run or a failure of the launcher. */
export type ReportSubject =
  | { type: 'game'; runId: string; instanceId: string }
  | { type: 'launcher'; failureId: string }
  /** A hosted world's server that crashed or hung too often. */
  | { type: 'world'; worldId: string };

export interface ReportFile {
  name: string;
  /** Already scrubbed: what would be sent. */
  text: string;
  /** Left unticked at first: long and seldom needed (Forge's debug.log). */
  optional?: boolean;
}

/** How much the scrubbing replaced. */
export interface ScrubCounts {
  chatLines: number;
  names: number;
  addresses: number;
  worlds: number;
  ids: number;
}

export interface ReportPreview {
  id: string;
  source: 'game' | 'launcher';
  kind: string;
  signature: string;
  game: {
    version: string;
    loader: string;
    loaderVersion: string;
    java: string;
    mods: number;
    /** The phone's graphics chip and Android version, only from a phone. */
    device?: string;
  } | null;
  files: ReportFile[];
  removed: ScrubCounts;
}

/** `queued`: the service could not be reached; the report goes later by itself. `refused`:
 * the service did not take it, and it goes nowhere. */
export type Delivery = 'sent' | 'queued' | 'refused';

/** What a log link is made from: a finished game's files, or the game lines the
 * console holds now. */
export type LogShareSubject =
  { type: 'run'; instanceId: string; runId: string } | { type: 'console' };

/** One file a link can show, already scrubbed: what the page would show. */
export interface LogShareFile {
  name: string;
  text: string;
  lines: number;
  bytes: number;
}

export interface LogSharePreview {
  id: string;
  files: LogShareFile[];
  removed: ScrubCounts;
  /** The longest file a link takes, in bytes (signed `log-share` data, bounded). */
  maxBytes: number;
}

/** The crash's cause in the words the player saw, for the page. */
export interface LogShareCause {
  title: string;
  fix: string;
}

/** A link the player made: kept on this computer with its delete key (not shown). */
export interface LogShareLink {
  id: string;
  url: string;
  file: string;
  /** The installation's name when it came from a game; null from the console. */
  instance: string | null;
  createdAt: string;
  expiresAt: string;
}

/** A file of a review: scrubbed text, or a PNG or JPEG in base64. */
export interface ReviewFile {
  name: string;
  kind: 'text' | 'image';
  text?: string;
  data?: string;
}

/** Texts found or read for a review, scrubbed, and what the scrubbing replaced. */
export interface ReviewFound {
  files: ReviewFile[];
  removed: ScrubCounts;
}

export type ReviewKind = 'bug' | 'idea' | 'question' | 'impression';

/** What the review form sends. */
export interface ReviewDraft {
  kind: ReviewKind;
  category: string;
  subcategory: string | null;
  /** Optional, one line of at most 80 characters ("Crash with shaders"). */
  subject: string | null;
  message: string;
  rating: number | null;
  linkAccount: boolean;
  diagnosticId: string | null;
  ad: number | null;
  /** The monitoring's server complained about. */
  listing: number | null;
  /** What a complaint says is wrong (`complaintReasons` of shared/reviews-categories.json). */
  reason: string | null;
  files: ReviewFile[];
}

export type ReviewStatus = 'sent' | 'read' | 'answered' | 'closed' | 'gone';

/** A review this computer sent, with what the service last said of it. */
export interface SentReview {
  id: number;
  sentAt: string;
  kind: ReviewKind;
  category: string;
  subcategory: string;
  /** What the player called it, if they did. */
  subject: string | null;
  excerpt: string;
  account: boolean;
  status: ReviewStatus;
  reply: string | null;
  replied: string | null;
  replySeen: boolean;
  /** The launcher's screen the button under the answer opens. */
  replyShow?: FenekShot | null;
  /** What Fenek found right after the review was sent. */
  hint?: ReviewHint | null;
  hintSeen?: boolean;
}

/** "The launcher may already have this": a sentence and the screen it is about. */
export interface ReviewHint {
  text: string;
  show: FenekShot;
}

export interface MyReviews {
  reviews: SentReview[];
  /** Answers not read yet. */
  unseen: number;
  /** Reviews waiting to be sent. */
  waiting: number;
}

/** A coin and network the creator program pays in. Money is in micro-dollars. */
export interface EarnPayout {
  id: string;
  coin: string;
  network: string;
  /** The network wants a memo or comment besides the address. */
  memo: boolean;
  minMicro: number;
  feeMicro: number;
}

/** The creator program's rules, the same for every player. */
export interface EarnRules {
  /** Open to every player; while closed, only test accounts see it. */
  open: boolean;
  currency: 'USD';
  /** YouTube videos' price, micro-dollars per 1000 counted views. */
  ratePer1000Micro: number;
  /** Each platform's price, YouTube Shorts apart; null from an older service. */
  ratesPer1000Micro?: EarnKindRates | null;
  thresholdMicro: number;
  windowDays: number;
  holdDays: number;
  /** The version of the rules a player agrees to. */
  terms: number;
  payouts: EarnPayout[];
}

/** One line of the player's money journal. */
export interface EarnLine {
  id: number;
  /** Unix seconds. */
  at: number;
  kind: 'earn' | 'adjust' | 'payout' | 'refund' | 'void';
  amountMicro: number;
  reason: string;
}

/** The signed-in player's place in the program. */
export interface EarnCabinet {
  visible: boolean;
  tester: boolean;
  joined: boolean;
  terms: number;
  acceptedTerms: number | null;
  adult: boolean | null;
  status: 'active' | 'blocked' | null;
  balanceMicro: number;
  availableMicro: number;
  pendingMicro: number;
  paidMicro: number;
  todayMicro: number;
  thresholdMicro: number;
  lines: EarnLine[];
  /** The creator's code and the link for descriptions, once joined (stage 2). */
  code: string | null;
  link: string | null;
  channels: EarnChannel[];
  /** Which platforms can be linked and counted now. */
  platforms: EarnPlatformState[];
  videos: EarnVideo[];
  /** Asked for and not sent yet, already off the balance (stage 3). */
  payingMicro: number;
  /** The newest payouts the player asked for. */
  payouts: EarnWithdrawal[];
}

export type EarnWithdrawalState = 'waiting' | 'sending' | 'sent' | 'refused' | 'cancelled';

/** A payout the player asked for; a person sends it by hand. Times are Unix seconds. */
export interface EarnWithdrawal {
  id: number;
  rail: string;
  coin: string | null;
  network: string | null;
  address: string;
  memo: string;
  /** Taken off the balance, the network's fee included. */
  amountMicro: number;
  feeMicro: number;
  state: EarnWithdrawalState;
  asked: number;
  done: number | null;
  tx: string | null;
  /** The transaction on its network's explorer. */
  txUrl: string | null;
  /** What was sent, in the coin. */
  coinAmount: string | null;
  /** The program's words, when refused. */
  note: string;
}

/** What asking for a payout, or cancelling one, came to. */
export type EarnPayoutDone =
  | { result: 'done'; view: EarnView }
  | {
      result:
        | 'address'
        | 'memo'
        | 'rail'
        | 'belowMinimum'
        | 'short'
        | 'open'
        | 'terms'
        | 'state'
        | 'missing'
        | 'tooMany'
        | 'closed'
        | 'notJoined'
        | 'blocked'
        | 'held'
        | 'signedOut'
        | 'signInAgain'
        | 'unreachable';
    };

export type EarnPlatform =
  'youtube' | 'vk' | 'twitch' | 'telegram' | 'vkpost' | 'rutube' | 'twitchclip';

/** What a video's price is chosen by: its platform, YouTube Shorts apart. */
export type EarnKind = 'youtube' | 'shorts' | EarnPlatform;

/** Micro-dollars per 1000 counted views on each platform. */
export type EarnKindRates = Record<'youtube' | 'shorts' | 'vk' | 'twitch', number> & {
  /** Kinds added later; an older service sends none. */
  telegram?: number | null;
  vkpost?: number | null;
  rutube?: number | null;
  twitchclip?: number | null;
};

/** A channel the player proved is theirs. */
export interface EarnChannel {
  platform: EarnPlatform;
  title: string;
  linked: number;
}

export interface EarnPlatformState {
  id: EarnPlatform;
  count: boolean;
}

export type EarnVideoState = 'checking' | 'counting' | 'fix' | 'review' | 'rejected' | 'closed';

/** A video the player sent. Times are Unix seconds. */
export interface EarnVideo {
  id: number;
  platform: EarnPlatform;
  url: string;
  title: string;
  state: EarnVideoState;
  /** A fixed word: what to fix, or why it waits or stopped. */
  problem: string;
  /** The program's words for the player. */
  note: string;
  added: number;
  published: number | null;
  windowEnd: number | null;
  views: number;
  earnedMicro: number;
  checked: number | null;
  recheckAt: number | null;
  /** Which price it earns by; empty while not checked yet. */
  kind?: EarnKind | '';
  /** The multiplier its newest counted day was paid at, and why; none before. */
  level?: EarnVideoLevel | null;
}

/**
 * A video's price level: `permille` of the kind's price (1000 = as set), told
 * by `from` (`language:hi,clicks:300,installs:40,plays:12`, or empty).
 */
export interface EarnVideoLevel {
  permille: number;
  from: string;
}

/** What sending a video, or asking for its new check, came to. */
export type EarnVideoDone =
  | { result: 'done'; view: EarnView }
  | { result: 'wait'; retryAt: number }
  | {
      result:
        | 'notAVideo'
        | 'later'
        | 'taken'
        | 'tooMany'
        | 'notReady'
        | 'platform'
        | 'missing'
        | 'closed'
        | 'notJoined'
        | 'blocked'
        | 'signedOut'
        | 'signInAgain'
        | 'unreachable';
    };

export type EarnProblem = 'signedOut' | 'signInAgain' | 'unreachable';

/** The service turns this launcher away until it is updated. */
export interface EarnOutdated {
  /** The least version the service answers, `X.Y.Z`. */
  minimum: string;
  /** Earn shows in the rail: the program is open, or the player tests it. */
  shown: boolean;
}

/** The rules and the player's cabinet, or why not. */
export interface EarnView {
  rules: EarnRules | null;
  cabinet: EarnCabinet | null;
  problem: EarnProblem | null;
  /** Set when the service asks for a newer launcher; rules and cabinet are then null. */
  outdated?: EarnOutdated | null;
}

/** What joining the program came to. */
export type EarnJoined =
  | { result: 'joined'; view: EarnView }
  | { result: 'newTerms'; view: EarnView }
  | { result: 'closed' | 'blocked' | 'signedOut' | 'signInAgain' | 'unreachable' };

export type FailureKind = 'panic' | 'frontend' | 'unclean_exit' | 'hang';

/** A failure of the launcher itself, newest first. */
export interface FailureSummary {
  id: string;
  kind: FailureKind;
  at: string;
  version: string;
  message: string;
  /** Where a panic happened: a source file and line. */
  place?: string | null;
  reported: boolean;
}

// ----- the catalog of mods -----

/** What the catalog holds. */
export type ModsKind = 'mod' | 'modpack' | 'resourcepack' | 'shader' | 'datapack' | 'world';

/** A website link the launcher was opened with: a catalog project's page. */
/** A screenshot the game's [To a friend] asked the friends window for ("Screenshot to a friend"). */
export interface GameShot {
  instanceId: string;
  file: string;
}

export interface SiteLink {
  kind: ModsKind;
  slug: string;
}

/** Every link kind emitted by the core (`src-tauri/src/site_link.rs`). */
export type CoreSiteLinkKind =
  ModsKind | 'server' | 'share' | 'open' | 'play' | 'instance' | 'version' | 'help' | 'film';

/** Raw link returned by `site_link_take` (`src-tauri/src/site_link.rs::SiteLink`). */
export interface CoreSiteLink {
  kind: CoreSiteLinkKind;
  slug: string;
  /** `play`: optional build number on the server's card (1 to 4). */
  build?: number;
  /** `play` / `instance`: link origin (`site`, `discord`, `qr`, `shortcut`, `steam`, etc.). */
  from?: string;
  /** `instance`: start the game immediately when verified by shortcut/tile. */
  start?: boolean;
  /** `instance`: turn "Smooth play" on first, as the uninstaller's help was asked to. */
  smooth?: boolean;
  /** `help`: the crash whose window opens, with the fix to press. */
  crash?: { runId: string; instanceId: string; fix?: CrashAction };
  /** `help`: the way to the place the topic is about. */
  way?: FenekWay;
}
export type ModsSource = 'modrinth' | 'curseforge' | 'packwiz' | 'own' | 'external' | 'studio';
/** `trending`: the most downloads gained in the last week. */
export type ModsSort = 'relevance' | 'downloads' | 'updated' | 'new' | 'title' | 'trending';

export interface ModsSearchQuery {
  text: string;
  kind: ModsKind | null;
  game: string | null;
  loader: string | null;
  /** A category: an ID of the shared list (`mod.optimization`) or a site's slug. */
  category: string | null;
  /** More categories: a project in any of them (8 at most, with `category`). */
  categories?: string[];
  /** Where projects came from: `own` for players' packs. */
  source?: ModsSource | null;
  /** Added to the catalog in the last this many days (1 to 365). */
  since?: number | null;
  /** One of the catalog's collections, by its ID. */
  collection?: string | null;
  /** On a phone, only modpacks that suit it so. */
  fit?: PackFit | null;
  sort: ModsSort | null;
  offset: number;
  limit: number | null;
  /** The interface's language for translated summaries; set by `ipc`. */
  lang?: string | null;
}

/** How a modpack suits the phone, by its mods and the phone's strength. */
export type PackFit = 'light' | 'heavy' | 'computer';

/** A project in a list. */
export interface ModsHit {
  id: string;
  kind: ModsKind;
  slug: string;
  title: string;
  summary: string;
  /** Only from files-mods.lapi.sh. */
  icon: string | null;
  downloads: number;
  /** `importing`: still being brought in. */
  status: 'importing' | 'ready';
  /** Unix seconds. */
  updated: number;
  author: string | null;
  sources: ModsSource[];
  /** Loaders its versions are for (of the game version searched for). */
  loaders: string[];
  /** Its categories in the shared list (`mod.optimization`). */
  categoryIds: string[];
  /** The first picture of its gallery, small; only from files-mods.lapi.sh. */
  cover: string | null;
  /** Its summary machine-translated into the interface's language. */
  summaryTranslated?: string | null;
  /** Our review's first sentence in the interface's language, once the review is in all
   * of the site's languages: shown over the summary. */
  pitch?: string | null;
  /** On a phone, a modpack's mods and how it suits it, once the catalog read it. */
  mods?: number | null;
  packFit?: PackFit | null;
}

/** One of the player's folders of favourites. */
export interface FavFolder {
  /** A UUID the launcher made. */
  id: string;
  /** The player's own text: shown as plain text, at most 40 characters. */
  name: string;
  /** At most 200 characters. */
  about: string;
  /** The catalog's project ids, in the folder's order. */
  projects: string[];
}

/** A change to the folders, as the catalog takes it. */
export type FavOp =
  | { op: 'folder'; id: string; name: string; about: string }
  | { op: 'drop'; id: string }
  | { op: 'add'; folder: string; project: string }
  | { op: 'remove'; folder: string; project: string }
  | { op: 'note'; project: string; note: string }
  | { op: 'order'; folder: string; projects: string[] }
  | { op: 'folders'; ids: string[] }
  | { op: 'follow'; code: string }
  | { op: 'unfollow'; code: string }
  | { op: 'wait'; project: string; game: string; loader: string }
  | { op: 'unwait'; project: string; game: string; loader: string };

/**
 * A version waited for (stage 4): a project with no file yet for an installation's
 * game version and loader (`LoaderKind`, empty for none).
 */
export interface FavWait {
  project: string;
  game: string;
  loader: string;
}

/** A version waited for that came out. */
export interface FavReady extends FavWait {
  versionId: string;
  number: string;
  title: string;
  kind: ModsKind;
  icon: string | null;
}

/** A project of a Modrinth collection the catalog does not have. */
export interface FavMissing {
  /** Modrinth's id. */
  id: string;
  /** Modrinth's name; empty when it did not say. */
  title: string;
  /** The link a request to the catalog takes. */
  link: string;
}

/** What a public Modrinth collection holds of the catalog. */
export interface FavCollection {
  /** Its name, for the new folder; empty when it had none. */
  name: string;
  /** The catalog's projects of it, in its order. */
  projects: string[];
  missing: FavMissing[];
}

/** A game version with a loader for a new installation from a folder (stage 5). */
export interface FavPair {
  game: string;
  /** Empty for the game without a loader. */
  loader: '' | 'fabric' | 'quilt' | 'forge' | 'neoforge';
  /** The folder's projects with a version for it. */
  count: number;
  /** Those without one. */
  missing: string[];
}

/** The best pairs for a folder, best first. */
export interface FavPairs {
  /** The folder's projects a new installation takes (mods, resource packs, shaders). */
  total: number;
  pairs: FavPair[];
}

/** A new installation for a folder. */
export interface FavInstancePayload {
  displayName: string;
  game: string;
  loader: FavPair['loader'];
  /** The projects it will take, for its memory. */
  count: number;
  /** Made to become a pack. */
  pack: boolean;
}

/** A code the account gave one of its folders (stage 3). */
export interface FavCode {
  code: string;
  folder: string;
  /** The owner's notes show with the folder. */
  notes: boolean;
}

/** A friend's folder as its code shows it: never whose it is. */
export interface FavShared {
  code: string;
  name: string;
  about: string;
  projects: string[];
  /** Only when the owner shows them. */
  notes: Record<string, string>;
}

/** The favourites as the launcher keeps them. */
export interface FavsView {
  folders: FavFolder[];
  /** The player's note per project id. */
  notes: Record<string, string>;
  /** The codes of the folders shared. */
  codes: FavCode[];
  /** Friends' folders followed, by their codes. */
  follows: string[];
  /** Versions waited for. */
  waits: FavWait[];
  /** Kept in the launcher account, the same on every device. */
  signedIn: boolean;
  /** Changes not in the account yet (offline, or signed out). */
  waiting: number;
}

/** A project of a folder, with what fits the installation chosen. */
export interface FavCard extends ModsHit {
  /** The newest version for the installation; null when none fits (or none is chosen). */
  fit: { versionId: string; number: string } | null;
  /** The launcher put it into the installation already. */
  installed: boolean;
}

export interface FavCards {
  cards: FavCard[];
  /** Projects the catalog no longer shows. */
  gone: string[];
}

/** A version of a folder chosen to go in. */
export interface FavPick {
  projectId: string;
  versionId: string;
  title: string;
}

export interface FavPlanItem {
  projectId: string;
  title: string;
  kind: string;
  icon: string | null;
  number: string;
  size: number;
  /** For a dependency: the chosen project that needs it. */
  neededBy: string | null;
}

/** A chosen version that will not go in: `there`, `missing`, `incompatible`, `name_taken`,
 * `held` or `failed`. */
export interface FavRefused {
  title: string;
  reason: string;
}

/** What putting a folder's versions into an installation would do. */
export interface FavPlan {
  items: FavPlanItem[];
  needed: FavPlanItem[];
  refused: FavRefused[];
  totalBytes: number;
  approval: ApprovalRequest | null;
}

export interface ModsSearchPage {
  total: number;
  hits: ModsHit[];
  /** What the catalog read from the words, when that is more than the words. */
  understood?: Understood | null;
}

/**
 * A description as safe nodes (never HTML): `k` is the element; `a` has `href`
 * (https only), `img` has `href` (files-mods.lapi.sh only) and `text` (its
 * description).
 */
export interface DocNode {
  k: string;
  text?: string;
  href?: string;
  c?: DocNode[];
}

export interface ModsProject {
  id: string;
  kind: ModsKind;
  slug: string;
  title: string;
  summary: string;
  body: DocNode[];
  license: string;
  icon: string | null;
  clientSide: 'required' | 'optional' | 'unsupported' | 'unknown';
  serverSide: 'required' | 'optional' | 'unsupported' | 'unknown';
  status: 'importing' | 'ready';
  downloads: number;
  followers: number;
  published: number;
  updated: number;
  /** When the source stopped having it; the catalog keeps it. */
  goneAt: number | null;
  authors: { name: string; role: string }[];
  /** The sites' own slugs. */
  categories: string[];
  /** Its categories in the shared list (`mod.optimization`). */
  categoryIds: string[];
  sources: { source: ModsSource; url: string | null }[];
  gallery: { url: string; thumb: string | null; title: string; description: string }[];
  /** Its short trailers, one per language, the source language first. */
  trailers?: ModsTrailer[];
  /** Its long video reviews, the same way. */
  videos?: ModsTrailer[];
  /** In the interface's language, when the catalog has one or is making it. */
  translation?: ModsTranslation | null;
  /** A modpack's graphics in 26.2+, as its author set them. */
  graphics?: PackGraphics;
  /** What this modpack needs, against what this device gives. */
  packNeeds?: ModsPackNeeds;
}

/** A modpack against this device (`mods::PackNeeds`): the memory such a pack asks for and the
 * game gets here by itself, in MiB. */
export interface ModsPackNeeds {
  mods: number;
  /** On a phone, how the pack suits it. */
  fit: PackFit | null;
  needsMib: number | null;
  getsMib: number | null;
  /** This computer gives the game far less than the pack needs. */
  short: boolean;
}

/** A project's video in one language (`mods::Trailer`), a short trailer or a long
 * review: its YouTube video where there is one, else our own file (`https://cdn-mods.lapi.sh/farm/<sha256>`). */
export interface ModsTrailer {
  lang: string;
  youtube: string | null;
  file: string | null;
  /** A poster of its shape on files-mods.lapi.sh. */
  poster: string;
  /** How long it is, and its own title in its language, where known. */
  seconds: number | null;
  title: string | null;
}

/** Our released review of a project (`mods::review::Review`), in the interface's
 * language when a review is written in it, else in the source language. */
export interface ModsReview {
  /** When a moderator released it (Unix seconds). */
  at: number;
  lang: 'en' | 'ru';
  summary: string;
  sections: ModsReviewSection[];
  /** The bot's numbers, made by our code from its play. */
  table: ModsReviewRow[];
  /** The section after which the table goes. */
  tableAt: number;
}

export interface ModsReviewSection {
  heading: string;
  /** Its claims as points rather than one paragraph. */
  list: boolean;
  /** `lead`: the one a player should not miss. */
  claims: { text: string; lead: boolean }[];
  /** `after`: the claim it shows; the page puts it right after that claim. */
  pictures: {
    caption: string;
    after: number;
    thumb: string;
    full: string;
    anim: string | null;
  }[];
  /** The tables of the mod's things shown after it (its food, tools, mobs…). */
  tables: ModsReviewThings[];
}

/** A table of the mod's things made from the bot's play: the mod's rows, then the plain
 * game's (`plain`) for comparison. */
export interface ModsReviewThings {
  id: string;
  title: string;
  columns: string[];
  rows: { cells: string[]; plain: boolean }[];
}

export interface ModsReviewRow {
  label: string;
  plain: string;
  with: string;
  change: string;
  /** Whether the change is clear; an unclear one is shown muted. */
  clear: boolean;
  tone: '' | 'better' | 'worse';
}

/** A modpack's graphics in 26.2+; a side left out runs as the game decides. */
export interface PackGraphics {
  pc?: GraphicsBackend;
  phone?: GraphicsBackend;
}

/** A machine translation of a project's summary and description. */
export interface ModsTranslation {
  /** `pending`: being made, ask again later. */
  state: 'machine' | 'pending';
  lang: string;
  summary: string;
  body: DocNode[];
  /** Some pieces were left untranslated. */
  partial: boolean;
  /** Unix seconds. */
  at: number;
}

export interface ModsVersionFile {
  name: string;
  size: number;
  sha256: string | null;
  primary: boolean;
  url: string | null;
  /** Held back by the catalog's malware check: not installed. */
  held: boolean;
  /** Kept by the catalog and found clean by its check (or kept by the owner's word). */
  checked: boolean;
}

export interface ModsVersion {
  id: string;
  projectId: string;
  number: string;
  name: string;
  /** Empty in lists. */
  changelog: DocNode[];
  channel: 'release' | 'beta' | 'alpha';
  published: number;
  downloads: number;
  /** `all`: kept; otherwise the catalog fetches the files on first install. */
  saved: 'all' | 'partial' | 'none';
  games: string[];
  loaders: string[];
  files: ModsVersionFile[];
  dependencies: {
    kind: 'required' | 'optional' | 'incompatible' | 'embedded';
    projectId: string | null;
    versionId: string | null;
    /** Its card, when the catalog has the project. */
    title: string | null;
    slug: string | null;
    icon: string | null;
    /** Its page on Modrinth when the catalog has not got it: to add it. */
    sourcePage: string | null;
  }[];
  goneAt: number | null;
  /** Where the catalog took it from. */
  source: ModsSource | null;
  /** The phone lab's checks of this very version, the newest first. */
  phone: ModsPhoneCheck[];
  /** Confirmed single-mod failures of this very version on the lab's phones (Layer 2). */
  phoneFail?: ModsPhoneFailCheck[];
  /** Soft Android bytecode risk words from `.class` scanning (Layer 3). */
  phoneRisks?: ModsPhoneRisk[];
  /** The computers whose native libraries its files carry, when none is for a phone: it
   * will not start on one (stage 7). Empty: nothing found. */
  pcOnly: ('windows' | 'macos' | 'linux')[];
  /** Exact native library targets carried by the main file (`windows-x64`, `macos-arm64`, ...). */
  nativeTargets?: string[];
  /** Manual per-OS incompatibility tags set in the catalog (`macos-arm64`, `android`, ...). */
  incompatibleOs?: string[];
  /** Compatibility with this machine (`ok`, `pc_only`, `likely_incompatible`, `os_incompatible`). */
  nativeCompat?: 'ok' | 'pc_only' | 'likely_incompatible' | 'os_incompatible';
  /** Platforms the mod carries natives for when `nativeCompat` flags a mismatch. */
  nativePlatforms?: string[];
  /** Catalog launch check state for a modpack version. */
  packCheck?: ModsPackCheck | null;
}

/** Catalog launch check state for a modpack version. */
export type ModsPackCheck = 'queued' | 'static_fail' | 'works' | 'fails';

/** Soft Android bytecode risk flags detected statically from `.class` constant pools. */
export type ModsPhoneRisk = 'vulkan_only' | 'desktop_gui' | 'desktop_gl' | 'runtime_native_dl';

/** A version went into a world over a loader on the lab's phones. */
export interface ModsPhoneCheck {
  game: string;
  loader: string;
  loaderVersion: string;
  phones: number;
  passed: number;
  /** Seconds since 1970. */
  at: number;
}

/** Fixed failure reason words reported by the phone lab. */
export type ModsPhoneFailReason =
  | 'glibc'
  | 'unsatisfied_link'
  | 'gl_unsupported'
  | 'mixin_crash'
  | 'oom'
  | 'native_crash'
  | 'timeout'
  | 'other';

/** A version failed alone on one or more lab phones despite a passing baseline. */
export interface ModsPhoneFailCheck {
  game: string;
  loader: string;
  loaderVersion: string;
  phones: number;
  passed: number;
  failed: number;
  reason: ModsPhoneFailReason;
  failedSlots: string[];
  /** Seconds since 1970. */
  at: number;
}

/** How many projects a search finds in one category of the shared list. */
export interface ModsCategoryCount {
  id: string;
  count: number;
}

/**
 * A collection of the catalog's. Presets (`popular-week`, `new`,
 * `players-packs`) are named by the interface; the owner's carry titles.
 */
export interface ModsCollection {
  id: string;
  preset: boolean;
  /** By language tag. */
  titles: Record<string, string>;
  notes: Record<string, string>;
  /** The game version and loader the owner made it for. */
  game: string | null;
  loader: string | null;
  /** The search fields that list it. */
  query: {
    sort: ModsSort | null;
    since: number | null;
    source: ModsSource | null;
    collection: string | null;
  };
  /** Its projects for the game version and loader asked for. */
  count: number;
  /** The first projects' icons (4 at most) and titles (2). */
  icons: string[];
  names: string[];
}

export interface ModsVersionsQuery {
  game: string | null;
  loader: string | null;
  channel: 'release' | 'beta' | 'alpha' | null;
  offset: number;
  /** At most 100; 50 when null. */
  limit: number | null;
}

export interface ModsVersionPage {
  /** How many match the query. */
  total: number;
  versions: ModsVersion[];
  /** The game versions (newest first) and loaders of all its versions: the filters' choices. */
  games: string[];
  loaders: string[];
  /** Newest modpack version with a passing launch check (`works`), if any. */
  newestWorking?: string | null;
}

export interface ModsCandidate {
  source: ModsSource;
  id: string;
  kind: ModsKind | null;
  title: string;
  summary: string;
  author: string;
  downloads: number;
  /** Already in the catalog. */
  projectId: string | null;
  /** Its icon and poster, kept by the catalog. */
  icon: string | null;
  banner: string | null;
}

/** A request to add to the catalog. */
export interface ModsImportRequest {
  id: string;
  input: string;
  state: 'queued' | 'choosing' | 'importing' | 'ready' | 'failed';
  error: string | null;
  projectId: string | null;
  candidates: ModsCandidate[];
  created: number;
  finished: number | null;
}

export type ModsMisfit = 'no_loader' | 'wrong_loader' | 'wrong_game';

export interface ModsPlanItem {
  projectId: string;
  title: string;
  kind: ModsKind;
  icon: string | null;
  versionId: string;
  number: string;
  published: number;
  fileName: string;
  size: number;
  /** The catalog keeps the file already; otherwise it fetches it first. */
  kept: boolean;
  dependency: boolean;
  path: string;
  replaces: string | null;
  /** The same file is there already. */
  present: boolean;
}

export interface ModsPlan {
  items: ModsPlanItem[];
  missing: { projectId: string | null; title: string | null }[];
  conflicts: {
    path: string;
    reason: 'incompatible' | 'name_taken' | 'held';
    title: string | null;
  }[];
  misfit: ModsMisfit | null;
  totalBytes: number;
  /** On a metered connection, why this download asks first. */
  approval: ApprovalRequest | null;
  /** Files there but turned off that this needs: turned on with it. */
  turnOn: { path: string; title: string }[];
  /** What the mods' own jars say may stop the game; not in the way. */
  problems: ModsSetProblem[];
  /** The version asked for does not run here, and this one does. */
  instead: { versionId: string; number: string } | null;
}

/** Something in the way of a set of mods starting, as their jars say. */
export interface ModsSetProblem {
  kind:
    | 'missing'
    | 'wrong'
    | 'breaks'
    | 'twice'
    | 'other_loader'
    | 'pc_only'
    | 'other_platform'
    | 'known_broken';
  /** The mod that says so; for `twice`, the files that are the same mod. */
  titles: string[];
  /** The mod it needs or breaks: a mod ID, or `minecraft`, the loader's ID or `java`;
   * for `other_loader`, the mod's own ID (empty when unknown). */
  id: string;
  /** The versions it takes, in the loader's own words; none: any. */
  versions: string[];
  found: string | null;
  /** The mod that gives what was found; null: the game, the loader or Java. */
  from: string | null;
  /** For `other_loader`: the loader the jar is made for. */
  loader: 'fabric' | 'quilt' | 'forge' | 'neoforge' | null;
  /** For `known_broken` and `other_loader`: what puts it right; `versions` holds the version that works. */
  fix?: 'newer' | 'older' | 'off';
  /** For `known_broken` and `other_loader`: the jar, as on disk now. */
  file?: string;
}

/** What the jars of an installation's mods folder say, for its list. */
/** What a jar the launcher did not install says it is (content::OwnMod). */
export interface ModsOwnMod {
  path: string;
  name: string | null;
  version: string | null;
}

export interface ModsFolderCheck {
  problems: ModsSetProblem[];
  /** The name and version each jar the launcher did not install gives itself. */
  own: ModsOwnMod[];
  /** Files added because another mod needed them that no turned-on mod needs. */
  unused?: string[];
}

/** How a mod at the other end of a link stands. */
export type ModLinkState = 'on' | 'off' | 'missing' | 'wrong';

/** A mod at the other end of a link. */
export interface ModLink {
  /** Its file as on disk now; null when missing. */
  path: string | null;
  /** The mod ID that ties the two. */
  modId: string;
  /** What to call it when the list knows nothing better. */
  name: string;
  state: ModLinkState;
  /** For `wrong` (and `missing`): the versions taken, in the loader's words. */
  wanted: string | null;
  /** For `wrong`: the version there. */
  have: string | null;
}

/** What a mod needs and what needs it (`mods_links`). */
export interface ModsLinks {
  /** False: its jar could not be read, it is shown without its own needs. */
  read: boolean;
  modIds: string[];
  needs: ModLink[];
  neededBy: ModLink[];
}

/** A step of an invite link counted anonymously, as `usage::INVITES` names it: the
 * card shown, how the link was sent, and what who came by one answered. */
export type InviteStep =
  InvitePlace | 'discord' | 'shown' | 'copied' | 'sheet' | 'qr' | 'asked' | 'added' | 'declined';

/** A step of the "Links" dialog counted anonymously. */
export type LinksStep = 'open' | 'step' | 'more' | 'turn_on' | 'add';

/** Which mods need one about to be turned off or removed. */
export interface ModsNeededBy {
  neededBy: string[];
  /** What the launcher added that only it needed. */
  unused: { path: string; title: string }[];
  /** The worlds holding its blocks, which the game drops without it. */
  worlds?: string[];
  /** Some worlds were not looked through in time: they may hold its blocks too. */
  worldsUnchecked?: boolean;
}

export interface ModsInstallPayload {
  instanceId: string;
  version: string;
  world: string | null;
  replaces: string | null;
  /** An update goes on without copying the worlds first. */
  withoutCopy?: boolean;
}

/** The point "Put back as it was" goes back to. Times in seconds. */
export interface ModsRestorePoint {
  at: number;
  until: number;
  /** The game ran well since. */
  ranWell: boolean;
  /** A pack's or mood's update: the whole installation goes back. */
  whole: boolean;
  /** The worlds that come back with it. */
  worlds: string[];
  /** Of those, the ones played in since their copy: going back loses that. */
  changed: string[];
  /** The player went on without copying the worlds. */
  withoutWorlds: boolean;
}

/** What "Put back as it was" put back. */
export interface ModsUndone {
  files: number;
  worlds: string[];
  /** Worlds whose copy was deleted since. */
  lost: string[];
  whole: boolean;
  /** The earlier Minecraft version or loader came back: it needs an install. */
  reinstall: boolean;
}

/** Adding a map from the catalog as a new world. */
export interface ModsWorldPayload {
  instanceId: string;
  version: string;
}

/** What adding a map will do. */
export interface ModsWorldPlan {
  /** The world's folder name, one no world has yet. */
  name: string;
  size: number;
  /** The catalog keeps the file already. */
  kept: boolean;
  approval: ApprovalRequest | null;
}

/** What a picked instance, game folder or mods folder holds (stage 5). */
/** A file dropped on the window, read by the core. */
export interface DroppedFile {
  name: string;
  size: number;
  /** Base64 of the file, or of its end when `tail`; null when it is too large. */
  data: string | null;
  tail: boolean;
}

/** Something dragged over the main window. Positions are physical pixels of the page;
 * the counts come with enter and drop. */
export interface FileDropSignal {
  phase: 'enter' | 'over' | 'leave' | 'drop';
  x: number;
  y: number;
  items: number;
  folders: number;
  zips: number;
}

export interface ModsImportFound {
  /** Which of the pick's instances this is. */
  key: number;
  /** `minecraft`: a profile of the official launcher, or a build of a game folder without it. */
  format:
    | 'prism'
    | 'minecraft'
    | 'tlauncher'
    | 'atlauncher'
    | 'gdlauncher'
    | 'curseforge'
    | 'modrinth'
    | 'mrpack'
    | 'hmcl'
    | 'pcl'
    | 'lunar'
    | 'feather'
    | 'labymod'
    | 'badlion'
    | 'zalith'
    | 'fcl'
    | 'folder';
  /** Empty for the official launcher's profile of the latest release or snapshot (`preset`). */
  name: string;
  preset: 'release' | 'snapshot' | null;
  /** Its game folder is another profile's too. */
  shared: boolean;
  game: string | null;
  loader: LoaderKind | null;
  /** The version and loader were guessed from the mods. */
  guessed: boolean;
  files: number;
  bytes: number;
  mods: number;
  /** Jar mods its launcher laid over the game's jar. */
  jarMods: number;
  leftOut: number;
  /** The same by kind. */
  left: ModsImportLeft;
}

/** Structural finding inside a local .jar/.zip archive (pure format inspection). */
export type SafetyFinding =
  | { kind: 'embeddedProgram'; entry: string }
  | { kind: 'disguisedExecutable'; entry: string }
  | { kind: 'nativeLibrary'; entry: string }
  | { kind: 'unreadableNested'; entry: string }
  | { kind: 'hiddenEntries'; entry: string };

/** Overall safety level returned by the unified client safety gate. */
export type SafetyLevel = 'safe' | 'unverified' | 'structuralRisk' | 'blocked';

/** Unified safety evaluation for a single local file. */
export interface SafetyFileReport {
  name: string;
  bytes: number;
  sha1: string;
  level: SafetyLevel;
  findings: SafetyFinding[];
  inCatalog: boolean;
  hasProgram: boolean;
}

/** Prompt shown in the unified ModSafetyDialog before copying or launching. */
export interface SafetyPrompt {
  token: string;
  instanceId: string;
  level: SafetyLevel;
  sandboxOffered: boolean;
  offlineSandboxOffered: boolean;
  files: SafetyFileReport[];
}

export type SafetyConfirmChoice = 'cancel' | 'enableSandbox' | 'enableOfflineSandbox' | 'allowAsIs';

export type PrelaunchSafetyAction = 'removeAndPlay' | 'enableOfflineSandbox' | 'allowAsIs';

export type SafetyConfirmResult =
  | { kind: 'cancelled' }
  | { kind: 'contentDrop'; report: ModsContentDropReport }
  | { kind: 'jarMod'; view: JarModsView }
  | { kind: 'phoneFile'; name: string };

/** Result of dropping content files onto the Installed tab on a computer. */
export interface ModsContentDropReport {
  added: string[];
  blocked: string[];
  wrongLoader: string[];
  unsupported: string[];
  pending?: SafetyPrompt;
}

/** What stays in the other launcher, by kind. */
export interface ModsImportLeft {
  /** The launcher's own skins mod (TLauncher's). */
  skins: number;
  /** Accounts and the launcher's settings. */
  launcher: number;
  programs: number;
  logs: number;
  other: number;
  /** 1 when a PvP client's built-in mods (and LabyMod's addons) stay with it. */
  client: number;
}

/** The catalog's version of a mod a file of the player's is, found by its ID. */
export interface ModsReplacement {
  projectId: string;
  title: string;
  icon: string | null;
  versionId: string;
  number: string;
}

/** A file brought in that the catalog does not know, and what became of it. */
export interface ModsImportMissing {
  /** Relative to the game folder. */
  path: string;
  /** From the jar's own metadata, else the file's name. */
  title: string;
  state: 'harmful' | 'other' | 'found' | 'searching' | 'not_catalog' | 'own';
  /** For `other`: the catalog's version to replace it with. */
  offer: ModsReplacement | null;
}

/** What came over when bringing in: before the copy, after it, in the installation. */
export interface ModsImportCheck {
  /** The launcher it came from; set for an installation. */
  from: ModsImportFound['format'] | null;
  known: number;
  total: number;
  missing: ModsImportMissing[];
  /** More missing than are listed. */
  more: number;
  left: ModsImportLeft;
  /** The catalog was asked to look for what it lacks. */
  looked: boolean;
}

/** What one pick or drop holds: one source, or each instance of a launcher's folder. */
export interface ModsImportBatch {
  found: ModsImportFound[];
  /** Instances that could not be read, or more than are shown. */
  skipped: number;
  /** The phone's free space, for a move from another phone launcher. */
  freeBytes: number | null;
  /** No installation but a world, a mod or a pack, which the "Open file" sheet has now. */
  handed: boolean;
}

/** A usual place of another launcher's instances that holds some. */
export interface ModsImportPlace {
  key: number;
  launcher:
    | 'minecraft'
    | 'prism'
    | 'multimc'
    | 'tlauncher'
    | 'atlauncher'
    | 'gdlauncher'
    | 'curseforge'
    | 'modrinth'
    | 'hmcl'
    | 'pcl'
    | 'lunar'
    | 'feather'
    | 'labymod'
    | 'badlion'
    | 'pojav'
    | 'amethyst'
    | 'zalith'
    | 'fcl';
  /** Builds found; 0 for another phone launcher, read only after Android's window. */
  count: number;
}

/** What bringing in copied. */
export interface ModsImportReport {
  files: number;
  /** Already there from an earlier try. */
  kept: number;
  leftOut: number;
  /** Harmful files turned off as they were copied. */
  turnedOff: number;
  /** Jar mods added to the installation's list. */
  jarMods: number;
}

/** `mods://progress` while an install runs. */
export interface ModsProgress {
  instanceId: string;
  phase: 'fetching' | 'downloading' | 'unpacking' | 'uploading' | 'done' | 'failed' | 'cancelled';
  files: number;
  totalFiles: number;
  bytes: number;
  totalBytes: number;
}

/** A pack file the player may untick before it goes in ("Pack mods"). */
export interface ModsPackItem {
  path: string;
  kind: 'mod' | 'resourcepack' | 'shader';
  /** The file's name, for a file the catalog does not know. */
  name: string;
  title: string | null;
  icon: string | null;
  projectId: string | null;
  /** The pack's author marked it optional: unticked at first. */
  optional: boolean;
  /** Projects of the same pack it needs, as the catalog knows them. */
  requires: string[];
  /** A library other mods need: folded in the pick. */
  library: boolean;
  size: number;
}

/** A modpack version as the catalog has it (stage 3). */
export interface ModsPack {
  state: 'none' | 'working' | 'ready' | 'failed';
  /** Why it failed: a short code. */
  error: string | null;
  game: string | null;
  loader: { kind: LoaderKind; version: string } | null;
  /** Files the catalog keeps already, of all. */
  kept: number;
  total: number;
  /** Files left out by the catalog. */
  skipped: number;
  mods: number;
  totalBytes: number;
  /** On a metered connection, why the download asks first. */
  approval: ApprovalRequest | null;
}

/** What applying a modpack did. */
export interface ModsPackReport {
  files: number;
  /** The player's own changes, left as they are. */
  keptYours: number;
  leftOut: number;
  removed: number;
  /** Mods the player removed before, kept out of this version. */
  removedByYou: number;
  /** Pinned files left as they were, and copies of pinned projects not brought. */
  pinned: number;
}

/** A text of the catalog's in each language it was written in, by language tag. */
export type ModsTexts = Partial<Record<string, string>>;

/** A game version the moods are made for, with the loader its mods take. */
export interface ModsMoodGame {
  game: string;
  loader: LoaderKind;
}

/** A mood: the blocks that fit it, and those it starts with. */
export interface ModsMood {
  key: string;
  titles: ModsTexts;
  notes: ModsTexts;
  /** A launcher icon's name (`src/components/Icon.tsx`). */
  icon: string;
  blocks: string[];
  preset: string[];
}

/** A block: a few mods on one theme, taken or left whole. */
export interface ModsMoodBlock {
  key: string;
  titles: ModsTexts;
  notes: ModsTexts;
  /** Its main project's icon; only from files-mods.lapi.sh. */
  picture: string | null;
  /** It changes how worlds are made: it needs a new world. */
  world: boolean;
  mods: number;
  /** Bytes, all its mods. */
  size: number;
  /** When its mods were last found working together, Unix seconds. */
  checked: number;
  projects: string[];
}

/** `GET /v1/moods?game=…`: what an installation by mood is made of. */
export interface ModsMoods {
  /** The versions moods are made for; the first is the default. */
  games: ModsMoodGame[];
  game: string;
  loader: LoaderKind;
  /** The mods every installation by mood has; `projects` are their titles. */
  base: { mods: number; size: number; projects: string[] };
  moods: ModsMood[];
  blocks: ModsMoodBlock[];
  /** Pairs of blocks that do not go together. */
  apart: [string, string][];
}

/** A mood, a game version and the blocks chosen besides the base. */
export interface ModsMoodChoice {
  mood: string;
  game: string;
  blocks: string[];
}

/** What a chosen set would download, asked before the installation is made. */
export interface ModsMoodPlan {
  game: string;
  loader: LoaderKind;
  /** Jars in `mods/`. */
  mods: number;
  /** Versions the set puts in. */
  files: number;
  totalBytes: number;
  /** On a metered connection, why the download asks first. */
  approval: ApprovalRequest | null;
}

/** A version of the set that did not go in: `there` (it is in already) or `in_the_way`. */
export interface ModsMoodSkipped {
  title: string;
  reason: string;
}

/** What putting a mood's set into its installation did. */
export interface ModsMoodReport {
  /** Versions put in. */
  added: number;
  skipped: ModsMoodSkipped[];
}

/** What an installation's page shows of its mood (stage 5): a block of its mood
 * to add (at most once a week), and how many of its mods the catalog's set has in
 * another version. An installation without a mood has neither. */
export interface ModsMoodNews {
  addon: ModsMoodBlock | null;
  updates: number;
}

/** Overall progress of a mood's set (`mods://mood`): `done` of `total` versions. */
export interface ModsMoodProgress {
  instanceId: string;
  done: number;
  total: number;
}

export interface ContentItem {
  /** As on disk now, relative to the game folder. */
  path: string;
  folder: 'mods' | 'resourcepacks' | 'shaderpacks' | 'datapacks';
  /** Its name when on. */
  name: string;
  world: string | null;
  enabled: boolean;
  size: number;
  directory: boolean;
  projectId: string | null;
  versionId: string | null;
  title: string | null;
  versionNumber: string | null;
  icon: string | null;
  dependency: boolean;
  /** Where the catalog took its version from, when the launcher installed it. */
  source: ModsSource | null;
  /** The modpack the installation was made from brought it. */
  fromPack: boolean;
  /** The friend who shared this player's own file. */
  from?: string | null;
  /** The catalog still checks this own file: it plays only walled off. */
  held?: boolean;
  /** Pinned by the player: updates leave it as it is. */
  pinned: boolean;
  /**
   * The launcher's own Fenek Skins jar: the launcher puts it in and updates it,
   * and its switch is the installation's "Launcher skins".
   */
  launcherMod?: boolean;
}

/** Content of an installation that a search over all of them found. */
export interface ModsInstalledMatch {
  instanceId: string;
  instanceName: string;
  item: ContentItem;
}

/** The catalog's mod that puts in or updates one the game said is missing or too old. */
export interface ModsFix {
  /** As the loader named it. */
  modId: string;
  projectId: string;
  title: string;
  icon: string | null;
  versionId: string;
  number: string;
  /** The file there now that gives the mod: the fix is an update. */
  installed: string | null;
  /** A file of the player's the install replaces: pass it as `replaces` to the plan. */
  replaces: string | null;
  /** The file there now is pinned: the fix unpins it first. */
  pinned?: boolean;
}

/** The modpack an installation was made from. */
export interface ContentPack {
  projectId: string;
  versionId: string;
  title: string;
  versionNumber: string;
  icon: string | null;
  /** The code the pack came by, as the player sees it (`K7QM-3XRP`); updates come by it. */
  share: string | null;
  /** "Update without asking": a new version by the code goes in at Play without asking. */
  autoUpdate: boolean;
  /** "Do not get updates": updates by the code are neither looked for nor offered (stage 5). */
  unfollowed: boolean;
}

/** A new version by the code, asked about at Play (stage 3). */
export interface ModsPackDue {
  version: ModsVersion;
  /** As the player sees it, `K7QM-3XRP`. */
  code: string;
  /** "Update without asking": it goes in without asking. */
  auto: boolean;
}

/** One project another version of a pack adds, updates or removes. */
export interface ModsChange {
  title: string;
  icon: string | null;
  /** The version it had, when the catalog names it. */
  from: string | null;
  /** The version it gets, when the catalog names it. */
  to: string | null;
  /** An added one's files the player may untick before the update. */
  paths?: string[];
  /** An added one the pack marks optional: unticked at first. */
  optional?: boolean;
}

/** What another version of a pack changes (stage 3). */
export interface ModsChanges {
  /** Another Minecraft version: worlds open in the new one. */
  game: { from: string; to: string } | null;
  /** Another mod loader, as `Fabric 0.16.9`. */
  loader: { from: string; to: string } | null;
  added: ModsChange[];
  updated: ModsChange[];
  removed: ModsChange[];
  /** Counted in full, whatever the lists show. */
  addedCount: number;
  updatedCount: number;
  removedCount: number;
  /** The player's own mods, which no version of the pack brought. */
  yours: ModsYours[];
}

/** One of the player's own mods and what the update does to it. */
export interface ModsYours {
  /** As on disk now, relative to the game folder. */
  path: string;
  title: string;
  icon: string | null;
  /** `in_pack`: the new version brings it too; `no_version`: none for the new
   * Minecraft; `newer`: `toNumber` goes in for it. */
  note: 'in_pack' | 'no_version' | 'newer' | null;
  to: string | null;
  toNumber: string | null;
  /** What the window picks at first. */
  pick: ModsYoursChoice;
}

export type ModsYoursChoice = 'keep' | 'off' | 'remove';

/** What the player picked for one of their own mods. */
export interface ModsYoursPick {
  path: string;
  pick: ModsYoursChoice;
  /** With `keep`: the version for the new Minecraft that replaces it. */
  to?: string;
}

/** What the pack an installation was made from has newer. */
export type ModsPackNewest =
  | { state: 'newer'; version: ModsVersion }
  | { state: 'latest' }
  /** The code the pack came by leads nowhere now: no more updates. */
  | { state: 'revoked' }
  /** Not on the catalog's pages and no code kept: a code entered brings its updates. */
  | { state: 'needsCode' };

export interface ContentView {
  items: ContentItem[];
  worlds: string[];
  pack: ContentPack | null;
}

/** What goes into a modpack export besides mods, packs, shaders and configs. */
export interface ModsExportChoice {
  worlds: boolean;
  options: boolean;
  /** With `worlds`, only these worlds (folder names in `saves/`); none means every world. */
  saves?: string[];
}

/** The archive an export writes: Modrinth's `.mrpack` or a CurseForge app zip. */
export type ModsExportFormat = 'mrpack' | 'curseforge';

/** What a modpack export wrote. */
export interface ModsExportResult {
  /** False when the save dialog was closed. */
  saved: boolean;
  fileName: string | null;
  /** The archive written; missing from older cores means `.mrpack`. */
  format?: ModsExportFormat;
  report: {
    /** Files named by their address on Modrinth. */
    linked: number;
    /** Files copied into the archive. */
    bundled: number;
    bytes: number;
  } | null;
}

/** What publishing an installation as a pack would take (stage 6). */
/** A pack shared by a short code (`mods::share`): where the code leads. */
export interface ModsShare {
  /** As the player sees it, `K7QM-3XRP`. */
  code: string;
  version: string;
  project: string;
  title: string;
  created: number;
  /** When the code was last pointed at a new version. */
  updated: number;
  /** What a friend's chat card shows (stage 6), once the catalog read the
   * pack: its Minecraft version, loader and number of mods. */
  game?: string | null;
  loader?: string | null;
  mods?: number | null;
  /** A player's own file this code leads to, rather than a pack. */
  file?: ModsSharedFile;
}

/** A player's own mod, resource pack or shader behind a code. */
export interface ModsSharedFile {
  kind: 'mod' | 'resourcepack' | 'shader';
  summary: string;
  icon: string | null;
  /** The catalog still checks it: it can't be installed yet. */
  checking: boolean;
  name: string;
  size: number;
}

/** Who has the pack of the account's code ("Installed by"): friends by nick, the rest counted. */
export interface ModsShareMembers {
  friends: { id: string; nick: string; current: boolean }[];
  /** Others with the version the code leads to now. */
  othersCurrent: number;
  /** Others with an older one. */
  othersOld: number;
}

/** One version a code led to. */
export interface ModsShareStep {
  version: string;
  number: string;
  /** The player published it. */
  mine: boolean;
  /** A friend who published it, by the nick this computer has. */
  nick: string | null;
  /** Unix seconds. */
  at: number;
  /** The number of the earlier version this one brought back. */
  restoredFrom: string | null;
  /** The code leads to it now. */
  current: boolean;
}

/** The last versions of a code's pack, newest first. */
export interface ModsShareHistory {
  version: string;
  steps: ModsShareStep[];
  /** The number a version brought back gets. */
  next: string;
}

/** One person who changes a code's pack. */
export interface ModsShareAuthor {
  id: string;
  /** The nick this computer has for them; null when they are no longer a friend. */
  nick: string | null;
  /** The player. */
  mine: boolean;
}

/** Who changes a code's pack: its owner and up to `most` co-authors. */
export interface ModsShareAuthors {
  me: 'owner' | 'author';
  owner: ModsShareAuthor;
  authors: ModsShareAuthor[];
  most: number;
}

/** What making a friend a co-author did. */
export type ModsShareAuthorAdded = 'added' | 'notInstalled' | 'full' | 'notFriend';

/** What bringing a version back did: done, or someone updated the pack first. */
export type ModsShareRestored =
  { outcome: 'done'; version: string; number: string } | { outcome: 'behind'; version: string };

/** What sharing an installation would take. */
export interface ModsPublishCheck {
  check: {
    /** Files named by their hashes in the catalog. */
    linked: number;
    /** The catalog's files by their path. */
    linkedPaths: string[];
    /** The player's own mods: shared as their own files first, then named by their hashes. */
    own: string[];
    /** The player's settings, copied in. */
    bundled: number;
    bytes: number;
    /** Mods the catalog does not have that can't go as the player's own: they stop it. */
    missing: string[];
    /** Files the catalog never takes in a pack (code, programs): left out. */
    refused: string[];
    /** Files over the size a pack may bring: left out; `*` when all together are too large. */
    tooBig: string[];
    /** The catalog's pack this installation was published as. */
    published: string | null;
  };
  /** The account's pack in the catalog's lists this installation became. */
  pack: ModsOwnPack | null;
  /** The code it went to friends or a link by. */
  code: string | null;
  /** Who it last went to. */
  who: ModsOwnFileWho | null;
  /** The next version for everyone in the catalog, and for friends and a link. */
  nextForAll: string;
  nextForCode: string;
  /** The installation's name, for the title. */
  name: string;
  /** The player is a co-author of the pack this installation came by. */
  author: ModsShareAuthorSide | null;
  /** The words the pack's page has now, kept by an update the player writes none for. */
  words?: { summary: string; body: string } | null;
}

/** A co-author's side of the share screen. */
export interface ModsShareAuthorSide {
  /** The version someone else put out since this installation had the pack. */
  behind: ModsShareStep | null;
  /** The number the co-author's update gets. */
  next: string;
}

/** A jar's name and logo as Fenek reads them. */
export interface ModsShareLook {
  path: string;
  title: string;
  picture: string | null;
}

/** One of the player's own packs, as the catalog lists it. */
export interface ModsOwnPack {
  id: string;
  slug: string;
  title: string;
  status: 'ready' | 'hidden' | 'removed' | 'importing' | 'unlisted';
  versions: number;
  latest: string | null;
  /** `modpack`, or an own file's kind. */
  kind: MineKind;
  who: 'friends' | 'link' | 'all' | null;
  version: string | null;
  downloads: number;
  icon: string | null;
  checking: boolean;
}

export type MineKind = 'modpack' | 'mod' | 'resourcepack' | 'shader' | 'datapack' | 'world';

/** One thing the player shared, as "Mine" lists it. */
export interface MineShared {
  project: string;
  title: string;
  kind: MineKind;
  who: 'friends' | 'link' | 'all';
  /** As `ModsOwnPack.status`, or `room` for a pack shared by a code. */
  status: ModsOwnPack['status'] | 'room';
  downloads: number;
  icon: string | null;
  checking: boolean;
  latest: string | null;
  code: string | null;
  /** The installation it came from, on this computer. */
  instanceId: string | null;
  /** An own file's path there. */
  path: string | null;
  /** The installation's files changed since it was shared. */
  changed: boolean;
}

/** Something of the player's that could be shared. */
export interface MineReady {
  kind: MineKind;
  title: string;
  instanceId: string;
  /** An own file's path; null for the installation. */
  path: string | null;
  files: number;
  own: number;
  size: number;
}

export interface Mine {
  shared: MineShared[];
  ready: MineReady[];
}

/** What the player fills in to publish a pack. */
export interface ModsPublishForm {
  title: string;
  summary: string;
  body: string;
  version: string;
  changes: string;
  choice: ModsExportChoice;
  /** The pack's graphics for 26.2+: the dialog's rows for computers and phones. */
  graphics?: { pc: GraphicsChoice; phone: GraphicsChoice };
}

/** What the catalog answered to a publish. */
export type ModsPublished =
  | {
      outcome: 'published';
      projectId: string;
      slug: string;
      versionId: string;
      /** The code friends install it by, for a pack not in the catalog's lists. */
      code: string | null;
    }
  | {
      outcome: 'refused';
      /** not_in_catalog, held, not_allowed or too_big. */
      code: string;
      paths: string[];
    }
  | {
      /** One of the player's own mods was refused. */
      outcome: 'ownRefused';
      file: string;
      title: string;
      code: string;
      paths: string[];
    }
  | {
      /** A co-author's update came after someone else's: nothing moved. */
      outcome: 'behind';
      version: string;
    };

/** What a player may report a pack for. */
export type ModsReportReason = 'malware' | 'stolen' | 'inappropriate' | 'broken' | 'other';

/**
 * A file the player or a modpack put there that the catalog recognized, with
 * the title, icon and version number the catalog shows for it.
 */
export interface ContentIdentified {
  path: string;
  projectId: string;
  versionId: string;
  title: string | null;
  icon: string | null;
  versionNumber: string | null;
  source: ModsSource | null;
}

export interface ContentUpdate {
  path: string;
  projectId: string;
  fromVersionId: string;
  toVersionId: string;
  toNumber: string;
}

/** A newer version of one file of an installation, as the feed's card shows it. */
export interface FeedModUpdate {
  /** The file now, relative to the game folder. */
  path: string;
  projectId: string;
  title: string;
  icon: string | null;
  fromNumber: string;
  toVersionId: string;
  toNumber: string;
}

/** A newer version of the modpack an installation was made from. */
export interface FeedPackUpdate {
  projectId: string;
  title: string;
  icon: string | null;
  fromNumber: string;
  toVersionId: string;
  toNumber: string;
  /** The code the pack came by, as the player sees it: its numbers say nothing. */
  code?: string | null;
}

/** How the week before this one went, counted on this computer. */
export interface WeekSummary {
  /** Its first and last day, `YYYY-MM-DD`. */
  firstDay: string;
  lastDay: string;
  seconds: number;
  games: number;
  previousSeconds: number;
  /** Seconds played each day, from its first day. */
  days: number[];
  favorite: { instanceId: string; seconds: number } | null;
  newWorlds: number;
  friendsSeconds: number;
  screenshots: number;
  /** Advancements taken in the week. */
  advancements?: number;
}

/** A service feed.lapi.sh watches for a player. */
export type OutageService =
  | 'microsoft'
  | 'sessions'
  | 'files'
  | 'oauth'
  | 'updates'
  | 'friends'
  | 'worlds'
  | 'mods'
  | 'skins';

/** A service a player needs that is down now, as our server saw it. */
export interface Outage {
  service: OutageService;
  /** When it stopped answering. */
  since: string;
}

/** A world played lately without a recent backup, for the feed's reminder. */
export interface WorldReminder {
  instanceId: string;
  instanceName: string;
  world: string;
  playedAt: string;
  /** The newest backup of it or of its whole installation; null when there is none. */
  backedUpAt: string | null;
  /** The world's own icon, as a data: URL; only for the first few. */
  icon?: string;
}

/** An installation's update card in the feed; `feed://mod-updates`. */
export interface FeedUpdatesCard {
  instanceId: string;
  /** When these offers were first found, in seconds. */
  foundAt: number;
  updates: FeedModUpdate[];
  pack: FeedPackUpdate | null;
  /** The files before an update are kept since then (seconds): Undo. */
  keptAt: number | null;
}

// ---- The start page feed ----------------------------------------------

/** A tab of the feed. */
export type FeedTab = 'all' | 'mine' | 'versions' | 'news' | 'videos' | 'shorts' | 'streams';
/** Which tab opens first when entering the feed. */
export type FeedStartTab = FeedTab | 'last';
/** Where a video or stream plays. */
export type PlayerMode = 'window' | 'browser';
/** A part of the feed the player can hide. */
export type FeedBlock = 'versions' | 'news' | 'videos' | 'streams';

export interface FeedSettings {
  /** False hides the Feed tab; the launcher then asks the feed for nothing. */
  enabled: boolean;
  /** Which tab opens first when entering Feed (`all` by default, or `last`). */
  startTab: FeedStartTab;
  /** Last tab opened in Feed (used when `startTab` is `last`). */
  lastTab: FeedTab;
  /** Snapshots, pre-releases and release candidates. */
  snapshots: boolean;
  /** Selected video and stream languages (empty = interface language; max 8 catalog tags). */
  videoLanguages: string[];
  /** YouTube Shorts among the videos. */
  shorts: boolean;
  /** Patch notes and news machine-translated into the interface language. */
  machineTranslation: boolean;
  player: PlayerMode;
  hidden: FeedBlock[];
  /** A system notification when a favourite Twitch channel goes live. */
  liveNotifications: boolean;
  /** A card when the player's installations have newer mods or modpacks. */
  modUpdates: boolean;
  /** Cards about friends: invites, open worlds, friend requests. */
  friends: boolean;
  /** The card asking to sign in to see friends, until the player closes it. */
  friendsSignIn: boolean;
  /** A card when a world the player plays has had no backup for a while. */
  worldBackups: boolean;
  /** Now and then, a screenshot the player took a month or a year ago (or recent shots). */
  memories: boolean;
  /** Minecraft events coming up and outages of the services a player needs. */
  alerts: boolean;
  /** Early in a week, how the week before went (counted on this computer). */
  week: boolean;
  /** "Continue playing" recent installations card on For you. */
  forYouResume: boolean;
  /** Compatible mods, shaders and packs card on For you. */
  forYouMods: boolean;
  /** Live servers matching the player's version on For you. */
  forYouServers: boolean;
  /** Videos and live streams from favourite and added channels on For you. */
  forYouChannels: boolean;
  /** Tip of the day card on For you. */
  forYouTip: boolean;
}

/** A feed language tag from the launcher's catalog. */
export type FeedLang = string;
export type VersionKind = 'release' | 'snapshot' | 'pre' | 'rc';

/** A patch note (`j-…`) or a news article (`n-…`), as a card. */
export interface NoteCard {
  id: string;
  title: string;
  date: string;
  summary: string;
  /** Machine-translated from the source language. */
  translated: boolean;
  /** Who translated it: DeepL alone, or DeepL with the feed's checked AI edits.
   * Null when not translated; left out by older cores. */
  translation?: 'machine' | 'machine+ai' | null;
  version: string | null;
  kind: VersionKind | null;
  /** `img/<sha>.jpg` on the `feed:` protocol. */
  image: string | null;
  /** The picture's size in pixels: both or neither, only with a picture. */
  imageWidth: number | null;
  imageHeight: number | null;
  /** The article on www.minecraft.net (news). */
  url: string | null;
}

export interface FeedVideo {
  id: string;
  channelId: string;
  channel: string;
  title: string;
  date: string;
  short: boolean;
  /** `yt/<id>.jpg`, 16:9. */
  image: string | null;
  /** `ys/<id>.jpg`, a Short's upright preview (9:16, 360×640); only for a Short. */
  imageTall: string | null;
  /**
   * `ya/<channel id>.jpg`, the channel's picture (square, 96 px). The service
   * may have none yet: show a stand-in when it does not load.
   */
  avatar: string | null;
  /** Length in seconds, when the service knows it (not for live streams). */
  duration: number | null;
}

export interface FeedStream {
  login: string;
  name: string;
  title: string;
  viewers: number;
  started: string;
  /** `tw/<login>.jpg`, 16:9. */
  image: string | null;
  /** `ta/<login>.jpg`, the channel's picture (square, 96 px), as for videos. */
  avatar: string | null;
}

export interface FeedCycle {
  target: string;
  snapshots: number;
  pre: number;
  rc: number;
  released: boolean;
  stage: VersionKind;
  latest: string;
  date: string;
}

export interface LatestVersion {
  id: string;
  kind: VersionKind;
  date: string;
}

/** What an event of the feed is, for its card's words and buttons. */
export type FeedEventKind = 'live' | 'cape' | 'release' | 'other';

export interface FeedEvent {
  id: string;
  kind: FeedEventKind;
  title: string;
  starts: string;
  ends: string;
  url: string | null;
  /** A line under the title. */
  text: string | null;
  /** The feed's copy of its picture (`img/<sha>.jpg`). */
  image: string | null;
}

export interface FeedAnnouncement {
  id: string;
  title: string;
  text: string;
  url: string | null;
}

export interface Feed {
  format: number;
  generated: string;
  lang: FeedLang;
  versions: NoteCard[];
  news: NoteCard[];
  videos: FeedVideo[];
  streams: FeedStream[];
  cycle: FeedCycle | null;
  latest: { release: LatestVersion | null; snapshot: LatestVersion | null };
  events: FeedEvent[];
  announcements: FeedAnnouncement[];
  tip: string | null;
  /** Our own cards: pinned cards, banners, articles and videos; left out by
   * older cores. */
  ours?: OurCard[];
  fetched: Record<string, string>;
}

/** How one of our cards shows. */
export type OurMode = 'pinned' | 'banner' | 'article' | 'video';

/** What one of our buttons does: a screen of the launcher, our article, or a page. */
export type OurAction =
  | { kind: 'rtx' }
  | { kind: 'newInstall' }
  | { kind: 'skins' }
  | { kind: 'worlds' }
  | { kind: 'friends' }
  | { kind: 'settings' }
  | { kind: 'mod'; project: string }
  | { kind: 'pack'; project: string }
  | { kind: 'version'; id: string }
  | { kind: 'article' }
  | { kind: 'link'; url: string };

/** When the launcher leaves one of our cards out. */
export type OurUnless = 'rtx' | 'oldPlayer' | 'signedOut';

export type OurSystem = 'windows' | 'macos' | 'linux' | 'android';

/** One of our own cards, written in the owner's panel. */
export interface OurCard {
  /** `l-<id>`, also the id of its article. */
  id: string;
  mode: OurMode;
  /** A pinned card's warning tone. */
  important: boolean;
  title: string;
  text: string;
  date: string;
  /** Counts the publications, from 1. */
  version: number;
  /** Empty: every system. */
  systems: OurSystem[];
  openOnce: boolean;
  /** A second button opens the article. */
  more: boolean;
  /** Whether the card has an article to open. */
  article: boolean;
  action: OurAction | null;
  button: string | null;
  unless: OurUnless | null;
  /** A video's YouTube id, with its preview `yt/<id>.jpg` in `image`. */
  video: string | null;
  image: string | null;
  /** `img/<sha>.jpg` and its size, both or neither. */
  picture: string | null;
  pictureWidth: number | null;
  pictureHeight: number | null;
}

/** What went wrong with the feed; the interface says it in words. */
export type FeedProblem =
  | 'disabled'
  | 'offline'
  | 'server'
  | 'not_found'
  | 'bad_input'
  | 'too_many'
  | 'full'
  | 'unavailable';

export const FEED_PROBLEMS: readonly FeedProblem[] = [
  'disabled',
  'offline',
  'server',
  'not_found',
  'bad_input',
  'too_many',
  'full',
  'unavailable',
];

/** One item of the endless list. */
export type FeedItem =
  | { type: 'note'; note: NoteCard }
  | { type: 'video'; video: FeedVideo }
  | { type: 'stream'; stream: FeedStream };

/** A page of the endless list, newest first; `next` asks for the page after. */
export interface FeedPage {
  items: FeedItem[];
  next: string | null;
}

export interface FeedView {
  feed: Feed;
  /** A copy kept on disk is shown: the service did not answer. */
  stale: boolean;
  problem: FeedProblem | null;
  /** The copy on disk, given before the service was asked: the fresh feed is asked for next. */
  early: boolean;
}

/** An ad for a Minecraft server in the feed, read through the core's rules. */
export interface ServerAd {
  id: string;
  name: string;
  /** What Play joins: `host`, `host:port` or `[IPv6]:port`. */
  address: string;
  text: string;
  /** The version Play starts by default. */
  version: string;
  /** Every version the server lets in, newest first. */
  versions: string[];
  /** A PNG data URL. */
  icon: string | null;
  /** Whether the server answered its last ping; null before the first. */
  up: boolean | null;
  online: number | null;
  max: number | null;
  /** Unix seconds since when it shows, for the newest first; null when the service does not say. */
  startsAt: number | null;
  /** Unix seconds; hidden from then on. */
  endsAt: number;
  weight: number;
  erid: string | null;
  /** A JPEG data URL of a 16:9 picture shown over the icon. */
  banner: string | null;
  /** The server wants a Microsoft sign-in (online mode); null when unknown. */
  licensed: boolean | null;
  /** What the server is about, at most three; the interface names each. */
  tags: ServerTag[];
  /** The launcher's staff checked the server by hand. */
  vetted: boolean;
}

/** Keys of what a server is about; the same list as the core's `TAGS`. */
export type ServerTag =
  | 'survival'
  | 'minigames'
  | 'skyblock'
  | 'bedwars'
  | 'skywars'
  | 'pvp'
  | 'rpg'
  | 'quests'
  | 'creative'
  | 'factions'
  | 'prison'
  | 'anarchy'
  | 'smp'
  | 'lifesteal'
  | 'parkour'
  | 'economy'
  | 'roleplay'
  | 'modded'
  | 'vanilla'
  | 'hardcore';

/** Where server ads show: the feed, the Worlds screen, the empty Installations screen,
 * the list of the Servers screen. */
export type AdPlace = 'feed' | 'worlds' | 'installs' | 'servers';

export interface ServerAdsView {
  ads: ServerAd[];
  stale: boolean;
}

/** The catalog's menu keys; the same list as the core's `monitor::CATEGORIES`. */
export type MonitorCategoryKey =
  | 'all'
  | 'minigames'
  | 'survival'
  | 'pvp'
  | 'skyblock'
  | 'bedwars'
  | 'rpg'
  | 'lifesteal'
  | 'anarchy'
  | 'prison'
  | 'creative'
  | 'modded'
  | 'economy';

export type MonitorSort = 'online' | 'votes' | 'new' | 'uptime';

/** What the catalog is asked for; the core checks every field again. */
export interface MonitorQuery {
  category: MonitorCategoryKey;
  /** A release the server must let in; empty is any. */
  version: string;
  /** A launcher catalog language tag; empty is any. */
  lang: string;
  /** true: only servers that want a Microsoft sign-in; false: only those that let any name in. */
  licensed: boolean | null;
  online: boolean;
  verified: boolean;
  search: string;
  sort: MonitorSort;
  /** From 1. */
  page: number;
  /** A server a link opens: its own row stays beside its ad. */
  keep?: string;
}

/** One server of the catalog. Who owns it or voted for it is never sent. */
export interface MonitorServer {
  id: string;
  name: string;
  /** What Play joins: `host`, `host:port` or `[IPv6]:port`. */
  address: string;
  oldest: string;
  newest: string;
  langs: string[];
  tags: ServerTag[];
  modded: boolean;
  /** Its owner proved the address is theirs. */
  verified: boolean;
  /** A PNG data URL. */
  icon: string | null;
  /** A JPEG data URL; only when opened in full. */
  banner: string | null;
  up: boolean;
  online: number | null;
  max: number | null;
  licensed: boolean | null;
  /** Votes of the last 30 days. */
  votes: number;
  /** Percent of the last 7 days' hours it answered. */
  uptime: number | null;
  /** Unix seconds it joined the catalog. */
  added: number;
  /** Builds of mods it plays with, 0 to 4. */
  buildCount: number;
}

/** A page of the catalog, with up to two fitting ads over the first one. */
export interface MonitorPage {
  servers: MonitorServer[];
  ads: ServerAd[];
  total: number;
  page: number;
  pages: number;
  /** This page's servers shown among the ads over it instead of in the list. */
  moved: number;
}

export interface MonitorCategory {
  key: MonitorCategoryKey;
  count: number;
}

export interface MonitorHour {
  /** Unix seconds. */
  at: number;
  up: boolean;
  online: number | null;
}

/** A server opened in full. */
export interface MonitorDetails {
  server: MonitorServer;
  text: string;
  /** Players online by hour for the last day, the oldest first. */
  hours: MonitorHour[];
  /** Every release it lets in, the newest first. */
  versions: string[];
  category: MonitorCategoryKey;
  /** Its place in its category by players online, from 1. */
  place: number;
  /** The builds of mods it plays with; empty for a server without its own. */
  builds: ServerBuild[];
  /** The server's rules for all its builds. */
  join: ServerJoin;
}

/** A build of mods a catalog server plays with (`shared/server-builds.md`). */
export interface ServerBuild {
  /** Its number on the server's card, 1 to 4. */
  n: number;
  name: string;
  /** A modpack of our catalog, or the code of a shared pack. */
  kind: 'pack' | 'code';
  /** The project's slug or ID, or the share code. */
  source: string;
  /** The version the server stays on; null for the newest. */
  version: string | null;
  game: string;
  loader: LoaderKind;
  /** For computers with little memory: advised there. */
  weak: boolean;
  /** The one used when nothing names another. */
  main: boolean;
  /** A `data:image/png` URL, when the build has a picture. */
  picture: string | null;
}

/** A server's rules for all its builds. */
export interface ServerJoin {
  /** After the download the game goes straight onto the server. */
  now: boolean;
  check: boolean;
  /** Projects of our catalog never turned on in the server's installations. */
  banned: string[];
}

/** What a server's build downloads now. */
export interface MonitorBuildFacts {
  n: number;
  /** The pack version it plays now. */
  version: string;
  /** Null while the catalog prepares the pack. */
  mods: number | null;
  bytes: number | null;
  /** The mod IDs it installs, sorted; null until the catalog has read them (stage 5). */
  modIds: string[] | null;
}

/** What a player agrees to before a server's build is installed. */
export interface BuildConsent {
  /** What to send back to agree: the version shown. */
  version: string;
  /** Nothing of this build is installed yet. */
  first: boolean;
  mods: number;
  bytes: number;
  game: string;
  loader: LoaderKind;
  /** Since what was agreed: another Minecraft version or loader, a new installation. */
  newGame: boolean;
  /** Since what was agreed: mods more, and bytes more to download. */
  moreMods: number;
  moreBytes: number;
}

/** The installation that plays a server's build, and what it waits for. */
export interface MonitorBuildInstance {
  instanceId: string | null;
  /** Its game files are installed. */
  ready: boolean;
  /** The build waits for the player's word: nothing was installed. */
  consent: BuildConsent | null;
  /** The catalog is still preparing the build's files: ask again soon. */
  preparing: boolean;
}

/** Why a write to the catalog did not happen (the core's `WriteProblem`). */
export type MonitorProblem =
  | 'signed_out'
  | 'offline'
  | 'limit'
  | 'not_found'
  | 'yours'
  | 'voted'
  | 'email_not_confirmed'
  | 'too_many'
  | 'not_verified'
  | 'not_there'
  | 'owner_only'
  | 'there'
  | 'address'
  | 'name'
  | 'text'
  | 'from'
  | 'to'
  | 'langs'
  | 'tags'
  | 'banner'
  | 'method'
  | 'claim'
  | 'blocked'
  | 'build'
  | 'build_name'
  | 'source'
  | 'version'
  | 'game'
  | 'loader'
  | 'banned'
  | 'webhook'
  | 'webhook_failed'
  | 'server';

export const MONITOR_PROBLEMS: readonly MonitorProblem[] = [
  'signed_out',
  'offline',
  'limit',
  'not_found',
  'yours',
  'voted',
  'email_not_confirmed',
  'too_many',
  'not_verified',
  'not_there',
  'owner_only',
  'there',
  'address',
  'name',
  'text',
  'from',
  'to',
  'langs',
  'tags',
  'banner',
  'method',
  'claim',
  'blocked',
  'build',
  'build_name',
  'source',
  'version',
  'game',
  'loader',
  'banned',
  'webhook',
  'webhook_failed',
  'server',
];

/** An address asked now, before it is added. */
export interface MonitorCheck {
  address: string;
  up: boolean;
  online: number | null;
  max: number | null;
  protocol: number | null;
  licensed: boolean | null;
  icon: boolean;
  /** The server's icon for the preview, decoded and written again by the core. */
  iconData: string | null;
  /** The first two lines of its MOTD, plain text. */
  motd: string | null;
  /** The state of the server at this address in the catalog, if it is there. */
  listed: MonitorState | null;
}

export type MonitorState = 'draft' | 'pending' | 'live' | 'rejected' | 'hidden';

/** A code that proves an address is the player's. */
export interface MonitorClaim {
  id: string;
  address: string;
  /** `fenek-verify=XXXX-XXXX`. */
  code: string;
  /** Unix seconds. */
  expires: number;
  verified: boolean;
}

/** What the player writes about a server; on an edit, only what changes. */
export interface MonitorForm {
  name?: string;
  text?: string;
  from?: string;
  to?: string;
  langs?: string[];
  tags?: ServerTag[];
  modded?: boolean;
  /** False: shown only by its link; true: in the catalog's lists again. */
  listed?: boolean;
}

export interface MonitorChange {
  field: 'name' | 'text' | 'banner';
  /** The new name or text, or a JPEG data URL of the new banner. */
  value: string | null;
  created: number;
}

export type MonitorEventKind =
  | 'added'
  | 'published'
  | 'rejected'
  | 'hidden'
  | 'shown'
  | 'removed'
  | 'claimed'
  | 'changed'
  | 'change_rejected'
  | 'owner_added'
  | 'owner_left'
  | 'handed_over'
  | 'resubmitted';

export type MonitorReason = 'link' | 'untrue' | 'abuse' | 'banner' | 'other';

export interface MonitorEvent {
  at: number;
  event: MonitorEventKind;
  reason: MonitorReason | null;
  note: string | null;
}

export interface MonitorPerson {
  account: string;
  role: 'owner' | 'helper';
  since: number;
  me: boolean;
}

/** One of «My servers». */
export interface MyServer {
  id: string;
  address: string;
  name: string;
  text: string;
  oldest: string;
  newest: string;
  langs: string[];
  tags: ServerTag[];
  modded: boolean;
  icon: string | null;
  banner: string | null;
  state: MonitorState;
  verified: boolean;
  created: number;
  published: number | null;
  role: 'owner' | 'helper';
  up: boolean | null;
  online: number | null;
  max: number | null;
  licensed: boolean | null;
  downSince: number | null;
  changes: MonitorChange[];
  history: MonitorEvent[];
  people: MonitorPerson[];
  /** Up to 30 days of players by hour. */
  hours: MonitorHour[];
  inCatalog: boolean;
  votes: number;
  uptime: number | null;
  category: MonitorCategoryKey | null;
  place: number;
  /** What launchers counted of it the last 30 days; null when unknown now. */
  launcher: LauncherNumbers | null;
  /** Its builds as the owners last wrote them. */
  builds: MyBuild[];
  join: JoinRules;
  /** What a Forge or NeoForge server listed when last asked (stage 5); null before. */
  serverMods: ServerMods | null;
  /** Owner-configured Discord downtime/recovery alert status (token stays masked). */
  alerts: ServerAlerts;
  /** False when it shows only by its link. */
  listed: boolean;
  /** The name of its short link (`fenek.to/play/<name>`), or null. */
  short: string | null;
  /** Fenek Link. */
  link: ServerLink;
}

/** A Fenek Link server: its key, the list its mod sent and the pack made of it. */
export interface ServerLink {
  /** When the key was made; null without one. */
  keyAt: number | null;
  /** When the mod last sent its list; null before. */
  listAt: number | null;
  game: string | null;
  loader: 'fabric' | 'neoforge' | null;
  loaderVersion: string | null;
  /** How many mods the list named. */
  mods: number;
  pack: LinkPack | null;
}

/** The pack the catalog made of a server's list; `code` is what a build names. */
export interface LinkPack {
  code: string | null;
  kept: number;
  missing: LinkMod[];
  serverOnly: LinkMod[];
  problem: 'limit' | 'refused' | 'unreachable' | null;
  at: number | null;
}

export interface LinkMod {
  id: string;
  version: string;
}

export interface ServerAlerts {
  enabled: boolean;
  masked: string | null;
}

/** One mod a Forge or NeoForge server lists. */
export interface ServerMod {
  id: string;
  /** Empty for a mod the server needs alone. */
  version: string;
}

/** What a server listed when the service last asked it. */
export interface ServerMods {
  /** Unix seconds. */
  at: number;
  /** Null: the server lists no mods in a shape the service knows. */
  mods: ServerMod[] | null;
  /** The server or the service left some out. */
  truncated: boolean;
}

/** One of a server's builds as its owner writes it (shared/server-builds.md). */
export interface BuildForm {
  /** 1 to 4, kept while the build lives. */
  n: number;
  name: string;
  kind: 'pack' | 'code';
  /** A project of the mods catalog (its ID or slug), or a share code. */
  source: string;
  /** Null for the newest version, or our ID of the version the server stays on. */
  version: string | null;
  game: string;
  loader: 'fabric' | 'quilt' | 'forge' | 'neoforge';
  weak: boolean;
  main: boolean;
}

export interface MyBuild extends BuildForm {
  /** A moderator has not looked yet; players see the build as it was. */
  waiting: boolean;
  /** The picture players see, a PNG data URL. */
  picture: string | null;
  /** A picture waiting on a moderator. */
  pictureWaiting: string | null;
}

/** What holds for all of a server's builds. */
export interface JoinRules {
  /** After the download the game goes straight onto the server. */
  now: boolean;
  /** Compare a Forge or NeoForge server's mods with the build. */
  check: boolean;
  /** Projects of the catalog the launcher does not turn on there. */
  banned: string[];
}

/** Views of a catalog row, card openings, runs, joins and 10 minutes played, in that order. */
export interface LauncherNumbers {
  total: [number, number, number, number, number];
  days: { day: string; counts: [number, number, number, number, number] }[];
  /** The join with the server's pack over the same days: the site's page
   * (`page…`) and the launcher's steps (`pack…`, `from_…`); a word not counted is left
   * out. */
  funnel: Partial<Record<JoinWord, number>>;
}

/** The words of the join with a server's pack. */
export type JoinWord =
  | 'page'
  | 'page_launch'
  | 'page_download'
  | `page_from_${JoinTag | 'none'}`
  | 'pack_asked'
  | 'pack_installed'
  | 'pack_updated'
  | 'pack_play'
  | 'pack_trusted'
  | 'pack_cancelled'
  | 'pack_shortcut'
  | 'pack_first_start'
  | 'pack_1'
  | 'pack_2'
  | 'pack_3'
  | 'pack_4'
  | `from_${JoinTag | 'link' | 'catalog' | 'shortcut' | 'friend'}`;

/** A link's or the server's page's `from` word. */
export type JoinTag = 'site' | 'discord' | 'youtube' | 'telegram' | 'vk' | 'qr';

export interface MyServers {
  servers: MyServer[];
  claims: MonitorClaim[];
}

/** A view or a press in a server ad's tile, counted for the statistics. */
export type AdEvent =
  | 'shown'
  | 'menu'
  | 'versionList'
  | 'copy'
  | 'report'
  | 'play'
  | 'license'
  | 'installed'
  | 'installFailed'
  /** The server's card opened: on the Servers tab, a catalog row unfolded, a feed row. */
  | 'open';

/** Where in the launcher an ad was seen or pressed. */
export type AdSurface = 'tile' | 'list' | 'card' | 'feedList' | 'catalog';

/** The surface, and the ad's place in its place's order (1 first) where it has one. */
export interface AdSpot {
  surface: AdSurface;
  position: number | null;
}

/** Settings → Privacy → What is sent: the last ping and ad counts as
 * they went, and today's ping before it goes. */
export interface StatsSent {
  ping: unknown;
  counts: unknown;
  next: unknown;
  /** Pings and batches waiting on this computer. */
  waiting: number;
  /** The last batches of the launcher's own use and of a newcomer's first
   * steps, as they went (stage 2). */
  usage: unknown;
  newcomer: unknown;
  /** The launcher's own use counted today so far. */
  today: unknown;
}

/** A run of text in a note: bold, italic, code, or a link the launcher may open. */
export interface NoteRun {
  text: string;
  b?: boolean;
  i?: boolean;
  code?: boolean;
  href?: string;
}

export type NoteBlock =
  | { t: 'h'; level: number; c: NoteRun[] }
  | { t: 'p'; c: NoteRun[] }
  | { t: 'ul'; items: NoteBlock[][] }
  | { t: 'ol'; items: NoteBlock[][] }
  | { t: 'img'; src: string; alt: string }
  /** One of YouTube's videos, in our own articles only. */
  | { t: 'yt'; id: string };

export interface Note extends NoteCard {
  /**
   * A patch note's wide picture from its article on minecraft.net, shown over
   * the whole note in place of the square card picture; with its size, all
   * three or none.
   */
  hero: string | null;
  heroWidth: number | null;
  heroHeight: number | null;
  lang: FeedLang;
  blocks: NoteBlock[];
  /** Our article's button beside its title, with its words. */
  action: OurAction | null;
  button: string | null;
}

export interface NoteView {
  note: Note;
  stale: boolean;
}

/** A YouTube channel the player added to the feed. */
export interface OwnChannel {
  channelId: string;
  title: string;
}

/** A Twitch channel the player added to the feed. */
export interface OwnStreamer {
  login: string;
  name: string;
}

/** Where a marked channel is. */
export type MarkKind = 'youtube' | 'twitch';

/** A channel the player hid from the feed or put first: a YouTube channel id or a Twitch login. */
export interface ChannelMark {
  kind: MarkKind;
  id: string;
  name: string;
}

/** Which list a mark puts a channel on. */
export type MarkList = 'hidden' | 'favorite';

export interface FeedMarks {
  hidden: ChannelMark[];
  favorite: ChannelMark[];
}

/** The newest videos and live streams of the favourite channels, shown first. */
export interface FavoriteFeed {
  videos: FeedVideo[];
  streams: FeedStream[];
}

// ----- Worlds with friends -----

/** Why a call to worlds.lapi.sh or a step of a room failed. */
export type WorldsProblem =
  | 'signed_out'
  | 'network'
  | 'server'
  | 'too_many'
  | 'invalid'
  | 'not_found'
  | 'forbidden'
  | 'banned'
  | 'nick_unfit'
  | 'invite_invalid'
  | 'not_member'
  | 'limit'
  | 'world_taken'
  | 'revision_conflict'
  | 'owner_cannot_leave'
  | 'not_hosting'
  | 'session_ended'
  | 'ticket_invalid'
  | 'wrong_session'
  | 'room_full'
  | 'already_connected'
  | 'device'
  | 'clock'
  | 'handoff_active'
  | 'hosting_active'
  | 'refused'
  | 'solo_bind'
  | 'solo_world_changed'
  | 'solo_lan'
  | 'solo_unsupported'
  | 'solo_no_answer'
  | 'solo_no_listener'
  | 'solo_no_game'
  | 'solo_no_world'
  | 'solo_mod_off'
  | 'solo_not_in_catalog'
  | 'solo_harmful_mods'
  | 'solo_guest_stayed'
  | 'solo_host_nick'
  | 'solo_phone_weak'
  | 'wake_failed'
  | 'no_files_yet';

export const WORLDS_PROBLEMS: readonly WorldsProblem[] = [
  'signed_out',
  'network',
  'server',
  'too_many',
  'invalid',
  'not_found',
  'forbidden',
  'banned',
  'nick_unfit',
  'invite_invalid',
  'not_member',
  'limit',
  'world_taken',
  'revision_conflict',
  'owner_cannot_leave',
  'not_hosting',
  'session_ended',
  'ticket_invalid',
  'wrong_session',
  'room_full',
  'already_connected',
  'device',
  'clock',
  'handoff_active',
  'hosting_active',
  'refused',
  'solo_bind',
  'solo_world_changed',
  'solo_lan',
  'solo_unsupported',
  'solo_no_answer',
  'solo_no_listener',
  'solo_no_game',
  'solo_no_world',
  'solo_mod_off',
  'solo_not_in_catalog',
  'solo_harmful_mods',
  'solo_guest_stayed',
  'solo_host_nick',
  'solo_phone_weak',
  'wake_failed',
  'no_files_yet',
];

export type WorldsRole = 'owner' | 'manager' | 'member';

/** A room of worlds with friends, as the launcher account sees it. */
export interface WorldsRoom {
  id: string;
  name: string;
  description: string;
  minecraft: string;
  revision: number;
  owner: string;
  ownerNick: string;
  role: WorldsRole;
  /** The world's ID on the owner's computer. */
  world: string | null;
  members: number;
  hosting: boolean;
  online: number;
  maxPlayers: number;
  created: number;
  updated: number;
  /** The mods the room plays now, while it is hosted with them. */
  pack: WorldsSessionPack | null;
  /**
   * The mods of the world as it was last hosted, also while it is closed: 0
   * without mods, null when it was never hosted or its launcher did not count them.
   */
  mods: number | null;
  /** The room pack of the session last hosted, also while the world is closed: a
   * member downloads its mods ahead. Older services do not say. */
  lastPack?: WorldsSessionPack | null;
  /** The picture its managers chose: a pixel picture on a ground. */
  icon?: WorldsRoomIcon | null;
  /** `single`: the owner's own single-player game, open while they play it. */
  kind?: WorldsRoomKind;
  /** A world kept open asleep: "Join" wakes it. Older services do not say. */
  sleeping?: boolean;
  /** Its server restarts after a crash; the room waits for it. */
  restarting?: boolean;
  /** A member asked it to wake and its host has not opened it yet. */
  waking?: boolean;
  /** The host's launcher shows the room's FTB Quests to members; older services do not say. */
  questsShared?: boolean;
  /** Single-player room opened with uncatalogued mods guests bring themselves. */
  customMods?: boolean;
  /** Active stopped-world host handoff, visible only to the source and target accounts. */
  handoff?: WorldsHandoffSummary | null;
}

export interface WorldsHandoffSummary {
  id: string;
  sourceAccount: string;
  sourceNick: string;
  targetAccount: string;
  targetNick: string;
  expectedRevision: number;
  manifestSha256: string;
  totalBytes: number;
  fileCount: number;
  state: 'offered' | 'accepted';
  until: number;
  giverEndpoint: string;
  takerEndpoint?: string | null;
}

export type WorldsHandoffRole = 'source' | 'target';

export type WorldsHandoffPhase =
  'preparing' | 'waiting' | 'sending' | 'receiving' | 'committing' | 'done' | 'failed';

export interface WorldsHandoffStatus {
  room: string;
  handoffId: string | null;
  role: WorldsHandoffRole;
  phase: WorldsHandoffPhase;
  bytes: number;
  totalBytes: number;
  files: number;
  totalFiles: number;
  error?: string | null;
}

export type WorldsRoomKind = 'world' | 'single';

/** A mod jar the catalog lacked, and where its search stands: looked for, found
 * and being checked, in the catalog now, nowhere to be found, or refused by the check
 * after the player passed it to friends. */
export interface WorldsMissingMod {
  name: string;
  state: 'searching' | 'checking' | 'ready' | 'not_found' | 'refused';
  /** The player passed it to friends with the world: it is asked once. */
  passed: boolean;
}

/** A new world waiting for its mods: made by itself once the catalog has them. */
export interface WorldsWaiting {
  id: string;
  name: string;
  instanceId: string;
  mods: WorldsMissingMod[];
  /** The mods are there, but the installation's game or another change holds its files. */
  blocked: boolean;
  /** The mods' check takes long: the player hears how to play together meanwhile. */
  slow: boolean;
  /** Why it was not made: a mod turned out harmful, or the making itself failed. */
  failed: LauncherError | null;
}

/** The game that runs now, as "Invite friends" sees it. */
export interface WorldsSolo {
  instanceId: string;
  /** `mod_off`: the launcher mod is off for the installation; `unsupported`: a demo or a
   * version without the mod. */
  reach: 'linked' | 'mod_off' | 'unsupported';
  /** The world the game plays as its own, when one is loaded. */
  world: { folder: string; name: string } | null;
  open: {
    room: string;
    folder: string;
    /** Guests in the world now, by nick. */
    players: string[];
    /** When the copy of the world was made before guests, in ms. */
    backupAt: number | null;
  } | null;
  /** The world is being saved, copied and opened. */
  opening: boolean;
  /** Why the last opening failed: a problem name or an error code. */
  failed: string | null;
  /** Mod jars friends could not install when the installation was looked at: the catalog
   * lacked them. Friends can be invited once every one is ready. */
  missingMods: WorldsMissingMod[];
  /** Mod jars the catalog blocks as harmful (cannot be opened even manually). */
  harmfulMods?: string[];
  /** Friends at once this device lets in: 8 on a computer (the mod's), fewer on a phone by
   * its tier, 0 on a phone too weak to host (stage 15). */
  limit: number;
}

/** A room's picture, as installations have them: a pixel picture's key and a ground. */
export interface WorldsRoomIcon {
  key: string;
  ground: string;
}

/** A world's room pack: the catalog version guests install, and its SHA-256. */
export interface WorldsSessionPack {
  version: string;
  sha256: string;
  /** How many mods a guest installs from it; older launchers do not say. */
  mods?: number;
}

export interface WorldsMember {
  account: string;
  nick: string;
  role: WorldsRole;
  state: string;
  joined: number;
  /** In the world now as a guest; the owner's own game is not counted. */
  playing: boolean;
}

export interface WorldsRoomPage {
  room: WorldsRoom;
  members: WorldsMember[];
}

/** What a room's feed tells: the room, its world, a guest in the world, an
 * advancement a player made there. */
export type WorldsActivityKind =
  | 'created'
  | 'joined'
  | 'left'
  | 'removed'
  | 'banned'
  | 'opened'
  | 'closed'
  | 'came'
  | 'went'
  | 'advancement'
  | 'goal'
  | 'challenge'
  | 'quest'
  | 'quests';

/** Something that happened lately in a room. */
export interface WorldsActivity {
  room: string;
  kind: WorldsActivityKind;
  /** Unix seconds. */
  at: number;
  /** Who it was; null for the world opening or closing. */
  nick: string | null;
  /** An advancement's id, when the host's launcher knew it. */
  advancement?: string;
  /** An advancement's title: the game's own in the player's language where
   * the core knows it, else as the host's launcher gave it. */
  title?: string;
}

/** Whose save a map shows: a single-player one of an installation, or a world's own. */
export type WorldsMapOf =
  { kind: 'save'; instanceId: string; save: string } | { kind: 'world'; world: string };

export interface WorldsInvite {
  id: string;
  created: number;
  expires: number;
  maxUses: number;
  uses: number;
}

export interface WorldsNewInvite {
  invite: WorldsInvite;
  /** Shown once: the service keeps only its digest. */
  code: string;
}

export interface WorldsPreview {
  room: string;
  name: string;
  ownerNick: string;
  members: number;
  minecraft: string;
  /**
   * The mods of the world as it was last hosted: 0 without mods, null when
   * it was never hosted or its launcher did not count them.
   */
  mods: number | null;
  /** The owner hosts it now, so a member can go in at once. */
  hosting: boolean;
}

export type WorldsDifficulty = 'peaceful' | 'easy' | 'normal' | 'hard';
export type WorldsGameMode = 'survival' | 'creative' | 'adventure';
export type WorldsPreset = 'normal' | 'flat' | 'large_biomes' | 'amplified';

export interface WorldsSettings {
  /** Empty for a random seed. */
  seed: string;
  preset: WorldsPreset;
  difficulty: WorldsDifficulty;
  gameMode: WorldsGameMode;
  hardcore: boolean;
  pvp: boolean;
  maxPlayers: number;
  /** Server view distance in chunks (4–16); absent when default (10). */
  viewDistance?: number;
  /** Server simulation distance in chunks (4–12); absent when default (10). */
  simulationDistance?: number;
  /** Whether players may fly without being kicked; absent when auto (on for modded). */
  allowFlight?: boolean;
  /** "Keep the world open"; absent when off. */
  keepOpen?: boolean;
  /** The mod sandbox for its server; absent when off. */
  sandbox?: boolean;
  /** "Commands in the game"; absent when off. */
  commands?: WorldsCommands;
}

/** Who may use commands in a world with friends: nobody, the owner, or the
 * owner and the friends chosen. */
export type WorldsCommandsMode = 'off' | 'owner' | 'friends';

export interface WorldsCommands {
  mode: WorldsCommandsMode;
  /** Account IDs of the friends chosen, kept while another mode is on; absent when
   * none. */
  friends?: string[];
}

/** What the owner can change of a world kept here, from its next opening; keeping it
 * open applies at once. */
export interface WorldsSettingsChange {
  difficulty: WorldsDifficulty;
  gameMode: WorldsGameMode;
  pvp: boolean;
  maxPlayers: number;
  viewDistance?: number | null;
  simulationDistance?: number | null;
  allowFlight?: boolean | null;
  keepOpen: boolean;
  sandbox: boolean;
}

/** A line of a world server's console, numbered since it started. */
export interface WorldsConsoleLine {
  n: number;
  text: string;
}

export interface WorldsConsoleLines {
  lines: WorldsConsoleLine[];
  /** The newest line's number: the next ask is after it. */
  last: number;
}

/** A deleted room. */
export interface WorldsDeletedRoom {
  /** File name of the world's final copy in the deleted worlds' folder; null when it had no world played here. */
  kept: string | null;
}

export interface LocalWorld {
  id: string;
  name: string;
  minecraft: string;
  eulaAccepted: boolean;
  serverInstalled: boolean;
  settings: WorldsSettings;
  createdAt: string;
  lastRun: { endedAt: string; clean: boolean } | null;
  /** Played at least once: only then is there a save to back up or export. */
  played: boolean;
  /** The mod loader of a world with mods, and how many mods it has. */
  loader: LoaderChoice | null;
  mods: number;
  /** Its generation of mods, and the installation they came from. */
  generation: number | null;
  source: string | null;
  /** Its mods were updated and it has not started with them yet. */
  updatePending: boolean;
  /** What the mod sandbox closes here for its server; null on a phone. */
  sandboxSupport: SandboxSupport | null;
}

/** A mod an update of a world's mods adds, removes or changes (W12). */
export interface WorldsModChange {
  name: string;
  side: 'client' | 'server' | 'both';
  /** The file it replaces, for a changed mod. */
  from?: string;
}

/** One side of a changed setting, as far as it is shown. */
export interface WorldsShownSetting {
  /** Null for a file that is not text. */
  text: string | null;
  bytes: number;
  truncated: boolean;
}

/** A server setting the host changed that the new mods bring another version of. */
export interface WorldsSettingConflict {
  path: string;
  /** What the current mods brought; null when they had no such file. */
  base: WorldsShownSetting | null;
  mine: WorldsShownSetting;
  theirs: WorldsShownSetting;
}

/** What updating a world's mods from an installation would change. */
export interface WorldsUpdatePreview {
  fingerprint: string;
  generation: number;
  next: number;
  loader: LoaderChoice;
  loaderChanged: boolean;
  added: WorldsModChange[];
  removed: WorldsModChange[];
  updated: WorldsModChange[];
  /** Settings that change without asking. */
  settings: number;
  conflicts: WorldsSettingConflict[];
  /** Nothing would change. */
  same: boolean;
}

/** The host's answer to a changed setting. */
export type WorldsKeep = 'mine' | 'theirs';

/** An installation whose single-player worlds can be imported. */
export interface WorldsImportable {
  instanceId: string;
  instanceName: string;
  minecraft: string;
  /** Its mod loader, whose mods the world takes. */
  loader: LoaderChoice | null;
  saves: string[];
  /**
   * The bytes of each save, in the order of `saves`; null for one that could not
   * be read or holds too many files to count.
   */
  sizes: (number | null)[];
  /**
   * Each save's icon as a `data:image/png` URL, in the order of `saves`; null for one
   * without a small PNG icon.
   */
  icons?: (string | null)[];
}

/** A mod of a world on this computer, as its room page shows it. */
export interface WorldsWorldMod {
  /** The catalog's title, or the jar's name without `.jar`. */
  name: string;
  /** The catalog's version number, or the version the jar gives. */
  version: string | null;
  projectId: string | null;
  /** Where it runs: guests install the client's. */
  side: 'client' | 'server' | 'both';
  /** Turned off on the server by the owner. */
  off?: boolean;
}

/** A Minecraft version a world can be made for. */
export interface WorldsVersionChoice {
  id: string;
  /** The name of a version of our own list: `Combat Test 8c`. */
  name: string | null;
}

/** An installation a world with mods can be made from. */
export interface WorldsModSource {
  instanceId: string;
  name: string;
  minecraft: string;
  loader: LoaderChoice;
  /** Mod files in its mods folder, enabled or not. */
  mods: number;
}

/** Why an installation cannot make a world with mods: no mod loader, OptiFine (it has
 * no server), or a release worlds with its loader were not tried on yet. */
export type WorldsUnfit = 'no_loader' | 'no_server' | 'untested';

/** An installation of the player's that cannot make a world with mods, and why. */
export interface WorldsUnfitSource {
  instanceId: string;
  name: string;
  minecraft: string;
  loader: LoaderKind | null;
  reason: WorldsUnfit;
}

/** The player's installations for a world with mods, each list by name. */
export interface WorldsModSources {
  fit: WorldsModSource[];
  unfit: WorldsUnfitSource[];
}

export interface WorldsImportPayload {
  instanceId: string;
  save: string;
  name: string;
  description: string;
}

export interface WorldsCreatePayload {
  name: string;
  description: string;
  minecraft: string;
  settings: WorldsSettings;
  /** An installation with a mod loader whose mods the world takes. */
  instanceId?: string | null;
}

export type WorldsStage = 'server' | 'starting' | 'opening' | 'joining' | 'backing_up' | 'trying';

export type WorldsEnding =
  | 'stopped'
  | 'server_exited'
  | 'session_lost'
  | 'room_gone'
  | 'guest_stayed'
  /** The server crashed or hung more times within the hour than it may restart. */
  | 'gave_up';

/** The hosted server's last restart by itself. */
export interface WorldsRestart {
  /** When it crashed or was found hung, in Unix seconds. */
  at: number;
  why: 'crashed' | 'hung';
  /** The mod its crash report names, when one does. */
  mod: string | null;
  /** Restarts within the last hour, this one included. */
  count: number;
  /** Restarts an hour allows before the world closes. */
  limit: number;
}

/** What the owner can do once the world closed after too many crashes. */
export interface WorldsRescue {
  crashes: number;
  /** The mod the crash reports name, when they do. */
  mod: string | null;
  /** That mod runs only on the server, so it can be turned off without the guests. */
  modServerOnly: boolean;
  /** The newest backup from before the first crash of that hour. */
  backup: { id: string; at: number } | null;
}

export type WorldsRefusal =
  | 'BAD_FRAME'
  | 'TICKET_INVALID'
  | 'NOT_MEMBER'
  | 'ALREADY_CONNECTED'
  | 'CONNECTION_CLOSING'
  | 'WRONG_SESSION'
  | 'ROOM_FULL'
  | 'HOST_BUSY'
  | 'UNAVAILABLE';

/** How a hosted world's server keeps up (stage 4). */
export interface WorldsHealth {
  /** Ticks a second (20 when it keeps up), from 1.20.3 on. */
  tps: number | null;
  /** Average time a tick takes, in microseconds, from 1.20.3 on. */
  tickUs: number | null;
  /** The server process's memory, in MiB. */
  memoryMib: number | null;
  /** The heap the launcher gave the server, in MiB. */
  heapMib: number;
  /** How many times it said it fell behind in the last 10 minutes. */
  behind: number;
}

/** What this computer does for a room (`worlds://state`). */
export interface WorldsState {
  preparing: {
    room: string;
    stage: WorldsStage;
    downloadedBytes: number;
    totalBytes: number;
  } | null;
  hosting: {
    room: string;
    world: string;
    phase: 'starting' | 'ready' | 'stopping' | 'exited' | 'restarting';
    players: string[];
    /** How each guest reaches this computer, by nick, once a path is chosen. */
    paths: Record<string, 'direct' | 'relay'>;
    /** Each guest's ping in milliseconds, by nick. */
    pings: Record<string, number>;
    /** A guest with whom as the host the largest ping would be clearly smaller (estimated). */
    betterHost: { nick: string; worstMs: number; nowMs: number } | null;
    ended: WorldsEnding | null;
    /** The lease lapsed (sleep, the service out of reach); a new session is being opened. */
    reopening: boolean;
    clean: boolean | null;
    /** How the server keeps up, for the owner; null until looked at. */
    health: WorldsHealth | null;
    /** Its last restart by itself in this session. */
    restart?: WorldsRestart | null;
    /** Set with the ending `gave_up`. */
    rescue?: WorldsRescue | null;
    /** Whether a game in a friend's world fits in the memory beside this one, by whether
     * that world has mods. */
    beside?: { plain: boolean; modded: boolean };
  } | null;
  guest: {
    room: string;
    connected: boolean;
    refused: WorldsRefusal | null;
    /** Straight to the host or through one of our relays, once chosen. */
    path: 'direct' | 'relay' | null;
    /** Where the relay of the host's gate stands, when the service said. */
    relayPlace: WorldsPlace | null;
    /** The tunnel was lost and is being opened again. */
    reconnecting: boolean;
    /** The room no longer lets this computer in: leave or join again. */
    gaveUp: boolean;
    /** The host's server restarts; the room waits for it. */
    restarting?: boolean;
  } | null;
  /** Why the last start or join failed: a problem name or an error code. */
  failed: string | null;
  /** A world is being backed up, restored, imported or exported. */
  maintenance: boolean;
  /** The game that runs now, for "Invite friends"; null while none runs. */
  solo?: WorldsSolo | null;
  /** Active or recently finished stopped-world host handoff on this computer. */
  handoff?: WorldsHandoffStatus | null;
  /** New worlds that wait for their mods, in the order they were asked for. */
  waiting?: WorldsWaiting[];
}

/** Where one of our relays stands: never its address. */
export interface WorldsPlace {
  /** Three lowercase letters, such as `fra`. */
  code: string;
  /** The city in the interface's language, as the service names it. */
  name: string;
  /** ISO 3166-1 alpha-2, such as `DE`. */
  country: string;
  lat: number;
  lon: number;
}

/** What the connection check shows (`worlds_connection`). */
export interface WorldsConnection {
  /** Our relays in the service's order, each with this computer's ping to it. */
  relays: {
    /** The relay's listed address: a key only, never shown. */
    name: string;
    place: WorldsPlace | null;
    /** Milliseconds; null when it did not answer. */
    ms: number | null;
  }[];
  /** How long ago the pings were measured, in seconds. */
  measuredSecs: number | null;
  /** The game this computer joined as a guest, while it does. */
  guest: {
    room: string;
    path: 'direct' | 'relay' | null;
    /** The relay of the host's gate, by its listed address. */
    relay: string | null;
    /** The round trip to the host now, in milliseconds. */
    ms: number | null;
    /** Round trips every two seconds, oldest first, up to five minutes. */
    history: number[];
    /** Packets lost over the last minute, in tenths of a percent. */
    lostTenths: number | null;
  } | null;
  /** What this computer's network allows, once checked: no addresses. */
  network: {
    udp: boolean;
    ipv6: boolean;
    /** The router gives another outside port for each address it sends to. */
    portsVary: boolean | null;
    /** A sign-in page of a hotel or a café stands in the way. */
    captive: boolean | null;
  } | null;
}

export interface WorldsInstance {
  instanceId: string;
  ready: boolean;
  /** The room's mods wait for the player's word: nothing was installed. */
  consent: RoomConsent | null;
}

/** What a guest agrees to before a room's mods go on their computer. */
export interface RoomConsent {
  /** The room pack, sent back with the player's yes. */
  sha256: string;
  mods: number;
  /** Mods this computer does not have yet: how many, their names, their bytes. */
  newMods: number;
  names: string[];
  bytes: number;
}

/** A computer of the launcher account for worlds. */
export interface WorldsDevice {
  id: string;
  name: string;
  /** Unix seconds. */
  created: number;
  /** This computer. */
  current: boolean;
}

/** What a clicked system notification opens: a chat, the friend requests, a world, or
 * the feed with a pack a friend updated. */
export type NotificationTarget =
  | { kind: 'chat'; id: string }
  | { kind: 'requests' }
  /** The friends, after one came by the invite link. */
  | { kind: 'friends' }
  | { kind: 'chats' }
  | { kind: 'world'; id: string }
  | { kind: 'feed' }
  | { kind: 'minecraft' }
  | { kind: 'reviews' }
  /** The window after the last crash, asked for in the console. */
  | { kind: 'crash' }
  /** The same, on the mod the game needs. */
  | { kind: 'crashInstall' };

/** How an advancement is drawn in the game. */
export type AdvancementFrame = 'task' | 'goal' | 'challenge';

/** One advancement of a world; title and description are null while secret. */
export interface AdvancementItem {
  id: string;
  title: string | null;
  description: string | null;
  /** Its item's ID; `WorldAdvancements.icons` may have no picture of it (a chest). */
  icon: string | null;
  frame: AdvancementFrame;
  done: boolean;
  /** Taken parts of one with many: [taken, all]. */
  parts: [number, number] | null;
  /** The parts not taken yet, while it is not done and not secret. */
  left?: AdvancementPart[];
}

/** One part of an advancement with many: a biome, a dish, a mob. */
export interface AdvancementPart {
  name: string;
  /** A key of `WorldAdvancements.icons`. */
  icon: string | null;
}

/** A tab of the game's advancement screen: one of the game's, a mod's or a datapack's. */
export interface AdvancementTab {
  id: string;
  title: string;
  icon: string | null;
  origin: 'game' | 'mod' | 'datapack';
  done: number;
  total: number;
  items: AdvancementItem[];
}

/** Where an FTB Quests quest stands for the player. */
export type QuestState = 'done' | 'open' | 'locked';

/** One quest of a world's FTB Quests book. */
export interface QuestItem {
  id: string;
  /** Null when the book names it nowhere. */
  title: string | null;
  description: string | null;
  /** A key of `WorldQuests.icons`. */
  icon: string | null;
  state: QuestState;
  /** Begun: some of its tasks are done. */
  started: boolean;
  /** Tasks done of a quest with more than one: [done, all]. */
  tasks: [number, number] | null;
  /** The tasks not done yet of an open quest with many. */
  left?: AdvancementPart[];
  /** The title of the quest it waits for, while locked. */
  after: string | null;
  /** Quests of the same chapter it follows. */
  dependencies: string[];
  x: number;
  y: number;
  size: number;
  /** `circle`, `square`, `hexagon`… as the book draws it. */
  shape: string;
  optional: boolean;
}

/** A picture on a chapter's map, in quest units; `picture` is a key of `WorldQuests.pictures`. */
export interface QuestImage {
  picture: string;
  x: number;
  y: number;
  width: number;
  height: number;
  rotation: number;
}

/** A chapter of a world's FTB Quests book. */
export interface QuestChapter {
  id: string;
  title: string;
  icon: string | null;
  done: number;
  total: number;
  quests: QuestItem[];
  images: QuestImage[];
}

/** One quest shape of FTB Quests: three textures as `data:image/png` URLs. */
export interface QuestShape {
  shape: string;
  background: string;
  outline: string;
}

/** How FTB Quests draws a chapter's map, from its theme and textures (CSS colours). */
export interface QuestMapLook {
  background: string | null;
  tile: number;
  tint: string;
  colours: {
    done: string;
    started: string;
    notStarted: string;
    locked: string;
    lineDone: string;
    lineOpen: string;
    lineLocked: string;
  };
  shapes: Record<string, QuestShape>;
}

/** A single-player world's FTB Quests for the player's team. */
export interface WorldQuests {
  done: number;
  total: number;
  chapters: QuestChapter[];
  /** Up to three open quests to do next, by ID. */
  next: string[];
  /** Item ID to a `data:image/png` URL the core drew. */
  icons: Record<string, string>;
  /** The world has quest progress of the player's team. */
  played: boolean;
  /** How the maps are drawn, when the installation has FTB Quests' textures. */
  look: QuestMapLook | null;
  /** A chapter picture's file to a `data:image/png` URL. */
  pictures: Record<string, string>;
  /** A single-player world played by several: each player's count, to choose whose
   * progress is shown; empty for one player. */
  players?: PlayerQuests[];
}

/** A player of a world shared with friends and how far their team got. */
export interface PlayerQuests {
  nick: string;
  /** Quests their team did; null when the world has no progress of theirs. */
  done: number | null;
  /** The team's UUID: players of one FTB Teams party share it. */
  team: string | null;
  /** The book shows this player's progress. */
  shown: boolean;
}

/** A room's FTB Quests for each member, and the whole book for one. */
export interface SharedQuests {
  players: PlayerQuests[];
  quests: WorldQuests;
  /** When the room's host last sent the shown player's progress, in seconds. */
  updated?: number;
  /** Who of the players did each quest, by its ID: heads on the map. */
  doneBy?: Record<string, string[]>;
}

/** Which world a room plays, as its page knows it. */
export interface QuestsOf {
  room: string;
  /** The room's world on this computer. */
  world: string;
  /** The room is a single-player world opened for friends. */
  single: boolean;
}

/** A single-player world's advancements for the player of its installation. */
export interface WorldAdvancements {
  done: number;
  total: number;
  tabs: AdvancementTab[];
  /** Up to three advancements to take next, by ID. */
  next: string[];
  /** Item ID to a `data:image/png` URL the core drew. */
  icons: Record<string, string>;
  /** The player has a file in this world. */
  played: boolean;
  /** A nick of this launcher whose advancements the world holds while the player has none. */
  other: string | null;
  /** The name the installation plays under, when known. */
  playerName: string | null;
}

/** What a check of the achievements found (`achievements_check`). */
export interface AchievementsCheck {
  /** The launcher's achievements earned by this check, in the book's order. */
  fresh: { id: string; icon: string; need: number; trophy: string | null }[];
  /** Earned or taken since the player last looked. */
  unseen: number;
  /** The launcher's achievements earned, of all. */
  earned: number;
  total: number;
  /** The game's and the mods' advancements ever taken. */
  game: number;
  mods: number;
  /** The last earned, newest first: [id, icon]. */
  latest: [string, string][];
  /** Every achievement's icon by id, for the badges friends show by the nick. */
  icons?: Record<string, string>;
  /** What the signed book brings for achievements newer than this launcher. */
  sent: Record<string, AchievementSent>;
}

/** An achievement newer than this launcher, as the signed book brings it: its
 * words in the asked language and whether it has drawings (`achievements_picture`). */
export interface AchievementSent {
  name: string;
  /** How it is earned: a message with `{count}`. */
  how: string;
  picture: boolean;
  moving: boolean;
}

/** One of the launcher's own achievements. */
export interface AchievementItem {
  id: string;
  /** A chat emote's id. */
  icon: string;
  /** Unix seconds. */
  earnedAt: number | null;
  /** What its rule needs (hours, games, friends): its text names it as `count`. */
  need: number;
  /** [now, needed] for one that needs more than one and is not earned yet. */
  progress: [number, number] | null;
  /** For a simple one, the game's item its trophy shows; a hard one opens a cosmetic. */
  trophy: string | null;
}

export interface AchievementGroup {
  id: string;
  items: AchievementItem[];
}

/** The game's or the mods' advancements ever taken. */
export interface AdvancementSide {
  done: number;
  total: number;
  tabs: AdvancementTab[];
}

/** Where and when an advancement was first taken. */
export interface AdvancementPlace {
  /** Unix seconds. */
  at: number;
  instance: string;
  world: string;
}

/** The achievements screen (`achievements_view`). */
export interface AchievementsView {
  groups: AchievementGroup[];
  collection: {
    game: AdvancementSide;
    mods: AdvancementSide;
    /** Item ID to a `data:image/png` URL the core drew. */
    icons: Record<string, string>;
    /** For the items of `icons` that are plain blocks: their side and top, as
     * `data:image/png` URLs, for a trophy's small cube. */
    blocks: Record<string, [string, string]>;
  };
  places: Record<string, AdvancementPlace>;
  /** Earned or taken after this (Unix seconds) is new to the player. */
  seenUntil: number;
  /** What the signed book brings for achievements newer than this launcher. */
  sent: Record<string, AchievementSent>;
}

/** What kind of thing the guard stopped (variant C). */
export type StoppedKind = 'entity' | 'block' | 'item';

/** One kind of thing the guard stopped in a game: where the first was, how many of its kind. */
export interface Stopped {
  kind: StoppedKind;
  /** Its registry id (`alexsmobs:crow`). */
  id: string;
  /** `minecraft:the_nether`; absent when the mod could not tell. */
  dimension?: string;
  x: number;
  y: number;
  z: number;
  /** The class of the error's deepest cause; absent when none. */
  error?: string;
  count: number;
}

/** What the guard stopped in the last game of an installation that stopped anything. */
export interface Guarded {
  at: string;
  items: Stopped[];
}

export interface SetInstanceGuardPayload {
  instanceId: string;
  /** On or off; left as it is when omitted. */
  on?: boolean;
  /** Put away what the guard stopped. */
  seen?: boolean;
}

/** What a server pack is made of. */
export type ServerPackSource = { kind: 'instance'; id: string } | { kind: 'world'; id: string };

/** A mod or setting of a server pack, with the side it runs on and who said so. */
export interface ServerPackItem {
  path: string;
  title: string | null;
  side: 'client' | 'server' | 'both';
  sideFrom: 'jar' | 'catalog' | 'default' | 'needed';
  isMod: boolean;
}

/** What the server pack window shows before the pack is made. */
export interface ServerPackPreview {
  name: string;
  minecraft: string;
  loader: { kind: string; version: string } | null;
  items: ServerPackItem[];
  /** The installation's single-player worlds, by folder. */
  saves: { folder: string }[];
  /** A world with friends that was played: its world goes in. */
  played: boolean;
  /** The player's own Minecraft accounts, by name. */
  accounts: string[];
  heapMib: number;
  /** What a hosting panel starts. */
  panelStart: string;
}

export interface ServerPackRequest {
  source: ServerPackSource;
  removed: string[];
  save: string | null;
  heapMib: number;
  eula: boolean;
  access: 'everyone' | 'listed' | 'offline';
  players: { name: string; own: boolean }[];
  readme: string;
  /** The read-me's part on friends whose files wait under their old ID; the core adds it. */
  readmeFriends: string;
}

export type ServerPackCheck =
  | { kind: 'started'; seconds: number }
  | { kind: 'failed'; error: LauncherError; file: string | null; modName: string | null };

export interface ServerPackResult {
  /** False when the save dialog was closed. */
  saved: boolean;
  fileName: string | null;
  /** Makes the pack again at the same place, without a dialog. */
  again: string | null;
  made: {
    bytes: number;
    javaMajor: number;
    panelStart: string;
    /** Null when the EULA was not accepted: the launcher does not run the server then. */
    check: ServerPackCheck | null;
  } | null;
}

/** How far a server pack is. */
export interface ServerPackStage {
  stage: 'preparing' | 'downloading' | 'writing' | 'checking';
  downloadedBytes: number;
  totalBytes: number;
}

/** A time of day, minutes after midnight (0–1439), on this device's clock. */
export type DayMinute = number;

/** The rules a parent set. Each limit is null when it is off. */
export interface ParentalRules {
  /** Minutes a day from Monday to Friday, in steps of 15. */
  weekdayMinutes: number | null;
  /** Minutes a day on Saturday and Sunday, in steps of 15. */
  weekendMinutes: number | null;
  /** No game from `from` to `to` (it may run past midnight). */
  bedtime: { from: DayMinute; to: DayMinute } | null;
  /** Swear words, links and scam lines hidden in the game's chat on other servers. */
  safeChat: boolean;
  /**
   * Files other players made: `all` allowed, `friends` only what friends send
   * (none from the catalog), `pin` a parent's PIN before each is installed.
   */
  playersMods: PlayersMods;
}

/** Who a child may take other players' own files from. */
export type PlayersMods = 'all' | 'friends' | 'pin';

/** Parental control while no PIN is set. */
export const PARENTAL_OFF: ParentalView = {
  on: false,
  unlockedUntil: null,
  waitUntil: null,
  rules: {
    weekdayMinutes: null,
    weekendMinutes: null,
    bedtime: null,
    safeChat: false,
    playersMods: 'all',
  },
  todayMinutes: 0,
  extraMinutes: 0,
  leftMinutes: null,
  closed: null,
};

/** Parental control as the interface shows it. */
export interface ParentalView {
  /** A PIN is set: the rules apply and their changes ask for it. */
  on: boolean;
  /** The PIN was given lately: rules can be changed until `unlockedUntil`. */
  unlockedUntil: string | null;
  /** Too many wrong PINs: the next try is taken from this moment. */
  waitUntil: string | null;
  rules: ParentalRules;
  /** Minutes played today in every installation together. */
  todayMinutes: number;
  /** Minutes a parent gave on top of today's limit. */
  extraMinutes: number;
  /** Minutes left today; null when no limit or bedtime is near. */
  leftMinutes: number | null;
  /** Play is closed now; null while it is open. */
  closed: { reason: 'limit' | 'bedtime'; until: string } | null;
}

/** What the Microsoft family settings of the signed-in player allow. */
export interface FamilyView {
  /** Playing on servers and in Realms is allowed. */
  multiplayer: boolean;
  /** The game's chat is allowed. */
  chat: boolean;
}

/** One installation's playing time, from this device's own count. */
export interface PlaytimeView {
  todayMinutes: number;
  weekMinutes: number;
  totalMinutes: number;
  /** The last 7 days, oldest first: the day (YYYY-MM-DD) and its minutes. */
  days: { day: string; minutes: number }[];
}

export interface ParentalPinPayload {
  pin: string;
}

export interface ParentalSetPinPayload {
  /** The current PIN or the recovery code; empty for the first PIN. */
  proof: string;
  pin: string;
}

/** The recovery code, shown once after a PIN is set. */
export interface ParentalRecovery {
  code: string;
}

/** The answer to a PIN: right, or how many tries are left before a wait. */
export interface ParentalAnswer {
  ok: boolean;
  /** Tries left before the wait; 0 once the wait began (`view.waitUntil`). */
  triesLeft: number;
  view: ParentalView;
}

export interface ParentalRulesPayload {
  rules: ParentalRules;
}

export interface ParentalMoreTimePayload {
  pin: string;
  minutes: 15 | 30 | 60;
}

/** A device of the launcher account that syncs. */
export interface SyncDevice {
  id: string;
  name: string;
  kind: 'pc' | 'phone';
  /** Unix seconds. */
  created: number;
  seen: number;
}

/** Why the last sync round did not go through. */
export type SyncProblem = 'signed_out' | 'forgotten' | 'full' | 'later' | 'refused';

/** Settings → Sync. */
export interface SyncView {
  on: boolean;
  /** This device's ID once sync is on. */
  device: string | null;
  devices: SyncDevice[];
  /** When the last round finished well, Unix seconds. */
  last: number | null;
  problem: SyncProblem | null;
  /** What goes between devices from here; play time always goes. */
  parts: SyncParts;
  /** Installations here made from another device's recipe: installation ID to device ID. */
  came: Record<string, string>;
  /** Why the worlds' last round stopped. */
  cloudProblem: SyncCloudProblem | null;
  /** The cloud the worlds go to, once connected on this device. */
  cloud: SyncCloud | null;
  /** Where a move of the worlds between clouds stands while it runs. */
  moving: SyncMoveStep | null;
  /** The world going to or coming from the cloud now. */
  transfer: SyncTransfer | null;
}

export type SyncCloudProblem =
  'cloud_signed_out' | 'cloud_full' | 'in_onedrive' | 'in_google' | 'other_account' | 'later';

/** The clouds the worlds can go to. */
export type SyncCloudProvider = 'onedrive' | 'google';

/** Settings → Sync's "Where worlds are kept" card. */
export interface SyncCloud {
  provider: SyncCloudProvider;
  /** What the launcher's folder there holds, in bytes, once a round asked. */
  used: number | null;
  /** The account's worlds. */
  worlds: number;
  /** The account's worlds one by one. */
  list: SyncCloudWorld[];
}

/** How a move of the worlds between clouds goes. */
export type SyncMoveStep =
  | { stage: 'signIn' }
  | {
      stage: 'moving';
      done: number;
      count: number;
      name: string;
      /** Bytes of the worlds moved so far, of `total`. */
      bytes: number;
      total: number;
    };

/** A world on its way to or from the cloud, as Downloads shows it. */
export interface SyncTransfer {
  /** To the cloud, from it, or between two clouds. */
  way: 'up' | 'down' | 'move';
  /** Where it goes, or where it comes from. */
  cloud: SyncCloudProvider;
  /** The world's folder. */
  name: string;
  bytes: number;
  /** The world's bytes, or every world's for a move. */
  total: number;
}

/** One of the account's worlds in the cloud. */
export interface SyncCloudWorld {
  key: string;
  name: string;
  /** Its installation's name here, or its recipe's. */
  install: string;
  bytes: number;
  /** The device that sent it last. */
  device: string | null;
  /** On this device now, or kept here by the player. */
  here: boolean;
}

/** Why connecting a cloud did not end connected. */
export type SyncConnectProblem = 'cancelled' | 'declined' | 'unavailable' | 'later';

export interface SyncParts {
  /** Game settings and the launcher's own. */
  settings: boolean;
  /** Installations as recipes. */
  installs: boolean;
  /** Single-player worlds, through the player's cloud; needs `installs`. */
  worlds: boolean;
}

/** What the share form of a player's own file starts with: Fenek's reading of the file. */
export interface ModsOwnFileDraft {
  /** `world`: a world of the installation, shared as a map. */
  kind: 'mod' | 'resourcepack' | 'shader' | 'world';
  /** The file's name; a world's folder. */
  fileName: string;
  size: number;
  title: string;
  summary: string;
  /** `data:` addresses of pictures found in the file, the best first. */
  pictures: string[];
  /** A world's files that stay out of the map because the catalog refuses them. */
  leftOut: string[];
}

/** Who gets a player's own file. */
export type ModsOwnFileWho = 'friends' | 'link' | 'all';

export interface ModsOwnFileForm {
  title: string;
  summary: string;
  who: ModsOwnFileWho;
  /** A `data:` address of the picture, or null for none. */
  picture: string | null;
  /** Screenshots for its page (at most 6, the first its cover): `screenshot:<file>`
   * for one of the installation's own, or a `data:` address of a picked picture. */
  shots: string[];
}

/** What the catalog answered to a player's own file. */
export type ModsOwnFileShared =
  | { outcome: 'shared'; projectId: string; versionId: string; code: string; checking: boolean }
  | { outcome: 'inCatalog'; projectId: string; slug: string; title: string }
  | { outcome: 'refused'; code: string; paths: string[] };
