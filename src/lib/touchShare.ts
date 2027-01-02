// A layout of a phone's touch buttons sent to a friend: one line in words, for a
// launcher that knows no such card, then the layout's own code (`TouchLayout.code`). The
// card is drawn from what the core reads in the code, never from the words.
//
//   My touch controls layout
//   LT2.eNqrVkpUs...

/** The most a chat message holds, as the friends service counts it. */
const MOST = 2000;
const MESSAGE = /^(?:[^\n]{1,120}\n)?(LT[1-9]\.[A-Za-z0-9_-]{8,})\s*$/;

/** The message that shares the layout of `code`, or null when it does not fit in one. */
export function touchShareBody(line: string, code: string): string | null {
  const body = `${line}\n${code}`;
  return body.length > MOST ? null : body;
}

/** The layout's code a message shares, or null when the message is something else. */
export function parseTouchShare(body: string): string | null {
  return MESSAGE.exec(body)?.[1] ?? null;
}
