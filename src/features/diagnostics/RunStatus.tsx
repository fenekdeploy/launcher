import { useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Fact, Facts } from '../../components/Facts';
import { LogLines } from '../../components/LogLines';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { StateDot, type DotTone } from '../../components/StateDot';
import { useFocusBack } from '../../components/useFocusBack';
import type { RunState, RunSummary, StopHow } from '../../lib/contracts';
import { localizeError, strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import { ReportDialog } from '../reports/ReportDialog';
import { crashTitle } from './crashText';
import styles from './RunStatus.module.css';
import { ErrorHelp } from './ErrorHelp';
import { isRosettaRequired, openRosettaGuide } from './rosettaStore';

const t = strings.runs;

const tones: Record<RunState, DotTone> = {
  preflight: 'busy',
  spawning: 'busy',
  running: 'busy',
  stopping: 'warning',
  exited: 'success',
  failed: 'danger',
  cancelled: 'neutral',
  stopped: 'neutral',
};

interface RunStatusProps {
  current: RunSummary | null;
  last: RunSummary | null;
  /**
   * Stops the run: a game is first asked to close with a save (`save`); the
   * answer `ask` (a `StopAnswer`)
   * means it cannot, and the old question comes. A stop that fails offers Stop
   * again.
   */
  onStop?: (runId: string, how: StopHow) => Promise<unknown>;
  /** The panels' heading level: 3 under a screen's title. */
  level?: 2 | 3;
  /** Installation names by id: What names the installation the game ran from. */
  names?: ReadonlyMap<string, string>;
  /** The last output lines in view (Diagnostics), or folded under their title. */
  output?: 'shown' | 'folded';
}

/** "Minecraft, “Survival”", or the kind alone when the installation is not known. The
 * name keeps its own direction. */
function what(run: RunSummary, names: ReadonlyMap<string, string> | undefined): string {
  const name = run.instanceId === null ? undefined : names?.get(run.instanceId);
  return name === undefined
    ? t.kind[run.kind]
    : t.whatInstance({ kind: t.kind[run.kind], name: isolate(name) });
}

/** "4.2 s" under a minute, "42 min 10 s" above. */
function duration(ms: number): string {
  if (ms < 60_000) return t.seconds({ seconds: ms / 1000 });
  const total = Math.round(ms / 1000);
  return t.minutesSeconds({ minutes: Math.floor(total / 60), seconds: total % 60 });
}

/** Current run and the recorded result of the last one. */
export function RunStatus({
  current,
  last,
  onStop,
  level = 2,
  names,
  output = 'folded',
}: RunStatusProps) {
  const [confirming, setConfirming] = useState<string | null>(null);
  // The run asked to stop: Stop is not offered again while it stops.
  const [stopSent, setStopSent] = useState<string | null>(null);
  // Stopped at once from the question about a game that does not close.
  const [nowSent, setNowSent] = useState<string | null>(null);
  // The report about a game the player stopped because it froze.
  const [reportingFrozen, setReportingFrozen] = useState(false);
  const stopButton = useRef<HTMLButtonElement>(null);
  const currentFacts = useRef<HTMLDivElement>(null);
  const lastFacts = useRef<HTMLDivElement>(null);
  const asking = current !== null && current.kind === 'game' && confirming === current.runId;
  const sent = current !== null && stopSent === current.runId;
  // The game was asked to close and has been quiet too long: stop it without saving?
  const overdue =
    current !== null &&
    current.state === 'stopping' &&
    current.stopOverdue === true &&
    nowSent !== current.runId;
  // The question replaces Stop game and gives the focus back to it when it closes; when
  // Stop goes (the run stops, or ends) the focus goes to what the run is now.
  useFocusBack(
    `${String(asking)}:${String(sent)}:${String(overdue)}:${current?.runId ?? ''}:${current?.state ?? ''}`,
    stopButton,
    currentFacts,
    lastFacts,
  );
  const stop = (runId: string, how: StopHow) => {
    if (onStop === undefined) return;
    setStopSent(runId);
    if (how === 'now') setNowSent(runId);
    onStop(runId, how).then(
      (answer) => {
        // It cannot close with a save here: the question before a stop at once.
        if (answer === 'ask') {
          setStopSent((id) => (id === runId ? null : id));
          setConfirming(runId);
        }
      },
      () => {
        setStopSent((id) => (id === runId ? null : id));
        setNowSent((id) => (id === runId ? null : id));
      },
    );
  };
  if (current !== null) {
    const isGame = current.kind === 'game';
    return (
      <Panel title={`${t.currentTitle}: ${t.kind[current.kind]}`} level={level}>
        <div ref={currentFacts} className={styles.facts} tabIndex={-1}>
          <Facts>
            <Fact term={t.what}>{what(current, names)}</Fact>
            <Fact term={t.stateLabel}>
              <StateDot tone={tones[current.state]} label={t.state[current.state]} />
            </Fact>
          </Facts>
        </div>
        {onStop !== undefined && current.state === 'running' && !asking && !sent && (
          <div className={styles.actions}>
            <Button
              ref={stopButton}
              variant="danger"
              size="small"
              onClick={() => {
                stop(current.runId, isGame ? 'save' : 'now');
              }}
            >
              {isGame ? t.stopGame : t.stop}
            </Button>
          </div>
        )}
        {onStop !== undefined && asking && current.state === 'running' && (
          <Confirm
            label={t.stopGame}
            text={t.stopWarning}
            action={t.stopConfirm}
            cancel={t.keepPlaying}
            pending={false}
            onYes={() => {
              setConfirming(null);
              stop(current.runId, 'now');
            }}
            onNo={() => {
              setConfirming(null);
            }}
          />
        )}
        {onStop !== undefined && overdue && (
          <Confirm
            label={t.stopGame}
            text={t.stopOverdue}
            action={t.stopConfirm}
            cancel={t.keepWaiting}
            pending={false}
            onYes={() => {
              stop(current.runId, 'now');
            }}
            onNo={() => {
              void onStop(current.runId, 'wait').catch(() => undefined);
            }}
          />
        )}
      </Panel>
    );
  }
  if (last === null) return null;
  // A run that failed in preflight never had a process.
  const notStarted = last.state === 'failed' && last.durationMs === null;
  return (
    <Panel title={t.lastTitle} level={level}>
      <div ref={lastFacts} className={styles.facts} tabIndex={-1}>
        <Facts>
          <Fact term={t.what}>{what(last, names)}</Fact>
          <Fact term={t.stateLabel}>
            <StateDot
              tone={tones[last.state]}
              label={notStarted ? t.notStarted : t.state[last.state]}
            />
          </Fact>
          <Fact term={t.exitCode} dir="ltr">
            {last.exitCode ?? (last.signal !== null ? `SIG ${String(last.signal)}` : '—')}
          </Fact>
          <Fact term={t.duration}>
            {last.durationMs === null ? '—' : duration(last.durationMs)}
          </Fact>
        </Facts>
      </div>
      {last.diagnosis !== null ? (
        <Notice tone="danger">
          {strings.crash.summary({
            title: crashTitle(last.diagnosis.kind, last.diagnosis.details),
          })}
        </Notice>
      ) : (
        last.error !== null && (
          <Notice tone="danger">
            <p>{localizeError(last.error)}</p>
            {isRosettaRequired(last.error) && (
              <p>
                <Button
                  size="small"
                  onClick={() => {
                    openRosettaGuide(last.runId);
                  }}
                >
                  {strings.rosetta.howToInstall}
                </Button>
              </p>
            )}
            <ErrorHelp
              code={last.error.code}
              diagnosticId={last.error.diagnosticId}
              category="launch"
            />
          </Notice>
        )
      )}
      {last.state === 'stopped' && last.threadSnapshot === true && last.instanceId !== null && (
        <Notice tone="info">
          <p>{t.frozenOffer}</p>
          <p>
            <Button
              size="small"
              onClick={() => {
                setReportingFrozen(true);
              }}
            >
              {t.reportFrozen}
            </Button>
          </p>
          {reportingFrozen && (
            <ReportDialog
              subject={{ type: 'game', runId: last.runId, instanceId: last.instanceId }}
              onClose={() => {
                setReportingFrozen(false);
              }}
            />
          )}
        </Notice>
      )}
      {last.drainTimedOut && <Notice tone="info">{t.drainTimedOut}</Notice>}
      {last.loggingDegraded && <Notice tone="warning">{t.loggingDegraded}</Notice>}
      {last.outputTail.length > 0 &&
        (output === 'shown' ? (
          <div className={styles.block}>
            <p className={styles.muted}>{t.outputTitle}</p>
            {last.outputLinesDropped > 0 && (
              <p className={styles.muted}>{t.dropped({ count: last.outputLinesDropped })}</p>
            )}
            {/* The game's own words: console-formatted plain text, scrolling from the keyboard too. */}
            <LogLines
              lines={last.outputTail}
              className={styles.output}
              label={t.outputTitle}
              focusable
            />
          </div>
        ) : (
          <details className={styles.folded}>
            <summary>{t.outputTitle}</summary>
            {last.outputLinesDropped > 0 && (
              <p className={styles.muted}>{t.dropped({ count: last.outputLinesDropped })}</p>
            )}
            <LogLines lines={last.outputTail} className={styles.output} />
          </details>
        ))}
    </Panel>
  );
}
