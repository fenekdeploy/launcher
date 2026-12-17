// How a start goes until the game's window opens: its steps, how far it is
// against the installation's last start, and whether the game has gone quiet. Pure: the
// bar reads it each second.
import type { RunSummary, StartupProgress } from '../lib/contracts';

/** The steps a start goes through: `loader` and `mods` with a loader, `game` without. */
export type StepId = 'check' | 'java' | 'loader' | 'mods' | 'game' | 'window';

export interface Step {
  id: StepId;
  state: 'done' | 'now' | 'later';
  /** How long a done step took, or how long the current one has gone on; null later. */
  ms: number | null;
}

export interface StartView {
  steps: Step[];
  /** The step going on now. */
  current: StepId;
  /** Since Play. */
  elapsedMs: number;
  /** Percent against the last start; null when there is none to compare with. */
  percent: number | null;
  /** The game has printed nothing for [`QUIET_MS`]. */
  quiet: boolean;
  startup: StartupProgress | null;
}

/** No line from the game for this long: "The game is thinking…". Pauses of 3 to 5 s
 * are usual while a pack of 150 mods loads (measured 2026-12-16). */
export const QUIET_MS = 20_000;
/** The bar never shows a start as done before its window opens. */
const MOST = 95;

/** Whether the launch bar shows this run's start: the game of this installation, before
 * its window opens, not a crash search's run or the command before the launch. */
export function startingRun(run: RunSummary | null, instanceId: string): run is RunSummary {
  return (
    run !== null &&
    run.kind === 'game' &&
    run.instanceId === instanceId &&
    run.probe == null &&
    run.windowOpened !== true &&
    run.runningCommand !== true &&
    (run.state === 'preflight' || run.state === 'spawning' || run.state === 'running')
  );
}

export function startView(run: RunSummary, withLoader: boolean, now: number): StartView {
  const begun = Date.parse(run.startedAt);
  const elapsedMs = Number.isFinite(begun) ? Math.max(0, now - begun) : 0;
  const s = run.startup ?? null;
  const spawned = s?.spawnedMs;
  const first = s?.firstLineMs;
  const modsAt = s?.mods !== undefined ? s.modsMs : undefined;
  // Each step with when it began; the next one's start ends it.
  const marks: { id: StepId; at: number | undefined }[] = [
    { id: 'check', at: 0 },
    { id: 'java', at: spawned },
    ...(withLoader
      ? [
          { id: 'loader' as const, at: first },
          ...(modsAt !== undefined ? [{ id: 'mods' as const, at: modsAt }] : []),
        ]
      : [{ id: 'game' as const, at: first }]),
    { id: 'window', at: undefined },
  ];
  let current: StepId = 'check';
  for (const m of marks) if (m.at !== undefined) current = m.id;
  const steps: Step[] = marks.map((m, i) => {
    const next = marks[i + 1]?.at;
    if (m.at === undefined) return { id: m.id, state: 'later', ms: null };
    if (m.id === current) return { id: m.id, state: 'now', ms: Math.max(0, elapsedMs - m.at) };
    return { id: m.id, state: 'done', ms: Math.max(0, (next ?? m.at) - m.at) };
  });
  const before = s?.before;
  let percent: number | null = null;
  if (before !== undefined && before.ms > 0) {
    const byTime = elapsedMs / before.ms;
    const byLines = before.lines > 0 ? (s?.lines ?? 0) / before.lines : 0;
    percent = Math.min(MOST, Math.max(byTime, byLines) * 100);
  }
  const heard = s?.lastLineMs ?? spawned;
  const quiet = heard !== undefined && elapsedMs - heard >= QUIET_MS;
  return { steps, current, elapsedMs, percent, quiet, startup: s };
}

/** "1:42": minutes and seconds of a start. */
export function clock(ms: number): string {
  const all = Math.floor(ms / 1000);
  const minutes = Math.floor(all / 60);
  const seconds = all % 60;
  return `${String(minutes)}:${String(seconds).padStart(2, '0')}`;
}
