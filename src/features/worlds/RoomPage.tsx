import { Loading } from '../../components/Loading';
import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import { MoreMenu, type MenuItem } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { FailedCard, RetryButton } from '../../components/LoadFailed';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Screen } from '../../components/Screen';
import { Tag } from '../../components/Tag';
import { useFocusBack } from '../../components/useFocusBack';
import forms from '../../components/forms.module.css';
import type {
  FriendPerson,
  InstanceSummary,
  LocalWorld,
  OperationResult,
  WorldsMember,
  WorldsNewInvite,
  WorldsRole,
  WorldsRoom,
  WorldsRoomPage,
  WorldsState,
} from '../../lib/contracts';
import { emailNotConfirmed, ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { ConfirmEmail } from '../accounts/ConfirmEmail';
import { PlayerHead, Presence } from '../friends/People';
import { showChat } from '../friends/showChat';
import { useAction } from '../friends/useAction';
import { useFriends } from '../friends/useFriends';
import { worldInviteBody } from '../friends/worldInvite';
import { isolate } from '../mods/helpers';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import { RoomMessages, RoomPlayButtons, RoomStartButtons } from './RoomActions';
import { ServerPackDialog } from '../serverPack/ServerPackDialog';
import { RoomTile } from './RoomIcon';
import { HandoffBanner, HandoffDialog } from './RoomHandoff';
import { RoomState } from './RoomState';
import { RoomManage } from './RoomManage';
import { WorldBackups } from './WorldBackups';
import { ConnectionCheck } from './ConnectionCheck';
import type { HostView } from './connectionFacts';
import { WorldMap } from './WorldMap';
import { type QuestCounts, RoomQuests } from './RoomQuests';
import { RoomPrepare } from './RoomPrepare';
import type { RoomInstall } from './roomInstall';
import { RoomWaiting } from './RoomWaiting';
import { RoomWhen } from './RoomWhen';
import { WorldsActivity } from './WorldsActivity';
import { useWorldsActivity } from './useWorldsActivity';
import { WorldMods } from './WorldMods';
import { WorldsStatus } from './WorldsStatus';
import { useRoomActions, type RoomActionsApi } from './useRoomActions';
import {
  ROOMS_EVERY_MS,
  betterHost,
  canJoin,
  guestPath,
  guestPing,
  roomOpen,
  roomsHere,
  worldsErrorText,
} from './useWorlds';
import styles from './Worlds.module.css';
import { gameVersionName } from '../../lib/format';
import { onPhone } from '../../lib/phone';

const t = strings.worlds;

/** How long an invite is valid, in hours: an hour to a week. The core checks 1–168. */
const HOURS = [1, 6, 24, 72, 168] as const;
const USES = [1, 3, 10] as const;

/** Who may moderate whom: only those of a lower role, never oneself. */
const RANK: Record<WorldsRole, number> = { owner: 3, manager: 2, member: 1 };

type Asking = { kind: 'remove' | 'ban' | 'unban'; member: WorldsMember } | { kind: 'leave' };

interface Props {
  room: string;
  /** The room as the list has it: its name and facts before the page comes. */
  listed: WorldsRoom | null;
  /** Every room of the account, for the band's name of the room this computer is in. */
  rooms: WorldsRoom[];
  /** The signed-in launcher account. */
  me: string | null;
  local: LocalWorld[];
  instances?: readonly InstanceSummary[] | undefined;
  /** What the room's installation installs now. */
  install?: RoomInstall | null | undefined;
  /** How that installation failed to install last. */
  failure?: OperationResult | null | undefined;
  state: WorldsState;
  /** What was pressed for the rooms this computer is in, kept by the view. */
  bandActions: { own: RoomActionsApi; visit: RoomActionsApi };
  bandRef: RefObject<HTMLElement | null>;
  headingRef: RefObject<HTMLHeadingElement | null>;
  onBack: () => void;
  onLocal: (world: LocalWorld) => void;
  /** The account left the room. */
  onLeft: () => void;
  /** The installations: a world that needs less memory is opened from a game. */
  onPickGame?: (() => void) | undefined;
  /** Opens with the choice of who takes the world. */
  handingOff?: boolean;
}

/**
 * One room as its own screen (concept A): a way back, its name with its facts and what
 * this computer can do with it, what this computer does now, then its members and
 * mods beside the invite and the backups.
 */
export function RoomPage({
  room,
  listed,
  rooms,
  me,
  local,
  instances,
  install = null,
  failure = null,
  state,
  bandActions,
  bandRef,
  headingRef,
  onBack,
  onLocal,
  onLeft,
  onPickGame,
  handingOff = false,
}: Props) {
  const [page, setPage] = useState<WorldsRoomPage | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [asking, setAsking] = useState<Asking | null>(null);
  const [checking, setChecking] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [handoffTarget, setHandoffTarget] = useState<string | null | undefined>(
    handingOff ? null : undefined,
  );
  const [answering, setAnswering] = useState(false);
  const [askError, setAskError] = useState<string | null>(null);
  const [questCounts, setQuestCounts] = useState<QuestCounts | null>(null);
  // The button that asked: the focus goes back to it when the question closes.
  const opener = useRef<HTMLElement | null>(null);
  const play = useRef<HTMLButtonElement>(null);
  const start = useRef<HTMLButtonElement>(null);
  const memberList = useRef<HTMLUListElement>(null);
  // A member removed or banned takes the row's buttons along: the list has the focus.
  useFocusBack(asking === null ? null : asking.kind, opener, memberList, headingRef);

  /** The page again; it settles once shown, whether or not it came. */
  const load = useCallback(() => {
    return ipc
      .worldsRoom(room)
      .then((next) => {
        setPage(next);
        setError(null);
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
      });
  }, [room]);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => {
      if (!document.hidden) void load();
    }, ROOMS_EVERY_MS);
    const onVisibility = () => {
      if (!document.hidden) void load();
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [load]);

  // Opening or closing the world here shows at once (skip initial mount already loaded above).
  const hostingHere = state.hosting?.room === room ? state.hosting.phase : null;
  const lastHosting = useRef(hostingHere);
  useEffect(() => {
    const prev = lastHosting.current;
    lastHosting.current = hostingHere;
    if (hostingHere !== null && hostingHere !== prev) void load();
  }, [hostingHere, load]);

  const found = page?.room ?? listed;
  const world = found === null ? null : (local.find((w) => w.id === found.world) ?? null);
  const actions = useRoomActions({
    roomId: room,
    room: found,
    local: world,
    instances,
    installing: install !== null,
    failure,
    onLocal,
  });
  // Accept the EULA goes with its answer: Open for friends takes the focus, or the title
  // while another room is played here.
  useFocusBack(world?.eulaAccepted, start, headingRef);
  const { own, visit } = roomsHere(state);
  const here = own === room || visit === room;
  // A member's page tells when the world is open from the room's feed: read once for
  // its parts. The owner's page reads its feed in its own panel.
  const member = found !== null && found.role !== 'owner';
  const feed = useWorldsActivity(found === null ? [] : [found], room, !member);

  const ask = (next: Asking, from: HTMLElement | null) => {
    opener.current = from;
    setAskError(null);
    setAsking(next);
  };

  const answer = (action: () => Promise<unknown>, after: () => void) => {
    if (answering) return;
    setAnswering(true);
    setAskError(null);
    action()
      .then(() => {
        setAsking(null);
        after();
      })
      .catch((e: unknown) => {
        setAskError(worldsErrorText(e));
      })
      .finally(() => {
        setAnswering(false);
      });
  };

  const back = (
    <button type="button" className={styles.back} onClick={onBack}>
      <Icon name="back" size={18} className={styles.mirror} />
      {t.back}
    </button>
  );

  if (found === null) {
    return (
      <Screen title={t.title} headingRef={headingRef} top={back} onBack={onBack}>
        {error !== null ? (
          <FailedCard
            title={t.openFailed}
            text={error}
            report={{ category: 'friends', subcategory: 'worlds_connect' }}
            actions={
              <RetryButton
                onRetry={() => {
                  void load();
                }}
              />
            }
          />
        ) : (
          <Loading label={t.loading} />
        )}
      </Screen>
    );
  }

  const owner = found.role === 'owner';
  const manages = owner || found.role === 'manager';
  const now = roomOpen(found, state);
  const backups = owner && world !== null;
  const aside = manages || backups || member;
  // Closed: a member downloads what the room plays ahead, and the answers show there.
  const prepare = member && !now.open && !here && found.customMods !== true;

  const check: MenuItem = {
    kind: 'item',
    key: 'check',
    label: t.check.menu,
    onSelect: () => {
      setChecking(true);
    },
  };
  // The owner cannot leave; the connection check is theirs too, from the hosting side.
  const menu = (
    <MoreMenu
      label={t.roomActions}
      ariaLabel={t.roomActions}
      icon={<Icon name="more" />}
      caret={false}
      current={false}
      buttonClassName={styles.moreButton}
      entries={
        owner
          ? world !== null && !onPhone()
            ? [
                check,
                {
                  kind: 'item',
                  key: 'server',
                  label: strings.serverPack.worldAction,
                  onSelect: () => {
                    setExporting(true);
                  },
                },
              ]
            : [check]
          : [
              check,
              { kind: 'separator', key: 'sep' },
              {
                kind: 'item',
                key: 'leave',
                label: t.leave,
                onSelect: () => {
                  // The menu gave the focus back to its button: the answer returns it there.
                  ask(
                    { kind: 'leave' },
                    document.activeElement instanceof HTMLElement ? document.activeElement : null,
                  );
                },
              },
            ]
      }
    />
  );
  // The owner's check: who is in the world this computer hosts, and how they reach it.
  const hostedHere = state.hosting?.room === room ? state.hosting : null;
  const hostView: HostView | null = !owner
    ? null
    : {
        open: hostedHere !== null && hostedHere.ended === null,
        guests:
          hostedHere === null || hostedHere.ended !== null
            ? []
            : hostedHere.players
                .filter((nick) => nick !== found.ownerNick)
                .map((nick) => ({
                  nick,
                  path: guestPath(state, room, nick),
                  ms: guestPing(state, room, nick),
                })),
      };

  const canHandOff =
    found.role === 'owner' && world !== null && found.kind !== 'single' && !onPhone();
  const buttons = here ? (
    <RoomPlayButtons
      actions={own === room ? bandActions.own : bandActions.visit}
      roomId={room}
      roomName={found.name}
      state={state}
      playRef={play}
    />
  ) : (
    <RoomStartButtons
      actions={actions}
      room={found}
      local={world}
      state={state}
      hosted={rooms.find((r) => r.id === state.hosting?.room) ?? null}
      startRef={start}
      onPickGame={onPickGame}
      onHandoff={
        canHandOff && found.members > 1
          ? () => {
              setHandoffTarget(null);
            }
          : undefined
      }
    />
  );

  const joins = canJoin(state) && (found.hosting || found.sleeping === true);
  // A member's card: on a phone it holds the way in, right under the room's name.
  const waiting =
    member && !here ? (
      <RoomWaiting
        room={found}
        members={page?.members ?? []}
        join={onPhone() && joins ? buttons : null}
        open={now}
        feed={feed}
      />
    ) : null;

  return (
    <Screen
      title={found.name}
      isolateTitle
      headingRef={headingRef}
      top={
        // A phone's head: the way back and ⋯ on one line, as an app bar.
        onPhone() ? (
          <div className={styles.phoneTop}>
            {back}
            {menu}
          </div>
        ) : (
          back
        )
      }
      onBack={onBack}
      back={<RoomTile room={found} />}
      aside={
        <>
          {(waiting === null || !onPhone()) && <RoomState now={now} max={found.maxPlayers} />}
          <Tag>{t.roles[found.role]}</Tag>
          {owner && (
            <Tag>{world === null ? t.keptElsewhere : onPhone() ? t.keptOnPhone : t.keptHere}</Tag>
          )}
        </>
      }
      actions={
        onPhone() ? undefined : (
          <>
            {buttons}
            {menu}
          </>
        )
      }
    >
      {onPhone() && (waiting ?? <div className={styles.phoneButtons}>{buttons}</div>)}
      <div className={styles.roomHint}>
        {found.description !== '' && (
          <p className={styles.description} dir="auto">
            {found.description}
          </p>
        )}
        <p className={styles.panelHint}>
          {t.roomMeta({
            owner: isolate(found.ownerNick),
            version: gameVersionName(found.minecraft),
            members: found.members,
          })}
        </p>
        {owner && onPhone() && !here && !found.hosting && (
          <p className={styles.panelHint}>{t.phoneRoom}</p>
        )}
        {owner && !onPhone() && world !== null && !world.eulaAccepted && (
          <p className={styles.panelHint}>{t.eulaNeeded}</p>
        )}
      </div>
      {exporting && world !== null && (
        <ServerPackDialog
          source={{ kind: 'world', id: world.id }}
          members={(page?.members ?? [])
            .filter((m) => m.state === 'active' && m.nick !== found.ownerNick)
            .map((m) => m.nick)}
          onClose={() => {
            setExporting(false);
          }}
        />
      )}
      {handoffTarget !== undefined && world !== null && (
        <HandoffDialog
          room={found}
          members={page?.members ?? []}
          initialTarget={handoffTarget}
          hosted={hostedHere !== null && hostedHere.ended === null}
          onClose={() => {
            setHandoffTarget(undefined);
          }}
          onStarted={() => {
            void load();
          }}
        />
      )}
      {checking && (
        <ConnectionCheck
          room={room}
          host={found.ownerNick}
          hosting={hostView}
          onClose={() => {
            setChecking(false);
          }}
        />
      )}
      {asking?.kind === 'leave' && (
        <div className={styles.headWide}>
          <Confirm
            label={found.name}
            text={t.leaveConfirm({ room: isolate(found.name) })}
            action={t.leave}
            cancel={t.cancel}
            pending={answering}
            onYes={() => {
              answer(() => ipc.worldsLeaveRoom(room), onLeft);
            }}
            onNo={() => {
              setAsking(null);
            }}
          />
          {askError !== null && <Notice tone="danger">{askError}</Notice>}
        </div>
      )}
      {!prepare && (actions.note !== null || actions.error !== null) && (
        <div className={styles.headWide}>
          <RoomMessages actions={actions} />
        </div>
      )}
      {!onPhone() && waiting}
      <HandoffBanner
        room={found}
        me={me}
        state={state}
        onChanged={() => {
          void load();
        }}
        onAccepted={(accepted) => {
          onLocal(accepted);
          void load();
        }}
      />
      <WorldsStatus
        state={state}
        rooms={rooms}
        actions={bandActions}
        bandRef={bandRef}
        head={here ? room : null}
        playRef={here ? play : undefined}
      />
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div
        className={[styles.roomColumns, aside && styles.roomColumnsTwo].filter(Boolean).join(' ')}
      >
        <div className={styles.column}>
          {prepare && <RoomPrepare room={found} actions={actions} install={install} />}
          <Members
            page={page}
            role={found.role}
            me={me}
            state={state}
            room={room}
            asking={asking}
            answering={answering}
            askError={askError}
            onAsk={ask}
            onNo={() => {
              setAsking(null);
            }}
            onAnswer={answer}
            onDone={load}
            listRef={memberList}
            quests={questCounts?.room === room ? questCounts : null}
            onHandoffTo={
              canHandOff
                ? (account) => {
                    setHandoffTarget(account);
                  }
                : undefined
            }
          />
          <RoomQuests
            room={found}
            members={page?.members ?? []}
            me={me}
            onCounts={setQuestCounts}
          />
          {owner && world?.loader != null && (
            <WorldMods room={found.id} world={world} state={state} />
          )}
          {owner && <WorldsActivity rooms={[found]} room={found.id} />}
        </div>
        {aside && (
          <div className={styles.column}>
            {member && <RoomWhen room={found} feed={feed} />}
            {member && <WorldsActivity rooms={[found]} room={found.id} events={feed.events} />}
            {manages && <Invite room={room} />}
            {manages && (
              <RoomManage
                room={found}
                world={owner ? world : null}
                state={state}
                members={page?.members ?? null}
                onChanged={() => {
                  void load();
                }}
                onLocal={onLocal}
                onDeleted={onLeft}
                onHandoff={
                  canHandOff
                    ? () => {
                        setHandoffTarget(null);
                      }
                    : undefined
                }
              />
            )}
            {owner && world !== null && (
              <WorldMap
                world={world}
                name={found.name}
                open={hostedHere !== null && hostedHere.ended === null}
              />
            )}
            {backups && <WorldBackups world={world} state={state} />}
          </div>
        )}
      </div>
    </Screen>
  );
}

/** The room's members: who they are to the room and to this player, and moderation
 * where the service allows it. */
function Members({
  page,
  role,
  me,
  state,
  room,
  asking,
  answering,
  askError,
  onAsk,
  onNo,
  onAnswer,
  onDone,
  listRef,
  quests,
  onHandoffTo,
}: {
  page: WorldsRoomPage | null;
  role: WorldsRole;
  me: string | null;
  state: WorldsState;
  room: string;
  asking: Asking | null;
  answering: boolean;
  askError: string | null;
  onAsk: (next: Asking, from: HTMLElement | null) => void;
  onNo: () => void;
  onAnswer: (action: () => Promise<unknown>, after: () => void) => void;
  /** The page again: the question closes once it shows what the answer did. */
  onDone: () => Promise<void>;
  listRef: RefObject<HTMLUListElement | null>;
  /** Each member's quest count, when the room shows its quests. */
  quests: QuestCounts | null;
  /** Opens host handoff pre-selected to the suggested member. */
  onHandoffTo?: ((account: string) => void) | undefined;
}) {
  const friends = useFriends();
  const members = page?.members ?? [];
  const heads = usePlayerHeads(members.map((m) => m.nick));
  const present = members.filter((m) => m.state === 'active');
  const former = members.filter((m) => m.state !== 'active');
  // Who is in the world: while this computer hosts it, its own live list, the host too,
  // and nobody once it closed (the service may not know yet); else the guests
  // worlds.lapi.sh knows in a session (the host's own game is not there).
  const hosting = state.hosting?.room === room ? state.hosting : null;
  const known = friends?.signedIn === true ? friends.friends : [];
  const action = useAction();
  const [told, setTold] = useState<string | null>(null);

  /** What this player can do with another member as a person: write to a friend, ask
   * anyone else to be friends, take a request they sent. Nothing with someone blocked. */
  const personal = (member: WorldsMember): MenuItem[] => {
    if (friends?.signedIn !== true || member.account === me) return [];
    const id = member.account;
    const nick = isolate(member.nick);
    const has = (people: { id: string }[]) => people.some((p) => p.id === id);
    if (has(friends.blocked) || has(friends.outgoing)) return [];
    const done = (result: 'sent' | 'friends' | null) => {
      if (result !== null)
        setTold(
          (result === 'friends' ? strings.friends.nowFriends : strings.friends.sent)({ nick }),
        );
    };
    if (has(friends.friends)) {
      return [
        {
          kind: 'item',
          key: 'message',
          label: strings.friends.message,
          onSelect: () => {
            setTold(null);
            void action
              .run(() => ipc.friendsOpenDirect(id))
              .then((chat) => {
                if (chat !== null) showChat(chat);
              });
          },
        },
      ];
    }
    if (has(friends.incoming)) {
      return [
        {
          kind: 'item',
          key: 'accept',
          label: t.memberAccept,
          onSelect: () => {
            setTold(null);
            void action
              .run(() => ipc.friendsAct('accept', id).then(() => 'friends' as const))
              .then(done);
          },
        },
      ];
    }
    return [
      {
        kind: 'item',
        key: 'add',
        label: t.memberAdd,
        onSelect: () => {
          setTold(null);
          void action.run(() => ipc.friendsRequest(member.nick)).then(done);
        },
      },
    ];
  };

  const row = (member: WorldsMember) => {
    const active = member.state === 'active';
    const here =
      active &&
      (hosting === null
        ? member.playing
        : hosting.ended === null && hosting.players.includes(member.nick));
    const path = here ? guestPath(state, room, member.nick) : null;
    const ping = path !== null ? guestPing(state, room, member.nick) : null;
    const friend: FriendPerson | undefined = known.find((f) => f.id === member.account);
    const lowerRole = member.account !== me && RANK[member.role] < RANK[role];
    const moderates = active && lowerRole;
    const canUnban = member.state === 'banned' && lowerRole;
    const question =
      asking !== null && asking.kind !== 'leave' && asking.member.account === member.account;
    const moderation: MenuItem[] = moderates
      ? (['remove', 'ban'] as const).map((kind) => ({
          kind: 'item',
          key: kind,
          label: kind === 'remove' ? t.remove : t.ban,
          danger: true,
          onSelect: () => {
            if (answering) return;
            // The menu gave the focus back to its button: the answer returns it there.
            onAsk(
              { kind, member },
              document.activeElement instanceof HTMLElement ? document.activeElement : null,
            );
          },
        }))
      : canUnban
        ? [
            {
              kind: 'item',
              key: 'unban',
              label: t.unban,
              onSelect: () => {
                if (answering) return;
                onAsk(
                  { kind: 'unban', member },
                  document.activeElement instanceof HTMLElement ? document.activeElement : null,
                );
              },
            },
          ]
        : [];
    const mine = personal(member);
    const entries: MenuItem[] =
      mine.length > 0 && moderation.length > 0
        ? [...mine, { kind: 'separator', key: 'sep' }, ...moderation]
        : [...mine, ...moderation];
    return (
      <li
        key={member.account}
        className={[
          styles.memberRow,
          !active && styles.memberGone,
          entries.length > 0 && styles.memberActive,
        ]
          .filter(Boolean)
          .join(' ')}
        onClick={(event) => {
          // A press anywhere on the row opens its menu, as its button does.
          if (entries.length === 0 || question) return;
          const target = event.target as HTMLElement;
          if (target.closest('button, a, input, [role="menu"], [role="alertdialog"]') !== null)
            return;
          event.currentTarget.querySelector<HTMLButtonElement>('[aria-haspopup="menu"]')?.click();
        }}
      >
        <span className={styles.memberHead}>
          <PlayerHead nick={member.nick} heads={heads} size={32} />
        </span>
        <div className={styles.memberText}>
          <div className={styles.rowLine}>
            <span className={styles.memberName} dir="auto">
              {member.nick}
            </span>
            <Tag>{t.roles[member.role]}</Tag>
            {here && <Tag tone="success">{t.inWorld}</Tag>}
            {!active && <Tag>{member.state === 'banned' ? t.memberBanned : t.memberGone}</Tag>}
          </div>
          {active && quests?.done.has(member.nick) === true && (
            <span className={styles.rowMeta}>
              {strings.quests.memberCount({
                done: quests.done.get(member.nick) ?? 0,
                total: quests.total,
              })}
            </span>
          )}
          {member.account === me ? (
            <span className={styles.rowMeta}>{t.you}</span>
          ) : path !== null ? (
            <span className={styles.rowMeta}>
              {ping === null
                ? t.memberPath[path]
                : t.memberPing({ path: t.memberPath[path], ms: ping })}
            </span>
          ) : (
            // In this world already says where the friend is.
            friend !== undefined && !here && <Presence person={friend} />
          )}
        </div>
        {entries.length > 0 && (
          <div className={styles.memberActions}>
            <MoreMenu
              label={t.memberMenu({ nick: member.nick })}
              ariaLabel={t.memberMenu({ nick: member.nick })}
              icon={<Icon name="more" size={18} />}
              caret={false}
              current={false}
              buttonClassName={styles.memberMore}
              entries={entries}
            />
          </div>
        )}
        {question && (
          <div className={styles.rowWide}>
            <Confirm
              label={member.nick}
              text={(asking.kind === 'remove'
                ? t.removeConfirm
                : asking.kind === 'ban'
                  ? t.banConfirm
                  : t.unbanConfirm)({
                nick: isolate(member.nick),
              })}
              action={asking.kind === 'remove' ? t.remove : asking.kind === 'ban' ? t.ban : t.unban}
              actionVariant={asking.kind === 'unban' ? 'primary' : 'danger'}
              cancel={t.cancel}
              pending={answering}
              onYes={() => {
                onAnswer(
                  () => ipc.worldsModerate(room, member.account, asking.kind).then(onDone),
                  () => undefined,
                );
              }}
              onNo={onNo}
            />
            {askError !== null && <Notice tone="danger">{askError}</Notice>}
          </div>
        )}
      </li>
    );
  };

  const better = betterHost(state, room);
  const betterMember =
    better === null
      ? null
      : (present.find((m) => m.nick === better.nick && m.role !== 'owner') ?? null);
  return (
    <Panel title={t.members} level={3} count={page === null ? undefined : present.length}>
      {better !== null && (
        <div className={styles.actionRow}>
          <p className={styles.muted}>
            {t.betterHost({ nick: isolate(better.nick), worst: better.worstMs, now: better.nowMs })}
          </p>
          {onHandoffTo !== undefined && betterMember !== null && (
            <Button
              size="small"
              onClick={() => {
                onHandoffTo(betterMember.account);
              }}
            >
              <Icon name="share" size={16} />
              {t.handoff.betterAction({ nick: isolate(better.nick) })}
            </Button>
          )}
        </div>
      )}
      {action.error !== null && <Notice tone="danger">{action.error}</Notice>}
      {told !== null && (
        <p className={styles.muted} role="status">
          {told}
        </p>
      )}
      {page === null ? (
        <Loading label={t.loading} />
      ) : (
        <ul ref={listRef} className={styles.memberList} aria-label={t.members} tabIndex={-1}>
          {present.map(row)}
          {former.map(row)}
        </ul>
      )}
    </Panel>
  );
}

/** A one-time code for a friend: how long and how many times, shown once, copied or
 * sent in a direct chat. */
function Invite({ room }: { room: string }) {
  const [hours, setHours] = useState<number>(24);
  const [uses, setUses] = useState<number>(1);
  const [invite, setInvite] = useState<WorldsNewInvite | null>(null);
  const [making, setMaking] = useState(false);
  const [sending, setSending] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const friends = useFriends();
  const [friend, setFriend] = useState('');
  const [sent, setSent] = useState<string | null>(null);
  /** The friends service refused a send: the account's email is not confirmed yet. */
  const [refusedEmail, setRefusedEmail] = useState(false);
  const unconfirmed = refusedEmail || friends?.problem === 'email_not_confirmed';
  const people = friends?.signedIn === true ? friends.friends : [];
  const chosen = people.some((p) => p.id === friend) ? friend : (people[0]?.id ?? '');

  const make = () => {
    // A code sent meanwhile would be said of the new one.
    if (making || sending) return;
    setMaking(true);
    setError(null);
    setCopied(false);
    setSent(null);
    ipc
      .worldsInvite(room, hours, uses)
      .then(setInvite)
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
      })
      .finally(() => {
        setMaking(false);
      });
  };

  const send = (code: string) => {
    const person = people.find((p) => p.id === chosen);
    if (person === undefined || sending) return;
    setSending(true);
    setError(null);
    setSent(null);
    ipc
      .friendsOpenDirect(person.id)
      .then((chat) => ipc.friendsSend(chat, worldInviteBody(code)))
      .then(() => {
        setSent(person.nick);
      })
      .catch((e: unknown) => {
        if (emailNotConfirmed(e)) setRefusedEmail(true);
        else setError(worldsErrorText(e));
      })
      .finally(() => {
        setSending(false);
      });
  };

  return (
    <Panel title={t.invite.title} level={3}>
      <div className={styles.inviteForm}>
        <Field label={t.invite.hours}>
          {(field) => (
            <select
              {...field}
              className={forms.select}
              value={hours}
              onChange={(e) => {
                const next = Number(e.target.value);
                if (HOURS.some((h) => h === next)) setHours(next);
              }}
            >
              {HOURS.map((h) => (
                <option key={h} value={h}>
                  {h < 24
                    ? t.invite.hourOptions({ count: h })
                    : t.invite.dayOptions({ count: h / 24 })}
                </option>
              ))}
            </select>
          )}
        </Field>
        <Field label={t.invite.uses}>
          {(field) => (
            <select
              {...field}
              className={forms.select}
              value={uses}
              onChange={(e) => {
                const next = Number(e.target.value);
                if (USES.some((u) => u === next)) setUses(next);
              }}
            >
              {USES.map((u) => (
                <option key={u} value={u}>
                  {u.toLocaleString(numberLocale())}
                </option>
              ))}
            </select>
          )}
        </Field>
        <Button aria-disabled={making || sending || undefined} onClick={make}>
          <Icon name="key" size={18} />
          {t.invite.make}
        </Button>
      </div>
      {error !== null && <Notice tone="danger">{error}</Notice>}
      {invite !== null && (
        <div className={styles.codeBox}>
          <p className={styles.panelHint}>{t.invite.code}</p>
          <div className={styles.codeRow}>
            {/* A one-time secret: shown as text, never kept or written anywhere. */}
            <bdi dir="ltr" className={styles.code}>
              {invite.code}
            </bdi>
            <Button
              size="small"
              onClick={() => {
                void navigator.clipboard
                  .writeText(invite.code)
                  .then(() => {
                    setCopied(true);
                  })
                  .catch(() => undefined);
              }}
            >
              <Icon name={copied ? 'check' : 'copy'} size={16} />
              {copied ? t.invite.copied : t.invite.copy}
            </Button>
          </div>
          <p className={styles.panelHint}>
            {t.invite.hint({
              uses: invite.invite.maxUses,
              date: new Date(invite.invite.expires * 1000).toLocaleString(numberLocale()),
            })}
          </p>
          {unconfirmed ? (
            <ConfirmEmail
              text={strings.friends.emailNeeded}
              onConfirmed={() => {
                setRefusedEmail(false);
              }}
            />
          ) : people.length > 0 ? (
            <div className={styles.inviteForm}>
              <Field label={t.invite.sendTo}>
                {(field) => (
                  <select
                    {...field}
                    className={forms.select}
                    value={chosen}
                    onChange={(e) => {
                      setFriend(e.target.value);
                      setSent(null);
                    }}
                  >
                    {people.map((person) => (
                      <option key={person.id} value={person.id}>
                        {person.nick}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
              <Button
                variant="primary"
                size="small"
                aria-disabled={sending || undefined}
                onClick={() => {
                  send(invite.code);
                }}
              >
                <Icon name="send" size={16} className={styles.mirror} />
                {t.invite.send}
              </Button>
            </div>
          ) : null}
          <p className={styles.live} role="status">
            {sent === null ? '' : t.invite.sent({ nick: isolate(sent) })}
          </p>
        </div>
      )}
    </Panel>
  );
}
