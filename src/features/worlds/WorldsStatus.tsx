import { useEffect, useId, useRef, useState, type ReactNode, type RefObject } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Notice } from '../../components/Notice';
import { useFocusBack } from '../../components/useFocusBack';
import type { WorldsHealth, WorldsRescue, WorldsRoom, WorldsState } from '../../lib/contracts';
import { focusLost } from '../../lib/focus';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import { RoomMessages, RoomPlayButtons } from './RoomActions';
import type { RoomActionsApi } from './useRoomActions';
import { BandPicture, BandRow, StateBand } from './StateBand';
import { ReportDialog } from '../reports/ReportDialog';
import { failedText, roomsHere, worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

const t = strings.worlds;

/** What the hosted world is now, by its name when the list has it. */
function hostingTitle(hosting: NonNullable<WorldsState['hosting']>, name: string | null): string {
  const h = t.hosting;
  const say = (named: (values: { room: string }) => string, unknown: string) =>
    name === null ? unknown : named({ room: name });
  // A lapsed lease is opened again with the world still running.
  if (hosting.reopening) return say(h.titleReopening, h.titleUnknownReopening);
  if (hosting.ended !== null || hosting.phase === 'exited')
    return say(h.titleClosed, h.titleUnknownClosed);
  if (hosting.phase === 'starting') return say(h.titleStarting, h.titleUnknownStarting);
  if (hosting.phase === 'stopping') return say(h.titleStopping, h.titleUnknownStopping);
  if (hosting.phase === 'restarting') return say(h.titleRestarting, h.titleUnknownRestarting);
  return say(h.title, h.titleUnknown);
}

interface Props {
  state: WorldsState;
  rooms: WorldsRoom[];
  /** What was pressed for the rooms this computer is in (the view keeps it, so it goes
   * on between the list and a room's page). */
  actions: { own: RoomActionsApi; visit: RoomActionsApi };
  /** The band, to take the focus when the button that had it went with a state. */
  bandRef: RefObject<HTMLElement | null>;
  /** The room whose page this is on: its Play and the way out are in the page's head. */
  head?: string | null;
  /** Play, wherever it is: the focus goes there when a state takes what had it. */
  playRef?: RefObject<HTMLButtonElement | null> | undefined;
}

/**
 * Getting ready, hosting or being a guest: what this computer does now, as one quiet card
 * over the rooms, with Play and the way out of each room. The player's own open
 * world and a friend's have a row each.
 */
export function WorldsStatus({ state, rooms, actions, bandRef, head = null, playRef }: Props) {
  const { preparing, hosting, guest, failed } = state;
  const { own: ownRoom, visit } = roomsHere(state);
  const both = hosting !== null && guest !== null;
  const titleId = useId();
  const own = useRef<HTMLButtonElement>(null);
  const play = playRef ?? own;
  const accept = useRef<HTMLButtonElement>(null);
  // Play asked the mods question: its first answer takes the focus Play had.
  const asked = actions.visit.consent;
  useEffect(() => {
    if (asked === null) return;
    if (document.activeElement === play.current || focusLost()) accept.current?.focus();
  }, [asked, play]);
  // A button that went with a state (Close the world, Not now) hands the focus on.
  useFocusBack(
    [
      ownRoom,
      visit,
      preparing?.stage,
      hosting?.phase,
      hosting?.ended,
      hosting?.reopening,
      guest?.connected,
      guest?.reconnecting,
      actions.visit.consent === null,
    ].join(':'),
    play,
    bandRef,
  );

  const failedNotice = failed !== null && preparing === null && (
    <Notice tone="danger">{failedText(failed)}</Notice>
  );
  if (ownRoom === null && visit === null) return failedNotice;

  const roomOf = (id: string | null | undefined) => rooms.find((r) => r.id === id) ?? null;
  const nameOf = (room: WorldsRoom | null) => (room === null ? null : isolate(room.name));
  const hostedRoom = roomOf(hosting?.room);
  const guestRoom = roomOf(guest?.room);
  // The friend's world is where this computer plays now: its Play is the main one.
  const buttonsOf = (id: string, which: RoomActionsApi, main: boolean) =>
    id === head ? undefined : (
      <RoomPlayButtons
        actions={which}
        roomId={id}
        roomName={roomOf(id)?.name ?? ''}
        state={state}
        playRef={main && head === null ? play : undefined}
        describedBy={main ? titleId : undefined}
        size="small"
        quiet={!main}
      />
    );

  return (
    <>
      <StateBand bandRef={bandRef} label={t.state.label}>
        {preparing !== null && (
          // The stage is read out when it changes; the bytes are not, at each step.
          <BandRow
            picture={<BandPicture room={roomOf(preparing.room)} />}
            title={t.stages[preparing.stage]}
            progress={
              preparing.totalBytes > 0
                ? { value: preparing.downloadedBytes, max: preparing.totalBytes }
                : { value: null }
            }
            facts={
              preparing.totalBytes > 0
                ? t.progress({
                    done: formatBytes(preparing.downloadedBytes),
                    total: formatBytes(preparing.totalBytes),
                  })
                : null
            }
            actions={
              preparing.stage === 'server' ? (
                <Button
                  size="small"
                  onClick={() => {
                    void ipc.worldsCancel().catch(() => undefined);
                  }}
                >
                  {t.cancel}
                </Button>
              ) : undefined
            }
          />
        )}
        {hosting !== null &&
          (hosting.ended !== null && !hosting.reopening ? (
            <Closed
              hosting={hosting}
              picture={<BandPicture room={hostedRoom} />}
              title={hostingTitle(hosting, nameOf(hostedRoom))}
              titleId={both ? undefined : titleId}
              onClose={hosting.room === head ? null : actions.own.stopHosting}
              closing={actions.own.leaving}
            />
          ) : (
            <Hosting
              hosting={hosting}
              picture={<BandPicture room={hostedRoom} />}
              title={hostingTitle(hosting, nameOf(hostedRoom))}
              titleId={both ? undefined : titleId}
              actions={buttonsOf(hosting.room, actions.own, !both)}
            />
          ))}
        {guest !== null && (
          <Guest
            guest={guest}
            name={nameOf(guestRoom)}
            single={guestRoom?.kind === 'single'}
            picture={<BandPicture room={guestRoom} />}
            titleId={titleId}
            actions={buttonsOf(guest.room, actions.visit, true)}
          />
        )}
        {(actions.own.note !== null || actions.own.error !== null) && (
          <div className={styles.bandWide}>
            <RoomMessages actions={actions.own} />
          </div>
        )}
        {(actions.visit.consent !== null ||
          actions.visit.note !== null ||
          actions.visit.error !== null ||
          (guest !== null && actions.visit.customMods)) && (
          <div className={styles.bandWide}>
            <RoomMessages actions={actions.visit} acceptRef={accept} />
          </div>
        )}
      </StateBand>
      {failedNotice}
    </>
  );
}

interface RowProps {
  picture: ReactNode;
  titleId: string | undefined;
  actions: ReactNode;
}

/** The world this computer keeps open, or is opening and closing. */
function Hosting({
  hosting,
  title,
  ...row
}: RowProps & { hosting: NonNullable<WorldsState['hosting']>; title: string }) {
  const h = t.hosting;
  const restart = hosting.restart ?? null;
  if (hosting.reopening)
    return <BandRow {...row} warn title={title} tip={h.reopening} hint={h.reopeningShort} />;
  switch (hosting.phase) {
    case 'starting':
      return <BandRow {...row} title={title} tip={h.hostPlays} progress={{ value: null }} />;
    case 'stopping':
      return <BandRow {...row} title={title} hint={h.closesNext} progress={{ value: null }} />;
    case 'restarting':
      return (
        <BandRow
          {...row}
          warn
          title={title}
          hint={[
            restart !== null && h.crashed({ why: restart.why, time: clock(restart.at) }),
            restart?.mod != null && h.restartMod({ mod: isolate(restart.mod) }),
            h.friendsReturn,
          ]
            .filter((line) => typeof line === 'string')
            .join(' ')}
          facts={
            restart === null ? null : h.restartCount({ count: restart.count, limit: restart.limit })
          }
        />
      );
    default: {
      const behind = hosting.health?.behind ?? 0;
      return (
        <BandRow
          {...row}
          warn={behind > 0}
          title={title}
          // How to play in it, and its last restart, open from "?".
          tip={
            <>
              <span>{h.hostPlays}</span>
              {restart !== null && (
                <>
                  <br />
                  <span>
                    {[
                      h.restarted({ why: restart.why, time: clock(restart.at) }),
                      restart.mod !== null && h.restartMod({ mod: isolate(restart.mod) }),
                      h.restartCount({ count: restart.count, limit: restart.limit }),
                    ]
                      .filter((line) => typeof line === 'string')
                      .join(' ')}
                  </span>
                </>
              )}
            </>
          }
          hint={
            <>
              <span>
                {h.players({ count: hosting.players.length, names: hosting.players.join(', ') })}
              </span>
              {behind > 0 && (
                <>
                  <br />
                  <span>{h.behind({ count: behind })}</span>
                </>
              )}
            </>
          }
          facts={healthFacts(hosting.health)}
        />
      );
    }
  }
}

/** A friend's world this computer is in, or lost. */
function Guest({
  guest,
  name,
  single,
  ...row
}: RowProps & {
  guest: NonNullable<WorldsState['guest']>;
  name: string | null;
  /** The host's own single-player game: it closes when they leave. */
  single: boolean;
}) {
  const g = t.guest;
  const inRoom = name === null ? g.titleUnknown : g.title({ room: name });
  if (guest.restarting === true)
    return <BandRow {...row} warn title={inRoom} hint={g.restarting} />;
  if (guest.connected) {
    const place = guest.path === 'relay' ? guest.relayPlace : null;
    return (
      <BandRow
        {...row}
        title={inRoom}
        tip={guest.path === 'relay' ? g.relayWhy : undefined}
        hint={g.connected}
        facts={
          guest.path === null
            ? null
            : place === null
              ? g.route[guest.path]
              : g.route.relayIn({ city: place.name })
        }
      />
    );
  }
  if (guest.reconnecting)
    return <BandRow {...row} title={inRoom} hint={g.reconnecting} progress={{ value: null }} />;
  const refused = guest.refused === null ? null : t.refusals[guest.refused];
  const why = refused ?? (single ? t.solo.hostLeft : null);
  if (name === null) return <BandRow {...row} warn title={inRoom} hint={why ?? g.lost} />;
  return (
    <BandRow
      {...row}
      warn
      title={refused === null ? g.titleLost({ room: name }) : g.titleRefused({ room: name })}
      hint={why ?? undefined}
    />
  );
}

/** How the server keeps up, for the owner: one quiet line of numbers. */
function healthFacts(health: WorldsHealth | null | undefined): string | null {
  if (!health) return null;
  const ms = new Intl.NumberFormat(numberLocale(), {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  return [
    health.tps !== null && health.tickUs !== null
      ? t.hosting.health({ tps: health.tps, ms: ms.format(health.tickUs / 1000) })
      : null,
    health.memoryMib !== null
      ? t.hosting.memory({
          used: formatBytes(health.memoryMib * 1024 * 1024),
          max: formatBytes(health.heapMib * 1024 * 1024),
        })
      : null,
  ]
    .filter((fact) => fact !== null)
    .join(' · ');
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

/** The hosted world closed: why, the cross that puts the card away and, after too many
 * crashes in an hour, what the owner can do about it. */
function Closed({
  hosting,
  picture,
  title,
  titleId,
  onClose,
  closing,
}: {
  hosting: NonNullable<WorldsState['hosting']>;
  picture: ReactNode;
  title: string;
  titleId: string | undefined;
  /** Null on the room's own page, whose head has the button. */
  onClose: (() => void) | null;
  closing: boolean;
}) {
  const r = t.hosting.rescue;
  const ended = hosting.ended ?? 'stopped';
  const rescue = ended === 'gave_up' ? (hosting.rescue ?? null) : null;
  const mod = rescue?.mod == null ? null : isolate(rescue.mod);
  // "Stopped with an error" says more than "stopped" does.
  const unclean =
    rescue === null &&
    hosting.clean === false &&
    (ended === 'server_exited' || ended === 'stopped');
  const words = [
    unclean ? null : rescue === null ? t.hosting.ended[ended] : r.title({ count: rescue.crashes }),
    mod !== null && r.mod({ mod }),
    mod !== null && rescue?.modServerOnly === false && r.modShared,
    rescue === null
      ? hosting.clean === false && t.hosting.unclean
      : hosting.clean === false
        ? r.lastMinutes
        : r.saved,
  ].filter((line) => typeof line === 'string');
  return (
    <>
      <BandRow
        picture={picture}
        warn={ended !== 'stopped' || unclean}
        title={title}
        titleId={titleId}
        tip={
          rescue === null ? undefined : (
            <>
              {rescue.mod !== null && rescue.modServerOnly && <p>{r.disableHint}</p>}
              {rescue.backup !== null && <p>{r.restoreHint}</p>}
              <p>{r.reportHint}</p>
            </>
          )
        }
        hint={words.join(' ')}
        onClose={onClose}
        closing={closing}
      />
      {rescue !== null && (
        <div className={styles.bandWide}>
          <Rescue world={hosting.world} rescue={rescue} />
        </div>
      )}
    </>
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
