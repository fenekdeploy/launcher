import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import type {
  FenekAction,
  FenekReason,
  FenekReply,
  FenekWay,
  InstanceSummary,
} from '../../lib/contracts';
import { fenekProblem, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { isoTime, messageTime } from './chatTime';
import {
  answerLine,
  asksHelped,
  changeConversation,
  charCount,
  clearConversation,
  earlierTurns,
  handed,
  type FenekConversation,
  type FenekLine,
  loadConversation,
  MAX_QUESTION,
  putTipAway,
  saidLine,
  shownLines,
  takeHanded,
  tipSeen,
} from './fenekStore';
import styles from './Friends.module.css';
import { EmojiPicker } from './EmojiPicker';
import { FenekAvatar } from './FenekAvatar';
import { FenekActCard } from './FenekActCard';
import { FenekPicks, FenekProjectCard } from './FenekProjects';
import type { ActContext, ActHands } from './fenekActions';
import { givesSecret } from './secrets';
import { ShowButton } from './ShowButton';
import { TeamCard } from './TeamCard';

const t = strings.friends.fenek;

/** Fenek's row, pinned first among the chats: with the team's newest unread reply, if any. */
export function FenekRow({
  chosen,
  replies,
  onOpen,
}: {
  chosen: boolean;
  replies: readonly FenekReply[];
  onOpen: () => void;
}) {
  const unread = replies.filter((r) => !r.seen);
  const newest = unread.at(-1);
  return (
    <button
      type="button"
      className={styles.roomRow}
      aria-current={chosen ? 'true' : undefined}
      onClick={onOpen}
    >
      <FenekAvatar size={32} />
      <span className={styles.roomText}>
        <span className={styles.roomLine}>
          <span className={styles.roomName}>{t.name}</span>
        </span>
        <span className={styles.roomLine}>
          <span className={styles.preview} dir="auto">
            {newest === undefined ? t.preview : t.team.preview({ text: newest.text })}
          </span>
          {unread.length > 0 && (
            <span
              className={styles.count}
              aria-label={strings.friends.unread({ count: unread.length })}
            >
              {unread.length}
            </span>
          )}
        </span>
      </span>
    </button>
  );
}

const REASONS: readonly FenekReason[] = ['off_topic', 'not_worked', 'unclear'];

/** "Did this help?" under the last answer: "No" asks what was wrong, which sends the
 * answer with its question to the team, and then offers another answer. */
function Helped({
  line,
  busy,
  onSay,
  onReason,
  onAgain,
}: {
  line: FenekLine;
  /** The answer is on its way to the team: a second press sends nothing. */
  busy: boolean;
  onSay: (helped: 'yes' | 'no') => void;
  onReason: (reason: FenekReason) => void;
  onAgain: () => void;
}) {
  const row = useRef<HTMLDivElement>(null);
  const step = line.reported ? 'sent' : line.helped === 'no' ? 'why' : 'ask';
  const before = useRef(step);
  // The pressed button is gone: the focus goes to the first of the next ones.
  useEffect(() => {
    if (before.current === step) return;
    before.current = step;
    row.current?.querySelector<HTMLElement>('[data-next]')?.focus();
  }, [step]);
  const h = t.helped;
  return (
    <div className={styles.fenekLinks} ref={row}>
      {step === 'ask' && (
        <>
          <span className={styles.fenekRole}>{h.ask}</span>
          <span className={styles.fenekSuggest} role="group" aria-label={h.ask}>
            {(['yes', 'no'] as const).map((say) => (
              <Button
                key={say}
                size="small"
                variant="ghost"
                onClick={() => {
                  onSay(say);
                }}
              >
                {h[say]}
              </Button>
            ))}
          </span>
        </>
      )}
      {step === 'why' && (
        <>
          <span className={styles.fenekSuggest}>
            <span className={styles.fenekRole}>{h.why}</span>
            <HelpTip label={h.why}>{h.hint}</HelpTip>
          </span>
          <span className={styles.fenekReasons} role="group" aria-label={h.why}>
            {REASONS.map((reason, i) => (
              <Button
                key={reason}
                size="small"
                data-next={i === 0 ? '' : undefined}
                aria-disabled={busy || undefined}
                onClick={() => {
                  onReason(reason);
                }}
              >
                {h.reasons[reason]}
              </Button>
            ))}
          </span>
        </>
      )}
      {step === 'sent' && (
        <>
          <span className={styles.fenekRole} role="status">
            {t.suggestedMark}
          </span>
          <Button size="small" data-next="" onClick={onAgain}>
            {h.again}
          </Button>
        </>
      )}
    </div>
  );
}

/** Words of a line from Fenek: its own, or the catalog's fixed text. */
function wordsOf(line: FenekLine): string {
  return line.kind === 'words' ? line.text : t.kinds[line.kind];
}

/**
 * The conversation with Fenek, the AI helper: a tip, a greeting, the questions and
 * answers with a launcher button and a help page, and writing. It is kept only on this
 * device, for the account `account`.
 */
export function FenekChat({
  account,
  replies,
  onAction,
  onShow,
  actContext,
  instances,
  hands,
  onBack,
}: {
  account: string;
  /** The team's replies to this account's complaints; opening the chat reads them. */
  replies: readonly FenekReply[];
  /** One of the launcher's buttons an answer carried was pressed. */
  onAction: (action: FenekAction, question: string) => void;
  /** "Show me" was pressed: the way to the screen and the part to ring there. */
  onShow: (way: FenekWay) => void;
  /** What an answer's action card reads: the settings and the installation chosen by Play. */
  actContext: Omit<ActContext, 'project'>;
  /** Every installation, for an action card's choice of one. */
  instances: readonly InstanceSummary[];
  /** What an answer's action hands over to the launcher (the install dialog). */
  hands: ActHands;
  /** Back to the list of chats: on a phone the chat takes the whole sheet. */
  onBack?: () => void;
}) {
  usePhoneBack(
    onBack !== undefined,
    () => {
      onBack?.();
    },
    'overlay',
  );
  // What another screen handed over: the question for the field, and Fenek's answer from
  // there, which joins the conversation on this device once.
  const [given] = useState(handed);
  const [said] = useState(() =>
    given === null || given.said === '' ? null : saidLine(given.said, Date.now()),
  );
  const [conversation, setConversation] = useState<FenekConversation>(() => {
    const kept = loadConversation(account);
    return said === null ? kept : { ...kept, lines: [...kept.lines, said] };
  });
  const [draft, setDraft] = useState(() => given?.question ?? '');
  useEffect(() => {
    if (given !== null && takeHanded(given) && said !== null)
      changeConversation(account, (lines) => [...lines, said]);
  }, [account, given, said]);
  const [sending, setSending] = useState(false);
  const [reporting, setReporting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [tip, setTip] = useState(() => !tipSeen());
  const [here, setHere] = useState<boolean | null>(null);
  const [clearing, setClearing] = useState(false);
  const list = useRef<HTMLOListElement>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    let shown = true;
    void ipc.statsFenek('opened').catch(() => undefined);
    if (given !== null) {
      void ipc.statsFenek('from_crash').catch(() => undefined);
    }
    ipc.fenekStatus().then(
      (answer) => {
        if (shown) setHere(answer);
      },
      () => undefined,
    );
    box.current?.focus();
    return () => {
      shown = false;
    };
  }, [given]);

  const shown = shownLines(conversation, replies);
  // Replies on screen are read, on every device of the account.
  const unreadTo = Math.max(0, ...replies.filter((r) => !r.seen).map((r) => r.at));
  useEffect(() => {
    if (unreadTo > 0) ipc.fenekRepliesSeen(unreadTo).catch(() => undefined);
  }, [unreadTo]);

  // The newest line stays in sight, with what stands under it.
  const last = conversation.lines.at(-1);
  const toEnd = () => {
    const element = list.current;
    if (element !== null) element.scrollTop = element.scrollHeight;
  };
  useLayoutEffect(toEnd, [shown.length, sending, last?.helped, last?.reported]);

  /** Changes the conversation on the device, and on screen. */
  const keep = (change: (lines: FenekLine[]) => FenekLine[]) => {
    setConversation(changeConversation(account, change));
  };

  const send = () => {
    const text = draft.trim();
    if (sending || text.length === 0) return;
    setError(null);
    setNotice(null);
    if (givesSecret(text)) {
      setError(t.secret);
      return;
    }
    setDraft('');
    void ask(text, () => {
      setDraft(text);
    });
  };

  /** Asks Fenek; `back` puts a question that was not asked back where it came from. */
  const ask = async (text: string, back?: () => void) => {
    if (sending) return;
    setError(null);
    setNotice(null);
    const earlier = earlierTurns(conversation.lines);
    const asked: FenekLine = {
      who: 'player',
      text,
      at: Date.now(),
      kind: 'words',
      link: '',
      title: '',
      action: '',
      mark: '',
      helped: '',
      reported: false,
      suggested: false,
      show: null,
      project: null,
      cards: [],
      act: null,
    };
    keep((lines) => [...lines, asked]);
    setSending(true);
    try {
      const answer = await ipc.fenekAsk(text, language(), earlier);
      keep((lines) => [...lines, answerLine(answer, Date.now())]);
      if (answer.kind === 'off') setHere(false);
    } catch (e) {
      // Not asked: the question leaves the conversation, to send again.
      keep((lines) => lines.filter((l) => !(l.who === 'player' && l.at === asked.at)));
      back?.();
      const problem = fenekProblem(e);
      setError(t.problems[problem]);
      if (problem === 'away') setHere(false);
    } finally {
      setSending(false);
    }
  };

  const insertEmoji = (emoji: string) => {
    const element = box.current;
    const start = element?.selectionStart ?? draft.length;
    const end = element?.selectionEnd ?? draft.length;
    const next = draft.slice(0, start) + emoji + draft.slice(end);
    if (charCount(next) > MAX_QUESTION) return;
    setDraft(next);
    const caret = start + emoji.length;
    requestAnimationFrame(() => {
      element?.focus();
      element?.setSelectionRange(caret, caret);
    });
  };

  /** "Did this help?" was answered: a word for the counters, and on this device. */
  const say = (line: FenekLine, helped: 'yes' | 'no') => {
    void ipc.statsFenek(helped === 'yes' ? 'helped_yes' : 'helped_no').catch(() => undefined);
    keep((lines) =>
      lines.map((l) => (l.at === line.at && l.mark === line.mark ? { ...l, helped } : l)),
    );
    if (helped === 'yes') list.current?.focus();
  };

  const questionBefore = (index: number) =>
    conversation.lines
      .slice(0, index)
      .reverse()
      .find((l) => l.who === 'player')?.text ?? '';

  /** Sends the answer at `index` with its question and what was wrong to the team. */
  const report = (index: number, reason: FenekReason) => {
    const line = conversation.lines[index];
    if (line === undefined || reporting) return;
    setReporting(true);
    setError(null);
    setNotice(null);
    ipc
      .fenekReport(
        questionBefore(index),
        {
          kind: 'words',
          text: line.text,
          link: line.link,
          title: line.title,
          action: line.action,
          mark: line.mark,
        },
        reason,
        language(),
      )
      .then(
        () => {
          keep((lines) =>
            lines.map((l) =>
              l.at === line.at && l.mark === line.mark ? { ...l, reported: true } : l,
            ),
          );
        },
        (e: unknown) => {
          setError(t.problems[fenekProblem(e)]);
        },
      )
      .finally(() => {
        setReporting(false);
      });
  };

  /** Fenek could not answer this one: the player may send the question to the help. */
  const askable = (index: number) => {
    const line = conversation.lines[index];
    return (
      line !== undefined &&
      line.who === 'fenek' &&
      (line.action === 'ask_team' || line.kind === 'fallback') &&
      questionBefore(index) !== ''
    );
  };

  /** Sends the question before the answer at `index` to the help's list: only the
   * question, never the conversation, and only when the player presses for it. */
  const suggest = (index: number) => {
    const line = conversation.lines[index];
    const question = questionBefore(index);
    if (line === undefined || question === '') return;
    setError(null);
    setNotice(null);
    ipc.fenekSuggest(question, language()).then(
      () => {
        keep((lines) => lines.map((l, i) => (i === index ? { ...l, suggested: true } : l)));
        setNotice(t.suggested);
      },
      (e: unknown) => {
        setError(t.problems[fenekProblem(e)]);
      },
    );
  };

  const entries: MenuItem[] = [];
  if (shown.length > 0) {
    entries.push({
      kind: 'item',
      key: 'clear',
      label: t.clear,
      danger: true,
      onSelect: () => {
        setClearing(true);
      },
    });
  }

  return (
    <div className={styles.chat}>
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
        <FenekAvatar size={28} />
        <span className={styles.fenekWho}>
          <h3 className={styles.chatTitle}>{t.name}</h3>
          <span className={styles.fenekRole}>{t.role}</span>
        </span>
        {entries.length > 0 && (
          <div className={styles.chatMenu}>
            <MoreMenu
              label={t.menu}
              ariaLabel={t.menu}
              icon={<Icon name="more" size={18} />}
              caret={false}
              current={false}
              buttonClassName={styles.iconButton}
              entries={entries}
            />
          </div>
        )}
      </div>

      {clearing && (
        <Confirm
          label={t.clear}
          text={t.clearAsk}
          action={t.clearYes}
          cancel={t.cancel}
          pending={false}
          onYes={() => {
            setConversation(clearConversation(account, replies));
            setClearing(false);
            setNotice(null);
            box.current?.focus();
          }}
          onNo={() => {
            setClearing(false);
          }}
        />
      )}

      {tip && (
        <div className={styles.safetyTip} role="note">
          <Icon name="shield" size={16} />
          <p>{t.tip}</p>
          <Button
            size="small"
            onClick={() => {
              putTipAway();
              setTip(false);
              box.current?.focus();
            }}
          >
            {t.tipOk}
          </Button>
        </div>
      )}

      <ol className={styles.messages} ref={list} aria-label={t.name} tabIndex={-1}>
        <li className={styles.message}>
          <p className={styles.meta}>
            <time dateTime={isoTime(conversation.started / 1000)}>
              {t.fenekAt({ time: messageTime(conversation.started / 1000) })}
            </time>
          </p>
          <p className={styles.bubble}>{t.greeting}</p>
        </li>
        {shown.map((item) => {
          if ('reply' in item) {
            const { reply } = item;
            return (
              <li key={`reply ${String(reply.id)}`} className={styles.message}>
                <p className={styles.meta}>
                  <time dateTime={isoTime(reply.at)}>{messageTime(reply.at)}</time>
                </p>
                <TeamCard
                  name={t.team.name}
                  role={reply.report ? t.team.role : t.team.people}
                  question={reply.question}
                  text={reply.text}
                >
                  {reply.show !== null && <ShowButton shot={reply.show} onShow={onShow} short />}
                </TeamCard>
              </li>
            );
          }
          const { line, index } = item;
          const mine = line.who === 'player';
          const time = messageTime(line.at / 1000);
          const context = { ...actContext, project: line.project };
          const onGrow = index === conversation.lines.length - 1 ? toEnd : undefined;
          // The project's card stands in for a plain "Open Mods".
          const action = line.project !== null && line.action === 'open_mods' ? '' : line.action;
          return (
            <li
              key={`${String(line.at)} ${String(index)}`}
              className={styles.message}
              data-mine={mine ? 'true' : undefined}
              data-cards={line.project !== null || line.cards.length > 0 ? 'true' : undefined}
            >
              <p className={styles.meta}>
                <time dateTime={isoTime(line.at / 1000)}>
                  {mine ? t.you({ time }) : t.fenekAt({ time })}
                </time>
              </p>
              <p className={styles.bubble} dir="auto">
                {wordsOf(line)}
              </p>
              {line.project !== null && (
                <FenekProjectCard
                  project={line.project}
                  act={line.act?.kind === 'install' ? line.act : null}
                  context={context}
                  hands={hands}
                  onGrow={onGrow}
                />
              )}
              <FenekPicks projects={line.cards} context={context} hands={hands} onGrow={onGrow} />
              {!mine && line.act !== null && line.act.kind !== 'install' && (
                <FenekActCard
                  act={line.act}
                  context={context}
                  instances={instances}
                  hands={hands}
                />
              )}
              {!mine &&
                (action !== '' || line.link !== '' || line.show !== null || askable(index)) && (
                  <div className={styles.fenekLinks}>
                    {(() => {
                      const open =
                        action === '' ? null : (
                          <Button
                            size="small"
                            onClick={() => {
                              void ipc.statsFenek('action').catch(() => undefined);
                              onAction(action, questionBefore(index));
                            }}
                          >
                            {t.actions[action]}
                          </Button>
                        );
                      if (line.show === null) return open;
                      // "Ask the team" stays beside the screen; a plain "Open …" gives way to it.
                      return (
                        <>
                          <ShowButton
                            shot={line.show}
                            onShow={onShow}
                            instead={action === 'ask_team' ? null : open}
                          />
                          {action === 'ask_team' && open}
                        </>
                      );
                    })()}
                    {line.link !== '' && (
                      <button
                        type="button"
                        className={styles.link}
                        dir="auto"
                        onClick={() => {
                          setError(null);
                          ipc.fenekOpenHelp(line.link).catch(() => {
                            setError(t.problems.server);
                          });
                        }}
                      >
                        {t.help({ title: line.title })}
                      </button>
                    )}
                    {askable(index) &&
                      (line.suggested ? (
                        <span className={styles.muted}>{t.suggestedMark}</span>
                      ) : (
                        <span className={styles.fenekSuggest}>
                          <Button
                            size="small"
                            variant="ghost"
                            onClick={() => {
                              suggest(index);
                            }}
                          >
                            {t.suggest}
                          </Button>
                          <HelpTip label={t.suggest}>{t.suggestHint}</HelpTip>
                        </span>
                      ))}
                  </div>
                )}
              {!sending && asksHelped(conversation.lines, index) && (
                <Helped
                  line={line}
                  busy={reporting}
                  onSay={(helped) => {
                    say(line, helped);
                  }}
                  onReason={(reason) => {
                    report(index, reason);
                  }}
                  onAgain={() => {
                    void ask(t.helped.askAgain);
                  }}
                />
              )}
            </li>
          );
        })}
        {sending && (
          <li className={styles.message} aria-live="polite">
            <p className={styles.fenekTyping}>{t.typing}</p>
          </li>
        )}
      </ol>

      {here === false && error === null && (
        <p className={styles.muted} role="status">
          {t.problems.away}
        </p>
      )}
      {notice !== null && (
        <p className={styles.success} role="status">
          {notice}
        </p>
      )}
      {error !== null && <ErrorLine className={styles.error}>{error}</ErrorLine>}

      <form
        className={styles.composer}
        onSubmit={(event) => {
          event.preventDefault();
          send();
        }}
      >
        <div className={styles.composerRow}>
          <div className={styles.field}>
            <EmojiPicker sending={sending} onInsertEmoji={insertEmoji} />
            <textarea
              ref={box}
              className={styles.draft}
              aria-label={t.write}
              placeholder={t.write}
              rows={1}
              dir="auto"
              maxLength={MAX_QUESTION}
              value={draft}
              onChange={(event) => {
                setDraft(event.target.value);
              }}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  send();
                }
              }}
            />
          </div>
          <Button
            type="submit"
            variant="primary"
            className={styles.send}
            aria-label={t.send}
            title={t.send}
            // Never disabled: the focus stays on it while the question goes.
            aria-disabled={sending || draft.trim().length === 0 || undefined}
          >
            <Icon name="send" size={18} className={styles.mirror} />
          </Button>
        </div>
      </form>
    </div>
  );
}
