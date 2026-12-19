import { afterEach, describe, expect, it } from 'vitest';
import { forgetChats, rememberDraft, rememberedDraft } from './chatMemory';

afterEach(() => {
  forgetChats();
});

describe('chat drafts', () => {
  it('keeps the words not sent for each chat until wiped, and only the newest chats', () => {
    rememberDraft('a', 'hello');
    rememberDraft('b', 'hi');
    expect(rememberedDraft('a')).toBe('hello');
    expect(rememberedDraft('b')).toBe('hi');
    rememberDraft('a', '');
    expect(rememberedDraft('a')).toBe('');
    for (let i = 0; i < 25; i += 1) rememberDraft(`room${String(i)}`, 'x');
    expect(rememberedDraft('b')).toBe('');
    expect(rememberedDraft('room24')).toBe('x');
  });
});
