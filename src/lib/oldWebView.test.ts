import { afterEach, describe, expect, it } from 'vitest';

import { addMissing } from './oldWebView';

type Holder = Record<string, unknown>;

const taken: { on: Holder; name: string; was: PropertyDescriptor }[] = [];

/** Takes a built-in away, as an old WebView lacks it, until the test ends. */
function without(on: object, name: string): void {
  const holder = on as Holder;
  const was = Object.getOwnPropertyDescriptor(holder, name);
  if (!was) throw new Error(`${name} is not there to take away`);
  taken.push({ on: holder, name, was });
  Reflect.deleteProperty(holder, name);
}

afterEach(() => {
  for (const { on, name, was } of taken.splice(0).reverse()) {
    Object.defineProperty(on, name, was);
  }
});

describe('the old WebView stand-ins', () => {
  it('are added only where the built-in is missing', () => {
    const at = Object.getOwnPropertyDescriptor(Array.prototype, 'at')?.value as unknown;
    addMissing();
    expect(Object.getOwnPropertyDescriptor(Array.prototype, 'at')?.value).toBe(at);
  });

  it('behave as the built-ins', async () => {
    without(Array.prototype, 'at');
    without(String.prototype, 'at');
    without(Array.prototype, 'flat');
    without(Array.prototype, 'flatMap');
    without(String.prototype, 'replaceAll');
    without(Object, 'hasOwn');
    without(Object, 'fromEntries');
    without(Promise, 'allSettled');
    without(Object.getPrototypeOf(crypto) as object, 'randomUUID');
    addMissing();
    // Everything is read with the stand-ins alone, then the built-ins come back before
    // the checks: the test runner itself needs them.
    let refused = false;
    try {
      'a'.replaceAll(/a/, 'b');
    } catch (error) {
      refused = error instanceof TypeError;
    }
    const settled = Promise.allSettled([Promise.resolve(1), Promise.reject(new Error('no'))]);
    const ids = [crypto.randomUUID(), crypto.randomUUID()];
    const got = {
      lastOf: [1, 2, 3].at(-1),
      past: [1, 2, 3].at(5),
      letter: 'abc'.at(-2),
      flatOnce: [1, [2, [3, [4]]]].flat(),
      flatAll: [1, [2, [3, [4]]]].flat(Infinity),
      flatMapped: [1, 2].flatMap((n) => [n, n * 10]),
      replaced: 'a.b.c'.replaceAll('.', '-'),
      dollar: 'a$b'.replaceAll('$', '$$'),
      pattern: 'aXbx'.replaceAll(/x/gi, '_'),
      own: Object.hasOwn({ a: 1 }, 'a'),
      inherited: Object.hasOwn(Object.create({ a: 1 }) as object, 'a'),
      entries: Object.fromEntries([['a', 1]]),
    };
    for (const { on, name, was } of taken.splice(0).reverse()) {
      Object.defineProperty(on, name, was);
    }
    expect(got).toEqual({
      lastOf: 3,
      past: undefined,
      letter: 'b',
      flatOnce: [1, 2, [3, [4]]],
      flatAll: [1, 2, 3, 4],
      flatMapped: [1, 10, 2, 20],
      replaced: 'a-b-c',
      dollar: 'a$b',
      pattern: 'a_b_',
      own: true,
      inherited: false,
      entries: { a: 1 },
    });
    expect(refused).toBe(true);
    await expect(settled).resolves.toEqual([
      { status: 'fulfilled', value: 1 },
      { status: 'rejected', reason: new Error('no') },
    ]);
    expect(ids[0]).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    expect(ids[1]).not.toBe(ids[0]);
  });
});
