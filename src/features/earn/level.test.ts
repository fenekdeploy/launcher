import { describe, expect, it } from 'vitest';
import { levelFrom, levelText } from './level';

describe('A video price level', () => {
  it('reads what told it, strictly', () => {
    expect(levelFrom('')).toEqual({ language: null, clicks: 0, installs: 0, plays: 0 });
    expect(levelFrom('language:hi,clicks:300,installs:40,plays:12')).toEqual({
      language: 'hi',
      clicks: 300,
      installs: 40,
      plays: 12,
    });
    for (const junk of [
      'language:HI',
      'language:hi,language:en',
      'clicks:-3',
      'clicks:1234567890',
      'views:3',
      'clicks:3,',
      '<b>',
      'clicks',
      'x'.repeat(81),
    ]) {
      expect(levelFrom(junk), junk).toBeNull();
    }
  });

  it('says the base price when nothing told it, and nothing for junk', () => {
    expect(levelText({ permille: 1000, from: '' })).toMatch(/^Price ×.*1.* · viewer location/);
    expect(levelText({ permille: 1000, from: 'views:3' })).toBeNull();
    expect(levelText({ permille: 20_001, from: '' })).toBeNull();
    expect(levelText({ permille: 1.5, from: '' })).toBeNull();
  });
});
