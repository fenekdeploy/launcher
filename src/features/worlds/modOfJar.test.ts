import { describe, expect, it } from 'vitest';
import { modOfJar } from './modOfJar';

describe('modOfJar', () => {
  it('names a mod before its version and loader', () => {
    expect(modOfJar('BelowLand-1.20.1-2.3.jar')).toBe('BelowLand');
    expect(modOfJar('create_1.21.1-6.0.4.jar')).toBe('create');
    expect(modOfJar('sodium-fabric-0.6.0+mc1.21.jar')).toBe('sodium');
    expect(modOfJar('My Tweaks [1.4].jar')).toBe('My Tweaks');
    expect(modOfJar('ore-buddy.jar')).toBe('ore-buddy');
    expect(modOfJar('Fabric-1.0.jar')).toBe('Fabric');
    expect(modOfJar('forgematica.jar')).toBe('forgematica');
  });

  it('keeps the whole name when nothing else is left', () => {
    expect(modOfJar('-1.0.jar')).toBe('-1.0');
    expect(modOfJar('.jar')).toBe('');
  });
});
