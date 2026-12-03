import { beforeEach, describe, expect, it } from 'vitest';
import {
  ALLOWED_UNICODE_REACTIONS,
  applyReaction,
  EMOTE_FALLBACKS,
  emoteFallback,
  emoteUrl,
  isEmoteId,
  isJumboEmoji,
  isReactionEmoji,
  QUICK_REACTIONS,
  recentEmojis,
  rememberEmoji,
  STICKER_CATEGORIES,
  UNICODE_CATEGORIES,
} from './emotes';

describe('friends chat emotes catalog and helpers', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it('has 300 unique Fenek/Minecraft sticker emotes across categories with fallbacks', () => {
    const fallbackIds = Object.keys(EMOTE_FALLBACKS);
    expect(fallbackIds).toHaveLength(300);

    const seen = new Set<string>();
    for (const cat of STICKER_CATEGORIES) {
      expect(cat.items.length).toBeGreaterThan(0);
      expect(isEmoteId(cat.icon)).toBe(true);
      for (const id of cat.items) {
        expect(isEmoteId(id)).toBe(true);
        expect(isReactionEmoji(id)).toBe(true);
        expect(seen.has(id)).toBe(false);
        seen.add(id);
      }
    }
    expect(seen.size).toBe(300);
    expect(isEmoteId('fenek_hi')).toBe(true);
    expect(isEmoteId('unknown_sticker')).toBe(false);
    expect(emoteUrl('fenek_hi')).toBe('/emotes/fenek_hi.webp');
    expect(emoteFallback('fenek_hi')).toBeTruthy();
    expect(emoteFallback('unknown_sticker')).toBe('🦊');
  });

  it('allows kid-safe quick reactions and rejects unapproved strings', () => {
    expect(QUICK_REACTIONS).toHaveLength(6);
    for (const emoji of QUICK_REACTIONS) {
      expect(isReactionEmoji(emoji)).toBe(true);
    }
    expect(ALLOWED_UNICODE_REACTIONS.length).toBeGreaterThanOrEqual(60);
    expect(UNICODE_CATEGORIES.length).toBeGreaterThanOrEqual(4);
    expect(isReactionEmoji('❤️')).toBe(true);
    expect(isReactionEmoji('play_gg')).toBe(true);
    expect(isReactionEmoji('hello')).toBe(false);
    expect(isReactionEmoji('<script>')).toBe(false);
  });

  it('detects 1 to 3 emoji-only messages as Jumboji', () => {
    expect(isJumboEmoji('❤️')).toBe(true);
    expect(isJumboEmoji('😂 🔥 💎')).toBe(true);
    expect(isJumboEmoji('⛏️⚔️')).toBe(true);
    expect(isJumboEmoji('😂😂😂😂')).toBe(false);
    expect(isJumboEmoji('gg 🔥')).toBe(false);
    expect(isJumboEmoji('123')).toBe(false);
    expect(isJumboEmoji('   ')).toBe(false);
  });

  it('applies reaction additions and removals immutably', () => {
    const a = '00000000-0000-4000-8000-000000000001';
    const b = '00000000-0000-4000-8000-000000000002';
    const step1 = applyReaction(undefined, '❤️', a, true);
    expect(step1).toEqual([{ emoji: '❤️', users: [a] }]);

    // Idempotent duplicate add.
    expect(applyReaction(step1, '❤️', a, true)).toEqual([{ emoji: '❤️', users: [a] }]);

    const step2 = applyReaction(step1, '❤️', b, true);
    expect(step2).toEqual([{ emoji: '❤️', users: [a, b] }]);
    expect(step1).toEqual([{ emoji: '❤️', users: [a] }]);

    const step3 = applyReaction(step2, '❤️', a, false);
    expect(step3).toEqual([{ emoji: '❤️', users: [b] }]);

    const step4 = applyReaction(step3, '❤️', b, false);
    expect(step4).toEqual([]);
  });

  it('remembers recent emojis in order without duplicates', () => {
    const initial = recentEmojis();
    expect(initial.length).toBeGreaterThan(0);
    const next = rememberEmoji('🏆');
    expect(next[0]).toBe('🏆');
    expect(next.filter((e) => e === '🏆')).toHaveLength(1);
    expect(recentEmojis()[0]).toBe('🏆');
  });
});
