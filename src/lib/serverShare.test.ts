import { describe, expect, it } from 'vitest';
import {
  parseServerShare,
  serverPageUrl,
  serverShareBody,
  sharedNumber,
  sharedServerOf,
} from './serverShare';

describe('a shared server', () => {
  it('writes and reads the message and the number', () => {
    expect(serverShareBody({ kind: 'listing', id: '1042' })).toBe('🖥 server 1042');
    expect(serverShareBody({ kind: 'ad', id: '77' })).toBe('🖥 server a77');
    expect(parseServerShare('🖥 server 1042')).toEqual({ kind: 'listing', id: '1042' });
    expect(parseServerShare('🖥 server a77')).toEqual({ kind: 'ad', id: '77' });
    expect(sharedNumber({ kind: 'ad', id: '77' })).toBe('a77');
    expect(sharedServerOf('999999999999')).toEqual({ kind: 'listing', id: '999999999999' });
  });

  it('takes nothing else for a server', () => {
    for (const body of [
      '',
      'hi',
      '🖥 server',
      '🖥 server ',
      '🖥 server 0',
      '🖥 server 012',
      '🖥 server a',
      '🖥 server a0',
      '🖥 server A77',
      '🖥 server 1042 ',
      ' 🖥 server 1042',
      '🖥 server 1042 play.example.com',
      '🖥 server play.example.com',
      '🖥 server 127.0.0.1:25565',
      '🖥 server 1000000000000',
      '🖥 server ../1',
      '🖥 servers 1',
      '🖥 server ‮1042',
      '🎮 invite play.example.com:25565 1.21.1',
    ]) {
      expect(parseServerShare(body), body).toBeNull();
    }
  });

  it('links to the page on the site in the launcher’s language', () => {
    expect(serverPageUrl({ kind: 'listing', id: '1042' }, 'ru')).toBe(
      'https://fenek.to/ru/server/1042/',
    );
    expect(serverPageUrl({ kind: 'ad', id: '7' }, 'ar-EG')).toBe('https://fenek.to/ar/server/a7/');
    expect(serverPageUrl({ kind: 'listing', id: '5' }, 'de')).toBe('https://fenek.to/server/5/');
  });
});
