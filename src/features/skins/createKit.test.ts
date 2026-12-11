import { describe, expect, it } from 'vitest';
import { type CreateSession, CreateSessionStore } from './createKit';

const session = (accountId: string): CreateSession => ({
  accountId,
  text: 'star knight',
  what: 'set',
  style: '',
  arms: 'classic',
  colors: [],
  freedom: 'close',
  finish: { size: 64, animation: 'none' },
  capeFinish: { size: 64, animation: 'none' },
  variants: [],
  earlier: [],
  tuning: null,
  asking: null,
  refusal: null,
  tried: null,
  returnToCreate: false,
});

describe('the Create session carried over a sign-in', () => {
  it('goes to the signed-in account and reopens Create', () => {
    const store = new CreateSessionStore();
    store.set(session(''));
    const carried = store.carry('', 'acct-a');
    expect(carried).toMatchObject({
      accountId: 'acct-a',
      text: 'star knight',
      returnToCreate: true,
    });
    expect(store.get('acct-a')).toBe(carried);
  });

  it('carries nothing that is not the one asked for', () => {
    const store = new CreateSessionStore();
    store.set(session('acct-b'));
    expect(store.carry('', 'acct-a')).toBeNull();
    expect(store.get('acct-a')).toBeNull();
  });
});
