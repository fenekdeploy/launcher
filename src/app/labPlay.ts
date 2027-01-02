// Firebase Test Lab's real game: on Test Lab's own
// phones the debug build's Kotlin side leaves a mark for the page, which then makes an
// installation of one game version, puts a new world in it and plays that world for a few
// minutes, as a player would. Each step goes to the system log as a `lab play:` line of
// fixed words and numbers for `.github/test-lab/run.mjs`, which reads how far the phone
// got and the game's frame rate in the world. A release build has none of the commands,
// so `lab_play_take` is refused there and nothing happens.
import { invoke } from '@tauri-apps/api/core';
import type { AppSnapshot, InstanceSummary, OperationStarted, RunSummary } from '../lib/contracts';

const WORLD = 'lab';
// Two phones of Test Lab got 0.5 and 1.2 MB a second for the game's 522 MB (2026-12-24):
// at 0.5 the download alone takes 17 minutes.
const INSTALL_MINUTES = 22;
/** How long the game is left to start and play: the title, the world's first load and
 * about two minutes in it on a slow phone. */
const PLAY_MINUTES = 7;
/** When the game starts twice: how long the first start plays (the title and the
 * world's first load on a slow phone), and the second, measured one. */
const FIRST_MINUTES = 4;
const SECOND_MINUTES = 5;
/** Between the two: the time the app takes to turn the first game's classes into Java's
 * class cache (GameCds.kt), which a new start would end. */
const DUMP_MINUTES = 4;

/** What Test Lab asked for (`lab_play.rs`). */
interface LabAsked {
  twice: boolean;
  /** The game version to play: 1.21.4, the one the world is made for, or the newest
   * release the lab knows (`lab_play.rs`). */
  version: string;
  /** The catalog's version of the modpack to install instead of the bare game. */
  pack: string | null;
}

/** A step in the phone's log, through the core's standard error (WebView's console may
 * not reach the log). */
const say = (words: string): void => {
  void invoke('lab_play_say', { words }).catch(() => undefined);
};

const sleep = (ms: number): Promise<void> => new Promise((done) => setTimeout(done, ms));

/** A fixed word for a refusal or an error: its code alone. */
function code(error: unknown): string {
  const raw =
    error && typeof error === 'object' && 'code' in error ? String(error.code) : 'no_code';
  return raw.replace(/[^a-z0-9_]/gi, '').slice(0, 60) || 'no_code';
}

/** How far the install got, in fixed words and numbers: phase, megabytes, files, speed. */
function progressWords(now: AppSnapshot | null): string {
  if (!now) return 'no snapshot';
  const p = now.operationProgress;
  if (!p) return now.activeOperation ? 'running, no progress yet' : 'not running';
  const mb = (bytes: number | null): string =>
    bytes === null ? '?' : String(Math.round(bytes / 1e6));
  const phase = p.phase.replace(/[^a-z_]/gi, '').slice(0, 30);
  return (
    `${phase}, ${mb(p.downloadedBytes)} of ${mb(p.totalDownloadBytes)} MB, ` +
    `${String(p.verifiedFiles)} of ${p.totalFiles === null ? '?' : String(p.totalFiles)} files, ` +
    `${p.bytesPerSecond === null ? '?' : String(Math.round(p.bytesPerSecond / 1e3))} kB/s`
  );
}

async function installGame(version: string): Promise<InstanceSummary> {
  const instance = await invoke<InstanceSummary>('create_instance', {
    request: {
      requestId: crypto.randomUUID(),
      payload: { displayName: 'Lab', versionId: version },
    },
  });
  await invoke<OperationStarted>('install_instance', {
    request: { requestId: crypto.randomUUID(), payload: { instanceId: instance.id } },
  });
  return instance;
}

/** A modpack of the catalog, as its Install button puts it in. */
async function installPack(version: string): Promise<InstanceSummary> {
  const queued = await invoke<{ instance: InstanceSummary }>('mods_enqueue_pack_install', {
    request: { requestId: crypto.randomUUID(), payload: { version, displayName: 'Lab' } },
  });
  return queued.instance;
}

async function play(asked: LabAsked): Promise<void> {
  // Only a plain version id goes into the log and the request.
  const version = /^[0-9][0-9.]{0,15}$/.test(asked.version) ? asked.version : '1.21.4';
  say(`making the installation of ${version}${asked.pack ? ', a modpack' : ''}`);
  const began = Date.now();
  const instance = asked.pack ? await installPack(asked.pack) : await installGame(version);
  let installed = false;
  let saidMinute = 0;
  while (Date.now() - began < INSTALL_MINUTES * 60_000) {
    await sleep(5000);
    const now = await invoke<AppSnapshot>('get_app_snapshot').catch(() => null);
    const result = now?.recentOperations.find((r) => r.instanceId === instance.id);
    if (!result) {
      // Once a minute how far the install got, so a phone that runs out of time shows
      // whether it was the download, the checks or a wait.
      const minute = Math.floor((Date.now() - began) / 60_000);
      if (minute > saidMinute) {
        saidMinute = minute;
        say(`install at ${String(minute)} min: ${progressWords(now)}`);
      }
      continue;
    }
    const seconds = Math.round((Date.now() - began) / 1000);
    const megabytes = Math.round(result.networkBytes / 1e6);
    if (result.outcome !== 'succeeded') {
      say(`install failed after ${String(seconds)} s: ${code(result.error)}`);
      return;
    }
    say(`installed in ${String(seconds)} s, ${String(megabytes)} MB`);
    installed = true;
    break;
  }
  if (!installed) {
    say(`install did not end in ${String(INSTALL_MINUTES)} minutes`);
    return;
  }
  await invoke('lab_play_world', { instanceId: instance.id });
  say('world made');
  if (asked.twice) {
    if (!(await playFor(instance.id, FIRST_MINUTES, 'first game'))) return;
    say('waiting for the class cache');
    await sleep(DUMP_MINUTES * 60_000);
    await playFor(instance.id, SECOND_MINUTES, 'game');
    return;
  }
  await playFor(instance.id, PLAY_MINUTES, 'game');
}

/** Starts the game into the world and plays it for `minutes`, then stops it; whether it
 * was still running then. `what` names the start in the log: run.mjs measures the one
 * said as `game started`. */
async function playFor(instanceId: string, minutes: number, what: string): Promise<boolean> {
  const run = await invoke<RunSummary>('launch_game', {
    request: { requestId: crypto.randomUUID(), payload: { instanceId, world: WORLD } },
  });
  say(`${what} started, ${run.state}`);
  const started = Date.now();
  while (Date.now() - started < minutes * 60_000) {
    await sleep(10_000);
    const now = await invoke<AppSnapshot>('get_app_snapshot').catch(() => null);
    if (now && !now.currentRun) {
      const last = now.lastRun;
      say(
        `${what} ended after ${String(Math.round((Date.now() - started) / 1000))} s, code ${String(last?.exitCode ?? 'none')}, ${code(last?.error)}`,
      );
      return false;
    }
  }
  say(`time is up, the ${what} is stopped`);
  await invoke('stop_game', {
    request: { requestId: crypto.randomUUID(), payload: { runId: run.runId, how: 'now' } },
  }).catch(() => undefined);
  // The game's process is gone before the next start.
  for (let i = 0; i < 12; i++) {
    await sleep(5000);
    const now = await invoke<AppSnapshot>('get_app_snapshot').catch(() => null);
    if (now && !now.currentRun) break;
  }
  return true;
}

/** Plays once when Test Lab asked for it; otherwise does nothing. */
export async function labPlay(): Promise<void> {
  const asked = await invoke<LabAsked | null>('lab_play_take').catch(() => null);
  if (!asked) return;
  try {
    await play(asked);
  } catch (error) {
    say(`stopped: ${code(error)}`);
  }
  say('done');
  await invoke('lab_play_end').catch(() => undefined);
}
