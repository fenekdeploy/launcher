import { describe, expect, it } from 'vitest';
import { versionsMatching } from './gameVersions';

describe('versionsMatching', () => {
  const versions = ['1.21.4', '1.21.1', '1.20.1', '1.12.2', '1.2.5'];

  it('puts the versions starting with the words before those holding them', () => {
    expect(versionsMatching(versions, '1.2')).toEqual(['1.21.4', '1.21.1', '1.20.1', '1.2.5']);
    expect(versionsMatching(versions, ' 12 ')).toEqual(['1.12.2']);
    expect(versionsMatching(['1.21', '21.0', '1.0'], '21')).toEqual(['21.0', '1.21']);
  });

  it('lists all for no words, and none for junk', () => {
    expect(versionsMatching(versions, '  ')).toEqual(versions);
    expect(versionsMatching(versions, '<script>')).toEqual([]);
    expect(versionsMatching(versions, '%')).toEqual([]);
  });

  it('keeps the list short', () => {
    const many = Array.from({ length: 500 }, (_, index) => `1.${String(index)}`);
    expect(versionsMatching(many, '')).toHaveLength(200);
    expect(versionsMatching(many, '1.')).toHaveLength(200);
  });
});
