import { describe, expect, it } from 'vitest';
import { withoutPart } from './understood';

describe('withoutPart', () => {
  it('takes one piece out and closes the gap', () => {
    expect(withoutPart('furniture mod 26.1', 'mod')).toBe('furniture 26.1');
    expect(withoutPart('  furniture   26.1 ', '26.1')).toBe('furniture');
    expect(withoutPart('horror', 'horror')).toBe('');
  });

  it('takes the word of its own, not the start of another', () => {
    expect(withoutPart('carpet car', 'car')).toBe('carpet');
    expect(withoutPart('26.1.2 and 26.1', '26.1')).toBe('26.1.2 and');
  });

  it('leaves the text when the piece is not in it', () => {
    expect(withoutPart('furniture', 'weapon')).toBe('furniture');
    expect(withoutPart('furniture', ' ')).toBe('furniture');
  });
});
