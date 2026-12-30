import type { BrokenDriver, ModsPackDue, ModsSetProblem, SafetyPrompt } from './contracts';
import { idStore } from './idStore';

/** A launch waiting on the player's answer about what the mods' files say. */
export interface LaunchQuestion {
  instanceId: string;
  problems: ModsSetProblem[];
  answer: (start: boolean) => void;
}

type Listener = (question: LaunchQuestion | null) => void;

const listeners = new Set<Listener>();
let current: LaunchQuestion | null = null;
/** The problems the player started with anyway, by installation, until the
 * launcher closes: the same ones are not asked about again. */
const accepted = new Map<string, string>();

function emit(): void {
  for (const listener of listeners) listener(current);
}

/** Hears each question (and `null` once it is answered). */
export function onLaunchQuestion(listener: Listener): () => void {
  listeners.add(listener);
  listener(current);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * Whether to start an installation the mods' own files say may not start
 * a warning the player answers, not a block. Without problems, or
 * with nothing on screen to ask with, it starts.
 */
export function askToStart(instanceId: string, problems: ModsSetProblem[]): Promise<boolean> {
  const key = JSON.stringify(problems);
  if (problems.length === 0 || listeners.size === 0 || accepted.get(instanceId) === key) {
    return Promise.resolve(true);
  }
  // One question at a time; an older one is taken as declined.
  current?.answer(false);
  return new Promise((resolve) => {
    const question: LaunchQuestion = {
      instanceId,
      problems,
      answer: (start) => {
        if (current !== question) return;
        if (start) accepted.set(instanceId, key);
        current = null;
        emit();
        resolve(start);
      },
    };
    current = question;
    emit();
  });
}

/** A launch waiting on the player's answer about flagged files in mods/ or jar_mods. */
export interface SafetyLaunchQuestion {
  prompt: SafetyPrompt;
  answer: (proceed: boolean) => void;
}

type SafetyListener = (question: SafetyLaunchQuestion | null) => void;

const safetyListeners = new Set<SafetyListener>();
let safetyCurrent: SafetyLaunchQuestion | null = null;

function emitSafety(): void {
  for (const listener of safetyListeners) listener(safetyCurrent);
}

/** Hears each pre-launch safety question (and `null` once resolved). */
export function onSafetyLaunchQuestion(listener: SafetyListener): () => void {
  safetyListeners.add(listener);
  listener(safetyCurrent);
  return () => {
    safetyListeners.delete(listener);
  };
}

/**
 * Asks the player before launch when `mods_safety_before_launch` finds blocked or
 * structurally risky local files in `mods/` or `jar_mods`.
 */
export function askSafetyBeforeLaunch(prompt: SafetyPrompt | null): Promise<boolean> {
  if (prompt === null || prompt.files.length === 0) return Promise.resolve(true);
  if (safetyListeners.size === 0) {
    return Promise.resolve(prompt.level !== 'blocked');
  }
  safetyCurrent?.answer(false);
  return new Promise((resolve) => {
    const question: SafetyLaunchQuestion = {
      prompt,
      answer: (proceed) => {
        if (safetyCurrent !== question) return;
        safetyCurrent = null;
        emitSafety();
        resolve(proceed);
      },
    };
    safetyCurrent = question;
    emitSafety();
  });
}

/** A Play waiting on the player's answer about a new version of the pack by its code. */
export interface PackQuestion {
  instanceId: string;
  due: ModsPackDue;
  /** `true` starts the game, `false` does not now. */
  answer: (start: boolean) => void;
}

type PackListener = (question: PackQuestion | null) => void;

const packListeners = new Set<PackListener>();
let packCurrent: PackQuestion | null = null;

/** The longest Play waits to hear whether the pack has a new version. */
export const PACK_WAIT_MS = 1500;

function emitPack(): void {
  for (const listener of packListeners) listener(packCurrent);
}

/** Hears each question about a pack's new version (and `null` once it is answered). */
export function onPackQuestion(listener: PackListener): () => void {
  packListeners.add(listener);
  listener(packCurrent);
  return () => {
    packListeners.delete(listener);
  };
}

/**
 * Whether to start after asking about a new version of the pack by its code
 * (stage 3): "Update and play" or "Play as it is". Play waits at most `PACK_WAIT_MS` to
 * hear of one; offline, slow or failing, and with nothing on screen to ask with, it
 * starts.
 */
export async function askPackUpdate(
  instanceId: string,
  find: () => Promise<ModsPackDue | null>,
): Promise<boolean> {
  if (packListeners.size === 0) return true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((resolve) => {
    timer = setTimeout(() => {
      resolve(null);
    }, PACK_WAIT_MS);
  });
  const due = await Promise.race([find().catch(() => null), late]).finally(() => {
    clearTimeout(timer);
  });
  if (due === null || packListeners.size === 0) return true;
  // One question at a time; an older one is taken as not now.
  packCurrent?.answer(false);
  return new Promise((resolve) => {
    const question: PackQuestion = {
      instanceId,
      due,
      answer: (start) => {
        if (packCurrent !== question) return;
        packCurrent = null;
        emitPack();
        resolve(start);
      },
    };
    packCurrent = question;
    emitPack();
  });
}

/** A Play waiting on the player's answer about a graphics driver the game crashes in. */
export interface DriverQuestion {
  driver: BrokenDriver;
  /** `true` starts the game, `false` does not now. */
  answer: (start: boolean) => void;
}

type DriverListener = (question: DriverQuestion | null) => void;

const driverListeners = new Set<DriverListener>();
let driverCurrent: DriverQuestion | null = null;
/** The driver versions the player chose to play on anyway: never asked about again. */
const playedAnyway = idStore('launch.driverPlayedAnyway', /^(intel|amd|nvidia)\/[0-9.]{3,23}$/, 20);

function emitDriver(): void {
  for (const listener of driverListeners) listener(driverCurrent);
}

/** Hears each question about a known bad graphics driver (and `null` once it is answered). */
export function onDriverQuestion(listener: DriverListener): () => void {
  driverListeners.add(listener);
  listener(driverCurrent);
  return () => {
    driverListeners.delete(listener);
  };
}

/**
 * Whether to start on a graphics driver the game is known to crash in: "Update the
 * graphics driver" (not now), "Play anyway" (and never again for this version) or "Not
 * now". With no such driver, one played on anyway, or nothing on screen to ask with, it
 * starts.
 */
export function askDriverBeforeLaunch(driver: BrokenDriver | null): Promise<boolean> {
  if (driver === null || driverListeners.size === 0) return Promise.resolve(true);
  const key = `${driver.maker}/${driver.version}`;
  if (playedAnyway.has(key)) return Promise.resolve(true);
  driverCurrent?.answer(false);
  return new Promise((resolve) => {
    const question: DriverQuestion = {
      driver,
      answer: (start) => {
        if (driverCurrent !== question) return;
        if (start) playedAnyway.add(key);
        driverCurrent = null;
        emitDriver();
        resolve(start);
      },
    };
    driverCurrent = question;
    emitDriver();
  });
}

/** For tests: no driver played on anyway. */
export function forgetDriversPlayed(): void {
  playedAnyway.forget();
}

/** Who answers whether an installation has someone to play as: the main window. */
interface PlayerGuard {
  /** `null` asks for a new installation, which plays as the default player. */
  has: (instanceId: string | null) => boolean;
  missing: () => void;
}

let guard: PlayerGuard | null = null;

/**
 * Hands launches to `has` before they start: nobody plays as a made-up "Player", so an
 * installation without a player calls `missing` (which opens Accounts) instead of
 * starting.
 */
export function guardPlayers(next: PlayerGuard): () => void {
  guard = next;
  return () => {
    if (guard === next) guard = null;
  };
}

/** When a launch last found nobody to play as; 0 once Accounts has shown where to add one. */
let wantedAt = 0;
const wantedListeners = new Set<() => void>();

/**
 * Whether a launch just found nobody to play as, taken once: Accounts then shows where to
 * add a player. Pressed on Accounts itself, Play would otherwise change nothing in sight.
 */
export function takePlayerWanted(): boolean {
  const fresh = wantedAt !== 0 && Date.now() - wantedAt < 2000;
  wantedAt = 0;
  return fresh;
}

/** Calls `listener` each time a launch finds nobody to play as; returns the unsubscribe. */
export function onPlayerWanted(listener: () => void): () => void {
  wantedListeners.add(listener);
  return () => {
    wantedListeners.delete(listener);
  };
}

/** Whether the installation can start as someone; when not, the window is told. */
export function playerReady(instanceId: string | null): boolean {
  if (guard === null || guard.has(instanceId)) return true;
  wantedAt = Date.now();
  guard.missing();
  for (const listener of wantedListeners) listener();
  return false;
}

/** Accounts shows where a player is added: "Play with a nick" under a refused sign-in. */
export function askForPlayer(): void {
  wantedAt = Date.now();
  for (const listener of wantedListeners) listener();
}
