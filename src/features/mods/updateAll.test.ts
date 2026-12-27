import { describe, expect, it, vi } from 'vitest';
import { updateEach } from './updateAll';

vi.mock('../downloads/contentJobs', () => ({
  enqueueContent: vi.fn(() => Promise.resolve('job')),
  // The player stops the job in "Downloads" after one file.
  whenContentOver: vi.fn(
    (_job: string, onView: (view: { done: number; failed: number }) => void) => {
      onView({ done: 1, failed: 0 });
      return Promise.resolve(null);
    },
  ),
}));

describe('updateEach', () => {
  it('closes the count when the player stops the job, so the tab is usable again', async () => {
    const seen: [number, number][] = [];
    const result = await updateEach(
      'id',
      [
        { path: 'mods/a.jar', toVersionId: '1' },
        { path: 'mods/b.jar', toVersionId: '2' },
        { path: 'mods/c.jar', toVersionId: '3' },
      ],
      (done, failed) => seen.push([done, failed]),
      true,
    );
    expect(result).toEqual({ failed: 2 });
    expect(seen.at(-1)).toEqual([3, 2]);
  });
});
