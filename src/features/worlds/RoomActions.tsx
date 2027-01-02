import { useId, useRef, useState, type Ref } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { useFocusBack } from '../../components/useFocusBack';
import forms from '../../components/forms.module.css';
import type { LocalWorld, WorldsRoom, WorldsState } from '../../lib/contracts';
import { formatBytes, gameVersionName } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { appStore } from '../../lib/store';
import { strings } from '../../lib/strings';
import { LeaveOwnWorld, ShortOfMemory, type OwnWorld } from './WorldDialogs';
import { canJoin } from './useWorlds';
import { useRoomActions, type RoomActionsApi, type RoomTarget } from './useRoomActions';
import styles from './Worlds.module.css';

const t = strings.worlds;

/** The installation whose game plays in this room now. */
function playingIn(room: string): string | null {
  const state = appStore.getState();
  if (state.status !== 'ready') return null;
  const { currentRun, instances } = state.snapshot;
  const id = currentRun?.kind === 'game' ? currentRun.instanceId : null;
  return instances.some((i) => i.id === id && i.worldRoom === room) ? id : null;
}

/** Another game that runs or starts now: this one cannot start, nor its installation
 * install, beside it. The player's own installation chosen for this room (`mine`) is this
 * room's game, not another. */
function otherGame(room: string, mine: string | null): OwnWorld | null {
  const state = appStore.getState();
  if (state.status !== 'ready') return null;
  const { currentRun, activeOperation, instances } = state.snapshot;
  const id =
    currentRun?.kind === 'game'
      ? currentRun.instanceId
      : activeOperation?.kind === 'launch'
        ? activeOperation.instanceId
        : null;
  if (id === null || id === mine) return null;
  const instance = instances.find((i) => i.id === id);
  if (instance === undefined || instance.worldRoom === room) return null;
  return { kind: 'game', instanceId: instance.id, name: instance.displayName, guests: [] };
}

/** What can be pressed for a room while this computer neither hosts nor joins it. */
export function RoomStartButtons({
  actions,
  room,
  local,
  state,
  hosted = null,
  size,
  startRef,
  onPickGame,
  onHandoff,
}: {
  actions: RoomActionsApi;
  room: WorldsRoom;
  local: LocalWorld | null;
  state: WorldsState;
  /** The room this computer hosts, when it is another one. */
  hosted?: WorldsRoom | null;
  size?: 'small' | 'normal';
  /** Open for friends or Join: the focus goes there once the EULA is accepted. */
  startRef?: Ref<HTMLButtonElement> | undefined;
  /** The installations, to play in a single-player world and call friends there. */
  onPickGame?: (() => void) | undefined;
  /** Give the world to a friend; absent when nobody can take it. */
  onHandoff?: (() => void) | undefined;
}) {
  // Join was pressed beside the player's own open world: what closes first is asked.
  const [leavingOwn, setLeavingOwn] = useState<{ own: OwnWorld; join: () => void } | null>(null);
  const solo = state.solo ?? null;
  const own = solo?.open ?? null;
  const joinBy = (join: () => void) => () => {
    if (actions.busy) return;
    if (solo !== null && own !== null) {
      setLeavingOwn({
        own: {
          kind: 'single',
          instanceId: solo.instanceId,
          name: solo.world?.folder === own.folder ? solo.world.name : own.folder,
          guests: own.players,
        },
        join,
      });
      return;
    }
    const { hosting } = state;
    if (hosting !== null) {
      const modded = room.customMods === true || (room.pack ?? room.lastPack ?? null) !== null;
      const stays = hosting.beside?.[modded ? 'modded' : 'plain'] !== false;
      const instanceId = playingIn(hosting.room);
      if (!stays || instanceId !== null) {
        setLeavingOwn({
          own: {
            kind: stays ? 'stays' : 'closes',
            instanceId,
            name: hosted?.name ?? local?.name ?? '',
            guests:
              hosting.ended === null
                ? hosting.players.filter((nick) => nick !== hosted?.ownerNick)
                : [],
          },
          join,
        });
        return;
      }
    }
    join();
  };
  const inRoom = state.preparing !== null || state.hosting !== null || state.guest !== null;
  const owner = room.role === 'owner';
  const pending = actions.busy || undefined;
  // In a row the buttons stay quiet: the room being played has the one accent.
  const variant = size === 'small' ? 'secondary' : 'primary';
  const sized = size ?? 'normal';
  return (
    <>
      {!onPhone() && owner && local !== null && !local.eulaAccepted && (
        <>
          <Button
            variant={variant}
            size={sized}
            aria-disabled={pending}
            onClick={actions.acceptEula}
          >
            {t.acceptEula}
          </Button>
          <Button
            size={sized}
            onClick={() => {
              void ipc.openExternal('minecraft_eula').catch(() => undefined);
            }}
          >
            {t.readEula}
          </Button>
        </>
      )}
      {!onPhone() && owner && local?.eulaAccepted === true && !inRoom && (
        <Button
          ref={startRef ?? null}
          variant={variant}
          size={sized}
          disabled={state.maintenance}
          aria-disabled={pending}
          onClick={actions.host}
        >
          {t.host}
        </Button>
      )}
      {!owner && room.hosting && canJoin(state) && (
        <Button
          ref={startRef ?? null}
          variant={variant}
          size={sized}
          disabled={state.maintenance}
          aria-disabled={pending}
          onClick={joinBy(actions.join)}
        >
          {t.join}
        </Button>
      )}
      {leavingOwn !== null && (
        <LeaveOwnWorld
          own={leavingOwn.own}
          room={room.name}
          open={own !== null}
          onLeft={() => {
            setLeavingOwn(null);
            leavingOwn.join();
          }}
          onClose={() => {
            setLeavingOwn(null);
          }}
        />
      )}
      {actions.short !== null && (
        <ShortOfMemory
          {...actions.short}
          onSingle={() => {
            actions.forgetShort();
            onPickGame?.();
          }}
          onHandoff={
            onHandoff === undefined
              ? null
              : () => {
                  actions.forgetShort();
                  onHandoff();
                }
          }
          onClose={actions.forgetShort}
        />
      )}
      {/* A world kept open asleep: Join wakes it, then joins once it opens. */}
      {!owner && !room.hosting && room.sleeping === true && canJoin(state) && (
        <>
          <Button
            ref={startRef ?? null}
            variant={variant}
            size={sized}
            disabled={state.maintenance}
            aria-disabled={pending}
            onClick={joinBy(actions.wakeJoin)}
          >
            {actions.waking ? t.waking : t.join}
          </Button>
          {actions.waking && (
            <Button size={sized} onClick={actions.cancelWake}>
              {t.cancelWake}
            </Button>
          )}
        </>
      )}
    </>
  );
}

/**
 * Play and the way out for the room this computer hosts or is a guest in: Close the
 * world, or Leave the world in every state of the connection, with Join again once
 * it is lost; Close once the hosted world has ended.
 */
export function RoomPlayButtons({
  actions,
  roomId,
  roomName,
  state,
  playRef,
  describedBy,
  size = 'normal',
  quiet = false,
}: {
  actions: RoomActionsApi;
  roomId: string;
  roomName: string;
  state: WorldsState;
  size?: 'small' | 'normal';
  /** Another room's Play is the main one. */
  quiet?: boolean;
  playRef?: Ref<HTMLButtonElement> | undefined;
  /** What Play plays, for assistive technology: the room's line. */
  describedBy?: string | undefined;
}) {
  const hosting = state.hosting?.room === roomId && state.hosting.ended === null;
  const ended =
    state.hosting?.room === roomId && state.hosting.ended !== null && !state.hosting.reopening;
  const guest = state.guest?.room === roomId ? state.guest : null;
  const lost = guest !== null && !guest.connected && !guest.reconnecting;
  // No Play while the world starts or closes, or the connection comes back: the
  // band takes the focus. It waits for the mods question and keeps the focus meanwhile;
  // the ways out wait only for each other.
  const phase = state.hosting?.phase;
  const playable = hosting ? phase === 'ready' : guest?.connected === true;
  const canPlay =
    playable &&
    (hosting ||
      (actions.consent === null && (!actions.customMods || actions.chosenInstance !== null)));
  const playPending = actions.busy || actions.leaving || !canPlay || undefined;
  const leaving = actions.leaving || undefined;
  const [other, setOther] = useState<OwnWorld | null>(null);
  const playButton = (
    <Button
      ref={playRef ?? null}
      variant={quiet ? 'secondary' : 'primary'}
      size={size}
      aria-disabled={playPending}
      aria-describedby={describedBy}
      onClick={() => {
        if (!canPlay || actions.busy || actions.leaving) return;
        // The question speaks of a friend's world: the player's own room has none.
        const running = hosting ? null : otherGame(roomId, actions.chosenInstance);
        if (running === null) actions.play();
        else setOther(running);
      }}
    >
      {size === 'normal' && <Icon name="play" size={18} />}
      {t.play}
    </Button>
  );
  return (
    <>
      {hosting && (
        <>
          {playable && playButton}
          {phase !== 'stopping' && (
            <Button size={size} aria-disabled={leaving} onClick={actions.stopHosting}>
              {t.stopHosting}
            </Button>
          )}
        </>
      )}
      {ended && (
        <Button size={size} aria-disabled={leaving} onClick={actions.stopHosting}>
          {t.close}
        </Button>
      )}
      {guest !== null && playable && playButton}
      {lost && (
        <Button variant="primary" size={size} aria-disabled={leaving} onClick={actions.joinAgain}>
          {t.guest.again}
        </Button>
      )}
      {guest !== null && (
        <Button size={size} aria-disabled={leaving} onClick={actions.disconnect}>
          {onPhone() ? t.disconnectShort : t.disconnect}
        </Button>
      )}
      {actions.pin}
      {other !== null && (
        <LeaveOwnWorld
          own={other}
          room={roomName}
          open={false}
          onLeft={() => {
            setOther(null);
            // The world may have gone meanwhile: nothing to play in then.
            if (canPlay && !actions.busy && !actions.leaving) actions.play();
          }}
          onClose={() => {
            setOther(null);
          }}
        />
      )}
    </>
  );
}

/** The mods question before a guest plays, and what the last press is doing or did. */
export function RoomMessages({
  actions,
  acceptRef,
}: {
  actions: RoomActionsApi;
  /** Install the mods: it takes the focus from Play when the question comes. */
  acceptRef?: Ref<HTMLButtonElement> | undefined;
}) {
  const { consent, note, error, customMods, roomMinecraft, matchingInstances, chosenInstance } =
    actions;
  const pending = actions.busy || undefined;
  const titleId = useId();
  const newId = useId();
  const version = roomMinecraft === null ? '' : gameVersionName(roomMinecraft);
  return (
    <>
      {customMods && (
        <Notice tone="info">
          <strong>{t.customMods.title}</strong>
          {matchingInstances.length > 0 ? (
            <>
              <p>{t.customMods.hint({ version })}</p>
              <Field label={t.customMods.pick}>
                {(props) => (
                  <select
                    {...props}
                    className={forms.select}
                    value={chosenInstance ?? ''}
                    onChange={(e) => {
                      actions.setChosenInstance(e.target.value);
                    }}
                  >
                    {matchingInstances.map((inst) => (
                      <option key={inst.id} value={inst.id}>
                        {inst.displayName}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
            </>
          ) : (
            <p>{t.customMods.none({ version })}</p>
          )}
        </Notice>
      )}
      {consent !== null && (
        <Notice tone="warning">
          <strong id={titleId}>{t.consent.title({ mods: consent.mods })}</strong>
          <p id={newId}>
            {t.consent.new({ count: consent.newMods, size: formatBytes(consent.bytes) })}{' '}
            {consent.names.join(', ')}
            {consent.newMods > consent.names.length &&
              ` ${t.consent.more({ count: consent.newMods - consent.names.length })}`}
          </p>
          <p>{t.consent.warning}</p>
          <div className={styles.actions}>
            <Button
              ref={acceptRef ?? null}
              variant="primary"
              size="small"
              aria-disabled={pending}
              aria-describedby={`${titleId} ${newId}`}
              onClick={() => {
                actions.accept(consent.sha256);
              }}
            >
              {t.consent.accept}
            </Button>
            <Button size="small" aria-disabled={pending} onClick={actions.decline}>
              {t.consent.decline}
            </Button>
          </div>
        </Notice>
      )}
      {note !== null && <Notice tone="info">{note}</Notice>}
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </>
  );
}

/** A room page's actions: start it, and what the room's state says about this computer. */
export function RoomActions({
  room,
  local,
  state,
  onLocal,
}: Omit<RoomTarget, 'roomId'> & {
  room: WorldsRoom;
}) {
  const actions = useRoomActions({ roomId: room.id, room, local, onLocal });
  const start = useRef<HTMLButtonElement>(null);
  // Accept the EULA goes with its answer: Open for friends takes the focus.
  useFocusBack(local?.eulaAccepted, start);
  const owner = room.role === 'owner';
  return (
    <div className={styles.actions}>
      <RoomStartButtons
        actions={actions}
        room={room}
        local={local}
        state={state}
        startRef={start}
      />
      {owner && local === null && <span className={styles.muted}>{t.keptElsewhere}</span>}
      {!onPhone() && owner && local !== null && !local.eulaAccepted && (
        <span className={styles.muted}>{t.eulaNeeded}</span>
      )}
      <RoomMessages actions={actions} />
    </div>
  );
}
