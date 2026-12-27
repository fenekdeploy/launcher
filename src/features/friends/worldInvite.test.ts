import { describe, expect, it } from 'vitest';
import {
  parseWorldAsk,
  parseWorldCall,
  parseWorldOpen,
  sameWorld,
  worldAskBody,
  worldCallBody,
  worldOpenBody,
} from './worldInvite';

describe('requests for a world invite', () => {
  it('read back the name they write', () => {
    for (const name of ['Our base', 'Долина', 'عالمنا', 'a', 'я'.repeat(64)]) {
      expect(parseWorldAsk(worldAskBody(name))).toBe(name);
    }
    expect(parseWorldAsk('🙋 world   Our base  ')).toBe('Our base');
  });

  it('are only messages in the exact form, with a name a room can have', () => {
    for (const body of [
      '',
      'hello',
      '🙋 world',
      '🙋 world ',
      '🙋 worlds Our base',
      ' 🙋 world Our base',
      '🌍 world AbCdEfGhIjKlMnOpQrStUv',
      `🙋 world ${'я'.repeat(65)}`,
      '🙋 world Our\nbase',
      '🙋 world Our\u0000base',
      '🙋 world ‮gnp.exe',
      '🙋 world a⁦b',
      '🙋 world a‏b',
      '🙋 world a\u009bb',
    ]) {
      expect(parseWorldAsk(body), JSON.stringify(body)).toBeNull();
    }
  });

  it('name a room by the first 56 characters a presence keeps', () => {
    const long = `${'Долина'.repeat(10)}!`;
    expect(sameWorld(long, Array.from(long).slice(0, 56).join(''))).toBe(true);
    expect(sameWorld('Our base', ' Our base ')).toBe(true);
    expect(sameWorld('Our base', 'Our bas')).toBe(false);
    expect(sameWorld('Our base 2', 'Our base')).toBe(false);
  });
});

describe('requests to open a world', () => {
  const ROOM = '0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d';

  it('read back the room they name', () => {
    expect(parseWorldOpen(worldOpenBody(ROOM))).toBe(ROOM);
  });

  it('are only messages with a room ID in its exact form', () => {
    for (const body of [
      '',
      '🔓 world',
      '🔓 world ',
      `🔓 worlds ${ROOM}`,
      ` 🔓 world ${ROOM}`,
      `🔓 world ${ROOM} `,
      `🔓 world ${ROOM.toUpperCase()}`,
      `🔓 world ${ROOM.replaceAll('-', '')}`,
      '🔓 world ../../etc/passwd',
      `🔓 world ${ROOM}\n${ROOM}`,
      '🔓 world Our base',
      `🙋 world ${ROOM}`,
    ]) {
      expect(parseWorldOpen(body), JSON.stringify(body)).toBeNull();
    }
  });
});

describe('calls into a room its reader is in', () => {
  const room = '0b6f2c1e-5d4a-4f3b-9c2d-1e0f9a8b7c6d';

  it('read back the room they write, and nothing else', () => {
    expect(parseWorldCall(worldCallBody(room))).toBe(room);
    expect(parseWorldOpen(worldCallBody(room))).toBeNull();
    for (const body of [
      '',
      '🌍 room ',
      `🌍 room ${room} `,
      `🌍 room ${room.toUpperCase()}`,
      `🌍 room ${room}/../x`,
      ` 🌍 room ${room}`,
      '🌍 world AbCdEfGhIjKlMnOpQrStUv',
      worldOpenBody(room),
    ]) {
      expect(parseWorldCall(body), JSON.stringify(body)).toBeNull();
    }
  });
});
