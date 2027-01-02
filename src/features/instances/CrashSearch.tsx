import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ProgressBar } from '../../components/ProgressBar';
import { StatusBadge } from '../../components/StatusBadge';
import type { BisectOffer, BisectOutcome, BisectStatus } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { ReportDialog } from '../reports/ReportDialog';
import styles from './CrashHelp.module.css';

const t = strings.crash.search;

interface OfferProps {
  instanceId: string;
  runId: string;
  /** Something runs, so a search cannot start now. */
  busy: boolean;
  /** The world folder the game crashed in: a search in a copy of it first. */
  world?: string | undefined;
  /** What the player calls that world. */
  worldName?: string | undefined;
  /** The search began: its progress is on the installation's page. */
  onStarted?: (() => void) | undefined;
}

interface Offered {
  run: string;
  offer: BisectOffer | null;
  /** The offer is for a search in the world. */
  inWorld: boolean;
}

/** "Find the culprit" in the crash window: only when the core says a search can help. */
export function CrashSearchOffer({
  instanceId,
  runId,
  busy,
  world,
  worldName,
  onStarted,
}: OfferProps) {
  const [offer, setOffer] = useState<Offered | null>(null);
  const [asking, setAsking] = useState(false);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    // A crash in a world is searched for in a copy of it when the game can; else the
    // search to the menu, as before.
    const inWorld =
      world === undefined
        ? Promise.resolve(null)
        : ipc.bisectOffer(instanceId, runId, world).catch(() => null);
    inWorld
      .then(async (answer) =>
        answer !== null
          ? { run: runId, offer: answer, inWorld: true }
          : { run: runId, offer: await ipc.bisectOffer(instanceId, runId), inWorld: false },
      )
      .then((found) => {
        if (live) setOffer(found);
      })
      .catch(() => {
        // Without an answer there is no offer; the other actions stay.
      });
    return () => {
      live = false;
    };
  }, [instanceId, runId, world]);
  const current = offer !== null && offer.run === runId ? offer : null;
  const shown = current?.offer ?? null;
  if (current === null || shown === null) return null;
  const searchWorld = current.inWorld ? world : undefined;
  const start = () => {
    setStarting(true);
    setError(null);
    ipc
      .bisectStart(instanceId, runId, searchWorld)
      .then(() => {
        onStarted?.();
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setStarting(false);
      });
  };
  // The game opens and closes by itself several times: the player hears of it first.
  const estimate = t.estimate({ runs: shown.runs, minutes: shown.minutes });
  return (
    <>
      <Button
        size="small"
        variant="ghost"
        aria-expanded={asking}
        disabled={busy || starting}
        onClick={() => {
          setAsking(!asking);
        }}
      >
        {searchWorld === undefined ? t.start : t.worldStart}
      </Button>
      {asking && (
        <Confirm
          label={searchWorld === undefined ? t.heading : t.worldTitle}
          action={strings.crash.search.begin}
          actionVariant="primary"
          cancel={strings.reviews.cancel}
          pending={starting}
          held={busy}
          onYes={start}
          onNo={() => {
            setAsking(false);
          }}
        >
          <p>
            {searchWorld === undefined
              ? t.offer
              : t.worldOffer({ world: isolate(worldName ?? searchWorld) })}
          </p>
          <p className={styles.muted}>{estimate}</p>
        </Confirm>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </>
  );
}

interface CardProps {
  instanceId: string;
  status: BisectStatus;
  /** Something else runs in the launcher. */
  busy: boolean;
}

/** The search card: under way, its result, or a search left unfinished. */
export function CrashSearch({ instanceId, status, busy }: CardProps) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const call = (work: () => Promise<unknown>) => {
    setPending(true);
    setError(null);
    work()
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };
  if (status.state === 'idle') return null;
  const errorNotice = error !== null && <Notice tone="danger">{error}</Notice>;

  if (status.state === 'reading' || status.state === 'running') {
    const running = status.state === 'running' ? status : null;
    return (
      <Panel
        title={t.heading}
        level={4}
        asideAtTitle
        aside={
          running !== null && (
            <span className={styles.muted}>
              {t.run({ run: running.run, about: Math.max(running.about, running.run) })}
            </span>
          )
        }
      >
        <ProgressBar
          value={running === null ? null : running.run}
          max={running === null ? 1 : Math.max(running.about, running.run)}
          label={t.heading}
        />
        <p>{running === null ? t.reading : t.suspects({ suspects: running.suspects })}</p>
        {running?.asking === true && (
          <Notice tone="warning">
            <p>
              <strong>{running.world === true ? t.askingWorld : t.asking}</strong> {t.askingHint}
            </p>
            <div className={styles.actions}>
              <Button
                size="small"
                variant="primary"
                disabled={pending}
                onClick={() => {
                  call(() => ipc.bisectAnswer(instanceId, true));
                }}
              >
                {t.yes}
              </Button>
              <Button
                size="small"
                disabled={pending}
                onClick={() => {
                  call(() => ipc.bisectAnswer(instanceId, false));
                }}
              >
                {t.no}
              </Button>
            </div>
          </Notice>
        )}
        <div className={styles.actions}>
          <Button
            size="small"
            disabled={pending}
            onClick={() => {
              call(() => ipc.bisectStop(instanceId));
            }}
          >
            {t.stop}
          </Button>
        </div>
        {errorNotice}
      </Panel>
    );
  }

  if (status.state === 'unfinished' || status.state === 'damaged') {
    const damaged = status.state === 'damaged';
    return (
      <>
        <Notice
          tone="warning"
          actions={
            damaged ? (
              <Button
                size="small"
                disabled={pending}
                onClick={() => {
                  call(() => ipc.bisectDismiss(instanceId));
                }}
              >
                {t.forget}
              </Button>
            ) : (
              <>
                <Button
                  size="small"
                  variant="primary"
                  disabled={busy || pending}
                  onClick={() => {
                    call(() => ipc.bisectResume(instanceId));
                  }}
                >
                  {t.resume}
                </Button>
                <Button
                  size="small"
                  disabled={busy || pending}
                  onClick={() => {
                    call(() => ipc.bisectPutBack(instanceId));
                  }}
                >
                  {t.putBack}
                </Button>
              </>
            )
          }
        >
          {damaged ? t.damaged : t.unfinished}
        </Notice>
        {errorNotice}
      </>
    );
  }

  return <SearchResult key={status.runs} instanceId={instanceId} outcome={status} busy={busy} />;
}

interface ResultProps {
  instanceId: string;
  outcome: BisectOutcome;
  busy: boolean;
}

/** What the search found; the mods are back as they were. */
function SearchResult({ instanceId, outcome, busy }: ResultProps) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [off, setOff] = useState(false);
  const [reporting, setReporting] = useState(false);
  const found = outcome.end === 'found' ? outcome.mods : [];
  const name = (mod: { file: string; title?: string | undefined }) => mod.title ?? mod.file;
  const notBack = [
    ...outcome.restored.missing,
    ...outcome.restored.changed,
    ...outcome.restored.stuck,
  ];
  const disable = () => {
    setPending(true);
    setError(null);
    found
      .reduce<Promise<unknown>>(
        (chain, mod) => chain.then(() => ipc.modsSetEnabled(instanceId, `mods/${mod.file}`, false)),
        Promise.resolve(),
      )
      .then(() => {
        setOff(true);
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };
  const close = () => {
    setPending(true);
    ipc
      .bisectDismiss(instanceId)
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setPending(false);
      });
  };
  const [title, text] =
    outcome.end === 'found'
      ? [
          found.length === 1 && found[0] !== undefined
            ? t.found({ name: name(found[0]) })
            : t.foundPair,
          null,
        ]
      : outcome.end === 'notMods'
        ? [t.notMods, t.notModsText]
        : outcome.end === 'notAgain'
          ? [t.notAgain, t.notAgainText]
          : [t.stopped[outcome.why], notBack.length > 0 ? null : t.stoppedText];
  return (
    <Panel
      title={t.heading}
      level={4}
      asideAtTitle
      aside={
        <StatusBadge
          tone={outcome.end === 'found' ? 'success' : 'neutral'}
          label={outcome.end === 'found' ? t.foundBadge : t.notFoundBadge}
          dot={false}
        />
      }
    >
      <p dir="auto">
        <strong>{title}</strong>
      </p>
      {found.length > 1 && (
        <ul>
          {found.map((mod) => (
            <li key={mod.file}>
              <bdi>{name(mod)}</bdi>
            </li>
          ))}
        </ul>
      )}
      {text !== null && <p>{text}</p>}
      <p className={styles.muted}>
        {notBack.length > 0 ? t.runsOnly({ runs: outcome.runs }) : t.runs({ runs: outcome.runs })}
      </p>
      <div className={styles.actions}>
        {outcome.end === 'found' && !off && (
          <Button size="small" variant="primary" disabled={busy || pending} onClick={disable}>
            {found.length === 1 && found[0] !== undefined
              ? t.disable({ name: name(found[0]) })
              : t.disableAll}
          </Button>
        )}
        {outcome.end === 'notMods' && (
          <>
            <Button
              size="small"
              variant="primary"
              disabled={busy || pending}
              onClick={() => {
                setPending(true);
                ipc
                  .repairInstance(instanceId)
                  .catch((e: unknown) => {
                    setError(describeIpcError(e));
                  })
                  .finally(() => {
                    setPending(false);
                  });
              }}
            >
              {t.repair}
            </Button>
            {outcome.crashRun !== undefined && (
              <Button
                size="small"
                onClick={() => {
                  setReporting(true);
                }}
              >
                {t.report}
              </Button>
            )}
          </>
        )}
        <Button size="small" variant="ghost" disabled={pending} onClick={close}>
          {t.close}
        </Button>
      </div>
      {off && <Notice tone="info">{t.turnedOff}</Notice>}
      {notBack.length > 0 && (
        <Notice tone="warning">
          <span dir="auto">{t.notBack({ files: notBack.join(', ') })}</span>
        </Notice>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {reporting && outcome.crashRun !== undefined && (
        <ReportDialog
          subject={{ type: 'game', runId: outcome.crashRun, instanceId }}
          onClose={() => {
            setReporting(false);
          }}
        />
      )}
    </Panel>
  );
}
