import { describe, expect, it } from 'vitest';
import cases from '../../tests/fixtures/server-addresses.json';
import { parseServerAddress, shownServerAddress, validServerAddress } from './serverAddress';

describe('a server address', () => {
  it('reads every valid case of the set the core reads', () => {
    for (const one of cases.valid) {
      const address = parseServerAddress(one.text);
      expect(address, one.text).not.toBeNull();
      expect(address?.hostPort, one.text).toBe(one.hostPort);
      expect(address?.full, one.text).toBe(one.full);
      expect(parseServerAddress(address?.full ?? '')?.full, one.text).toBe(one.full);
    }
  });

  it('refuses every invalid case whole', () => {
    for (const text of cases.invalid) {
      expect(validServerAddress(text), JSON.stringify(text)).toBe(false);
    }
  });

  it('shows the host and port, never the code', () => {
    expect(shownServerAddress('s3cr3t@Play.Example.com:25570?room=r1')).toBe(
      'play.example.com:25570',
    );
    expect(shownServerAddress('s3cr3t@play.example.com')).toBe('play.example.com');
    expect(shownServerAddress('Play.Example.com')).toBe('Play.Example.com');
    expect(parseServerAddress('play.example.com')?.plain).toBe(true);
    expect(parseServerAddress('a@play.example.com')?.plain).toBe(false);
  });
});
