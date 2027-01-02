import { describe, expect, it } from 'vitest';
import { parseTouchShare, touchShareBody } from './touchShare';

const CODE = 'LT2.eNqrVkpUslIy-_A1';

describe('a layout in a chat message', () => {
  it('reads back what it writes, and a code sent alone', () => {
    expect(parseTouchShare(touchShareBody('My layout', CODE) ?? '')).toBe(CODE);
    expect(parseTouchShare(CODE)).toBe(CODE);
    expect(parseTouchShare(`${CODE}\n`)).toBe(CODE);
  });

  it('leaves a message with words of its own a message', () => {
    for (const body of [
      `look ${CODE}`,
      `${CODE} is mine`,
      `one\ntwo\n${CODE}`,
      'LT2.',
      'LT2.<script>',
      '',
    ]) {
      expect(parseTouchShare(body)).toBeNull();
    }
  });

  it('writes nothing a message can’t hold', () => {
    expect(touchShareBody('My layout', `LT2.${'a'.repeat(2000)}`)).toBeNull();
  });
});
