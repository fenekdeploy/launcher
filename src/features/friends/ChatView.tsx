import { ErrorLine } from '../../components/ErrorLine';
import { LoadingGrid } from '../../components/Loading';
import { Fragment, useEffect, useRef, useState } from 'react';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import forms from '../../components/forms.module.css';
import type { ChatMessage, ChatRoom, FriendsView } from '../../lib/contracts';
import {
  friendsProblem,
  ipc,
  onFriendsEdited,
  onFriendsMessage,
  onFriendsReaction,
  onFriendsRemoved,
  onFriendsSuspect,
  onShotGot,
  shotProblem,
} from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { around } from '../downloads/operationText';
import { rememberChat, rememberDraft, rememberedChat, rememberedDraft } from './chatMemory';
import { isoTime, messageTime } from './chatTime';
import { Confirm } from '../../components/Confirm';
import { applyEdit } from './edits';
import { EmojiPicker } from './EmojiPicker';
import { EmoteGlyph } from './EmoteGlyph';
import { applyReaction, isEmoteId, isJumboEmoji } from './emotes';
import { focusLost, useRowFocus } from './focus';
import styles from './Friends.module.css';
import { type GameForInvites, InviteCard } from './InviteCard';
import { PackShareCard } from './PackShareCard';
import { packCodeOf } from './packShare';
import { inviteBody, parseInvite } from './invite';
import { hasLink } from './links';
import { asksForSecret, givesSecret } from './secrets';
import { PlayerHead, Presence, RoomAvatar } from './People';
import { QuickReactionBar, ReactionBar } from './ReactionBar';
import { Spinner } from './Spinner';
import { WorldAskCard } from './WorldAskCard';
import { WorldInviteCard } from './WorldInviteCard';
import { ServerShareCard } from './ServerShareCard';
import { ProjectShareCard } from './ProjectShareCard';
import { FolderShareCard } from './FolderShareCard';
import { TouchShareCard } from './TouchShareCard';
import { parseTouchShare } from '../../lib/touchShare';
import { parseFolderShare } from '../../lib/folderShare';
import { parseServerShare } from '../../lib/serverShare';
import { parseProjectShare } from '../../lib/projectShare';
import { parseWorldAsk, parseWorldCall, parseWorldInvite, parseWorldOpen } from './worldInvite';
import { WorldOpenCard } from './WorldOpenCard';
import { ShotCard } from './ShotCard';
import { ShotPicker } from './ShotPicker';
import { shotFacts, shotProblemText } from './shot';
import { isRoomMuted, problemText, replyPreviewText, roomTitle, sanctionText } from './useFriends';
import {
  CallButton,
  CallLine,
  CallStrip,
  GroupStrip,
  JoinVoice,
  VoiceRoster,
} from '../voice/CallParts';
import { voiceProblemText } from '../voice/callText';
import { ringingFor, useVoice } from '../voice/useVoice';
import { shownServerAddress } from '../../lib/serverAddress';

const t = strings.friends;
/** The friends server's page of history. */
const PAGE = 50;
const MESSAGE_MAX = 2000;
const NAME_MAX = 40;
const REASON_MAX = 500;
/** Authors can edit their own text messages within 15 minutes of sending. */
const EDIT_WINDOW_SECONDS = 900;
/** One-tap report reasons, in the words the moderators read, whatever the language. */
const REPORT_SCAM = 'Мошенничество';
const REPORT_HIJACKED = 'Аккаунт взломан';
/** The chats' safety tip was read and put away. */
const TIP_KEY = 'friends.safety-tip';

function tipRead(): boolean {
  try {
    return window.localStorage.getItem(TIP_KEY) === '1';
  } catch {
    return false;
  }
}

/** Adds messages to a room's history by id, oldest first, without twins. */
function merge(list: ChatMessage[], more: ChatMessage[]): ChatMessage[] {
  const byId = new Map(list.map((m) => [m.id, m]));
  for (const message of more) byId.set(message.id, message);
  return [...byId.values()].sort((a, b) => a.id - b.id);
}

/**
 * What the chat shows once its newest page came. The page is the truth for what was shown
 * when it was asked for (`known`): a message removed meanwhile goes, but not one older than
 * a full page; what came while it was asked for stays. When more than a page was missed,
 * the older messages go too, so "earlier" asks for the ones between.
 */
function withNewest(
  current: ChatMessage[],
  known: ReadonlySet<number>,
  page: ChatMessage[],
): ChatMessage[] {
  const from = page.length >= PAGE ? Math.min(...page.map((m) => m.id)) : 0;
  const missed = from > 0 && !current.some((m) => known.has(m.id) && m.id >= from);
  return merge(
    current.filter((m) => !known.has(m.id) || (m.id < from && !missed)),
    page,
  );
}

/** A question asked before a step that cannot be taken back. */
type Asking = 'leave' | 'remove' | 'block';

/**
 * One chat in the conversation pane: who it is with, its history (loaded a page at a
 * time), new messages as they come, and writing. Message text is always shown as text,
 * never as markup or links.
 */
export function ChatView({
  room,
  view,
  game,
  heads,
  onLeft,
  onBack,
}: {
  room: ChatRoom;
  view: FriendsView;
  game: GameForInvites;
  heads: ReadonlyMap<string, string>;
  /** The player left this group. */
  onLeft: () => void;
  /** Back to the list of chats: on a phone the chat takes the whole sheet. */
  onBack?: () => void;
}) {
  const me = view.me;
  usePhoneBack(
    onBack !== undefined,
    () => {
      onBack?.();
    },
    'overlay',
  );
  const voice = useVoice();
  const [messages, setMessages] = useState<ChatMessage[]>(() => rememberedChat(room.id) ?? []);
  const [more, setMore] = useState(false);
  const [loading, setLoading] = useState(() => rememberedChat(room.id) === undefined);
  const [draft, setDraft] = useState(() => rememberedDraft(room.id));
  // The question asked, and the button that asked it: the focus goes back to it.
  const [asking, setAsking] = useState<{ what: Asking; by: HTMLElement | null } | null>(null);
  const [answering, setAnswering] = useState(false);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [reporting, setReporting] = useState<number | null>(null);
  const [reason, setReason] = useState('');
  // The report's reason from the list; «Something else» opens a line for words.
  const [why, setWhy] = useState<'' | 'scam' | 'hijacked' | 'other'>('');
  // The draft looks like a password or a code: asked about before it goes.
  const [secretAsk, setSecretAsk] = useState(false);
  const [tipShown, setTipShown] = useState(() => !tipRead());
  const [reported, setReported] = useState<Set<number>>(new Set());
  const [showMembers, setShowMembers] = useState(false);
  const [loadingEarlier, setLoadingEarlier] = useState(false);
  const [replyTo, setReplyTo] = useState<ChatMessage | null>(null);
  const [editing, setEditing] = useState<ChatMessage | null>(null);
  // Words being written stay for this chat until sent or wiped; a message being edited is
  // not a draft.
  useEffect(() => {
    if (editing === null) rememberDraft(room.id, draft);
  }, [room.id, draft, editing]);
  const [deleting, setDeleting] = useState<number | null>(null);
  const [muteOpen, setMuteOpen] = useState(false);
  const [highlightedId, setHighlightedId] = useState<number | null>(null);
  const highlightTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [nowSec, setNowSec] = useState(() => Math.floor(Date.now() / 1000));
  // What was unread when the chat opened stays marked while it is open.
  const [unreadAtOpen] = useState(room.unread);
  const divider = useRef<HTMLLIElement>(null);
  const [newName, setNewName] = useState<string | null>(null);
  const [adding, setAdding] = useState('');
  const list = useRef<HTMLOListElement>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  const renameLink = useRef<HTMLButtonElement>(null);
  const addSelect = useRef<HTMLSelectElement>(null);
  const memberList = useRef<HTMLUListElement>(null);
  const memberFocus = useRowFocus(memberList, room.members);
  // The message whose report form just closed, and whether earlier messages were asked
  // for: the focus goes on from there when what had it goes away.
  const reportClosed = useRef<number | null>(null);
  const askedEarlier = useRef(false);
  const readUpTo = useRef(0);
  /** The first page came: the history shown is worth remembering. */
  const answered = useRef(false);
  const stick = useRef(true);
  // The control in the chat that had the focus last.
  const lastFocus = useRef<Element | null>(null);

  useEffect(() => {
    const id = setInterval(() => {
      setNowSec(Math.floor(Date.now() / 1000));
    }, 60_000);
    return () => {
      clearInterval(id);
      if (highlightTimer.current !== null) clearTimeout(highlightTimer.current);
    };
  }, []);

  useEffect(() => {
    let live = true;
    const stop = onFriendsMessage((message) => {
      if (live && message.room === room.id) setMessages((current) => merge(current, [message]));
    });
    // A moderator or the author removed a message: it leaves the chat at once.
    const stopRemoved = onFriendsRemoved((removed) => {
      if (live && removed.room === room.id) {
        setMessages((current) =>
          current
            .filter((m) => m.id !== removed.message)
            .map((m) => (m.replyTo === removed.message ? { ...m, reply: null } : m)),
        );
        setReplyTo((cur) => (cur?.id === removed.message ? null : cur));
        setEditing((cur) => (cur?.id === removed.message ? null : cur));
        setDeleting((cur) => (cur === removed.message ? null : cur));
      }
    });
    // The author edited a message within the 15-minute window.
    const stopEdited = onFriendsEdited((edited) => {
      if (!live || edited.room !== room.id) return;
      setMessages((current) => applyEdit(current, edited));
    });
    // The friends service saw its sender spread one site to many rooms.
    const stopSuspect = onFriendsSuspect((suspect) => {
      if (!live || suspect.room !== room.id) return;
      const marked = new Set(suspect.messages);
      setMessages((current) =>
        current.map((m) => (marked.has(m.id) ? { ...m, suspect: true } : m)),
      );
    });
    // Someone fetched a screenshot sent here: mine says it reached them.
    const stopShotGot = onShotGot((got) => {
      if (!live || got.room !== room.id) return;
      setMessages((current) =>
        current.map((m) =>
          m.id === got.message && !(m.fetchedBy ?? []).includes(got.account)
            ? { ...m, fetchedBy: [...(m.fetchedBy ?? []), got.account] }
            : m,
        ),
      );
    });
    // Live reactions added or removed by any member in this room.
    const stopReaction = onFriendsReaction((reaction) => {
      if (!live || reaction.room !== room.id) return;
      setMessages((current) =>
        current.map((m) =>
          m.id === reaction.message
            ? {
                ...m,
                reactions: applyReaction(
                  m.reactions,
                  reaction.emoji,
                  reaction.account,
                  reaction.added,
                ),
              }
            : m,
        ),
      );
    });
    return () => {
      live = false;
      stop();
      stopRemoved();
      stopEdited();
      stopSuspect();
      stopShotGot();
      stopReaction();
    };
  }, [room.id]);

  // The newest messages: when the chat opens, and again after the live connection was
  // lost, since nothing tells what came, changed or went meanwhile.
  const shown = useRef(messages);
  useEffect(() => {
    shown.current = messages;
  }, [messages]);
  useEffect(() => {
    if (!view.connected && answered.current) return;
    let live = true;
    const known = new Set(shown.current.map((m) => m.id));
    const again = answered.current;
    ipc
      .friendsMessages(room.id, null)
      .then((page) => {
        if (!live) return;
        answered.current = true;
        setMessages((current) => withNewest(current, known, page));
        // Read again, a full page says nothing of what is older than what is shown.
        const joined = page.length >= PAGE && page.some((m) => known.has(m.id));
        if (!again || !joined) setMore(page.length >= PAGE);
        if (!again) setError(null);
      })
      .catch((e: unknown) => {
        // What is shown stays; the next connection asks again.
        if (live && !again) setError(problemText(friendsProblem(e)));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [room.id, view.connected]);

  // Once the chat has answered, what is shown is what it shows at once next time.
  useEffect(() => {
    if (answered.current) rememberChat(room.id, messages, PAGE);
  }, [messages, room.id]);

  // Keep the newest message in sight unless the player scrolled up to read, and bring
  // it into sight when it is mine; on opening, the first unread message comes into
  // sight instead, and stays there until the player scrolls or a message comes.
  const last = messages.at(-1)?.id ?? 0;
  const lastMine = me !== null && messages.at(-1)?.sender === me.id;
  const shownFirstUnread = useRef(false);
  /** Where the first unread message was put in sight, while the player has not scrolled. */
  const pinned = useRef<number | null>(null);
  const showFirstUnread = (element: HTMLOListElement, line: HTMLLIElement) => {
    element.scrollTop = Math.max(0, line.offsetTop - element.offsetTop - 8);
    pinned.current = element.scrollTop;
    stick.current = element.scrollHeight - element.scrollTop - element.clientHeight < 40;
  };
  useEffect(() => {
    const element = list.current;
    if (element === null) return;
    if (!shownFirstUnread.current && divider.current !== null) {
      shownFirstUnread.current = true;
      showFirstUnread(element, divider.current);
      return;
    }
    pinned.current = null;
    if (stick.current || lastMine) {
      element.scrollTop = element.scrollHeight;
      stick.current = true;
    }
  }, [last, lastMine]);

  // What grows in the list after it was drawn (a world's facts coming in) keeps the
  // first unread message in sight while it is there, else the newest one while it was.
  useEffect(() => {
    const element = list.current;
    if (element === null || typeof MutationObserver === 'undefined') return;
    const observer = new MutationObserver(() => {
      if (pinned.current !== null && divider.current !== null) {
        showFirstUnread(element, divider.current);
      } else if (stick.current) {
        element.scrollTop = element.scrollHeight;
      }
    });
    observer.observe(element, { childList: true, subtree: true, characterData: true });
    return () => {
      observer.disconnect();
    };
  }, []);

  // A closed form gives the focus back to what opened it, or to what stands in its place.
  useEffect(() => {
    if (newName === null && focusLost()) renameLink.current?.focus();
  }, [newName]);
  useEffect(() => {
    const id = reportClosed.current;
    reportClosed.current = null;
    if (reporting !== null || id === null || !focusLost()) return;
    list.current?.querySelector<HTMLElement>(`[data-report="${String(id)}"]`)?.focus();
  }, [reporting]);
  // The last page came: "Earlier messages" went, and the list keeps the focus.
  useEffect(() => {
    if (more || !askedEarlier.current) return;
    askedEarlier.current = false;
    if (focusLost()) list.current?.focus();
  }, [more]);

  // Whatever else went with the focus (a message a moderator removed, a card's button):
  // the list takes it, so Tab and Escape go on working.
  useEffect(() => {
    const gone = lastFocus.current;
    if (gone === null || gone.isConnected || !focusLost()) return;
    lastFocus.current = null;
    list.current?.focus();
  });

  // What is on screen counts as read.
  useEffect(() => {
    if (last > readUpTo.current && room.unread > 0) {
      readUpTo.current = last;
      void ipc.friendsRead(room.id, last).catch(() => undefined);
    }
  }, [last, room.id, room.unread]);

  const isGroup = room.kind === 'group';
  const owner = isGroup && me !== null && room.owner === me.id;
  const other = isGroup ? undefined : room.members.find((m) => m.id !== me?.id);
  const friend = other === undefined ? undefined : view.friends.find((f) => f.id === other.id);
  // Two people who are no longer friends keep their history but write no more.
  const readOnly = other !== undefined && friend === undefined;
  const canWrite = view.sanction === null && !readOnly;
  const title = roomTitle(room, me);
  const nick = (id: string) =>
    id === me?.id ? t.you : (room.members.find((m) => m.id === id)?.nick ?? '—');
  // Someone here spread one site to many rooms (the friends service decides).
  const spreader = messages.find((m) => m.suspect === true && m.sender !== me?.id)?.sender;
  const addable = view.friends.filter((f) => !room.members.some((m) => m.id === f.id));
  // The room's call: its strip while the player sits in it or it rings for them; else
  // the phone in the header, or «Join voice» and who sits there in a group.
  const call = voice.calls.get(room.id);
  const seatedHere = voice.state.room === room.id;
  const showStrip =
    call !== undefined &&
    me !== null &&
    other !== undefined &&
    (seatedHere || ringingFor(call, me.id));
  const showGroupStrip = isGroup && call !== undefined && me !== null && seatedHere;
  const canCall =
    friend !== undefined && canWrite && !showStrip && (call === undefined || !call.direct);
  const canJoin = isGroup && canWrite && !seatedHere;

  const run = async (work: () => Promise<unknown>) => {
    setError(null);
    try {
      await work();
      return true;
    } catch (e) {
      setError(problemText(friendsProblem(e)));
      return false;
    }
  };

  const earlier = async () => {
    if (loadingEarlier) return;
    const oldest = messages[0]?.id ?? null;
    stick.current = false;
    askedEarlier.current = true;
    setLoadingEarlier(true);
    await run(async () => {
      const page = await ipc.friendsMessages(room.id, oldest);
      setMessages((current) => merge(current, page));
      setMore(page.length >= PAGE);
    });
    setLoadingEarlier(false);
  };

  // The first message that was unread when the chat opened: the last
  // `unreadAtOpen` messages from others.
  let firstUnread: number | null = null;
  if (unreadAtOpen > 0) {
    let count = 0;
    for (const message of [...messages].reverse()) {
      if (message.sender !== me?.id) count++;
      if (count === unreadAtOpen) {
        firstUnread = message.id;
        break;
      }
    }
  }

  // Messages that are invites to a server or to a world, shown as cards.
  const invites = new Map(
    messages.flatMap((m) => {
      const invite = parseInvite(m.body);
      return invite === null ? [] : [[m.id, invite] as const];
    }),
  );
  const worldInvites = new Map(
    messages.flatMap((m) => {
      const code = parseWorldInvite(m.body);
      return code === null ? [] : [[m.id, code] as const];
    }),
  );
  const worldAsks = new Map(
    messages.flatMap((m) => {
      const name = parseWorldAsk(m.body);
      return name === null ? [] : [[m.id, name] as const];
    }),
  );
  const serverShares = new Map(
    messages.flatMap((m) => {
      const server = parseServerShare(m.body);
      return server === null ? [] : [[m.id, server] as const];
    }),
  );
  const projectShares = new Map(
    messages.flatMap((m) => {
      const project = parseProjectShare(m.body);
      return project === null ? [] : [[m.id, project] as const];
    }),
  );
  const folderShares = new Map(
    messages.flatMap((m) => {
      const code = parseFolderShare(m.body);
      return code === null ? [] : [[m.id, code] as const];
    }),
  );
  const worldOpens = new Map<number, { about: 'open' | 'call'; room: string }>(
    messages.flatMap((m) => {
      const open = parseWorldOpen(m.body);
      const call = parseWorldCall(m.body);
      const room = open ?? call;
      const about = open === null ? ('call' as const) : ('open' as const);
      return room === null ? [] : [[m.id, { about, room }] as const];
    }),
  );

  const sendInvite = async () => {
    if (game.invite === null || sending) return;
    setSending(true);
    const body = inviteBody(game.invite);
    await run(async () => {
      const message = await ipc.friendsSend(room.id, body);
      setMessages((current) => merge(current, [message]));
    });
    setSending(false);
  };

  const stopReporting = () => {
    reportClosed.current = reporting;
    setReporting(null);
    setReason('');
    setWhy('');
  };
  const report = (id: number, why: string, shot: boolean) => {
    // A screenshot's report carries this launcher's copy of the picture.
    const sent = shot
      ? ipc.shotReport(id, why).then(
          () => true,
          (e: unknown) => {
            setError(shotProblemText(shotProblem(e)));
            return false;
          },
        )
      : run(() => ipc.friendsReport(id, why));
    setError(null);
    void sent.then((ok) => {
      if (!ok) return;
      setReported((current) => new Set(current).add(id));
      stopReporting();
    });
  };
  const putTipAway = () => {
    setTipShown(false);
    try {
      window.localStorage.setItem(TIP_KEY, '1');
    } catch {
      // Shown again next time: nothing is lost.
    }
  };

  const muted = isRoomMuted(room, nowSec);

  const setRoomMute = async (until: number) => {
    setMuteOpen(false);
    await run(() => ipc.friendsSetRoomMute(room.id, until));
  };

  const jumpToMessage = (id: number) => {
    const el = list.current?.querySelector<HTMLElement>(`[data-msg-id="${String(id)}"]`);
    if (el == null) return;
    el.scrollIntoView({ behavior: 'smooth', block: 'center' });
    setHighlightedId(id);
    if (highlightTimer.current !== null) clearTimeout(highlightTimer.current);
    highlightTimer.current = setTimeout(() => {
      setHighlightedId((cur) => (cur === id ? null : cur));
    }, 1400);
  };

  const startReply = (message: ChatMessage) => {
    setEditing(null);
    setDeleting(null);
    setReplyTo(message);
    requestAnimationFrame(() => {
      box.current?.focus();
    });
  };

  const startEdit = (message: ChatMessage) => {
    setReplyTo(null);
    setDeleting(null);
    setEditing(message);
    setDraft(message.body);
    setSecretAsk(false);
    requestAnimationFrame(() => {
      const el = box.current;
      if (el === null) return;
      el.focus();
      el.setSelectionRange(message.body.length, message.body.length);
    });
  };

  const cancelComposerMode = () => {
    if (editing !== null) {
      setEditing(null);
      setDraft('');
    }
    setReplyTo(null);
    setSecretAsk(false);
  };

  const confirmDelete = async (id: number) => {
    const ok = await run(() => ipc.friendsDelete(id));
    if (ok) {
      setMessages((current) =>
        current
          .filter((m) => m.id !== id)
          .map((m) => (m.replyTo === id ? { ...m, reply: null } : m)),
      );
      setDeleting(null);
      setReplyTo((cur) => (cur?.id === id ? null : cur));
      setEditing((cur) => (cur?.id === id ? null : cur));
    }
  };

  const send = async (anyway = false) => {
    const body = draft.trim();
    if (body.length === 0 || sending) return;
    // A password or a sign-in code is asked about first (secrets.ts).
    if (!anyway && givesSecret(body)) {
      setSecretAsk(true);
      return;
    }
    setSecretAsk(false);
    if (editing !== null) {
      if (body === editing.body) {
        setEditing(null);
        setDraft('');
        return;
      }
      setSending(true);
      const targetId = editing.id;
      const ok = await run(async () => {
        const updated = await ipc.friendsEdit(targetId, body);
        setMessages((current) =>
          current.map((m) =>
            m.id === updated.id
              ? { ...m, ...updated }
              : m.replyTo === updated.id && m.reply != null
                ? { ...m, reply: { ...m.reply, body: updated.body } }
                : m,
          ),
        );
      });
      if (ok) {
        setEditing(null);
        setDraft('');
      }
      setSending(false);
      return;
    }
    setSending(true);
    const parentId = replyTo?.id;
    const ok = await run(async () => {
      const message = await ipc.friendsSend(room.id, body, parentId);
      setMessages((current) => merge(current, [message]));
    });
    if (ok) {
      setDraft('');
      setReplyTo(null);
    }
    setSending(false);
  };

  const toggleReaction = async (messageId: number, emoji: string) => {
    if (!canWrite || me === null) return;
    const target = messages.find((m) => m.id === messageId);
    const already =
      target?.reactions?.some((g) => g.emoji === emoji && g.users.includes(me.id)) === true;
    const optimisticAdded = !already;
    setMessages((current) =>
      current.map((m) =>
        m.id === messageId
          ? { ...m, reactions: applyReaction(m.reactions, emoji, me.id, optimisticAdded) }
          : m,
      ),
    );
    const answer: { replaced: string | null } = { replaced: null };
    const ok = await run(async () => {
      answer.replaced = (await ipc.friendsReact(messageId, emoji)).replaced;
    });
    // Past the per-player cap the service drops the player's oldest reaction for this one.
    const gone = answer.replaced;
    if (ok && gone !== null) {
      setMessages((current) =>
        current.map((m) =>
          m.id === messageId
            ? { ...m, reactions: applyReaction(m.reactions, gone, me.id, false) }
            : m,
        ),
      );
    }
    if (!ok) {
      setMessages((current) =>
        current.map((m) =>
          m.id === messageId
            ? { ...m, reactions: applyReaction(m.reactions, emoji, me.id, already) }
            : m,
        ),
      );
    }
  };

  const sendEmote = async (emoteId: string) => {
    if (!canWrite || sending) return;
    setSending(true);
    await run(async () => {
      const message = await ipc.friendsSendEmote(room.id, emoteId);
      setMessages((current) => merge(current, [message]));
    });
    setSending(false);
  };

  const insertEmoji = (emoji: string) => {
    const el = box.current;
    if (el === null) {
      setDraft((current) => (current + emoji).slice(0, MESSAGE_MAX));
      return;
    }
    const start = el.selectionStart;
    const end = el.selectionEnd;
    const next = (draft.slice(0, start) + emoji + draft.slice(end)).slice(0, MESSAGE_MAX);
    setDraft(next);
    setSecretAsk(false);
    const caret = Math.min(start + emoji.length, next.length);
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(caret, caret);
    });
  };

  const ask = (what: Asking) => {
    if (answering) return;
    const by = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setAsking({ what, by });
  };
  const closeQuestion = () => {
    const by = asking?.by ?? null;
    setAsking(null);
    if (by?.isConnected === true) by.focus();
  };
  const answer = async () => {
    if (asking === null || answering || me === null) return;
    const { what } = asking;
    setAnswering(true);
    const ok = await run(() =>
      what === 'leave'
        ? ipc.friendsChangeRoom(room.id, 'remove', me.id)
        : other === undefined
          ? Promise.resolve()
          : ipc.friendsAct(what, other.id),
    );
    setAnswering(false);
    closeQuestion();
    if (ok && what === 'leave') onLeft();
  };

  const entries: MenuItem[] = [];
  if (canWrite && game.invite !== null) {
    entries.push({
      kind: 'item',
      key: 'invite',
      label: t.inviteToServer({ server: shownServerAddress(game.invite.server) }),
      onSelect: () => {
        void sendInvite();
      },
    });
  }
  entries.push({
    kind: 'item',
    key: 'mute',
    label: muted ? t.actions.unmuteRoom : t.actions.muteRoom,
    onSelect: () => {
      if (muted) void setRoomMute(0);
      else setMuteOpen(true);
    },
  });
  if (isGroup && me !== null) {
    entries.push({
      kind: 'item',
      key: 'leave',
      label: t.leave,
      onSelect: () => {
        ask('leave');
      },
    });
  }
  if (other !== undefined) {
    if (friend !== undefined) {
      entries.push({
        kind: 'item',
        key: 'remove',
        label: t.removeFriend,
        onSelect: () => {
          ask('remove');
        },
      });
    }
    entries.push({
      kind: 'item',
      key: 'block',
      label: t.block,
      onSelect: () => {
        ask('block');
      },
    });
  }

  return (
    <div
      className={styles.chat}
      onFocus={(event) => {
        lastFocus.current = event.target;
      }}
    >
      <div className={styles.chatHead}>
        {onBack !== undefined && (
          <button
            type="button"
            className={styles.chatBack}
            aria-label={strings.friends.allChats}
            title={strings.friends.allChats}
            onClick={onBack}
          >
            <Icon name="back" size={18} mirror />
          </button>
        )}
        <RoomAvatar room={room} me={me} heads={heads} size={36} />
        {/* Who on the first line, what they do under it: neither cut short by the other. */}
        <div className={styles.chatWho}>
          <div className={styles.chatName}>
            <h3 className={styles.chatTitle} dir="auto">
              {title}
            </h3>
            {muted && (
              <span
                className={styles.mutedBell}
                title={t.actions.roomMuted}
                aria-label={t.actions.roomMuted}
              >
                <Icon name="bellOff" size={14} />
              </span>
            )}
          </div>
          {friend !== undefined && <Presence person={friend} />}
          {isGroup && (
            <button
              type="button"
              className={styles.link}
              aria-expanded={showMembers}
              onClick={() => {
                setShowMembers(!showMembers);
              }}
            >
              {t.members({ count: room.members.length })}
            </button>
          )}
        </div>
        {(entries.length > 0 || canCall || canJoin) && (
          <div className={styles.chatMenu}>
            {canCall && <CallButton room={room.id} friend={friend} />}
            {canJoin && <JoinVoice room={room.id} call={call} />}
            {entries.length > 0 && (
              <MoreMenu
                label={t.chatActions}
                ariaLabel={t.chatActions}
                icon={<Icon name="more" size={18} />}
                caret={false}
                current={false}
                buttonClassName={styles.iconButton}
                entries={entries}
              />
            )}
          </div>
        )}
      </div>

      {muteOpen && (
        <div
          className={styles.muteBar}
          role="region"
          aria-label={t.actions.mutePrompt}
          onKeyDown={(event) => {
            if (event.key === 'Escape') {
              event.preventDefault();
              event.stopPropagation();
              setMuteOpen(false);
            }
          }}
        >
          <span className={styles.mutePrompt}>
            <Icon name="bellOff" size={14} />
            <span>{t.actions.mutePrompt}</span>
          </span>
          <div className={styles.muteChoices}>
            <Button
              size="small"
              onClick={() => void setRoomMute(Math.floor(Date.now() / 1000) + 3600)}
            >
              {t.actions.mute1h}
            </Button>
            <Button
              size="small"
              onClick={() => void setRoomMute(Math.floor(Date.now() / 1000) + 8 * 3600)}
            >
              {t.actions.mute8h}
            </Button>
            <Button size="small" onClick={() => void setRoomMute(-1)}>
              {t.actions.muteForever}
            </Button>
            <Button
              size="small"
              variant="ghost"
              onClick={() => {
                setMuteOpen(false);
              }}
            >
              {t.cancel}
            </Button>
          </div>
        </div>
      )}

      {showStrip && (
        <CallStrip call={call} state={voice.state} me={me} other={other} heads={heads} />
      )}
      {showGroupStrip && (
        <GroupStrip call={call} state={voice.state} me={me} room={room} heads={heads} />
      )}
      {isGroup && call !== undefined && !seatedHere && (
        <VoiceRoster call={call} members={room.members} heads={heads} />
      )}

      {asking !== null && (
        <Confirm
          // Another question is a new one: it takes the focus and is read out.
          key={asking.what}
          label={asking.what === 'leave' ? t.leave : (other?.nick ?? title)}
          text={
            asking.what === 'leave'
              ? t.confirmLeave
              : asking.what === 'block'
                ? t.confirmBlock({ nick: other?.nick ?? title })
                : t.confirmRemove({ nick: other?.nick ?? title })
          }
          action={asking.what === 'leave' ? t.leave : asking.what === 'block' ? t.block : t.remove}
          cancel={t.cancel}
          pending={answering}
          onYes={() => void answer()}
          onNo={closeQuestion}
        />
      )}

      {isGroup && showMembers && (
        <div className={styles.members}>
          <ul className={styles.people} ref={memberList} {...memberFocus}>
            {room.members.map((member) => (
              <li key={member.id} className={styles.person}>
                <PlayerHead nick={member.nick} heads={heads} size={24} />
                <span className={styles.who}>
                  <span className={styles.nick}>
                    {member.nick}
                    {member.id === room.owner && ' ★'}
                  </span>
                </span>
                {owner && member.id !== me.id && (
                  <span className={styles.actions}>
                    <Button
                      size="small"
                      variant="ghost"
                      onClick={() =>
                        void run(() => ipc.friendsChangeRoom(room.id, 'remove', member.id))
                      }
                    >
                      {t.removeMember}
                    </Button>
                  </span>
                )}
              </li>
            ))}
          </ul>
          {owner && addable.length > 0 && (
            <div className={styles.inline}>
              <select
                ref={addSelect}
                className={forms.select}
                aria-label={t.addMember}
                value={adding}
                onChange={(event) => {
                  setAdding(event.target.value);
                }}
              >
                <option value="">{t.addMember}</option>
                {addable.map((person) => (
                  <option key={person.id} value={person.id}>
                    {person.nick}
                  </option>
                ))}
              </select>
              <Button
                size="small"
                disabled={adding === ''}
                onClick={(event) => {
                  const by = event.currentTarget;
                  void run(() => ipc.friendsChangeRoom(room.id, 'add', adding)).then((ok) => {
                    if (!ok) return;
                    // The emptied choice turns Add off: the focus, if still on it, goes to
                    // the choice. Where the player went meanwhile, it stays.
                    if (document.activeElement === by || focusLost()) addSelect.current?.focus();
                    setAdding('');
                  });
                }}
              >
                {t.addToGroup}
              </Button>
            </div>
          )}
          {owner &&
            (newName === null ? (
              <button
                ref={renameLink}
                type="button"
                className={styles.link}
                onClick={() => {
                  setNewName(room.name);
                }}
              >
                {t.rename}
              </button>
            ) : (
              <form
                className={styles.inline}
                onSubmit={(event) => {
                  event.preventDefault();
                  void run(() => ipc.friendsChangeRoom(room.id, 'name', newName.trim())).then(
                    (ok) => {
                      if (ok) setNewName(null);
                    },
                  );
                }}
                onKeyDown={(event) => {
                  // Escape closes the renaming, not the whole sheet.
                  if (event.key === 'Escape') {
                    event.preventDefault();
                    event.stopPropagation();
                    setNewName(null);
                  }
                }}
              >
                <input
                  className={forms.input}
                  aria-label={t.groupName}
                  // The Rename link that opened it is gone: the field takes the focus.
                  autoFocus
                  value={newName}
                  maxLength={NAME_MAX}
                  onChange={(event) => {
                    setNewName(event.target.value);
                  }}
                />
                <Button type="submit" size="small" disabled={newName.trim().length === 0}>
                  {t.rename}
                </Button>
              </form>
            ))}
        </div>
      )}

      {spreader !== undefined && (
        <p className={styles.spreadBanner} role="alert">
          <Icon name="shield" size={16} />
          <span>{t.spreadBanner({ nick: nick(spreader) })}</span>
        </p>
      )}

      {tipShown && (
        <div className={styles.safetyTip} role="note">
          <Icon name="shield" size={16} />
          {onPhone() ? (
            // A phone keeps the rule in one line; the whole tip opens from "?".
            <p>
              {t.safetyTipShort} <HelpTip label={t.safetyTipShort}>{t.safetyTip}</HelpTip>
            </p>
          ) : (
            <p>{t.safetyTip}</p>
          )}
          <Button size="small" onClick={putTipAway}>
            {t.safetyTipOk}
          </Button>
        </div>
      )}

      <ol
        className={styles.messages}
        ref={list}
        aria-label={title}
        // Takes the focus when what had it in the list went away.
        tabIndex={-1}
        onScroll={(event) => {
          const element = event.currentTarget;
          // The player moved it: the first unread message is theirs to keep in sight.
          if (pinned.current !== null && Math.abs(element.scrollTop - pinned.current) > 1) {
            pinned.current = null;
          }
          stick.current = element.scrollHeight - element.scrollTop - element.clientHeight < 40;
        }}
      >
        {more && (
          <li className={styles.earlier}>
            {/* It stays while the page comes, keeping the focus. */}
            <button
              type="button"
              className={styles.link}
              aria-disabled={loadingEarlier || undefined}
              onClick={() => void earlier()}
            >
              {loadingEarlier && <LoadingGrid />}
              {loadingEarlier ? t.loadingMessages : t.earlier}
            </button>
          </li>
        )}
        {loading && messages.length === 0 && (
          <li>
            <Spinner label={t.loadingMessages} />
          </li>
        )}
        {!loading && messages.length === 0 && error === null && (
          <li className={styles.muted}>{t.noMessages}</li>
        )}
        {messages.map((message) => {
          const mine = message.sender === me?.id;
          if (message.kind === 'call') {
            return (
              <Fragment key={message.id}>
                {message.id === firstUnread && (
                  <li className={styles.newDivider} ref={divider} role="separator">
                    <span>{t.newMessages}</span>
                  </li>
                )}
                <CallLine
                  message={message}
                  me={me?.id}
                  time={
                    <time dateTime={isoTime(message.created)}>{messageTime(message.created)}</time>
                  }
                />
              </Fragment>
            );
          }
          const invite = invites.get(message.id);
          const worldCode = worldInvites.get(message.id);
          const worldAsk = worldAsks.get(message.id);
          const worldOpen = worldOpens.get(message.id);
          const shared = serverShares.get(message.id);
          const sharedProject = projectShares.get(message.id);
          const sharedFolder = folderShares.get(message.id);
          const sharedTouch = message.kind === undefined ? parseTouchShare(message.body) : null;
          const isShot = message.kind === 'shot';
          const isPack = message.kind === 'pack';
          const isEmote = message.kind === 'emote';
          const packCode = isPack ? packCodeOf(message) : null;
          const shot = isShot ? shotFacts(message) : null;
          const sender = nick(message.sender);
          const isPlainText =
            message.kind === undefined &&
            shared === undefined &&
            sharedProject === undefined &&
            sharedFolder === undefined &&
            sharedTouch === null &&
            invite === undefined &&
            worldCode === undefined &&
            worldOpen === undefined &&
            worldAsk === undefined;
          const canEdit = mine && isPlainText && nowSec - message.created <= EDIT_WINDOW_SECONDS;
          const replyQuoteNode =
            message.replyTo !== undefined ? (
              <button
                type="button"
                className={styles.replyQuote}
                disabled={message.reply == null}
                onClick={() => {
                  if (message.reply != null) jumpToMessage(message.reply.id);
                }}
              >
                {message.reply != null ? (
                  <>
                    <span className={styles.replyQuoteAuthor}>{nick(message.reply.sender)}</span>
                    <span className={styles.replyQuoteBody} dir="auto">
                      {replyPreviewText(message.reply)}
                    </span>
                  </>
                ) : (
                  <span className={styles.replyQuoteBody}>{t.actions.replyDeleted}</span>
                )}
              </button>
            ) : null;
          // Only the time is a <time>; the words around it are the language's.
          const [before, after] = around((value) => t.messageMeta({ nick: sender, time: value }));
          return (
            <Fragment key={message.id}>
              {message.id === firstUnread && (
                <li className={styles.newDivider} ref={divider} role="separator">
                  <span>{t.newMessages}</span>
                </li>
              )}
              <li
                className={styles.message}
                data-mine={mine ? 'true' : undefined}
                data-msg-id={message.id}
                data-highlight={highlightedId === message.id ? 'true' : undefined}
              >
                <p className={styles.meta}>
                  {before}
                  <time dateTime={isoTime(message.created)}>{messageTime(message.created)}</time>
                  {after}
                  {(message.editedAt ?? 0) > 0 && (
                    <span className={styles.editedMark}>· {t.actions.edited}</span>
                  )}
                </p>
                <div
                  className={styles.bubbleWrap}
                  onDoubleClick={() => {
                    if (canWrite) void toggleReaction(message.id, '❤️');
                  }}
                >
                  {canWrite && (
                    <QuickReactionBar
                      onReact={(emoji) => {
                        void toggleReaction(message.id, emoji);
                      }}
                      onReply={() => {
                        startReply(message);
                      }}
                      onEdit={
                        canEdit
                          ? () => {
                              startEdit(message);
                            }
                          : undefined
                      }
                      onDelete={
                        mine
                          ? () => {
                              setDeleting(message.id);
                            }
                          : undefined
                      }
                    />
                  )}
                  {isShot ? (
                    shot === null ? (
                      <p className={styles.muted}>{t.shot.problems.invalid}</p>
                    ) : (
                      <ShotCard
                        message={message}
                        facts={shot}
                        mine={mine}
                        from={sender}
                        peer={
                          other === undefined
                            ? null
                            : {
                                nick: other.nick,
                                online: friend?.online === true,
                              }
                        }
                        others={Math.max(1, room.members.length - 1)}
                      />
                    )
                  ) : isPack ? (
                    packCode === null ? (
                      <p className={styles.muted}>{t.pack.invalid}</p>
                    ) : (
                      <PackShareCard
                        code={packCode}
                        mine={mine}
                        from={sender}
                        onOpen={game.openShare}
                      />
                    )
                  ) : isEmote && isEmoteId(message.body) ? (
                    <div className={styles.bubbleWithReply}>
                      {replyQuoteNode}
                      <div className={styles.emoteSticker}>
                        <EmoteGlyph value={message.body} size={64} decorative={false} />
                      </div>
                    </div>
                  ) : shared !== undefined ? (
                    <ServerShareCard server={shared} mine={mine} game={game} from={sender} />
                  ) : sharedProject !== undefined ? (
                    <ProjectShareCard
                      project={sharedProject}
                      mine={mine}
                      from={sender}
                      onOpen={game.openProject}
                    />
                  ) : sharedFolder !== undefined ? (
                    <FolderShareCard
                      code={sharedFolder}
                      mine={mine}
                      from={sender}
                      onOpen={game.openShare}
                    />
                  ) : sharedTouch !== null ? (
                    <TouchShareCard code={sharedTouch} mine={mine} from={sender} />
                  ) : invite !== undefined ? (
                    <InviteCard invite={invite} mine={mine} game={game} from={sender} />
                  ) : worldCode !== undefined ? (
                    <WorldInviteCard
                      code={worldCode}
                      from={sender}
                      mine={mine}
                      onOpen={game.openWorld}
                    />
                  ) : worldOpen !== undefined ? (
                    <WorldOpenCard
                      about={worldOpen.about}
                      room={worldOpen.room}
                      from={sender}
                      mine={mine}
                      onOpen={game.openWorld}
                    />
                  ) : worldAsk !== undefined ? (
                    <WorldAskCard
                      message={message}
                      name={worldAsk}
                      from={sender}
                      mine={mine}
                      onSent={(invite) => {
                        setMessages((current) => merge(current, [invite]));
                      }}
                    />
                  ) : isJumboEmoji(message.body) && replyQuoteNode === null ? (
                    <p className={styles.bubbleJumbo} dir="auto">
                      {message.body}
                    </p>
                  ) : replyQuoteNode !== null ? (
                    <div className={[styles.bubble, styles.bubbleWithReply].join(' ')}>
                      {replyQuoteNode}
                      <span dir="auto">{message.body}</span>
                    </div>
                  ) : (
                    <p className={styles.bubble} dir="auto">
                      {message.body}
                    </p>
                  )}
                </div>
                {message.reactions !== undefined && message.reactions.length > 0 && (
                  <ReactionBar
                    reactions={message.reactions}
                    meId={me?.id}
                    canReact={canWrite}
                    nickOf={nick}
                    onReact={(emoji) => {
                      void toggleReaction(message.id, emoji);
                    }}
                  />
                )}
                {mine && deleting === message.id && (
                  <div
                    className={styles.deleteAsk}
                    role="alertdialog"
                    aria-label={t.actions.confirmDelete}
                    onKeyDown={(event) => {
                      if (event.key === 'Escape') {
                        event.preventDefault();
                        event.stopPropagation();
                        setDeleting(null);
                      }
                    }}
                  >
                    <span>{t.actions.confirmDelete}</span>
                    <Button
                      size="small"
                      variant="danger"
                      onClick={() => void confirmDelete(message.id)}
                    >
                      {t.actions.delete}
                    </Button>
                    <Button
                      size="small"
                      variant="ghost"
                      onClick={() => {
                        setDeleting(null);
                      }}
                    >
                      {t.cancel}
                    </Button>
                  </div>
                )}
                {!mine &&
                  !isShot &&
                  !isPack &&
                  !isEmote &&
                  shared === undefined &&
                  sharedProject === undefined &&
                  invite === undefined &&
                  worldCode === undefined &&
                  worldOpen === undefined &&
                  (message.deviceCode === true ? (
                    <p className={[styles.linkWarning, styles.secretWarning].join(' ')}>
                      <Icon name="shield" size={14} />
                      <span>{t.deviceCodeWarning}</span>
                    </p>
                  ) : message.suspect === true ? (
                    <p className={[styles.linkWarning, styles.secretWarning].join(' ')}>
                      <Icon name="shield" size={14} />
                      <span>{t.spreadWarning}</span>
                    </p>
                  ) : asksForSecret(message.body) ? (
                    <p className={[styles.linkWarning, styles.secretWarning].join(' ')}>
                      <Icon name="shield" size={14} />
                      <span>{t.secretWarning}</span>
                    </p>
                  ) : (
                    hasLink(message.body) && (
                      <p className={styles.linkWarning}>
                        <Icon name="warn" size={14} />
                        <span>{t.linkWarning}</span>
                      </p>
                    )
                  ))}
                {mine && message.deviceCode === true && (
                  <p className={[styles.linkWarning, styles.secretWarning].join(' ')}>
                    <Icon name="shield" size={14} />
                    <span>{t.deviceCodeOwnWarning}</span>
                  </p>
                )}
                {!mine &&
                  (reported.has(message.id) ? (
                    <p
                      className={styles.muted}
                      role="status"
                      tabIndex={-1}
                      data-report={message.id}
                    >
                      {t.reported}
                    </p>
                  ) : reporting === message.id ? (
                    <form
                      className={styles.reportForm}
                      onSubmit={(event) => {
                        event.preventDefault();
                        const words =
                          why === 'scam'
                            ? REPORT_SCAM
                            : why === 'hijacked'
                              ? REPORT_HIJACKED
                              : reason.trim();
                        if (why === '' || words === '') return;
                        report(message.id, words, isShot);
                      }}
                      onKeyDown={(event) => {
                        // Escape closes the report, not the whole panel.
                        if (event.key === 'Escape') {
                          event.preventDefault();
                          event.stopPropagation();
                          stopReporting();
                        }
                      }}
                    >
                      <select
                        className={forms.select}
                        aria-label={t.reportWhy}
                        // Opening the form brings it into view and ready to choose.
                        autoFocus
                        value={why}
                        onChange={(event) => {
                          setWhy(event.target.value as typeof why);
                        }}
                      >
                        <option value="" disabled>
                          {t.reportWhy}
                        </option>
                        <option value="scam">{t.reportScam}</option>
                        <option value="hijacked">{t.reportHijacked}</option>
                        <option value="other">{t.reportOther}</option>
                      </select>
                      {why === 'other' && (
                        <input
                          className={forms.input}
                          aria-label={t.reportReason}
                          placeholder={t.reportReason}
                          autoFocus
                          value={reason}
                          maxLength={REASON_MAX}
                          onChange={(event) => {
                            setReason(event.target.value);
                          }}
                        />
                      )}
                      <Button
                        type="submit"
                        size="small"
                        disabled={why === '' || (why === 'other' && reason.trim() === '')}
                      >
                        {t.report}
                      </Button>
                      <Button size="small" onClick={stopReporting}>
                        {t.cancel}
                      </Button>
                    </form>
                  ) : (
                    <button
                      type="button"
                      className={styles.report}
                      data-report={message.id}
                      onClick={() => {
                        setReporting(message.id);
                        setReason('');
                        setWhy('');
                      }}
                    >
                      {t.report}
                    </button>
                  ))}
              </li>
            </Fragment>
          );
        })}
      </ol>

      {error !== null ? (
        <ErrorLine className={styles.error}>{error}</ErrorLine>
      ) : (
        !showStrip &&
        !showGroupStrip &&
        voice.failed?.room === room.id && (
          <ErrorLine className={styles.error}>{voiceProblemText(voice.failed.problem)}</ErrorLine>
        )
      )}

      {view.sanction !== null ? (
        <p className={styles.muted} role="status">
          {sanctionText(view.sanction)}
        </p>
      ) : readOnly ? (
        <p className={styles.muted}>{t.readOnly}</p>
      ) : (
        <form
          className={styles.composer}
          onSubmit={(event) => {
            event.preventDefault();
            void send().then(() => {
              box.current?.focus();
            });
          }}
        >
          {(editing ?? replyTo) !== null && (
            <div className={styles.composerBanner}>
              <Icon
                name={editing !== null ? 'edit' : 'reply'}
                size={15}
                className={styles.composerBannerIcon}
              />
              <div className={styles.composerBannerText}>
                <span className={styles.composerBannerTitle}>
                  {editing !== null
                    ? t.actions.editing
                    : t.actions.replyingTo({ nick: nick((replyTo ?? editing)?.sender ?? '') })}
                </span>
                <span className={styles.composerBannerBody} dir="auto">
                  {replyPreviewText(editing ?? replyTo ?? { body: '' })}
                </span>
              </div>
              <button
                type="button"
                className={styles.composerBannerClose}
                aria-label={t.cancel}
                title={t.cancel}
                onClick={cancelComposerMode}
              >
                <Icon name="x" size={14} />
              </button>
            </div>
          )}
          <div className={styles.composerRow}>
            <div className={styles.field}>
              <EmojiPicker
                sending={sending}
                onInsertEmoji={insertEmoji}
                onSendSticker={(emoteId) => {
                  void sendEmote(emoteId);
                }}
              />
              <textarea
                ref={box}
                className={styles.draft}
                aria-label={t.write}
                placeholder={t.write}
                rows={1}
                dir="auto"
                maxLength={MESSAGE_MAX}
                value={draft}
                onChange={(event) => {
                  setDraft(event.target.value);
                  setSecretAsk(false);
                }}
                onKeyDown={(event) => {
                  if (event.key === 'Escape' && (replyTo !== null || editing !== null)) {
                    event.preventDefault();
                    event.stopPropagation();
                    cancelComposerMode();
                    return;
                  }
                  if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                    event.preventDefault();
                    void send();
                  }
                }}
              />
              <ShotPicker
                room={room.id}
                onSent={(message) => {
                  setMessages((current) => merge(current, [message]));
                }}
              />
            </div>
            <Button
              type="submit"
              variant="primary"
              className={styles.send}
              aria-label={editing !== null ? t.actions.save : t.send}
              title={editing !== null ? t.actions.save : t.send}
              // Never disabled: the focus stays on it while the message goes.
              aria-disabled={sending || draft.trim().length === 0 || undefined}
            >
              <Icon
                name={editing !== null ? 'check' : 'send'}
                size={18}
                className={editing !== null ? undefined : styles.mirror}
              />
            </Button>
          </div>
          {secretAsk && (
            <div className={styles.secretAsk} role="alert">
              <p>
                <Icon name="shield" size={14} />
                <span>{t.secretGive}</span>
              </p>
              <span className={styles.secretAskButtons}>
                <Button size="small" onClick={() => void send(true)}>
                  {t.secretGiveSend}
                </Button>
                <Button
                  size="small"
                  variant="primary"
                  onClick={() => {
                    setSecretAsk(false);
                    box.current?.focus();
                  }}
                >
                  {t.secretGiveKeep}
                </Button>
              </span>
            </div>
          )}
        </form>
      )}
    </div>
  );
}
