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

/** What the player was writing in each chat and has not sent, in memory only: leaving
 * a chat (Back from the emoji panel, another chat) keeps it for the way back. */
const drafts = new Map<string, string>();

/** The words not sent yet in this chat, or none. */
export function rememberedDraft(room: string): string {
  return drafts.get(room) ?? '';
}

/** Keeps the words not sent yet; empty forgets them. */
export function rememberDraft(room: string, text: string) {
  drafts.delete(room);
  if (text === '') return;
  drafts.set(room, text);
  if (drafts.size > ROOMS) {
    const oldest = drafts.keys().next().value;
    if (oldest !== undefined) drafts.delete(oldest);
  }
}

/** Forgets the chats seen this run (tests start afresh). */
export function forgetChats() {
  seen.clear();
  drafts.clear();
}
