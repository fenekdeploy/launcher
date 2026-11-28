import { afterEach, describe, expect, it } from 'vitest';
import type { Gallery } from '../../lib/contracts';
import { EVERY_MS, forgetMemories, hideMemory, memoryNow, SHOWN_MS } from './memories';

const DAY = 24 * 3600 * 1000;
const NOW = Date.parse('2026-11-01T12:00:00Z');
const live = new Set(['i-1', 'i-2']);

function gallery(shots: { id?: string; file: string; days: number }[]): Gallery {
  const ids = [...new Set(shots.map((s) => s.id ?? 'i-1'))];
  return {
    installations: ids.map((id) => ({
      instanceId: id,
      screenshots: shots
        .filter((s) => (s.id ?? 'i-1') === id)
        .map((s) => ({
          file: s.file,
          takenAt: new Date(NOW - s.days * DAY).toISOString(),
          bytes: 1,
          width: null,
          height: null,
        })),
    })),
    totalBytes: shots.length,
  };
}

describe('screenshots from the past', () => {
  afterEach(() => {
    forgetMemories();
  });

  it('prefers a year ago, keeps it three days, then waits a week', () => {
    const shots = gallery([
      { file: 'month.png', days: 25 },
      { file: 'year.png', days: 365 },
      { file: 'recent.png', days: 3 },
    ]);
    const first = memoryNow(shots, live, NOW);
    expect(first?.kind).toBe('year');
    expect(first?.shot.file).toBe('year.png');
    expect(memoryNow(shots, live, NOW + SHOWN_MS - 1)?.shot.file).toBe('year.png');
    expect(memoryNow(shots, live, NOW + SHOWN_MS)).toBeNull();
    // A week on (the month one is 32 days old then): never the same twice.
    const next = memoryNow(shots, live, NOW + EVERY_MS);
    expect(next?.kind).toBe('month');
    expect(next?.shot.file).toBe('month.png');
  });

  it('shows nothing without a shot from then, or of a deleted installation', () => {
    expect(memoryNow(gallery([{ file: 'a.png', days: 10 }]), live, NOW)).toBeNull();
    expect(memoryNow(gallery([{ id: 'gone', file: 'a.png', days: 30 }]), live, NOW)).toBeNull();
  });

  it('counts the other shots of that day, and hides on request', () => {
    const shots = gallery([
      { file: 'a.png', days: 30 },
      { file: 'b.png', days: 30 },
      { file: 'c.png', days: 30 },
      { id: 'i-2', file: 'd.png', days: 30 },
    ]);
    const shown = memoryNow(shots, live, NOW);
    expect(shown?.sameDay).toBe(shown?.instanceId === 'i-1' ? 2 : 0);
    hideMemory(NOW + 1);
    expect(memoryNow(shots, live, NOW + 2)).toBeNull();
  });

  it('reads damaged storage as nothing shown', () => {
    localStorage.setItem(
      'feed.memories',
      JSON.stringify({ shownAt: 'x', seen: [1, null], current: { kind: 'decade' } }),
    );
    forgetMemories();
    localStorage.setItem('feed.memories', '{"shownAt":"x","seen":[1,null],"current":{"kind":7}}');
    expect(memoryNow(gallery([{ file: 'a.png', days: 30 }]), live, NOW)?.shot.file).toBe('a.png');
  });
});
