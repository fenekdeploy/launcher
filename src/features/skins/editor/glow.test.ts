import { describe, expect, it } from 'vitest';
import { resized, withArms } from './convert';
import { splitStrip, stripPixels } from './frames';
import { crc32, decodeGlow, encodeGlow, glowOf, withGlow } from './glow';
import { Layout } from './layout';
import { History, Picture, Step } from './picture';
import { blankSkin } from './template';
import { type Target, brush, clearGlow, fill, glowCount, pickGlow } from './tools';

const ALL: Target = { layers: ['base', 'outer'], hidden: [] };
const RED = { r: 255, g: 0, b: 0, a: 255 };

function chunk(type: string, data: number[]): number[] {
  const typed = Array.from(type, (c) => c.charCodeAt(0)).concat(data);
  const crc = crc32(Uint8Array.from(typed));
  const n = data.length;
  return [
    (n >>> 24) & 255,
    (n >>> 16) & 255,
    (n >>> 8) & 255,
    n & 255,
    ...typed,
    (crc >>> 24) & 255,
    (crc >>> 16) & 255,
    (crc >>> 8) & 255,
    crc & 255,
  ];
}

/** A PNG's chunks as a decoder walks them (the pixels themselves are not read here). */
function png(...chunks: number[][]): Uint8Array {
  return Uint8Array.from([
    0x89,
    0x50,
    0x4e,
    0x47,
    0x0d,
    0x0a,
    0x1a,
    0x0a,
    ...chunk('IHDR', [0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0]),
    ...chunk('IDAT', [1, 2, 3]),
    ...chunks.flat(),
    ...chunk('IEND', []),
  ]);
}

describe('the glow chunk', () => {
  it('writes runs of a level and their length, as glow.rs does', () => {
    expect([...encodeGlow(Uint8Array.from([0, 0, 15]))]).toEqual([1, 0, 2, 15, 1]);
    // 200 in LEB128; a level above 15 counts as 15.
    expect([...encodeGlow(new Uint8Array(200).fill(40))]).toEqual([1, 15, 0xc8, 0x01]);
  });

  it('reads back what it writes', () => {
    const levels = Uint8Array.from({ length: 4096 }, (_, i) => (i * 7) % 16);
    expect(decodeGlow(encodeGlow(levels), 4096)).toEqual(levels);
  });

  it('refuses data that is not a mask of the picture', () => {
    expect(decodeGlow(Uint8Array.from([2, 0, 4]), 4)).toBeNull();
    expect(decodeGlow(Uint8Array.from([1, 16, 4]), 4)).toBeNull();
    expect(decodeGlow(Uint8Array.from([1, 0, 0, 3, 4]), 4)).toBeNull();
    expect(decodeGlow(Uint8Array.from([1, 0, 3]), 4)).toBeNull();
    expect(decodeGlow(Uint8Array.from([1, 0, 5]), 4)).toBeNull();
    expect(decodeGlow(Uint8Array.from([1, 0, 0x80]), 4)).toBeNull();
    expect(decodeGlow(Uint8Array.from([1, 0, 0x80, 0x80, 0x80, 0x80, 0x80, 1]), 4)).toBeNull();
    expect(decodeGlow(Uint8Array.from([1]), 4)).toBeNull();
  });

  it('puts one chunk before IEND and finds it again', () => {
    const levels = Uint8Array.from([0, 15, 9, 0]);
    const lit = withGlow(png(), levels);
    expect(lit).not.toBeNull();
    expect(glowOf(lit ?? new Uint8Array(), 4)).toEqual(levels);
    // Written again, it replaces its chunk; with nothing glowing, it has none.
    const again = withGlow(lit ?? new Uint8Array(), Uint8Array.from([1, 1, 1, 1]));
    expect(glowOf(again ?? new Uint8Array(), 4)).toEqual(Uint8Array.from([1, 1, 1, 1]));
    expect(withGlow(lit ?? new Uint8Array(), new Uint8Array(4))).toEqual(png());
  });

  it('opens a broken or doubled chunk, or a broken file, without a glow', () => {
    const data = [...encodeGlow(Uint8Array.from([15, 15, 15, 15]))];
    expect(glowOf(png(chunk('fkGl', data)), 4)).toEqual(Uint8Array.from([15, 15, 15, 15]));
    expect(glowOf(png(chunk('fkGl', data), chunk('fkGl', data)), 4)).toBeNull();
    expect(glowOf(png(chunk('fkGl', data)), 5)).toBeNull();
    const bad = png(chunk('fkGl', data));
    bad[bad.length - 14] = (bad[bad.length - 14] ?? 0) ^ 1;
    expect(glowOf(bad, 4)).toBeNull();
    expect(glowOf(png(chunk('fkGl', data)).slice(0, 40), 4)).toBeNull();
    expect(glowOf(Uint8Array.from([1, 2, 3]), 4)).toBeNull();
    expect(withGlow(Uint8Array.from([1, 2, 3]), null)).toBeNull();
  });
});

describe('painting the glow', () => {
  const layout = new Layout(64, false);
  const at = (x: number, y: number) => y * 64 + x;

  it('sets levels and keeps colours, and the history undoes it', () => {
    const p = blankSkin(64, false);
    const colour = p.word(at(9, 12));
    const history = new History();
    const step = new Step(p);
    brush(step, layout, ALL, 9, 12, 2, { glow: 15 }, false);
    history.push(step.done());
    expect(p.level(at(9, 12))).toBe(15);
    expect(p.level(at(10, 13))).toBe(15);
    expect(p.word(at(9, 12))).toBe(colour);
    expect(pickGlow(p, 9, 12)).toBe(15);
    expect(glowCount(p, layout)).toBe(4);
    history.undo(p);
    expect(p.level(at(9, 12))).toBe(0);
    history.redo(p);
    expect(p.level(at(9, 12))).toBe(15);
  });

  it('turns the glow off with the eraser, and an erased pixel glows no more', () => {
    const p = blankSkin(64, false);
    const step = new Step(p);
    brush(step, layout, ALL, 9, 12, 1, { glow: 8 }, false);
    brush(step, layout, ALL, 9, 12, 1, { glow: 0 }, false);
    expect(p.level(at(9, 12))).toBe(0);
    brush(step, layout, ALL, 9, 12, 1, { glow: 8 }, false);
    brush(step, layout, ALL, 9, 12, 1, null, false);
    expect(p.level(at(9, 12))).toBe(0);
    expect(p.alpha(at(9, 12))).toBe(0);
    expect(glowCount(p, layout)).toBe(0);
  });

  it('fills a patch of one colour with a glow and clears it all', () => {
    const p = new Picture(64);
    const paint = new Step(p);
    brush(paint, layout, ALL, 20, 20, 2, RED, false);
    const step = new Step(p);
    fill(step, p, layout, ALL, 20, 20, { glow: 6 }, 'face', 0, false);
    expect(p.level(at(20, 20))).toBe(6);
    expect(p.level(at(21, 21))).toBe(6);
    expect(p.level(at(23, 23))).toBe(0);
    expect(p.glows()).toBe(true);
    clearGlow(new Step(p), p);
    expect(p.glows()).toBe(false);
  });

  it('moves the glow with a new size, other arms and frames', () => {
    const p = blankSkin(64, false);
    p.glow[at(9, 12)] = 15;
    p.glow[at(44, 20)] = 7;
    const big = resized(p, 128);
    expect(big.level(24 * 128 + 18)).toBe(15);
    expect(big.level(25 * 128 + 19)).toBe(15);
    const slim = withArms(p, true, false);
    expect(slim.level(at(9, 12))).toBe(15);
    expect(slim.level(at(44, 20))).toBe(7);
    const second = p.clone();
    second.glow[at(9, 12)] = 3;
    const strip = stripPixels([
      { picture: p, ms: 100 },
      { picture: second, ms: 100 },
    ]);
    const [a, b] = splitStrip(strip.width, strip.height, strip.data, strip.glow);
    expect(a?.level(at(9, 12))).toBe(15);
    expect(b?.level(at(9, 12))).toBe(3);
    // A glow of the wrong size is left out.
    expect(splitStrip(64, 64, p.data, new Uint8Array(5))[0]?.glows()).toBe(false);
  });
});
