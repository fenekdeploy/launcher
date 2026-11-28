// The Minecraft nick: what the nick window and the players table share. The core
// asks Minecraft (src-tauri/src/nick); the page only says how it went.
import type { NickProblem } from '../../lib/contracts';
import { numberLocale, strings } from '../../lib/strings';

const PROBLEMS: readonly NickProblem[] = [
  'no_account',
  'sign_in',
  'network',
  'rate_limited',
  'taken',
  'not_allowed',
  'too_soon',
  'refused',
  'server',
];

/** Minecraft's own rule for a nick: 3 to 16 of `A-Z a-z 0-9 _`. */
export const NICK_RULE = /^[A-Za-z0-9_]{3,16}$/;
export const NICK_MAX = 16;

/** What a rejection of a `nick_*` command says. */
export function nickProblem(error: unknown): NickProblem {
  return typeof error === 'string' && (PROBLEMS as readonly string[]).includes(error)
    ? (error as NickProblem)
    : 'server';
}

export function nickProblemText(problem: NickProblem): string {
  return strings.accounts.nick.problems[problem];
}

/** The typed text with only what a nick may hold, at most 16 characters: other alphabets,
 * spaces and the rest never reach the field. */
export function nickChars(text: string): string {
  return text.replace(/[^A-Za-z0-9_]/g, '').slice(0, NICK_MAX);
}

/** A day as the interface's language writes it: "12 December". */
export function nickDate(iso: string): string {
  const at = Date.parse(iso);
  if (Number.isNaN(at)) return '';
  return new Date(at).toLocaleDateString(numberLocale(), { day: 'numeric', month: 'long' });
}
