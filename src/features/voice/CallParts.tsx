import { ErrorLine } from '../../components/ErrorLine';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import a11y from '../../components/a11y.module.css';
import type {
  CallView,
  ChatMessage,
  ChatRoom,
  FriendPerson,
  RoomMember,
  VoiceProblem,
  VoiceState,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { PlayerHead, RoomAvatar } from '../friends/People';
import { callLineText, voiceProblemText } from './callText';
import { playChime } from '../friends/sound';
import { presenceText, roomTitle } from '../friends/useFriends';
import { clock, friendVolume, joinCall, leaveCall, setFriendVolume, useNow } from './useVoice';
import styles from './Voice.module.css';

const t = strings.voice;

/** A call as a quiet line in the chat's history. */
export function CallLine({
  message,
  me,
  time,
}: {
  message: ChatMessage;
  me: string | undefined;
  time: ReactNode;
}) {
  const text = callLineText(message, me);
  return (
    <li className={styles.line} data-missed={message.body === 'missed' || undefined}>
      <Icon name="phone" size={14} />
      <span>{text ?? t.call}</span>
      <span>· {time}</span>
    </li>
  );
}

/** The phone in a chat's header (a chat of two); what goes wrong shows in the chat. */
export function CallButton({ room, friend }: { room: string; friend: FriendPerson }) {
  const [busy, setBusy] = useState(false);
  const label = friend.online ? t.call : t.callOffline({ nick: friend.nick });
  return (
    <button
      type="button"
      className={styles.round}
      aria-label={label}
      title={label}
      data-call
      aria-disabled={!friend.online || busy || undefined}
      onClick={() => {
        if (!friend.online || busy) return;
        setBusy(true);
        void joinCall(room).then(() => {
          setBusy(false);
        });
      }}
    >
      <Icon name="phone" size={18} />
    </button>
  );
}

/** «Join voice» in a group's header: starts the group's voice or takes a seat in it. */
export function JoinVoice({ room, call }: { room: string; call: CallView | undefined }) {
  const [busy, setBusy] = useState(false);
  const full = call !== undefined && call.seats.length >= call.seatsMax;
  return (
    <Button
      size="small"
      disabled={full}
      aria-disabled={busy || undefined}
      title={full ? t.full({ count: call.seats.length, max: call.seatsMax }) : undefined}
      onClick={() => {
        if (full || busy) return;
        setBusy(true);
        void joinCall(room).then(() => {
          setBusy(false);
        });
      }}
    >
      <Icon name="headphones" size={16} />
      {t.join}
    </Button>
  );
}

/** The members of a room sitting in its call, in seat order. */
function seatedMembers(call: CallView, members: readonly RoomMember[]): RoomMember[] {
  return call.seats.flatMap((seat) => members.filter((m) => m.id === seat.id).slice(0, 1));
}

/** Who sits in a group's voice, under the header before the player joins. */
export function VoiceRoster({
  call,
  members,
  heads,
}: {
  call: CallView;
  members: readonly RoomMember[];
  heads: ReadonlyMap<string, string>;
}) {
  const people = seatedMembers(call, members);
  const full = call.seats.length >= call.seatsMax;
  return (
    <div className={styles.roster}>
      <Icon name="headphones" size={16} />
      <span className={styles.rosterHeads}>
        {people.map((person) => (
          <PlayerHead key={person.id} nick={person.nick} heads={heads} size={20} />
        ))}
      </span>
      <span className={styles.quiet} dir="auto">
        {full
          ? t.full({ count: call.seats.length, max: call.seatsMax })
          : t.inVoiceList({ nicks: people.map((p) => p.nick).join(', ') })}
      </span>
    </div>
  );
}

/** The badge on a group's row in the chats list while its voice goes. */
export function InVoice({ count }: { count: number }) {
  return (
    <span className={styles.badge}>
      <Icon name="headphones" size={12} />
      {t.inVoice({ count })}
    </span>
  );
}

/** Microphone, sound and End (Leave in a group), the same in the strip and on the rail. */
function Controls({
  room,
  state,
  rail,
  group,
  onProblem,
}: {
  room: string;
  state: VoiceState;
  rail: boolean;
  group: boolean;
  onProblem: (problem: VoiceProblem | null) => void;
}) {
  const end = group ? t.leaveVoice : t.endCall;
  const round = rail ? styles.railRound : styles.round;
  const mic = state.muted ? t.micOn : t.micOff;
  const sound = state.deafened ? t.soundOn : t.soundOff;
  return (
    <div className={rail ? styles.railControls : styles.controls}>
      <button
        type="button"
        className={round}
        aria-pressed={state.muted}
        data-off={state.muted || undefined}
        aria-label={mic}
        title={mic}
        onClick={() => void ipc.voiceSet({ muted: !state.muted }).catch(() => undefined)}
      >
        <Icon name={state.muted ? 'micOff' : 'mic'} size={18} />
      </button>
      <button
        type="button"
        className={round}
        aria-pressed={state.deafened}
        data-off={state.deafened || undefined}
        aria-label={sound}
        title={sound}
        onClick={() => void ipc.voiceSet({ deafened: !state.deafened }).catch(() => undefined)}
      >
        <Icon name={state.deafened ? 'headphonesOff' : 'headphones'} size={18} />
      </button>
      <button
        type="button"
        className={rail ? styles.railEnd : styles.end}
        aria-label={rail ? end : undefined}
        title={rail ? end : undefined}
        onClick={() => void leaveCall(room).then(onProblem)}
      >
        <Icon name="hangup" size={18} />
        {!rail && (group ? t.leave : t.end)}
      </button>
    </div>
  );
}

/** "4:12 · direct", "Calling…" or "connecting". */
function callFacts(call: CallView, state: VoiceState, other: string | undefined, now: number) {
  if (call.talkingSince === null) return null;
  const path = other === undefined ? undefined : state.paths[other];
  const how = path === 'direct' ? t.direct : path === 'relay' ? t.relay : t.connecting;
  return `${clock(now - call.talkingSince)} · ${how}`;
}

/** "4:12 · 3 of 5" or "Waiting for the others…" for a group's voice. */
function groupFacts(call: CallView, now: number) {
  if (call.talkingSince === null) return t.waiting;
  return `${clock(now - call.talkingSince)} · ${t.seats({ count: call.seats.length, max: call.seatsMax })}`;
}

/** A friend's volume in this call, and muting them for oneself. */
function VolumePopover({ id, nick, onClose }: { id: string; nick: string; onClose: () => void }) {
  const [volume, setVolume] = useState(() => friendVolume(id));
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    box.current?.querySelector('input')?.focus();
  }, []);
  const set = (value: number) => {
    setVolume(value);
    void setFriendVolume(id, value);
  };
  return (
    <div
      ref={box}
      className={styles.popover}
      role="dialog"
      aria-label={t.volumeOf({ nick })}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          event.stopPropagation();
          onClose();
        }
      }}
    >
      <bdi className={styles.popTitle}>{nick}</bdi>
      <label className={styles.slider}>
        <Icon name="volume" size={16} />
        <input
          type="range"
          min={0}
          max={200}
          step={5}
          value={volume}
          aria-label={t.volume}
          aria-valuetext={t.percent({ value: volume })}
          onChange={(event) => {
            set(Number(event.target.value));
          }}
        />
        <span className={styles.value}>{t.percent({ value: volume })}</span>
      </label>
      <Button
        size="small"
        onClick={() => {
          set(volume === 0 ? 100 : 0);
        }}
      >
        <Icon name={volume === 0 ? 'volume' : 'micOff'} size={16} />
        {volume === 0 ? t.unsilence : t.silence}
      </Button>
    </div>
  );
}

/** One face in the strip; the friend's opens their volume. */
function Face({
  member,
  me,
  state,
  heads,
  caption = false,
}: {
  member: RoomMember;
  me: boolean;
  state: VoiceState;
  heads: ReadonlyMap<string, string>;
  /** The nick under the face (a group's strip). */
  caption?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const speaking = me ? state.speaking : state.speakers.includes(member.id);
  const micOff = me ? state.muted : state.mutedPeers.includes(member.id);
  const head = <PlayerHead nick={member.nick} heads={heads} size={32} />;
  return (
    <span className={styles.person}>
      <span className={styles.faceBox}>
        {me ? (
          <span className={styles.face} data-speaking={speaking || undefined}>
            {head}
          </span>
        ) : (
          <button
            ref={button}
            type="button"
            className={styles.face}
            data-speaking={speaking || undefined}
            aria-label={t.volumeOf({ nick: member.nick })}
            aria-expanded={open}
            onClick={() => {
              setOpen(!open);
            }}
          >
            {head}
          </button>
        )}
        {micOff && (
          <span className={styles.faceMark} title={t.friendMicOff}>
            <Icon name="micOff" size={12} />
            <span className={a11y.visuallyHidden}>{t.friendMicOff}</span>
          </span>
        )}
      </span>
      {caption && <bdi className={styles.personNick}>{me ? t.you : member.nick}</bdi>}
      {open && (
        <VolumePopover
          id={member.id}
          nick={member.nick}
          onClose={() => {
            setOpen(false);
            button.current?.focus();
          }}
        />
      )}
    </span>
  );
}

/**
 * The strip over a chat of two while its call goes, or while it rings for the player:
 * the faces (who speaks is outlined), time and how the sound goes, and the controls.
 */
export function CallStrip({
  call,
  state,
  me,
  other,
  heads,
}: {
  call: CallView;
  state: VoiceState;
  me: RoomMember;
  other: RoomMember;
  heads: ReadonlyMap<string, string>;
}) {
  const inCall = state.room === call.room;
  const now = useNow(inCall && call.talkingSince !== null);
  const [problem, setProblem] = useState<VoiceProblem | null>(null);
  const [busy, setBusy] = useState(false);
  const shown = problem ?? (inCall ? state.problem : null);
  const facts = inCall ? callFacts(call, state, other.id, now) : null;
  const title = !inCall
    ? t.incoming({ nick: other.nick })
    : call.talkingSince === null
      ? t.calling
      : t.inCall;
  return (
    <div className={styles.strip} role="region" aria-label={t.callWith({ nick: other.nick })}>
      <div className={styles.people}>
        <Face member={me} me state={state} heads={heads} />
        <Face member={other} me={false} state={state} heads={heads} />
      </div>
      <div className={styles.text}>
        <span className={styles.title}>{title}</span>
        {facts !== null && <span className={styles.quiet}>{facts}</span>}
      </div>
      {inCall ? (
        <Controls
          room={call.room}
          state={state}
          rail={false}
          group={false}
          onProblem={setProblem}
        />
      ) : (
        <div className={styles.actions}>
          <Button
            size="small"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void leaveCall(call.room).then((p) => {
                setBusy(false);
                setProblem(p);
              });
            }}
          >
            <Icon name="hangup" size={16} />
            {t.decline}
          </Button>
          <Button
            size="small"
            variant="primary"
            disabled={busy}
            onClick={() => {
              setBusy(true);
              void joinCall(call.room).then((p) => {
                setBusy(false);
                setProblem(p);
              });
            }}
          >
            <Icon name="phone" size={16} />
            {t.accept}
          </Button>
        </div>
      )}
      {shown !== null && (
        <ErrorLine className={styles.problem}>{voiceProblemText(shown)}</ErrorLine>
      )}
    </div>
  );
}

/** The strip over a group's chat while the player sits in its voice: everyone seated
 * with their nick (who speaks is outlined), time and seats, and the controls. */
export function GroupStrip({
  call,
  state,
  me,
  room,
  heads,
}: {
  call: CallView;
  state: VoiceState;
  me: RoomMember;
  room: ChatRoom;
  heads: ReadonlyMap<string, string>;
}) {
  const now = useNow(call.talkingSince !== null);
  const [problem, setProblem] = useState<VoiceProblem | null>(null);
  const shown = problem ?? state.problem;
  return (
    <div
      className={styles.strip}
      role="region"
      aria-label={t.voiceIn({ name: roomTitle(room, me) })}
    >
      <div className={styles.people}>
        {seatedMembers(call, room.members).map((member) => (
          <Face
            key={member.id}
            member={member}
            me={member.id === me.id}
            state={state}
            heads={heads}
            caption
          />
        ))}
      </div>
      <div className={styles.text}>
        <span className={styles.title}>{t.groupVoice}</span>
        <span className={styles.quiet}>{groupFacts(call, now)}</span>
      </div>
      <Controls room={call.room} state={state} rail={false} group onProblem={setProblem} />
      {shown !== null && (
        <ErrorLine className={styles.problem}>{voiceProblemText(shown)}</ErrorLine>
      )}
    </div>
  );
}

/** How often a call coming in rings while the launcher is in front, ms. */
const RING_EVERY = 2500;

/** A call coming in, over any screen above the launch bar. */
export function IncomingCall({
  call,
  caller,
  heads,
  ring,
}: {
  call: CallView;
  caller: FriendPerson;
  heads: ReadonlyMap<string, string>;
  /** Ring with the chat's sound. */
  ring: boolean;
}) {
  const [problem, setProblem] = useState<VoiceProblem | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!ring) return;
    const sound = () => {
      if (document.hasFocus()) playChime();
    };
    sound();
    const timer = window.setInterval(sound, RING_EVERY);
    return () => {
      window.clearInterval(timer);
    };
  }, [ring]);
  const act = (work: Promise<VoiceProblem | null>) => {
    setBusy(true);
    void work.then((p) => {
      setBusy(false);
      setProblem(p);
    });
  };
  const title = t.incoming({ nick: caller.nick });
  return (
    <section className={styles.incoming} aria-label={title}>
      <div className={styles.incomingTop}>
        <span className={styles.ring}>
          <PlayerHead nick={caller.nick} heads={heads} size={44} />
        </span>
        <div className={styles.text}>
          <span className={styles.title} role="status">
            {title}
          </span>
          <span className={styles.quiet} dir="auto">
            {presenceText(caller)}
          </span>
        </div>
      </div>
      {problem !== null && (
        <ErrorLine className={styles.problem}>{voiceProblemText(problem)}</ErrorLine>
      )}
      <div className={styles.actions}>
        <Button
          size="small"
          disabled={busy}
          onClick={() => {
            act(leaveCall(call.room));
          }}
        >
          <Icon name="hangup" size={16} />
          {t.decline}
        </Button>
        <Button
          size="small"
          variant="primary"
          disabled={busy}
          onClick={() => {
            act(joinCall(call.room));
          }}
        >
          <Icon name="phone" size={16} />
          {t.accept}
        </Button>
      </div>
    </section>
  );
}

/** The call on the rail, on every screen: the friend (or the group), time, the controls. */
export function RailCall({
  call,
  state,
  room,
  me,
  other,
  heads,
  onOpen,
}: {
  call: CallView;
  state: VoiceState;
  room: ChatRoom;
  me: RoomMember | null;
  /** The friend, in a chat of two. */
  other: RoomMember | undefined;
  heads: ReadonlyMap<string, string>;
  /** Opens the call's chat. */
  onOpen: () => void;
}) {
  const now = useNow(call.talkingSince !== null);
  const [problem, setProblem] = useState<VoiceProblem | null>(null);
  const shown = problem ?? state.problem;
  const group = other === undefined;
  const name = other?.nick ?? roomTitle(room, me);
  const facts = group
    ? groupFacts(call, now)
    : (callFacts(call, state, other.id, now) ?? t.calling);
  const speaking = group ? state.speakers.length > 0 : state.speakers.includes(other.id);
  return (
    <div
      className={styles.rail}
      role="region"
      aria-label={group ? t.voiceIn({ name }) : t.callWith({ nick: name })}
    >
      <button
        type="button"
        className={styles.railTop}
        title={shown === null ? name : voiceProblemText(shown)}
        onClick={onOpen}
      >
        <span className={styles.railFace} data-speaking={speaking || undefined}>
          {group ? (
            <RoomAvatar room={room} me={me} heads={heads} size={28} />
          ) : (
            <PlayerHead nick={name} heads={heads} size={28} />
          )}
        </span>
        <span className={styles.railText}>
          <bdi className={styles.railNick}>{name}</bdi>
          <span className={styles.railMuted}>{facts}</span>
        </span>
      </button>
      {shown !== null && (
        <span className={a11y.visuallyHidden} role="alert">
          {voiceProblemText(shown)}
        </span>
      )}
      <Controls room={call.room} state={state} rail group={group} onProblem={setProblem} />
    </div>
  );
}
