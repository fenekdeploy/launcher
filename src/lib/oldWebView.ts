// What the launcher's code calls that an old Android WebView (Chrome 64 to 92) lacks,
// added only where it is missing: a phone that never updated its WebView (Firebase Test
// Lab's Pixel 3 on Android 9) otherwise stops at the first call. The build lowers the
// code's syntax to Chrome 64 for Android (vite.config.ts); these are the library calls
// it cannot lower. `Intl.RelativeTimeFormat` and `Intl.ListFormat` fall back where they are
// used instead (`relativeFormat` in time.ts, `joinList` and `listOf` in strings.ts). Newer
// WebViews and the computer's have them all, so nothing changes there. `oldWebView.test.ts` checks each one with the built-in taken away.

type Loose = Record<string, unknown>;

function define(target: object, name: string, value: unknown): void {
  if (name in target) return;
  Object.defineProperty(target, name, { value, writable: true, configurable: true });
}

/** Adds each call that is missing; the launcher's entry runs it before anything else. */
export function addMissing(): void {
  define(Array.prototype, 'at', function at(this: unknown[], index: number) {
    const i = Math.trunc(index) || 0;
    const k = i < 0 ? this.length + i : i;
    return k >= 0 && k < this.length ? this[k] : undefined;
  });
  define(String.prototype, 'at', function at(this: string, index: number) {
    const i = Math.trunc(index) || 0;
    const k = i < 0 ? this.length + i : i;
    return k >= 0 && k < this.length ? this.charAt(k) : undefined;
  });

  define(Array.prototype, 'flat', function flat(this: unknown[], depth = 1): unknown[] {
    const out: unknown[] = [];
    const add = (items: unknown[], left: number) => {
      for (const item of items) {
        if (Array.isArray(item) && left > 0) add(item, left - 1);
        else out.push(item);
      }
    };
    add(this, Math.trunc(depth) || 0);
    return out;
  });
  define(
    Array.prototype,
    'flatMap',
    function flatMap(
      this: unknown[],
      map: (item: unknown, index: number, all: unknown[]) => unknown,
      self?: unknown,
    ): unknown[] {
      const out: unknown[] = [];
      this.forEach((item, index, all) => {
        const value = map.call(self, item, index, all);
        if (Array.isArray(value)) out.push(...(value as unknown[]));
        else out.push(value);
      });
      return out;
    },
  );

  define(
    String.prototype,
    'replaceAll',
    function replaceAll(
      this: string,
      pattern: string | RegExp,
      replacement: string | ((match: string, ...rest: unknown[]) => string),
    ): string {
      if (pattern instanceof RegExp) {
        if (!pattern.flags.includes('g')) {
          throw new TypeError('replaceAll must be called with a global RegExp');
        }
        return this.replace(pattern, replacement as string);
      }
      const escaped = pattern.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      return this.replace(new RegExp(escaped, 'g'), replacement as string);
    },
  );

  // Chrome 66.
  define(String.prototype, 'trimStart', function trimStart(this: string) {
    return this.replace(/^[\s\uFEFF\xA0]+/, '');
  });
  define(String.prototype, 'trimEnd', function trimEnd(this: string) {
    return this.replace(/[\s\uFEFF\xA0]+$/, '');
  });

  // Chrome 69.
  if (typeof Element !== 'undefined') {
    define(
      Element.prototype,
      'toggleAttribute',
      function toggleAttribute(this: Element, name: string, force?: boolean): boolean {
        const on = force ?? !this.hasAttribute(name);
        if (on) this.setAttribute(name, '');
        else this.removeAttribute(name);
        return on;
      },
    );
  }

  define(Object, 'hasOwn', (object: object, key: PropertyKey) =>
    Object.prototype.hasOwnProperty.call(object, key),
  );
  define(Object, 'fromEntries', (entries: Iterable<readonly [PropertyKey, unknown]>) => {
    const out: Loose = {};
    for (const [key, value] of entries) out[key as string] = value;
    return out;
  });

  define(Promise, 'allSettled', (items: Iterable<unknown>) =>
    Promise.all(
      Array.from(items, (item) =>
        Promise.resolve(item).then(
          (value) => ({ status: 'fulfilled', value }),
          (reason: unknown) => ({ status: 'rejected', reason }),
        ),
      ),
    ),
  );

  // `window`, not `globalThis`: Chrome 64 to 70 has no `globalThis`.
  if (typeof window !== 'undefined' && typeof window.queueMicrotask !== 'function') {
    define(window, 'queueMicrotask', (task: () => void) => {
      void Promise.resolve().then(task);
    });
  }

  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID !== 'function') {
    define(crypto, 'randomUUID', () => {
      const b = crypto.getRandomValues(new Uint8Array(16));
      b[6] = ((b[6] ?? 0) & 0x0f) | 0x40;
      b[8] = ((b[8] ?? 0) & 0x3f) | 0x80;
      const h = Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
      return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
    });
  }
}

addMissing();
