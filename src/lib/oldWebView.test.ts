import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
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
    without(String.prototype, 'trimStart');
    without(String.prototype, 'trimEnd');
    without(Element.prototype, 'toggleAttribute');
    without(Object.getPrototypeOf(crypto) as object, 'randomUUID');
    addMissing();
    const box = document.createElement('div');
    const toggled = [
      box.toggleAttribute('hidden'),
      box.hasAttribute('hidden'),
      box.toggleAttribute('hidden', true),
      box.toggleAttribute('hidden'),
      box.hasAttribute('hidden'),
    ];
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
      start: ' \u00a0a b '.trimStart(),
      end: ' a b \t\n'.trimEnd(),
      toggled,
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
      start: 'a b ',
      end: ' a b',
      toggled: [true, true, true, false, false],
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

describe('the old WebView fallbacks of Intl', () => {
  it('say times and lists in the catalog words without the built-ins', async () => {
    const { relativeFormat } = await import('./time');
    const { joinList, listOf } = await import('./strings');
    without(Intl, 'RelativeTimeFormat');
    without(Intl, 'ListFormat');
    const time = relativeFormat('en');
    const got = [
      time.format(0, 'second'),
      time.format(-1, 'day'),
      time.format(-5, 'minute'),
      time.format(-1, 'hour'),
      time.format(2, 'day'),
      time.format(1, 'day'),
      joinList(['Kira', 'Tim', 'Alex']),
      listOf(['4 mods', '12 configs']),
    ];
    for (const { on, name, was } of taken.splice(0).reverse()) {
      Object.defineProperty(on, name, was);
    }
    expect(got).toEqual([
      'now',
      'yesterday',
      '5 minutes ago',
      '1 hour ago',
      'in 2 days',
      'tomorrow',
      'Kira, Tim, Alex',
      '4 mods, 12 configs',
    ]);
  });
});

/** The launcher's own code, without its tests. */
function sources(folder: string): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return sources(path);
    return /\.tsx?$/.test(path) && !path.includes('.test.') ? [path] : [];
  });
}

describe('regular expressions', () => {
  // One that the WebView does not know stops the whole file at its first line, and no
  // stand-in can help: Chrome 64 knows the letter categories, not the emoji properties of
  // 71 and later, the `v` flag or inline flags; Safari before 16.4 has no lookbehind.
  it('use only what the oldest webviews know', () => {
    const known = /^(?:[LMNPSZC][a-z]?|Script=\w+)$/;
    const found = sources(resolve(__dirname, '..')).flatMap((path) => {
      const text = readFileSync(path, 'utf8');
      const properties = [...text.matchAll(/\\p\{([^}]*)\}/gi)].map((m) => m[1] ?? '');
      const wrong = properties.filter((name) => !known.test(name));
      if (/\(\?<[=!]/.test(text)) wrong.push('lookbehind');
      if (/\(\?[ims]*-?[ims]+:/.test(text)) wrong.push('inline flags');
      return wrong.map((what) => `${path}: ${what}`);
    });
    expect(found).toEqual([]);
  });
});
