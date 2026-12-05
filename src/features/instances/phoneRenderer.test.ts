import { describe, expect, it } from 'vitest';
import type { InstanceSummary } from '../../lib/contracts';
import { gl4esOfferedFor, phoneRendererMismatch } from './phoneRenderer';

type Game = Pick<InstanceSummary, 'javaMajor' | 'java' | 'loader'>;

const game = (javaMajor: number | null, kind?: string): Game =>
  ({
    javaMajor,
    java: null,
    loader: kind === undefined ? null : { kind, version: '1' },
  }) as Game;

describe('a phone’s OpenGL choice', () => {
  it('offers GL4ES only to a game it draws', () => {
    // OpenGL 2.1 is all it gives: 1.17 and newer ended on their first shader with it.
    expect(gl4esOfferedFor(game(8))).toBe(true);
    expect(gl4esOfferedFor(game(16))).toBe(false);
    expect(gl4esOfferedFor(game(17, 'fabric'))).toBe(false);
    expect(gl4esOfferedFor(game(21))).toBe(false);
    // Old games on a newer Java still draw the old way.
    expect(gl4esOfferedFor(game(21, 'cleanroom'))).toBe(true);
    expect(gl4esOfferedFor(game(17, 'lwjgl3ify'))).toBe(true);
    // Not installed yet: its Java is not known.
    expect(gl4esOfferedFor(game(null))).toBe(true);
  });

  it('warns about MobileGlues on a game of the fixed pipeline', () => {
    expect(phoneRendererMismatch('mobileglues', game(8))).toBe('mobilegluesLegacy');
    expect(phoneRendererMismatch('mobileglues', game(21, 'cleanroom'))).toBe('mobilegluesLegacy');
    expect(phoneRendererMismatch('mobileglues', game(21))).toBeNull();
    expect(phoneRendererMismatch('gl4es', game(8))).toBeNull();
    expect(phoneRendererMismatch('auto', game(8))).toBeNull();
  });
});
