import { afterEach, describe, expect, it, vi } from 'vitest';
import { crc32, glowOf, withGlow } from './editor/glow';
import { type Pixels, fixTexture, framesOf, slimArms } from './fixTexture';
import { fixPicked, pickedFormat, pictureSize, pngName } from './fixFile';

type Rgba = [number, number, number, number];

function picture(width: number, height: number): Pixels {
  return { width, height, data: new Uint8ClampedArray(width * height * 4) };
}

function put(p: Pixels, x: number, y: number, c: Rgba) {
  p.data.set(c, (y * p.width + x) * 4);
}

function get(p: Pixels, x: number, y: number): Rgba {
  const i = (y * p.width + x) * 4;
  return [p.data[i] ?? 0, p.data[i + 1] ?? 0, p.data[i + 2] ?? 0, p.data[i + 3] ?? 0];
}

function rect(p: Pixels, x: number, y: number, w: number, h: number, c: Rgba) {
  for (let yy = y; yy < y + h; yy++) for (let xx = x; xx < x + w; xx++) put(p, xx, yy, c);
}

/** The faces of a box on the 64-wide layout, as fixTexture reads them. */
function faces(u: number, v: number, w: number, h: number, d: number) {
  return [
    [u + d, v, w, d],
    [u + d + w, v, w, d],
    [u, v + d, d, h],
    [u + d, v + d, w, h],
    [u + d + w, v + d, d, h],
    [u + 2 * d + w, v + d, w, h],
  ] as const;
}

const BASE = [
  [0, 0, 8, 8, 8],
  [16, 16, 8, 12, 4],
  [40, 16, 4, 12, 4],
  [0, 16, 4, 12, 4],
  [32, 48, 4, 12, 4],
  [16, 48, 4, 12, 4],
] as const;

/** A classic 64×64 skin: every base face drawn, a pattern so pixels differ. */
function skin(): Pixels {
  const p = picture(64, 64);
  BASE.forEach(([u, v, w, h, d], box) => {
    for (const [x, y, fw, fh] of faces(u, v, w, h, d)) {
      for (let yy = y; yy < y + fh; yy++) {
        for (let xx = x; xx < x + fw; xx++)
          put(p, xx, yy, [box * 40, (xx * 3) % 256, (yy * 5) % 256, 255]);
      }
    }
  });
  return p;
}

/** `p` drawn `k` times larger, each pixel a k×k square. */
function upscaled(p: Pixels, k: number): Pixels {
  const out = picture(p.width * k, p.height * k);
  for (let y = 0; y < out.height; y++) {
    for (let x = 0; x < out.width; x++)
      put(out, x, y, get(p, Math.floor(x / k), Math.floor(y / k)));
  }
  return out;
}

/** A cape on the 64×32 layout: the cape part only. */
function cape(scale = 1): Pixels {
  const p = picture(64 * scale, 32 * scale);
  rect(p, 0, 0, 22 * scale, 17 * scale, [200, 20, 20, 255]);
  return p;
}

describe('fixTexture', () => {
  it('leaves a right skin as it is', () => {
    const s = skin();
    const fixed = fixTexture('skin', s);
    expect(fixed.ok && fixed.changed).toBe(false);
    if (fixed.ok) expect(fixed.pixels.data).toEqual(s.data);
  });

  it('brings an upscaled skin back to 64 exactly', () => {
    const s = skin();
    const fixed = fixTexture('skin', upscaled(s, 10));
    expect(fixed.ok).toBe(true);
    if (!fixed.ok) return;
    expect([fixed.pixels.width, fixed.pixels.height]).toEqual([64, 64]);
    expect(fixed.pixels.data).toEqual(s.data);
    expect(fixed.notes).toContainEqual({ kind: 'scaled', from: '640×640', to: '64×64' });
  });

  it('makes a detailed 1024 skin 512, a 192 one in squares 64', () => {
    const hd = upscaled(skin(), 16);
    for (let i = 0; i < hd.data.length; i += 4)
      if (hd.data[i + 3] === 255) hd.data[i] = (i / 4) % 256;
    const big = fixTexture('skin', hd);
    expect(big.ok && [big.pixels.width, big.pixels.height]).toEqual([512, 512]);
    const squares = fixTexture('skin', upscaled(skin(), 3));
    expect(squares.ok && squares.pixels.data).toEqual(skin().data);
  });

  it('crops the empty space a larger canvas left', () => {
    const s = skin();
    const canvas = picture(100, 80);
    for (let y = 0; y < 64; y++) canvas.data.set(s.data.subarray(y * 256, y * 256 + 256), y * 400);
    const fixed = fixTexture('skin', canvas);
    expect(fixed.ok).toBe(true);
    if (!fixed.ok) return;
    expect(fixed.pixels.data).toEqual(s.data);
    expect(fixed.notes).toEqual([{ kind: 'cropped', from: '100×80', to: '64×64' }]);
  });

  it('puts OptiFine capes on the 64×32 canvas at their scale', () => {
    for (const [w, h, to] of [
      [46, 22, '64×32'],
      [92, 44, '128×64'],
      [22, 17, '64×32'],
    ] as const) {
      const p = picture(w, h);
      rect(p, 0, 0, w, h, [10, 10, 200, 255]);
      const fixed = fixTexture('cape', p);
      expect(fixed.ok).toBe(true);
      if (!fixed.ok) continue;
      expect(fixed.notes[0]).toEqual({ kind: 'capeCanvas', from: `${String(w)}×${String(h)}`, to });
      expect(get(fixed.pixels, 0, 0)).toEqual([10, 10, 200, 255]);
      expect(get(fixed.pixels, fixed.pixels.width - 1, 0)[3]).toBe(0);
    }
  });

  it('cuts a leftover piece under the frames', () => {
    const strip = picture(64, 64 * 3 + 10);
    const s = skin();
    for (let f = 0; f < 3; f++) strip.data.set(s.data, f * 64 * 64 * 4);
    rect(strip, 0, 192, 64, 10, [1, 2, 3, 255]);
    const fixed = fixTexture('skin', strip);
    expect(fixed.ok && [fixed.pixels.height, framesOf('skin', 64, fixed.pixels.height)]).toEqual([
      192, 3,
    ]);
  });

  it('fills holes of a base face from its neighbours, not empty faces', () => {
    const s = skin();
    put(s, 10, 10, [0, 0, 0, 0]); // the head's front
    rect(s, 24, 8, 8, 8, [0, 0, 0, 0]); // the head's back, empty whole
    const fixed = fixTexture('skin', s);
    expect(fixed.ok).toBe(true);
    if (!fixed.ok) return;
    expect(get(fixed.pixels, 10, 10)[3]).toBe(255);
    expect([
      get(fixed.pixels, 9, 10),
      get(fixed.pixels, 11, 10),
      get(fixed.pixels, 10, 9),
      get(fixed.pixels, 10, 11),
    ]).toContainEqual(get(fixed.pixels, 10, 10));
    expect(get(fixed.pixels, 26, 10)[3]).toBe(0);
    expect(fixed.notes).toContainEqual({ kind: 'holes', count: 1 });
  });

  it('clears a second layer filled whole with one colour, keeps a drawn one', () => {
    const s = skin();
    for (const [x, y, w, h] of faces(32, 0, 8, 8, 8)) rect(s, x, y, w, h, [0, 0, 0, 255]);
    const fixed = fixTexture('skin', s);
    expect(fixed.ok && fixed.notes).toContainEqual({ kind: 'solidLayer' });
    if (fixed.ok) expect(get(fixed.pixels, 40, 8)[3]).toBe(0);
    put(s, 41, 9, [255, 255, 255, 255]);
    const drawn = fixTexture('skin', s);
    expect(drawn.ok && drawn.notes).not.toContainEqual({ kind: 'solidLayer' });
  });

  it('clears the second layer of a picture with no transparency (a JPEG)', () => {
    const s = skin();
    for (let i = 3; i < s.data.length; i += 4) {
      if (s.data[i] === 0) s.data.set([(i * 7) % 255, 20, 20, 255], i - 3);
    }
    const fixed = fixTexture('skin', s);
    expect(fixed.ok && fixed.notes).toContainEqual({ kind: 'solidLayer' });
    if (!fixed.ok) return;
    expect(get(fixed.pixels, 40, 8)[3]).toBe(0);
    expect(get(fixed.pixels, 20, 36)[3]).toBe(0);
    expect(get(fixed.pixels, 8, 8)[3]).toBe(255);
  });

  it('tells a cape given as a skin and a skin given as a cape', () => {
    expect(fixTexture('skin', cape())).toEqual({ ok: false, refusal: 'looks_like_cape' });
    expect(fixTexture('cape', skin())).toEqual({ ok: false, refusal: 'looks_like_skin' });
    const legacy = picture(64, 32);
    legacy.data.set(skin().data.subarray(0, 64 * 32 * 4));
    expect(fixTexture('cape', legacy)).toEqual({ ok: false, refusal: 'looks_like_skin' });
    expect(fixTexture('cape', cape()).ok).toBe(true);
  });

  it('takes a cape saved on a background, and still tells a skin on one', () => {
    for (const scale of [1, 4]) {
      const flat = picture(64 * scale, 32 * scale);
      rect(flat, 0, 0, flat.width, flat.height, [250, 250, 250, 255]);
      rect(flat, 0, 0, 22 * scale, 17 * scale, [200, 20, 20, 255]);
      // A JPEG's noise.
      for (let i = 0; i < flat.data.length; i += 4) flat.data[i] = (flat.data[i] ?? 0) - (i % 7);
      expect(fixTexture('cape', flat).ok).toBe(true);
    }
    const drawn = skin();
    for (let i = 0; i < drawn.data.length; i += 4)
      if (drawn.data[i + 3] === 0) drawn.data.set([255, 255, 255, 255], i);
    expect(fixTexture('cape', drawn)).toEqual({ ok: false, refusal: 'looks_like_skin' });
  });

  it('refuses a photo made to fit, and junk', () => {
    const photo = picture(300, 300);
    for (let i = 0; i < photo.data.length; i += 4)
      photo.data.set([i % 251, (i * 7) % 253, (i * 13) % 255, 255], i);
    expect(fixTexture('skin', photo)).toEqual({ ok: false, refusal: 'bad_size' });
    expect(fixTexture('skin', picture(300, 200))).toEqual({ ok: false, refusal: 'bad_size' });
    expect(fixTexture('skin', picture(1, 1))).toEqual({ ok: false, refusal: 'bad_size' });
    expect(fixTexture('skin', picture(32, 32))).toEqual({ ok: false, refusal: 'bad_size' });
    expect(fixTexture('skin', { width: 64, height: 64, data: new Uint8ClampedArray(10) })).toEqual({
      ok: false,
      refusal: 'too_large',
    });
    expect(fixTexture('skin', { width: 0, height: 64, data: new Uint8ClampedArray(0) }).ok).toBe(
      false,
    );
    expect(fixTexture('skin', { width: 1.5, height: 2, data: new Uint8ClampedArray(12) }).ok).toBe(
      false,
    );
    expect(
      fixTexture('skin', { width: 8192, height: 8192, data: new Uint8ClampedArray(0) }),
    ).toEqual({
      ok: false,
      refusal: 'too_large',
    });
  });

  it('reads slim arms', () => {
    const s = skin();
    expect(slimArms(s)).toBe(false);
    rect(s, 54, 20, 2, 12, [0, 0, 0, 0]);
    expect(slimArms(s)).toBe(true);
  });
});

describe('a glowing PNG that has to be fixed', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  /** A PNG of this size as far as its chunks go: a header and an end. */
  function bare(w: number, h: number): Uint8Array {
    const b = new Uint8Array(45);
    b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 73, 72, 68, 82]);
    b.set([0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82], 33);
    new DataView(b.buffer).setUint32(16, w);
    new DataView(b.buffer).setUint32(20, h);
    new DataView(b.buffer).setUint32(29, crc32(b.subarray(12, 29)));
    return b;
  }

  /** `fixPicked` of a glowing file that decodes to `pixels`. */
  async function fixed(pixels: Pixels, glow: Uint8Array) {
    vi.stubGlobal(
      'ImageData',
      class {
        constructor(
          public data: Uint8ClampedArray,
          public width: number,
          public height: number,
        ) {}
      },
    );
    vi.stubGlobal('createImageBitmap', () =>
      Promise.resolve({ width: pixels.width, height: pixels.height, close: () => undefined }),
    );
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
      drawImage: () => undefined,
      putImageData: () => undefined,
      getImageData: () => pixels,
    } as unknown as CanvasRenderingContext2D);
    vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(function (
      this: HTMLCanvasElement,
      done: BlobCallback,
    ) {
      const { buffer } = bare(this.width, this.height);
      done({ arrayBuffer: () => Promise.resolve(buffer) } as unknown as Blob);
    });
    const file = withGlow(bare(pixels.width, pixels.height), glow);
    const answer = await fixPicked('skin', 'fox.png', file ?? new Uint8Array());
    if (!answer.ok) throw new Error(answer.refusal);
    return answer;
  }

  it('keeps the glow where only pixels were painted', async () => {
    const holed = skin();
    put(holed, 10, 10, [0, 0, 0, 0]);
    const glow = Uint8Array.from({ length: 64 * 64 }, (_, i) => (i === 700 ? 15 : 0));
    const answer = await fixed(holed, glow);
    expect(answer.notes).toEqual([{ kind: 'holes', count: 1 }]);
    expect(glowOf(answer.bytes, 64 * 64)).toEqual(glow);
  });

  it('says that the glow is gone when the size had to change', async () => {
    const answer = await fixed(upscaled(skin(), 3), new Uint8Array(192 * 192).fill(9));
    expect(answer.notes.map((note) => note.kind)).toEqual(['scaled', 'glowLost']);
    expect(glowOf(answer.bytes, 64 * 64)?.some((level) => level > 0) ?? false).toBe(false);
  });

  it('says nothing of a glow that was not there', async () => {
    const answer = await fixed(upscaled(skin(), 3), new Uint8Array(192 * 192));
    expect(answer.notes.map((note) => note.kind)).toEqual(['scaled']);
  });
});

describe('fixFile', () => {
  const png = (w: number, h: number) => {
    const b = new Uint8Array(33);
    b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 73, 72, 68, 82]);
    new DataView(b.buffer).setUint32(16, w);
    new DataView(b.buffer).setUint32(20, h);
    return b;
  };

  it('reads formats and sizes from the content', () => {
    expect(pickedFormat(png(64, 64))).toBe('png');
    expect(pictureSize('png', png(64, 32))).toEqual({ width: 64, height: 32 });
    const bmp = new Uint8Array(26);
    bmp.set([66, 77]);
    new DataView(bmp.buffer).setInt32(18, 64, true);
    new DataView(bmp.buffer).setInt32(22, -64, true);
    expect(pickedFormat(bmp)).toBe('bmp');
    expect(pictureSize('bmp', bmp)).toEqual({ width: 64, height: 64 });
    const jpeg = new Uint8Array([
      0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 17, 8, 0, 32, 0, 64, 3,
    ]);
    expect(pickedFormat(jpeg)).toBe('jpeg');
    expect(pictureSize('jpeg', jpeg)).toEqual({ width: 64, height: 32 });
    const webp = new TextEncoder().encode('RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0\0\0\0\0\0\0');
    webp.set([63, 0, 0, 31, 0, 0], 24);
    expect(pickedFormat(webp)).toBe('webp');
    expect(pictureSize('webp', webp)).toEqual({ width: 64, height: 32 });
    expect(pickedFormat(new TextEncoder().encode('<svg onload=alert(1)>'))).toBeNull();
    expect(pictureSize('jpeg', new Uint8Array([0xff, 0xd8, 0xff, 0x00, 0x00]))).toBeNull();
  });

  it('refuses before decoding a small file that claims a huge picture, or junk', async () => {
    expect(await fixPicked('skin', 'bomb.png', png(30000, 30000))).toEqual({
      ok: false,
      refusal: 'too_large',
    });
    expect(await fixPicked('skin', 'x.png', new Uint8Array(9 * 1024 * 1024))).toEqual({
      ok: false,
      refusal: 'too_large',
    });
    expect(await fixPicked('skin', 'x.png', new TextEncoder().encode('not a picture'))).toEqual({
      ok: false,
      refusal: 'bad_png',
    });
    expect(await fixPicked('skin', 'x.png', png(0, 64))).toEqual({ ok: false, refusal: 'bad_png' });
  });

  it('passes a GIF on with a name the core reads', async () => {
    const gif = new TextEncoder().encode('GIF89a\x40\0\x40\0');
    const fixed = await fixPicked('skin', 'anim.webp', gif);
    expect(fixed.ok && [fixed.name, fixed.bytes]).toEqual(['anim.gif', gif]);
  });

  it('names a made PNG', () => {
    expect(pngName('Мой скин.jpg')).toBe('Мой скин.png');
    expect(pngName('.bmp')).toBe('skin.png');
    expect(pngName('noext')).toBe('noext.png');
  });
});
