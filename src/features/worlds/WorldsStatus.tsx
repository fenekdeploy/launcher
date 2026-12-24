import { useEffect, useId, useRef, useState, type RefObject } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import dialog from '../../components/Dialog.module.css';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import { Dot, type DotTone } from '../../components/StateDot';
import { useFocusBack } from '../../components/useFocusBack';
import type {
  WorldsHealth,
  WorldsRescue,
  WorldsRestart,
  WorldsRoom,
  WorldsState,
} from '../../lib/contracts';
import { focusLost } from '../../lib/focus';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import { RoomMessages, RoomPlayButtons } from './RoomActions';
import { cityOf } from './relayPlaces';
import type { RoomActionsApi } from './useRoomActions';
import { ReportDialog } from '../reports/ReportDialog';
import { activeRoom, failedText, worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

const t = strings.worlds;

/** The band's tone: the state at a glance, beside the words that say it. */
function bandTone(state: WorldsState): DotTone {
  const { preparing, hosting, guest } = state;
  const lost = guest !== null && !guest.connected && !guest.reconnecting;
  if (hosting !== null) {
    if (hosting.reopening || (hosting.ended !== null && hosting.ended !== 'stopped')) {
      return 'warning';
    }
    if (hosting.ended === null && hosting.phase === 'ready') return 'success';
    if (hosting.ended === null && hosting.phase === 'starting') return 'busy';
    if (hosting.ended === null && hosting.phase === 'restarting') return 'warning';
  }
  if (lost || guest?.restarting === true) return 'warning';
  if (guest?.connected === true) return 'success';
  if (preparing !== null || guest?.reconnecting === true) return 'busy';
  return 'neutral';
}

/** What the hosted world is now, by its name when the list has it. */
function hostingTitle(hosting: NonNullable<WorldsState['hosting']>, name: string | null): string {
  const h = t.hosting;
  // A lapsed lease is opened again with the world still running.
  if (!hosting.reopening && (hosting.ended !== null || hosting.phase === 'exited')) {
    return name === null ? h.titleUnknownClosed : h.titleClosed({ room: name });
  }
  if (hosting.phase === 'restarting' && name !== null) return h.titleRestarting({ room: name });
  if (hosting.phase === 'stopping') {
    return name === null ? h.titleUnknownStopping : h.titleStopping({ room: name });
  }
  const open = name === null ? h.titleUnknown : h.title({ room: name });
  return hosting.phase === 'starting' ? `${open} · ${h.phases.starting}` : open;
}

const BAND: Record<DotTone, string | undefined> = {
  success: styles.bandSuccess,
  busy: undefined,
  warning: styles.bandWarning,
  danger: styles.bandWarning,
  neutral: undefined,
};

interface Props {
  state: WorldsState;
  rooms: WorldsRoom[];
  /** What was pressed for the room this computer is in (the view keeps it, so it goes
   * on between the list and a room's page). */
  actions: RoomActionsApi;
  /** The band, to take the focus when the button that had it went with a state. */
  bandRef: RefObject<HTMLElement | null>;
  /** Play and the way out are in the band, or in the head of that room's page. */
  buttons?: boolean;
  /** Play, wherever it is: the focus goes there when a state takes what had it. */
  playRef?: RefObject<HTMLButtonElement | null> | undefined;
}

/**
 * Getting ready, hosting or being a guest: what this computer does now, as one band
 * over the rooms (concept A), with Play and the way out of that room. Its tone follows
 * the state; the words say it.
 */
export function WorldsStatus({ state, rooms, actions, bandRef, buttons = true, playRef }: Props) {
  const { preparing, hosting, guest, failed } = state;
  const roomId = activeRoom(state);
  const room = rooms.find((r) => r.id === roomId) ?? null;
  const titleId = useId();
  const own = useRef<HTMLButtonElement>(null);
  const play = playRef ?? own;
  const accept = useRef<HTMLButtonElement>(null);
  // Play asked the mods question: its first answer takes the focus Play had.
  const asked = actions.consent;
  useEffect(() => {
    if (asked === null) return;
    if (document.activeElement === play.current || focusLost()) accept.current?.focus();
  }, [asked, play]);
  // A button that went with a state (Close the world, Not now) hands the focus on.
  useFocusBack(
    [
      roomId,
      preparing?.stage,
      hosting?.phase,
      hosting?.ended,
      hosting?.reopening,
      guest?.connected,
      guest?.reconnecting,
      actions.consent === null,
    ].join(':'),
    play,
    bandRef,
  );

  const failedNotice = failed !== null && preparing === null && (
    <Notice tone="danger">{failedText(failed)}</Notice>
  );
  if (roomId === null) return failedNotice;

  const name = room === null ? null : isolate(room.name);
  const tone = bandTone(state);
  // Closed for good, with why and what to do about it: a card, not a tinted band.
  const closed = hosting !== null && hosting.ended !== null && !hosting.reopening;

  return (
    <>
      <section
        ref={bandRef}
        className={[styles.band, closed ? undefined : BAND[tone]].filter(Boolean).join(' ')}
        aria-label={t.state.label}
        tabIndex={-1}
      >
        {preparing !== null && (
          <div className={styles.bandRow}>
            <Dot tone="busy" />
            <div className={styles.bandText}>
              {/* The stage is read out when it changes; the bytes are not, at each step. */}
              <p role="status" className={styles.bandTitle}>
                {t.stages[preparing.stage]}
              </p>
              {preparing.totalBytes > 0 && (
                <div className={styles.bandProgress}>
                  <ProgressBar
                    value={preparing.downloadedBytes}
                    max={preparing.totalBytes}
                    label={t.stages[preparing.stage]}
                  />
                  <p className={styles.bandHint}>
                    {t.progress({
                      done: formatBytes(preparing.downloadedBytes),
                      total: formatBytes(preparing.totalBytes),
                    })}
                  </p>
                </div>
              )}
            </div>
            {preparing.stage === 'server' && (
              <div className={styles.bandActions}>
                <Button
                  size="small"
                  onClick={() => {
                    void ipc.worldsCancel().catch(() => undefined);
                  }}
                >
                  {t.cancel}
                </Button>
              </div>
            )}
          </div>
        )}
        {hosting !== null && !closed && (
          <div className={styles.bandRow}>
            <Dot tone={tone} />
            <div className={styles.bandText}>
              <div className={styles.bandTitleRow}>
                <p id={titleId} className={styles.bandTitle}>
                  {hostingTitle(hosting, name)}
                </p>
                {/* How to play in it opens from "?". */}
                {!hosting.reopening && hosting.ended === null && hosting.phase !== 'restarting' && (
                  <HelpTip label={hostingTitle(hosting, name)}>{t.hosting.hostPlays}</HelpTip>
                )}
              </div>
              {!hosting.reopening && hosting.ended === null && hosting.phase === 'restarting' && (
                <RestartLines restart={hosting.restart ?? null} now />
              )}
              {!hosting.reopening && hosting.ended === null && hosting.phase !== 'restarting' && (
                <>
                  <p className={styles.bandHint}>
                    {t.hosting.players({
                      count: hosting.players.length,
                      names: hosting.players.join(', '),
                    })}
                  </p>
                  {hosting.phase === 'ready' && <HealthLines health={hosting.health} />}
                  {hosting.phase === 'ready' && hosting.restart != null && (
                    <RestartLines restart={hosting.restart} now={false} />
                  )}
                </>
              )}
            </div>
            {buttons && (
              <div className={styles.bandActions}>
                <RoomPlayButtons
                  actions={actions}
                  roomId={roomId}
                  state={state}
                  playRef={play}
                  describedBy={titleId}
                  size="small"
                />
              </div>
            )}
            {hosting.reopening && (
              <div className={styles.bandWide}>
                <Notice tone="warning">{t.hosting.reopening}</Notice>
              </div>
            )}
          </div>
        )}
        {closed && (
          <Closed
            hosting={hosting}
            title={hostingTitle(hosting, name)}
            titleId={titleId}
            onClose={buttons ? actions.stopHosting : null}
            closing={actions.leaving}
          />
        )}
        {guest !== null && (
          <div className={styles.bandRow}>
            <Dot tone={tone} />
            <div className={styles.bandText}>
              <p id={hosting === null ? titleId : undefined} className={styles.bandTitle}>
                {name === null ? t.guest.titleUnknown : t.guest.title({ room: name })}
              </p>
              <p role="status" className={styles.bandHint}>
                {guest.restarting === true
                  ? t.guest.restarting
                  : guest.connected
                    ? t.guest.connected
                    : guest.reconnecting
                      ? t.guest.reconnecting
                      : room?.kind === 'single'
                        ? t.solo.hostLeft
                        : t.guest.lost}
              </p>
              {guest.connected && guest.path !== null && (
                <p className={styles.bandHint}>
                  {guest.path === 'relay' && guest.relayPlace !== null
                    ? t.guest.path.relayIn({ city: cityOf(guest.relayPlace) })
                    : t.guest.path[guest.path]}
                </p>
              )}
            </div>
            {buttons && hosting === null && (
              <div className={styles.bandActions}>
                <RoomPlayButtons
                  actions={actions}
                  roomId={roomId}
                  state={state}
                  playRef={play}
                  describedBy={titleId}
                  size="small"
                />
              </div>
            )}
            {guest.refused !== null && (
              <div className={styles.bandWide}>
                <Notice tone="warning">{t.refusals[guest.refused]}</Notice>
              </div>
            )}
          </div>
        )}
        {(actions.consent !== null ||
          actions.note !== null ||
          actions.error !== null ||
          (guest !== null && actions.customMods)) && (
          <div className={styles.bandWide}>
            <RoomMessages actions={actions} acceptRef={accept} />
          </div>
        )}
      </section>
      {failedNotice}
    </>
  );
}

/** How the server keeps up, for the owner: one quiet line of numbers, and a line when
 * it fell behind. */
function HealthLines({ health }: { health: WorldsHealth | null | undefined }) {
  if (!health) return null;
  const ms = new Intl.NumberFormat(numberLocale(), {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  const facts = [
    health.tps !== null && health.tickUs !== null
      ? t.hosting.health({ tps: health.tps, ms: ms.format(health.tickUs / 1000) })
      : null,
    health.memoryMib !== null
      ? t.hosting.memory({
          used: formatBytes(health.memoryMib * 1024 * 1024),
          max: formatBytes(health.heapMib * 1024 * 1024),
        })
      : null,
  ].filter((fact) => fact !== null);
  return (
    <>
      {health.behind > 0 && (
        <p className={styles.bandHint}>{t.hosting.behind({ count: health.behind })}</p>
      )}
      {facts.length > 0 && <p className={styles.bandFacts}>{facts.join(' · ')}</p>}
    </>
  );
}

/** A time today as 21:40; another day with its date. */
function clock(at: number): string {
  const date = new Date(at * 1000);
  const today = new Date().toDateString() === date.toDateString();
  return date.toLocaleString(numberLocale(), {
    ...(today ? {} : { day: 'numeric', month: 'short' }),
    hour: '2-digit',
    minute: '2-digit',
  });
}

/** The server's restart by itself: going on now, or the last one. */
function RestartLines({ restart, now }: { restart: WorldsRestart | null; now: boolean }) {
  const h = t.hosting;
  if (restart === null) return null;
  const time = clock(restart.at);
  return (
    <>
      <p role={now ? 'status' : undefined} className={styles.bandHint}>
        {now ? h.restarting({ why: restart.why, time }) : h.restarted({ why: restart.why, time })}
        {restart.mod !== null && ` ${h.restartMod({ mod: isolate(restart.mod) })}`}
      </p>
      <p className={styles.bandHint}>
        {h.restartCount({ count: restart.count, limit: restart.limit })}
      </p>
    </>
  );
}

/** The hosted world closed: why, the cross that puts the card away and, after too many
 * crashes in an hour, what the owner can do about it. */
function Closed({
  hosting,
  title,
  titleId,
  onClose,
  closing,
}: {
  hosting: NonNullable<WorldsState['hosting']>;
  title: string;
  titleId: string;
  /** Null on the room's own page, whose head has the button. */
  onClose: (() => void) | null;
  closing: boolean;
}) {
  const r = t.hosting.rescue;
  const ended = hosting.ended ?? 'stopped';
  const rescue = ended === 'gave_up' ? (hosting.rescue ?? null) : null;
  const mod = rescue?.mod == null ? null : isolate(rescue.mod);
  const words = [
    rescue === null ? t.hosting.ended[ended] : r.title({ count: rescue.crashes }),
    mod !== null && r.mod({ mod }),
    mod !== null && rescue?.modServerOnly === false && r.modShared,
    rescue === null
      ? hosting.clean === false && t.hosting.unclean
      : hosting.clean === false
        ? r.lastMinutes
        : r.saved,
  ].filter((line) => typeof line === 'string');
  return (
    <div className={styles.closed}>
      <div className={styles.closedHead}>
        <Icon
          name={ended === 'stopped' ? 'info' : 'warn'}
          size={20}
          className={ended === 'stopped' ? undefined : styles.closedWarn}
        />
        <p id={titleId} className={styles.closedTitle}>
          {title}
        </p>
        {onClose !== null && (
          <button
            type="button"
            className={dialog.cross}
            aria-label={t.close}
            title={t.close}
            aria-disabled={closing || undefined}
            onClick={onClose}
          >
            <Icon name="x" size={18} />
          </button>
        )}
      </div>
      <p role="status" className={styles.closedWhy}>
        {words.join(' ')}{' '}
        {rescue !== null && (
          <HelpTip label={title}>
            {rescue.mod !== null && rescue.modServerOnly && <p>{r.disableHint}</p>}
            {rescue.backup !== null && <p>{r.restoreHint}</p>}
            <p>{r.reportHint}</p>
          </HelpTip>
        )}
      </p>
      {rescue !== null && <Rescue world={hosting.world} rescue={rescue} />}
    </div>
  );
}

/** What the owner can do about a world whose server gave up: the likely fix first. */
function Rescue({ world, rescue }: { world: string; rescue: WorldsRescue }) {
  const r = t.hosting.rescue;
  const mod = rescue.mod === null ? null : isolate(rescue.mod);
  const [asking, setAsking] = useState(false);
  const [working, setWorking] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reporting, setReporting] = useState(false);
  const run = (action: () => Promise<string>) => {
    if (working) return;
    setWorking(true);
    setError(null);
    action()
      .then(setDone)
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
      })
      .finally(() => {
        setWorking(false);
      });
  };
  const pending = working || undefined;
  const { backup } = rescue;
  const canTurnOff = rescue.mod !== null && rescue.modServerOnly;
  const report = () => {
    setReporting(true);
  };
  return (
    <>
      {done !== null && <Notice tone="info">{done}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {asking && backup !== null ? (
        <Confirm
          label={r.restore({ time: clock(backup.at) })}
          text={r.restoreConfirm({ time: clock(backup.at) })}
          action={strings.backups.restore}
          actionVariant="primary"
          cancel={t.cancel}
          pending={working}
          onYes={() => {
            setAsking(false);
            run(async () => {
              await ipc.worldsRestore(world, backup.id);
              return r.restored;
            });
          }}
          onNo={() => {
            setAsking(false);
          }}
        />
      ) : (
        <div className={styles.ways}>
          {canTurnOff && (
            <span className={styles.way}>
              <Button
                size="small"
                variant="primary"
                aria-disabled={pending}
                onClick={() => {
                  const name = rescue.mod;
                  if (name === null) return;
                  run(async () => {
                    await ipc.worldsServerMod(world, name, false);
                    return r.disabled({ mod: isolate(name) });
                  });
                }}
              >
                {r.disable({ mod: mod ?? '' })}
              </Button>
            </span>
          )}
          {backup !== null && (
            <span className={styles.way}>
              <Button
                size="small"
                aria-disabled={pending}
                onClick={() => {
                  if (!working) setAsking(true);
                }}
              >
                {r.restore({ time: clock(backup.at) })}
              </Button>
            </span>
          )}
          <span className={styles.way}>
            <Button
              size="small"
              variant={canTurnOff || backup !== null ? 'ghost' : 'primary'}
              onClick={report}
            >
              {r.report}
            </Button>
          </span>
        </div>
      )}
      {reporting && (
        <ReportDialog
          subject={{ type: 'world', worldId: world }}
          onClose={() => {
            setReporting(false);
          }}
          onSent={() => {
            setDone(r.sent);
          }}
        />
      )}
    </>
  );
}
