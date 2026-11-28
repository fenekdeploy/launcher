// A server shared with friends: a chat message with the server's number
// and a link to its page on the site. The number is the catalog's (`1042`) or an
// ad's with an `a` (`a77`). The card in the chat and the page read the server by
// that number, never from the message's text, so a message cannot pass off another
// address as a known server.
//
//   🖥 server 1042

import { sitePageUrl } from './sitePage';

/** A shared server's number: the catalog's, or an ad's after `a`. */
export const SHARED_SERVER = /^a?[1-9][0-9]{0,11}$/;

const PREFIX = '🖥 server ';

/** What a shared number names. */
export type SharedServer = { kind: 'listing'; id: string } | { kind: 'ad'; id: string };

export function sharedServerOf(number: string): SharedServer | null {
  if (!SHARED_SERVER.test(number)) return null;
  return number.startsWith('a')
    ? { kind: 'ad', id: number.slice(1) }
    : { kind: 'listing', id: number };
}

/** The number a shared server goes by: `1042` or `a77`. */
export function sharedNumber(server: SharedServer): string {
  return server.kind === 'ad' ? `a${server.id}` : server.id;
}

export function serverShareBody(server: SharedServer): string {
  return `${PREFIX}${sharedNumber(server)}`;
}

/** The server a message shares, or null when the message is something else. */
export function parseServerShare(body: string): SharedServer | null {
  if (!body.startsWith(PREFIX)) return null;
  return sharedServerOf(body.slice(PREFIX.length));
}

/** A catalog server's page to play with its build on the site. */
export function playPageUrl(number: string, language: string): string {
  return sitePageUrl(language, `play/${number}`);
}

/** The server's page on the site, in the launcher's language when the site has it. */
export function serverPageUrl(server: SharedServer, language: string): string {
  return sitePageUrl(language, `server/${sharedNumber(server)}`);
}
