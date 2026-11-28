import { describe, expect, it } from 'vitest';
import { animatedKind, thinned } from './animated';

function png(chunks: string[]): Uint8Array {
  const out = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  for (const type of chunks) {
    const data = type === 'IHDR' ? 13 : 4;
    out.push(0, 0, 0, data, ...Array.from(type, (c) => c.charCodeAt(0)));
    for (let i = 0; i < data + 4; i++) out.push(0);
  }
  return Uint8Array.from(out);
}

describe('animated files', () => {
  it('tells a GIF and an animated PNG by their content', () => {
    expect(animatedKind(new TextEncoder().encode('GIF89a....'))).toBe('gif');
    expect(animatedKind(new TextEncoder().encode('GIF87a'))).toBe('gif');
    expect(animatedKind(png(['IHDR', 'acTL', 'IDAT']))).toBe('apng');
    expect(animatedKind(png(['IHDR', 'IDAT', 'acTL']))).toBeNull();
    expect(animatedKind(png(['IHDR', 'IEND']))).toBeNull();
    expect(animatedKind(new TextEncoder().encode('<svg onload=alert(1)>'))).toBeNull();
    expect(animatedKind(new Uint8Array())).toBeNull();
    // A chunk length running past the bytes read ends the search.
    const cut = png(['IHDR']);
    cut[8] = 0xff;
    expect(animatedKind(cut)).toBeNull();
  });

  it('keeps at most 32 frames, each lasting as the ones left out after it', () => {
    expect(thinned([100, 0, 2600])).toEqual({ keep: [0, 1, 2], ms: [100, 100, 2600] });
    const many = thinned(Array.from({ length: 100 }, () => 40));
    expect(many.keep).toHaveLength(25);
    expect(many.keep.slice(0, 3)).toEqual([0, 4, 8]);
    expect(many.ms[0]).toBe(160);
    expect(thinned(Array.from({ length: 1000 }, () => 50)).keep.length).toBeLessThanOrEqual(32);
    expect(thinned([99_999]).ms).toEqual([10_000]);
    expect(thinned([])).toEqual({ keep: [], ms: [] });
  });
});
