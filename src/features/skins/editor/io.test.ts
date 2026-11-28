import { afterEach, describe, expect, it, vi } from 'vitest';
import { RECENT_MAX, hsvOf, rgbOf, setColors, withRecent, COLOR_SETS } from './color';
import {
  DRAFTS_KEY,
  DRAFTS_MAX,
  type DraftStore,
  type EditorDraft,
  SKIN_MAX_BYTES,
  openImage,
  readDrafts,
  removeDraft,
  saveDraft,
} from './io';

const PNG = 'data:image/png;base64,iVBORw0KGgo=';

function memory(initial: string | null = null): DraftStore & { value: string | null } {
  return {
    value: initial,
    getItem(key) {
      return key === DRAFTS_KEY ? this.value : null;
    },
    setItem(key, value) {
      if (key === DRAFTS_KEY) this.value = value;
    },
  };
}

function draft(id: string, at: number, more: Partial<EditorDraft> = {}): EditorDraft {
  return { id, name: 'Rose', slim: false, size: 64, png: PNG, at, ...more };
}

describe('editor drafts', () => {
  it('keeps, replaces by id and drops the oldest past ten', () => {
    const store = memory();
    for (let i = 0; i < DRAFTS_MAX + 3; i++)
      expect(saveDraft(draft(`draft${String(i).padStart(4, '0')}`, i), store)).toBe(true);
    let drafts = readDrafts(store);
    expect(drafts).toHaveLength(DRAFTS_MAX);
    expect(drafts[0]?.at).toBe(DRAFTS_MAX + 2);
    expect(saveDraft(draft(drafts[3]?.id ?? '', 100, { name: 'Again' }), store)).toBe(true);
    drafts = readDrafts(store);
    expect(drafts).toHaveLength(DRAFTS_MAX);
    expect(drafts[0]?.name).toBe('Again');
    removeDraft(drafts[0]?.id ?? '', store);
    expect(readDrafts(store)).toHaveLength(DRAFTS_MAX - 1);
  });

  it('reads junk as nothing and leaves bad entries out', () => {
    for (const raw of [
      '',
      'not json',
      '{"a":1}',
      'null',
      '42',
      '"text"',
      '[[[[',
      '{"__proto__":{"x":1}}',
    ]) {
      expect(readDrafts(memory(raw))).toEqual([]);
    }
    const bad: unknown[] = [
      null,
      7,
      'draft',
      { ...draft('abcdefgh', 1), id: '../../etc' },
      { ...draft('abcdefgh', 1), id: 'ABCDEFGH' },
      { ...draft('abcdefgh', 1), id: 'short' },
      { ...draft('abcdefgh', 1), name: 'x'.repeat(65) },
      { ...draft('abcdefgh', 1), name: 5 },
      { ...draft('abcdefgh', 1), slim: 'yes' },
      { ...draft('abcdefgh', 1), size: 96 },
      { ...draft('abcdefgh', 1), size: '64' },
      { ...draft('abcdefgh', 1), png: 'javascript:alert(1)' },
      { ...draft('abcdefgh', 1), png: 'data:text/html;base64,PHNjcmlwdD4=' },
      {
        ...draft('abcdefgh', 1),
        png: `data:image/png;base64,${'A'.repeat(Math.ceil((SKIN_MAX_BYTES * 4) / 3) + 8)}`,
      },
      { ...draft('abcdefgh', 1), at: Number.NaN },
      { ...draft('abcdefgh', 1), at: '1' },
      { ...draft('abcdefgh', 1), size: 512 },
      { ...draft('abcdefgh', 1), frameMs: [100] },
      { ...draft('abcdefgh', 1), frameMs: [100, 49] },
      { ...draft('abcdefgh', 1), frameMs: [100, 10_001] },
      { ...draft('abcdefgh', 1), frameMs: [100, 100.5] },
      { ...draft('abcdefgh', 1), frameMs: [100, '100'] },
      { ...draft('abcdefgh', 1), frameMs: Array.from({ length: 33 }, () => 100) },
      { ...draft('abcdefgh', 1), frameMs: '100,100' },
    ];
    const good = draft('goodgood', 5, { name: '<img src=x onerror=alert(1)>' });
    const moving = draft('movingmo', 4, { size: 256, frameMs: [2600, 140] });
    const drafts = readDrafts(memory(JSON.stringify([...bad, good, moving])));
    expect(drafts).toEqual([good, moving]);
  });

  it('refuses a bad draft and storage that throws', () => {
    const store = memory();
    expect(saveDraft({ ...draft('abcdefgh', 1), png: 'data:image/gif;base64,R0lG' }, store)).toBe(
      false,
    );
    expect(store.value).toBeNull();
    const full: DraftStore = {
      getItem: () => null,
      setItem: () => {
        throw new Error('QuotaExceededError');
      },
    };
    expect(saveDraft(draft('abcdefgh', 1), full)).toBe(false);
    expect(saveDraft(draft('abcdefgh', 1), null)).toBe(false);
    expect(readDrafts(null)).toEqual([]);
    expect(() => {
      removeDraft('abcdefgh', full);
    }).not.toThrow();
  });
});

describe('editor colour', () => {
  it('goes to HSV and back', () => {
    for (const c of [
      { r: 0, g: 0, b: 0, a: 255 },
      { r: 255, g: 255, b: 255, a: 255 },
      { r: 242, g: 193, b: 46, a: 255 },
      { r: 12, g: 200, b: 99, a: 128 },
      { r: 90, g: 10, b: 240, a: 0 },
    ]) {
      expect(rgbOf(hsvOf(c), c.a)).toEqual(c);
    }
  });

  it('bounds what it is given', () => {
    expect(rgbOf({ h: -30, s: 2, v: -1 })).toEqual({ r: 0, g: 0, b: 0, a: 255 });
    expect(rgbOf({ h: 720, s: 1, v: 1 })).toEqual({ r: 255, g: 0, b: 0, a: 255 });
  });

  it('has six shades in each set and keeps recent colours once each', () => {
    for (const set of COLOR_SETS) expect(setColors(set)).toHaveLength(6);
    const red = { r: 255, g: 0, b: 0, a: 255 };
    const blue = { r: 0, g: 0, b: 255, a: 255 };
    let recent = withRecent([], red);
    recent = withRecent(recent, blue);
    recent = withRecent(recent, red);
    expect(recent).toEqual([red, blue]);
    for (let i = 0; i < 40; i++) recent = withRecent(recent, { r: i, g: 0, b: 0, a: 255 });
    expect(recent).toHaveLength(RECENT_MAX);
  });
});

describe('openImage', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  function installCanvasMock(sourcePixels: Uint8ClampedArray, sourceWidth: number) {
    if (typeof ImageData === 'undefined') {
      vi.stubGlobal(
        'ImageData',
        class {
          data: Uint8ClampedArray;
          width: number;
          height: number;
          constructor(data: Uint8ClampedArray, width: number, height: number) {
            this.data = data;
            this.width = width;
            this.height = height;
          }
        },
      );
    }
    const buffers = new WeakMap<HTMLCanvasElement, Uint8ClampedArray>();
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (
      this: HTMLCanvasElement,
    ) {
      const getBuf = () => {
        let buf = buffers.get(this);
        if (buf === undefined || buf.length !== this.width * this.height * 4) {
          buf = new Uint8ClampedArray(this.width * this.height * 4);
          buffers.set(this, buf);
        }
        return buf;
      };
      return {
        imageSmoothingEnabled: false,
        drawImage: () => {
          const buf = getBuf();
          buf.set(sourcePixels.subarray(0, buf.length));
        },
        putImageData: (img: { data: Uint8ClampedArray }) => {
          const buf = getBuf();
          buf.set(img.data.subarray(0, buf.length));
        },
        getImageData: (x: number, y: number, w: number, h: number) => {
          const buf = getBuf();
          const out = new Uint8ClampedArray(w * h * 4);
          const stride = this.width || sourceWidth;
          for (let row = 0; row < h; row++) {
            const from = ((y + row) * stride + x) * 4;
            out.set(buf.subarray(from, from + w * 4), row * w * 4);
          }
          return { data: out, width: w, height: h };
        },
      } as unknown as CanvasRenderingContext2D;
    });
  }

  it('detects slim arms on multi-frame animated skin strips', () => {
    // 2 frames of 64x64 (64x128 strip): opaque everywhere except the slim arm strip on frame 0.
    const slimStrip = new Uint8ClampedArray(64 * 128 * 4).fill(255);
    // Clear pixel (50, 16) in frame 0 (part of the classic-only arm column checked by looksSlim).
    slimStrip[(16 * 64 + 50) * 4 + 3] = 0;
    installCanvasMock(slimStrip, 64);
    const openedSlim = openImage({ width: 64, height: 128 } as HTMLImageElement);
    expect(openedSlim).not.toBeNull();
    expect(openedSlim?.frames).toHaveLength(2);
    expect(openedSlim?.slim).toBe(true);

    // Classic 2-frame strip: all arm pixels opaque.
    const classicStrip = new Uint8ClampedArray(64 * 128 * 4).fill(255);
    installCanvasMock(classicStrip, 64);
    const openedClassic = openImage({ width: 64, height: 128 } as HTMLImageElement);
    expect(openedClassic).not.toBeNull();
    expect(openedClassic?.frames).toHaveLength(2);
    expect(openedClassic?.slim).toBe(false);
  });
});
