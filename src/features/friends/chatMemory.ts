import type { ChatMessage } from '../../lib/contracts';

/** The newest messages of the chats seen this run, kept in memory only: a chat opened
 * again shows them at once while it asks for the latest. */
const seen = new Map<string, ChatMessage[]>();
/** Chats kept at most; the one seen longest ago goes first. */
const ROOMS = 20;

/** What the chat showed last this run, if it was seen. */
export function rememberedChat(room: string): ChatMessage[] | undefined {
  return seen.get(room);
}

/** Keeps the newest `keep` messages the chat shows now. */
export function rememberChat(room: string, messages: ChatMessage[], keep: number) {
  seen.delete(room);
  seen.set(room, messages.slice(-keep));
  if (seen.size > ROOMS) {
    const oldest = seen.keys().next().value;
    if (oldest !== undefined) seen.delete(oldest);
  }
}

/** Forgets the chats seen this run (tests start afresh). */
export function forgetChats() {
  seen.clear();
}
