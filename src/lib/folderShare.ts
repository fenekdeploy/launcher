// A favourites folder shared with friends (stage 3): a chat message holding the
// folder's code alone. The card in the chat reads the folder from the catalog by the
// code, never from the message's text.
//
//   🔖 F4QK7MZR

import { SHARE_CODE } from './siteLinks';

const PREFIX = '🔖 ';

/** The message that shares the folder of `code`. */
export function folderShareBody(code: string): string {
  return `${PREFIX}${code}`;
}

/** The folder's code a message shares, or null when the message is something else. */
export function parseFolderShare(body: string): string | null {
  if (!body.startsWith(PREFIX)) return null;
  const code = body.slice(PREFIX.length);
  return SHARE_CODE.test(code) ? code : null;
}
