import catalog from '../../../shared/chat-emotes.json';
import type { MessageReaction } from '../../lib/contracts';

export interface EmoteCategory {
  readonly id: string;
  readonly icon: string;
  readonly items: readonly string[];
}

export const QUICK_REACTIONS: readonly string[] = catalog.quick;
export const ALLOWED_UNICODE_REACTIONS: readonly string[] = catalog.reactions;
export const UNICODE_CATEGORIES: readonly EmoteCategory[] = catalog.unicodeCategories;
export const STICKER_CATEGORIES: readonly EmoteCategory[] = catalog.stickerCategories;
export const EMOTE_FALLBACKS: Readonly<Record<string, string>> = catalog.fallbacks;

const EMOTE_SET = new Set(Object.keys(EMOTE_FALLBACKS));
const REACTION_SET = new Set([...ALLOWED_UNICODE_REACTIONS, ...EMOTE_SET]);
const RECENT_KEY = 'friends.recent-emojis';
const RECENT_MAX = 24;
const DEFAULT_RECENT: readonly string[] = [
  '😂',
  '🔥',
  '❤️',
  '👍',
  '💎',
  '⛏️',
  '🦊',
  '👑',
  '🎉',
  '😎',
  '⚔️',
  '🐉',
  '✨',
  '🏆',
  '😮',
  '👋',
];

/** Whether `value` is one of the 300 built-in Fenek/Minecraft sticker emote IDs. */
export function isEmoteId(value: string): boolean {
  return EMOTE_SET.has(value);
}

/** Whether `value` is allowed as a reaction (either a kid-safe Unicode emoji or a built-in emote ID). */
export function isReactionEmoji(value: string): boolean {
  return REACTION_SET.has(value);
}

/** Static URL of a built-in WebP emote bundled in `public/emotes/`. */
export function emoteUrl(id: string): string {
  return `/emotes/${id}.webp`;
}

/** Unicode fallback glyph for previews, notifications, and accessible labels. */
export function emoteFallback(id: string): string {
  return EMOTE_FALLBACKS[id] ?? '🦊';
}

// Emoji and the symbols of their blocks, by number: a WebView older than Chrome 71 does
// not know the emoji property and stops the launcher at its start on a pattern with it.
const EMOJI_SEGMENT =
  /[\u00A9\u00AE\u203C\u2049\u2122\u2139\u2194-\u2199\u21A9\u21AA\u231A-\u23FF\u24C2\u25AA-\u25FE\u2600-\u27BF\u2934\u2935\u2B05-\u2B55\u3030\u303D\u3297\u3299\u{1F000}-\u{1FAFF}]/u;
const HAS_WORD_CHAR = /[\p{L}\p{N}]/u;

/** Splits text into user-perceived grapheme clusters using Intl.Segmenter when available. */
function graphemes(text: string): string[] {
  if (typeof Intl !== 'undefined' && 'Segmenter' in Intl) {
    const seg = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
    return [...seg.segment(text)].map((s) => s.segment);
  }
  return Array.from(text);
}

/**
 * True when a plain message contains only 1 to 3 emojis (and optional spaces),
 * so the chat renders it large (Jumboji) without a heavy bubble frame.
 */
export function isJumboEmoji(body: string): boolean {
  const trimmed = body.trim();
  if (trimmed.length === 0 || trimmed.length > 48 || HAS_WORD_CHAR.test(trimmed)) return false;
  const parts = graphemes(trimmed).filter((g) => g.trim().length > 0);
  if (parts.length === 0 || parts.length > 3) return false;
  return parts.every((g) => EMOJI_SEGMENT.test(g));
}

/** Applies a single reaction add/remove immutably to a message's reaction groups. */
export function applyReaction(
  current: readonly MessageReaction[] | undefined,
  emoji: string,
  account: string,
  added: boolean,
): MessageReaction[] {
  const groups = (current ?? []).map((g) => ({ emoji: g.emoji, users: [...g.users] }));
  const existing = groups.find((g) => g.emoji === emoji);
  if (added) {
    if (existing !== undefined) {
      if (!existing.users.includes(account)) existing.users.push(account);
    } else {
      groups.push({ emoji, users: [account] });
    }
    return groups;
  }
  if (existing === undefined) return groups;
  existing.users = existing.users.filter((u) => u !== account);
  return groups.filter((g) => g.users.length > 0);
}

/** Recently inserted Unicode emojis from localStorage, falling back to kid-favorite defaults. */
export function recentEmojis(): string[] {
  try {
    const raw = window.localStorage.getItem(RECENT_KEY);
    if (raw === null) return [...DEFAULT_RECENT];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [...DEFAULT_RECENT];
    const valid = parsed.filter((x): x is string => typeof x === 'string' && x.length > 0);
    return valid.length > 0 ? valid.slice(0, RECENT_MAX) : [...DEFAULT_RECENT];
  } catch {
    return [...DEFAULT_RECENT];
  }
}

/** Records a Unicode emoji at the front of the recently-used list. */
export function rememberEmoji(emoji: string): string[] {
  const next = [emoji, ...recentEmojis().filter((e) => e !== emoji)].slice(0, RECENT_MAX);
  try {
    window.localStorage.setItem(RECENT_KEY, JSON.stringify(next));
  } catch {
    // Storage unavailable: keep working in memory.
  }
  return next;
}
