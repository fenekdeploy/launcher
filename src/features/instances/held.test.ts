import { describe, expect, it } from 'vitest';
import type { AppSnapshot } from '../../lib/contracts';
import { isHeld } from './held';

const running = (instanceId: string | null): AppSnapshot['activeOperation'] => ({
  kind: instanceId === null ? 'relocate' : 'launch',
  instanceId,
  operationId: 'op',
});
const listed = (busy: boolean) => [{ id: 'a', busy }] as unknown as AppSnapshot['instances'];

describe('isHeld', () => {
  it('waits for its own game and for work of no installation, not for another game', () => {
    expect(isHeld('a', { activeOperation: null, instances: listed(false) })).toBe(false);
    expect(isHeld('a', { activeOperation: running('a'), instances: listed(false) })).toBe(true);
    expect(isHeld('a', { activeOperation: running(null), instances: listed(false) })).toBe(true);
    expect(isHeld('a', { activeOperation: running('b'), instances: listed(false) })).toBe(false);
  });

  it('waits for work held beside another game', () => {
    expect(isHeld('a', { activeOperation: running('b'), instances: listed(true) })).toBe(true);
  });
});
