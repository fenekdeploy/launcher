import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import forms from '../../components/forms.module.css';
import { launcherName } from '../../app/guide';
import { wayWords } from '../../app/guideWords';
import type {
  FenekAction,
  FenekShot,
  FenekWay,
  InstanceSummary,
  SiteLink,
} from '../../lib/contracts';
import { fenekProblem, ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { isoTime, messageTime } from './chatTime';
import {
  answerLine,
  changeConversation,
  charCount,
  clearConversation,
  earlierTurns,
  handed,
  FENEK_PICTURE,
  type FenekConversation,
  type FenekLine,
  loadConversation,
  MAX_QUESTION,
  putTipAway,
  reportable,
  saidLine,
  takeHanded,
  tipSeen,
} from './fenekStore';
import styles from './Friends.module.css';
import { EmojiPicker } from './EmojiPicker';
import { FenekActCard } from './FenekActCard';
import type { ActContext, ActHands } from './fenekActions';
import { givesSecret } from './secrets';

const t = strings.friends.fenek;

/** "Show me: Settings › Language": the screen a step of the answer's help page shows,
 * when this launcher shows it; `instead` (the answer's plain button) while the core looks
 * it up and for a screen it does not show. */
function ShowButton({
  shot,
  onShow,
  instead,
}: {
  shot: FenekShot;
  onShow: (way: FenekWay) => void;
  instead: ReactNode;
}) {
  const [way, setWay] = useState<FenekWay | null>(null);
  useEffect(() => {
    let live = true;
    ipc.fenekShowWay(shot).then(
      (found) => {
        if (live) setWay(found);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [shot]);
  if (way === null) return instead;
  const words = wayWords(way.open, way.ring, launcherName);
  const place = [words.path.at(-1), words.part].filter(
    (w, i, all): w is string => typeof w === 'string' && all.indexOf(w) === i,
  );
  if (place.length === 0) return instead;
  return (
    <Button
      size="small"
      onClick={() => {
        void ipc.statsFenek('show').catch(() => undefined);
        onShow(way);
      }}
    >
      <Icon name="next" size={16} />
      {t.show({ place: place.join(' › ') })}
    </Button>
  );
}

/** Fenek's picture, in the list and the chat. */
export function FenekAvatar({ size }: { size: number }) {
  return (
    <img
      src={FENEK_PICTURE}
      alt=""
      aria-hidden="true"
      width={size}
      height={size}
      decoding="async"
      draggable={false}
      className={styles.fenekAvatar}
    />
  );
}

/** Fenek's row, pinned first among the chats. */
export function FenekRow({ chosen, onOpen }: { chosen: boolean; onOpen: () => void }) {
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
          <span className={styles.preview}>{t.preview}</span>
        </span>
      </span>
    </button>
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
  onAction,
  onShow,
  onProject,
  actContext,
  instances,
  hands,
  onBack,
}: {
  account: string;
  /** One of the launcher's buttons an answer carried was pressed. */
  onAction: (action: FenekAction, question: string) => void;
  /** "Show me" was pressed: the way to the screen and the part to ring there. */
  onShow: (way: FenekWay) => void;
  /** An answer's catalog project was pressed: its page in Mods. */
  onProject: (link: SiteLink) => void;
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

  // The newest line stays in sight.
  useLayoutEffect(() => {
    const element = list.current;
    if (element !== null) element.scrollTop = element.scrollHeight;
  }, [conversation.lines.length, sending]);

  /** Changes the conversation on the device, and on screen. */
  const keep = (change: (lines: FenekLine[]) => FenekLine[]) => {
    setConversation(changeConversation(account, change));
  };

  const send = async () => {
    const text = draft.trim();
    if (sending || text.length === 0) return;
    setError(null);
    setNotice(null);
    if (givesSecret(text)) {
      setError(t.secret);
      return;
    }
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
      reported: false,
      suggested: false,
      show: null,
      project: null,
      act: null,
    };
    keep((lines) => [...lines, asked]);
    setDraft('');
    setSending(true);
    try {
      const answer = await ipc.fenekAsk(text, language(), earlier);
      keep((lines) => [...lines, answerLine(answer, Date.now())]);
      if (answer.kind === 'off') setHere(false);
    } catch (e) {
      // Not asked: the question goes back to the field, to send again.
      keep((lines) => lines.filter((l) => !(l.who === 'player' && l.at === asked.at)));
      setDraft(text);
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

  const report = () => {
    const found = reportable(conversation.lines);
    if (found === null) return;
    const line = conversation.lines[found.index];
    if (line === undefined) return;
    setError(null);
    setNotice(null);
    ipc
      .fenekReport(found.question, {
        kind: 'words',
        text: line.text,
        link: line.link,
        title: line.title,
        action: line.action,
        mark: line.mark,
      })
      .then(
        () => {
          keep((lines) => lines.map((l) => (l.mark === line.mark ? { ...l, reported: true } : l)));
          setNotice(t.reported);
        },
        (e: unknown) => {
          setError(t.problems[fenekProblem(e)]);
        },
      );
  };

  const questionBefore = (index: number) =>
    conversation.lines
      .slice(0, index)
      .reverse()
      .find((l) => l.who === 'player')?.text ?? '';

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
  if (reportable(conversation.lines) !== null) {
    entries.push({
      kind: 'item',
      key: 'report',
      label: t.report,
      hint: t.reportHint,
      onSelect: report,
    });
  }
  if (conversation.lines.length > 0) {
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
            clearConversation(account);
            setConversation({ started: Date.now(), lines: [] });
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
        {conversation.lines.map((line, index) => {
          const mine = line.who === 'player';
          const time = messageTime(line.at / 1000);
          return (
            <li
              key={`${String(line.at)} ${String(index)}`}
              className={styles.message}
              data-mine={mine ? 'true' : undefined}
            >
              <p className={styles.meta}>
                <time dateTime={isoTime(line.at / 1000)}>
                  {mine ? t.you({ time }) : t.fenekAt({ time })}
                </time>
              </p>
              <p className={styles.bubble} dir="auto">
                {wordsOf(line)}
              </p>
              {!mine && line.act !== null && (
                <FenekActCard
                  act={line.act}
                  context={{ ...actContext, project: line.project }}
                  instances={instances}
                  hands={hands}
                />
              )}
              {!mine &&
                (line.action !== '' ||
                  line.link !== '' ||
                  line.show !== null ||
                  (line.project !== null && line.act?.kind !== 'install') ||
                  askable(index)) && (
                  <div className={styles.fenekLinks}>
                    {line.project !== null && line.act?.kind !== 'install' && (
                      <Button
                        size="small"
                        onClick={() => {
                          if (line.project !== null) {
                            void ipc.statsFenek('project').catch(() => undefined);
                            onProject({ kind: line.project.kind, slug: line.project.slug });
                          }
                        }}
                      >
                        <Icon name="mods" size={16} />
                        <span dir="auto">{t.openProject({ title: line.project.title })}</span>
                      </Button>
                    )}
                    {(() => {
                      // The project's page stands in for a plain "Open Mods".
                      const action =
                        line.action === '' ||
                        (line.project !== null && line.action === 'open_mods') ? null : (
                          <Button
                            size="small"
                            onClick={() => {
                              if (line.action !== '') {
                                void ipc.statsFenek('action').catch(() => undefined);
                                onAction(line.action, questionBefore(index));
                              }
                            }}
                          >
                            {t.actions[line.action]}
                          </Button>
                        );
                      if (line.show === null) return action;
                      // "Ask the team" stays beside the screen; a plain "Open …" gives way to it.
                      return (
                        <>
                          <ShowButton
                            shot={line.show}
                            onShow={onShow}
                            instead={line.action === 'ask_team' ? null : action}
                          />
                          {line.action === 'ask_team' && action}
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
      {error !== null && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}

      <form
        className={styles.composer}
        onSubmit={(event) => {
          event.preventDefault();
          void send();
        }}
      >
        <div className={styles.composerRow}>
          <EmojiPicker sending={sending} onInsertEmoji={insertEmoji} />
          <textarea
            ref={box}
            className={[forms.input, styles.draft].join(' ')}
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
                void send();
              }
            }}
          />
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
