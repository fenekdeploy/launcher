// The conversation with Fenek, the AI helper in Friends. It is kept only on this
// device, per launcher account: the friends service keeps none of it, and each question
// takes the latest turns with it, Fenek's with the service's marks.

import type {
  FenekAct,
  FenekAction,
  FenekAnswer,
  FenekProject,
  FenekReply,
  FenekShot,
  FenekTurn,
  ModsKind,
} from '../../lib/contracts';
import { actOf } from './fenekActions';
import picture from './fenek.webp';
import { showChat } from './showChat';

/** Fenek's place among the chats; a real chat's id is a UUID. */
export const FENEK = 'fenek';
/** The picture of Fenek in the list and the chat. */
export const FENEK_PICTURE = picture;
/** Characters of a question at most, and of an answer (as the core checks them). */
export const MAX_QUESTION = 500;
const MAX_ANSWER = 700;
const MAX_TITLE = 120;
/** Lines kept on the device; the oldest go first. */
const MAX_LINES = 100;
/** Earlier turns a question takes with it. */
const TURNS = 5;

const ACTIONS: readonly FenekAction[] = [
  'open_mods',
  'open_installations',
  'open_friends',
  'open_settings',
  'open_accounts',
  'ask_team',
];
const KINDS: readonly FenekAnswer['kind'][] = ['words', 'fallback', 'safety', 'off'];

/** One line of the conversation. */
export interface FenekLine {
  who: 'player' | 'fenek';
  /** The player's words, or Fenek's; empty for a fixed text of the catalog. */
  text: string;
  /** When it was said (Unix milliseconds). */
  at: number;
  kind: FenekAnswer['kind'];
  link: string;
  title: string;
  action: FenekAction | '';
  mark: string;
  /** What the player pressed under "Did this help?", or empty. */
  helped: 'yes' | 'no' | '';
  /** The player sent this answer to the team, with what was wrong. */
  reported: boolean;
  /** The player sent the question before this answer to the help's list. */
  suggested: boolean;
  /** The launcher's screen the answer shows ("Show me"), or null. */
  show: FenekShot | null;
  /** The catalog project the answer offers, or null. */
  project: FenekProject | null;
  /** The projects Fenek recommends, at most three. */
  cards: FenekProject[];
  /** What the answer offers to do in the launcher, or null. */
  act: FenekAct | null;
}

export interface FenekConversation {
  /** When the conversation began: the greeting's time. */
  started: number;
  lines: FenekLine[];
  /** When the newest of the team's replies the player cleared with it was written (Unix
   * seconds), or 0: those up to it stay away. */
  cleared: number;
}

const key = (account: string) => `fenek.chat.${account}`;
const TIP_KEY = 'fenek.tipSeen';

const HELP = /^\/(?:[a-z][a-z0-9-]{1,7}\/)?help\/[A-Za-z0-9/_.-]*\/$/;
const MARK = /^[0-9a-f]{32}$/;
/** A guide's name: the core checks it again before it shows anything. */
const GUIDE_NAME = /^[A-Za-z0-9._-]{1,80}$/;

const PROJECT_KINDS: readonly ModsKind[] = [
  'mod',
  'modpack',
  'resourcepack',
  'shader',
  'datapack',
  'world',
];
/** Recommended projects in an answer at most. */
const MAX_CARDS = 3;
const SLUG = /^[a-z0-9_-]{1,64}$/;

/** A catalog project to open, or null for anything else. */
export function projectOf(value: unknown): FenekProject | null {
  if (typeof value !== 'object' || value === null) return null;
  const { kind, slug, title } = value as Record<string, unknown>;
  const known = PROJECT_KINDS.find((k) => k === kind);
  const named = bounded(title, MAX_TITLE);
  return known !== undefined &&
    typeof slug === 'string' &&
    SLUG.test(slug) &&
    named !== null &&
    named.trim() !== '' &&
    !named.includes('\n')
    ? { kind: known, slug, title: named }
    : null;
}

/** The projects an answer recommends, those that fit. */
export function cardsOf(value: unknown): FenekProject[] {
  return Array.isArray(value)
    ? value
        .slice(0, MAX_CARDS)
        .map(projectOf)
        .filter((p) => p !== null)
    : [];
}

/** A screen to show, or null for anything else. */
export function shotOf(value: unknown): FenekShot | null {
  if (typeof value !== 'object' || value === null) return null;
  const { screen, ring } = value as Record<string, unknown>;
  return typeof screen === 'string' &&
    typeof ring === 'string' &&
    GUIDE_NAME.test(screen) &&
    GUIDE_NAME.test(ring)
    ? { screen, ring }
    : null;
}

/** Characters as the core counts them (code points). */
export function charCount(text: string): number {
  return Array.from(text).length;
}

function bounded(value: unknown, max: number): string | null {
  return typeof value === 'string' && value.length <= max * 2 && charCount(value) <= max
    ? value
    : null;
}

/** A stored line, checked again: the storage is the device's, not ours. */
function lineOf(value: unknown): FenekLine | null {
  if (typeof value !== 'object' || value === null) return null;
  const v = value as Record<string, unknown>;
  const who = v.who === 'player' || v.who === 'fenek' ? v.who : null;
  const text = bounded(v.text, who === 'player' ? MAX_QUESTION : MAX_ANSWER);
  const at = typeof v.at === 'number' && Number.isFinite(v.at) ? v.at : null;
  const kind = KINDS.find((k) => k === v.kind) ?? null;
  if (who === null || text === null || at === null || kind === null) return null;
  const link =
    typeof v.link === 'string' && v.link.length <= 200 && HELP.test(v.link) ? v.link : '';
  const title = link === '' ? '' : (bounded(v.title, MAX_TITLE) ?? '');
  return {
    who,
    text: who === 'player' || kind === 'words' ? text : '',
    at,
    kind: who === 'player' ? 'words' : kind,
    link: who === 'fenek' && title !== '' ? link : '',
    title: who === 'fenek' && title !== '' ? title : '',
    action: who === 'fenek' ? (ACTIONS.find((a) => a === v.action) ?? '') : '',
    mark:
      who === 'fenek' && kind === 'words' && typeof v.mark === 'string' && MARK.test(v.mark)
        ? v.mark
        : '',
    helped: who === 'fenek' && (v.helped === 'yes' || v.helped === 'no') ? v.helped : '',
    reported: v.reported === true,
    suggested: who === 'fenek' && v.suggested === true,
    show: who === 'fenek' && kind === 'words' ? shotOf(v.show) : null,
    project: who === 'fenek' && kind === 'words' ? projectOf(v.project) : null,
    cards: who === 'fenek' && kind === 'words' ? cardsOf(v.cards) : [],
    act: who === 'fenek' && kind === 'words' ? actOf(v.act, projectOf(v.project) !== null) : null,
  };
}

/** The account's conversation on this device, or a new one. */
export function loadConversation(account: string, now = Date.now()): FenekConversation {
  try {
    const raw = window.localStorage.getItem(key(account));
    if (raw !== null && raw.length <= 512 * 1024) {
      const value: unknown = JSON.parse(raw);
      if (typeof value === 'object' && value !== null) {
        const v = value as Record<string, unknown>;
        const lines = Array.isArray(v.lines) ? v.lines.slice(-MAX_LINES).map(lineOf) : [];
        if (typeof v.started === 'number' && Number.isFinite(v.started)) {
          return {
            started: v.started,
            lines: lines.filter((l) => l !== null),
            cleared: typeof v.cleared === 'number' && Number.isFinite(v.cleared) ? v.cleared : 0,
          };
        }
      }
    }
  } catch {
    // Storage that cannot be read starts a new conversation.
  }
  return { started: now, lines: [], cleared: 0 };
}

/** Keeps the conversation on this device. */
export function saveConversation(account: string, conversation: FenekConversation) {
  try {
    window.localStorage.setItem(
      key(account),
      JSON.stringify({ ...conversation, lines: conversation.lines.slice(-MAX_LINES) }),
    );
  } catch {
    // A full storage keeps the conversation for this run only.
  }
}

/** Changes the account's conversation as kept on this device, even after its chat
 * closed (an answer that came late), and returns it as it is now. */
export function changeConversation(
  account: string,
  change: (lines: FenekLine[]) => FenekLine[],
): FenekConversation {
  const kept = loadConversation(account);
  const changed = { ...kept, lines: change(kept.lines) };
  saveConversation(account, changed);
  return changed;
}

/** Forgets the account's conversation on this device, with the team's `replies` in it; the
 * new one. */
export function clearConversation(
  account: string,
  replies: readonly FenekReply[],
): FenekConversation {
  const cleared = Math.max(0, ...replies.map((r) => r.at));
  const fresh = { started: Date.now(), lines: [], cleared };
  saveConversation(account, fresh);
  return fresh;
}

/** What the chat shows: the device's lines, each with its place in the conversation, and
 * the team's replies since it was last cleared, by time. */
export function shownLines(
  { lines, cleared }: FenekConversation,
  replies: readonly FenekReply[],
): ({ at: number; line: FenekLine; index: number } | { at: number; reply: FenekReply })[] {
  return [
    ...lines.map((line, index) => ({ at: line.at, line, index })),
    ...replies
      .filter((reply) => reply.at > cleared)
      .map((reply) => ({ at: reply.at * 1000, reply })),
  ].sort((a, b) => a.at - b.at);
}

/** The latest turns a question takes with it: the player's, and Fenek's own words. */
export function earlierTurns(lines: readonly FenekLine[]): FenekTurn[] {
  return lines
    .filter((l) => l.who === 'player' || (l.kind === 'words' && l.mark !== ''))
    .slice(-TURNS)
    .map((l) => ({ who: l.who, text: l.text, mark: l.mark }));
}

/** Fenek's line of an answer. */
export function answerLine(answer: FenekAnswer, at: number): FenekLine {
  const words = answer.kind === 'words';
  return {
    who: 'fenek',
    text: words ? answer.text : '',
    at,
    kind: answer.kind,
    link: words ? answer.link : '',
    title: words ? answer.title : '',
    action: words ? answer.action : '',
    mark: words ? answer.mark : '',
    helped: '',
    reported: false,
    suggested: false,
    show: words ? shotOf(answer.show) : null,
    project: words ? projectOf(answer.project) : null,
    cards: words ? cardsOf(answer.cards) : [],
    act: words ? actOf(answer.act, projectOf(answer.project) !== null) : null,
  };
}

/** Whether "Did this help?" stands under the line at `index`: the conversation's last
 * line, an answer in Fenek's own words that the player has not said "Yes" to. */
export function asksHelped(lines: readonly FenekLine[], index: number): boolean {
  const line = lines[index];
  return (
    line !== undefined &&
    index === lines.length - 1 &&
    line.who === 'fenek' &&
    line.kind === 'words' &&
    line.mark !== '' &&
    line.helped !== 'yes'
  );
}

/** Whether the player put the tip away. */
export function tipSeen(): boolean {
  try {
    return window.localStorage.getItem(TIP_KEY) === '1';
  } catch {
    return false;
  }
}

export function putTipAway() {
  try {
    window.localStorage.setItem(TIP_KEY, '1');
  } catch {
    // Shown again next time.
  }
}

/** What another screen hands to Fenek's chat: the question to write in, and what Fenek
 * already said about it there (the crash card's answer), or empty. */
export interface Handed {
  question: string;
  said: string;
}

let waiting: Handed | null = null;

/** Opens the chat with Fenek with `question` written in, for the player to send; `said`,
 * Fenek's answer on another screen, joins the conversation as Fenek's words without a
 * mark, so it is shown but never sent back as Fenek's. */
export function askFenek(question: string, said = '') {
  waiting = {
    question: Array.from(question).slice(0, MAX_QUESTION).join(''),
    said: bounded(said, MAX_ANSWER) ?? '',
  };
  showChat(FENEK);
}

/** What another screen handed over, left in place until `takeHanded`. */
export function handed(): Handed | null {
  return waiting;
}

/** Takes what was handed over, once: false when it was already taken. */
export function takeHanded(value: Handed): boolean {
  if (waiting !== value) return false;
  waiting = null;
  return true;
}

/** Fenek's words said on another screen, as a line of the conversation. */
export function saidLine(text: string, at: number): FenekLine | null {
  return lineOf({ who: 'fenek', text, at, kind: 'words' });
}
