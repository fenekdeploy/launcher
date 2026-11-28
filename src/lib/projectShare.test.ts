import { describe, expect, it } from 'vitest';
import { parseProjectShare, projectPageUrl, projectShareBody } from './projectShare';

describe('a shared project', () => {
  it('writes and reads the message', () => {
    expect(projectShareBody({ kind: 'mod', slug: 'sodium' })).toBe('📦 mod sodium');
    expect(projectShareBody({ kind: 'world', slug: 'skyblock' })).toBe('📦 map skyblock');
    expect(parseProjectShare('📦 mod sodium')).toEqual({ kind: 'mod', slug: 'sodium' });
    expect(parseProjectShare('📦 map skyblock')).toEqual({ kind: 'world', slug: 'skyblock' });
    expect(parseProjectShare('📦 shader complementary-reimagined')).toEqual({
      kind: 'shader',
      slug: 'complementary-reimagined',
    });
  });

  it('takes nothing else for a project', () => {
    for (const body of [
      '',
      'hi',
      '📦 mod',
      '📦 mod ',
      '📦 world skyblock',
      '📦 plugin x',
      '📦 mod Sodium',
      '📦 mod -x',
      '📦 mod sodium extra',
      '📦 mod sodium ',
      '📦  mod sodium',
      '📦 mod ../etc',
      '📦 mod a'.padEnd(80, 'b'),
      '📦 mod <b>x</b>',
      '📦 mod https://evil.example',
      ' 📦 mod sodium',
    ]) {
      expect(parseProjectShare(body), body).toBeNull();
    }
  });

  it('links the page in the launcher’s language when the site has it', () => {
    expect(projectPageUrl({ kind: 'mod', slug: 'sodium' }, 'ru')).toBe(
      'https://fenek.to/ru/mod/sodium/',
    );
    expect(projectPageUrl({ kind: 'world', slug: 'skyblock' }, 'ar')).toBe(
      'https://fenek.to/ar/map/skyblock/',
    );
    expect(projectPageUrl({ kind: 'mod', slug: 'sodium' }, 'de')).toBe(
      'https://fenek.to/mod/sodium/',
    );
  });
});
