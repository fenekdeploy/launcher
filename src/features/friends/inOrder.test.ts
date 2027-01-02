import { describe, expect, it } from 'vitest';
import { inOrder } from './inOrder';

/** Questions answered by hand, in any order. */
function asker() {
  const waiting: ((answer: string) => void)[] = [];
  return { waiting, ask: () => new Promise<string>((done) => waiting.push(done)) };
}

describe('inOrder', () => {
  it('asks again when a change went on meanwhile', async () => {
    const turns = inOrder();
    const { waiting, ask } = asker();
    const read = turns.read(ask);
    await turns.change(() => Promise.resolve());
    waiting[0]?.('before the change');
    await Promise.resolve();
    await Promise.resolve();
    waiting[1]?.('after it');
    expect(await read).toBe('after it');
  });

  it('drops an answer once a later question is answered', async () => {
    const turns = inOrder();
    const { waiting, ask } = asker();
    const first = turns.read(ask);
    const second = turns.read(ask);
    waiting[1]?.('new');
    expect(await second).toBe('new');
    waiting[0]?.('old');
    expect(await first).toBeNull();
  });

  it('keeps the earlier answer when the later question fails', async () => {
    const turns = inOrder();
    const { waiting, ask } = asker();
    const first = turns.read(ask);
    await expect(turns.read(() => Promise.reject(new Error('down')))).rejects.toThrow('down');
    waiting[0]?.('old');
    expect(await first).toBe('old');
  });
});
