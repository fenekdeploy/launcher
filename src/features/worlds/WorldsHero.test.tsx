/// <reference types="node" />
import { render } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { ServersPicture } from '../servers/ServersPicture';
import { WorldIconFallback } from './WorldIconFallback';
import { WorldsHero } from './WorldsHero';
import { pixelRects } from './pixelArt';

// A `?raw` import of a stylesheet is empty under vitest, so the file is read as text.
const tokens = readFileSync('src/styles/tokens.css', 'utf8');

/** The `--art-*` names a block of tokens.css defines, from its opening line on. */
function artTokens(from: string): Set<string> {
  const start = tokens.indexOf(from);
  expect(start).toBeGreaterThanOrEqual(0);
  const block = tokens.slice(start, tokens.indexOf('\n}', start));
  return new Set([...block.matchAll(/--art-([A-Za-z0-9]+):/g)].map((m) => m[1] as string));
}

/** Every pixel of a `w` × `h` picture is drawn exactly once, all in `--art-*` colours. */
function coversGrid(svg: SVGSVGElement, w: number, h: number): Set<string> {
  expect(svg.getAttribute('viewBox')).toBe(`0 0 ${String(w)} ${String(h)}`);
  const names = new Set<string>();
  const perRow = new Map<number, number>();
  for (const rect of Array.from(svg.querySelectorAll('rect'))) {
    const y = Number(rect.getAttribute('y'));
    perRow.set(y, (perRow.get(y) ?? 0) + Number(rect.getAttribute('width')));
    expect(rect.getAttribute('height')).toBe('1');
    const fill = rect.getAttribute('fill') ?? '';
    const match = /^var\(--art-([A-Za-z0-9]+)\)$/.exec(fill);
    expect(match, fill).not.toBeNull();
    names.add(match?.[1] as string);
  }
  expect(perRow.size).toBe(h);
  for (const [, total] of perRow) expect(total).toBe(w);
  return names;
}

describe('pixelRects', () => {
  it('merges runs of one colour and keeps the order of the rows', () => {
    expect(pixelRects(['aab', 'bbb'], { a: 'sky', b: 'dirt' })).toEqual([
      { x: 0, y: 0, w: 2, fill: 'var(--art-sky)' },
      { x: 2, y: 0, w: 1, fill: 'var(--art-dirt)' },
      { x: 0, y: 1, w: 3, fill: 'var(--art-dirt)' },
    ]);
  });

  it('refuses a ragged picture and an unknown colour', () => {
    expect(() => pixelRects(['ab', 'a'], { a: 'sky', b: 'dirt' })).toThrow(/row 1/);
    expect(() => pixelRects(['ax'], { a: 'sky' })).toThrow(/unknown colour "x"/);
  });
});

describe('the Worlds pictures', () => {
  const light = artTokens(':root {');
  const darkSystem = artTokens(":root:not([data-theme='light']) {");
  const darkChosen = artTokens(":root[data-theme='dark'] {");

  it('declares the same night colours whether dark follows the system or was chosen', () => {
    expect(darkChosen).toEqual(darkSystem);
    for (const name of darkSystem) expect(light, name).toContain(name);
  });

  it('WorldsHero renders day and night illustrations and names what it shows', () => {
    const { container } = render(<WorldsHero />);
    const img = container.querySelector('[role="img"]');
    expect(img).not.toBeNull();
    expect(img?.getAttribute('aria-label')).toMatch(/lake/);
    const pics = Array.from(container.querySelectorAll('img'));
    expect(pics).toHaveLength(2);
    expect(pics.map((p) => p.getAttribute('src'))).toEqual([
      expect.stringContaining('worlds-day.webp'),
      expect.stringContaining('worlds-night.webp'),
    ]);
    for (const pic of pics) {
      expect(pic.getAttribute('alt')).toBe('');
      expect(pic.getAttribute('width')).toBe('1280');
      expect(pic.getAttribute('height')).toBe('720');
    }
  });

  it('ServersPicture renders day and night illustrations and names what it shows', () => {
    const { container } = render(<ServersPicture />);
    const img = container.querySelector('[role="img"]');
    expect(img).not.toBeNull();
    expect(img?.getAttribute('aria-label')).toMatch(/castle/i);
    const pics = Array.from(container.querySelectorAll('img'));
    expect(pics).toHaveLength(2);
    expect(pics.map((p) => p.getAttribute('src'))).toEqual([
      expect.stringContaining('servers-day.webp'),
      expect.stringContaining('servers-night.webp'),
    ]);
  });

  it('WorldIconFallback is a decorative square in the same colours', () => {
    const { container } = render(<WorldIconFallback />);
    const svg = container.querySelector('svg') as SVGSVGElement;
    expect(svg.getAttribute('aria-hidden')).toBe('true');
    const used = coversGrid(svg, 16, 16);
    for (const name of used) expect(light, name).toContain(name);
  });
});
