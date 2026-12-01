// Synthetic, non-secret IPC fixtures for frontend tests only.
import { PARENTAL_OFF } from '../lib/contracts';
import type {
  AccountSummary,
  AppInfo,
  AppSnapshot,
  InstanceSummary,
  OurCard,
} from '../lib/contracts';

/**
 * Noon of the day before, in the local time zone. Not "now minus 24 hours": on the day
 * a clock goes back that is still today (America/Los_Angeles, 2026-11-01).
 */
export function yesterdayNoon(): number {
  const day = new Date();
  day.setDate(day.getDate() - 1);
  day.setHours(12, 0, 0, 0);
  return day.getTime();
}

export const appInfoFixture: AppInfo = {
  productName: 'Launcher',
  appVersion: '0.1.0',
  tauriVersion: '2.12.4',
  os: 'linux',
  arch: 'x86_64',
  buildProfile: 'debug',
  microsoftClientId: 'not_configured',
  testProfile: null,
};

export function instanceFixture(overrides: Partial<InstanceSummary> = {}): InstanceSummary {
  return {
    id: '0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
    displayName: 'Survival',
    versionId: '1.21.1',
    manifestSha1: null,
    createdAt: '2026-10-16T12:00:00Z',
    lastPlayedAt: null,
    playedMinutes: 0,
    maxHeapMib: 4096,
    resolution: { width: 1280, height: 720 },
    health: 'not_installed',
    lastResult: null,
    busy: false,
    java: null,
    loader: null,
    notes: '',
    javaProvider: null,
    customJava: null,
    javaMajor: null,
    smooth: null,
    gamepad: null,
    rtx: null,
    frames: null,
    framesResolution: null,
    graphics: {},
    memoryAuto: false,
    jvmArguments: '',
    profile: null,
    gameArguments: '',
    fullscreen: false,
    openConsole: false,
    phoneResolution: 'auto',
    launcherSkins: true,
    guard: false,
    guardOffered: false,
    guarded: null,
    icon: null,
    serverBuild: null,
    ownGameSettings: false,
    group: '',
    labels: [],
    ...overrides,
  };
}

export function accountFixture(overrides: Partial<AccountSummary> = {}): AccountSummary {
  return {
    accounts: [],
    loginOperationId: null,
    loginState: 'signed_out',
    loginError: null,
    loginPhoneError: null,
    sessionOnly: false,
    pendingSignOuts: [],
    notokenProfiles: [],
    defaultProfile: null,
    launcherAccount: {
      id: null,
      nick: null,
      emailVerified: false,
      signingIn: false,
      needsSignIn: false,
      problem: null,
      phoneOperationId: null,
    },
    fullGameAllowed: false,
    nickSetup: null,
    ...overrides,
  };
}

/** An account with a name to play as, set by default: what a launcher past its first
 * start has. Before one, nobody plays (Accounts opens instead). */
export function playerAccountFixture(overrides: Partial<AccountSummary> = {}): AccountSummary {
  return accountFixture({
    notokenProfiles: [{ id: 'name-1', name: 'Tester' }],
    defaultProfile: { kind: 'notoken', id: 'name-1' },
    ...overrides,
  });
}

export function snapshotFixture(overrides: Partial<AppSnapshot> = {}): AppSnapshot {
  return {
    apiSchemaVersion: 1,
    sessionEpoch: 'epoch-1',
    revision: 0,
    appVersion: '0.1.0',
    dataRoot: { status: 'ready', path: '/home/test/.local/share/launcher', error: null },
    settings: {
      theme: 'system',
      duringGameMode: 'unload_and_return',
      selectedInstanceId: null,
      defaultMaxHeapMib: null,
      defaultResolution: { width: 1280, height: 720 },
      defaultFullscreen: false,
      defaultOpenConsole: false,
      defaultPhoneResolution: 'auto',
      javaProvider: 'mojang',
      backupAfterPlay: false,
      backupKeep: 10,
      metered: false,
      meteredWarnMib: 100,
      monthlyLimitMib: 0,
      stats: true,
      // The line about the statistics is read; its own tests show it.
      statsNoticeSeen: true,
      chatSound: true,
      chatNotifications: true,
      wakeNotifications: true,
      launcherAccountOffline: false,
      notokenOffline: false,
      installId: null,
      downloadSource: 'automatic',
      publicMirrors: true,
      serverRoute: 'automatic',
      updateMode: 'auto',
      updateChannel: 'stable',
      // Most screens' tests start on Installations; the feed's own tests pick it.
      startView: 'home',
      lastView: 'feed',
      feed: {
        enabled: true,
        snapshots: true,
        videoLanguage: 'ui',
        shorts: false,
        machineTranslation: true,
        liveNotifications: false,
        modUpdates: true,
        friends: true,
        friendsSignIn: true,
        worldBackups: true,
        memories: true,
        alerts: true,
        week: true,
        player: 'window',
        hidden: [],
      },
      worldsRelayOnly: false,
      voice: {
        input: null,
        output: null,
        activation: 'voice',
        thresholdDb: -50,
        noiseSuppression: true,
        inputVolume: 100,
        outputVolume: 100,
        relayOnly: false,
        pushKey: null,
      },
      appearance: {
        palette: 'verstak',
        themes: [],
        textSize: 'normal',
        density: 'normal',
        highContrast: false,
        motion: true,
        snow: true,
      },
      // The welcome is gone through; its own tests open it.
      onboarding: { welcomeDone: true, checklist: false, done: [], hintsSeen: [] },
      closeWindow: 'ask',
      askWhenHosting: true,
      startWithSystem: false,
      discordPresence: true,
      discordBuildName: false,
      discordServer: false,
      discordAdvancement: false,
      discordAvailable: true,
      skipAccessibilityScreen: true,
      instanceLabels: [],
      collapsedGroups: [],
      gameSettings: {
        on: true,
        controls: true,
        sound: true,
        language: true,
        interface: true,
        servers: true,
        gamepad: true,
        from: null,
      },
      tray: true,
      language: 'en',
      writable: true,
    },
    account: playerAccountFixture(),
    microsoftClientId: 'not_configured',
    instances: [],
    activeOperation: null,
    queue: [],
    network: 'online',
    mirroredHosts: [],
    publicMirror: false,
    discordCommunity: false,
    quiet: { slowed: false },
    route: { current: null, why: 'not_measured', edges: [] },
    update: {
      configured: true,
      phase: 'idle',
      version: null,
      notes: {},
      mandatory: false,
      downloadUrl: null,
      downloaded: 0,
      total: null,
      error: null,
      whatsNew: null,
      rolledBack: null,
      needsPermission: false,
    },
    currentRun: null,
    lastRun: null,
    parental: PARENTAL_OFF,
    lifecycleHarnessAvailable: true,
    supportedVersions: [
      {
        id: '1.21.1',
        status: 'pending_verification',
        expectedJavaMajor: 21,
        acceptedDescriptorSha1: ['499680d659b7a0ccb2fa9a809c345c5baf2ace7d'],
      },
      {
        id: '26.3',
        status: 'pending_verification',
        expectedJavaMajor: 25,
        acceptedDescriptorSha1: ['11f1aefe473eefba0af62e3286c33b692807b2eb'],
      },
    ],
    memory: {
      policy: {
        physicalMib: 16384,
        minHeapMib: 1024,
        maxHeapMib: 13108,
        recommendedHeapMib: 4096,
        lowMemory: false,
      },
      error: null,
      resolution: { minWidth: 640, maxWidth: 7680, minHeight: 480, maxHeight: 4320 },
      phoneResolutionAuto: 100,
    },
    storageIssues: [],
    operationProgress: null,
    recentOperations: [],
    ...overrides,
  };
}

/** One of our cards: a plain pinned card unless changed. */
export function ourCardFixture(change: Partial<OurCard> = {}): OurCard {
  return {
    id: 'l-20261116-abc123',
    mode: 'pinned',
    important: false,
    title: 'Minecraft with ray tracing',
    text: 'Light as in life.',
    date: '2026-11-16T10:00:00Z',
    version: 1,
    systems: [],
    openOnce: false,
    more: false,
    article: false,
    action: null,
    button: null,
    unless: null,
    video: null,
    image: null,
    picture: null,
    pictureWidth: null,
    pictureHeight: null,
    ...change,
  };
}
