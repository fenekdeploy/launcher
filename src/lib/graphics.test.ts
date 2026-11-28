import { describe, expect, it } from 'vitest';
import type { FrameSample, GraphicsRecord } from './contracts';
import { fasterBackend, installationPackGraphics, packGraphicsWords } from './graphics';

const sample = (fps: number, stutters: number, smooth = false): FrameSample => ({
  at: '2026-11-13T06:00:00Z',
  seconds: 600,
  fps,
  low: Math.round(fps / 2),
  stutters,
  smooth,
});

describe('fasterBackend', () => {
  const both = (gl: FrameSample, vk: FrameSample, extra: Partial<GraphicsRecord> = {}) =>
    fasterBackend({ offered: true, opengl: gl, vulkan: vk, ...extra });

  it('suggests a backend more than 15% faster and no worse on stutters', () => {
    expect(both(sample(100, 10), sample(120, 10), { choice: 'opengl' })).toBe('vulkan');
    expect(both(sample(140, 2), sample(100, 5), { choice: 'vulkan' })).toBe('opengl');
    expect(both(sample(100, 10), sample(120, 10), { last: 'opengl' })).toBe('vulkan');
  });

  it('says nothing for a small gain, more stutters or unlike games', () => {
    expect(both(sample(100, 10), sample(115, 10))).toBeNull();
    expect(both(sample(100, 10), sample(150, 11))).toBeNull();
    expect(both(sample(100, 10, true), sample(150, 10, false))).toBeNull();
  });

  it('says nothing when it runs on the faster one or there is no choice', () => {
    expect(both(sample(100, 10), sample(130, 10), { choice: 'vulkan' })).toBeNull();
    expect(both(sample(100, 10), sample(130, 10), { last: 'vulkan' })).toBeNull();
    expect(fasterBackend({ opengl: sample(100, 1), vulkan: sample(200, 1) })).toBeNull();
    expect(fasterBackend({ offered: true, vulkan: sample(200, 1) })).toBeNull();
  });
});

describe('a modpack graphics', () => {
  const words = {
    pc: ({ pc }: { pc: string }) => `G: ${pc}`,
    phone: ({ pc, phone }: { pc: string; phone: string }) => `G: ${pc}, phone ${phone}`,
  };

  it('names what the pack sets, and nothing when it sets none', () => {
    expect(packGraphicsWords(undefined, 'Game', words)).toBeNull();
    expect(packGraphicsWords({}, 'Game', words)).toBeNull();
    expect(packGraphicsWords({ pc: 'opengl' }, 'Game', words)).toBe('G: OpenGL');
    expect(packGraphicsWords({ pc: 'vulkan', phone: 'vulkan' }, 'Game', words)).toBe('G: Vulkan');
    expect(packGraphicsWords({ pc: 'vulkan', phone: 'opengl' }, 'Game', words)).toBe(
      'G: Vulkan, phone OpenGL',
    );
    expect(packGraphicsWords({ phone: 'opengl' }, 'Game', words)).toBe('G: Game, phone OpenGL');
  });

  it('passes on the installation choice only where the game has one', () => {
    expect(installationPackGraphics({ choice: 'vulkan' })).toEqual({});
    expect(installationPackGraphics({ choice: 'vulkan', offered: true })).toEqual({ pc: 'vulkan' });
    expect(installationPackGraphics({ choice: 'game', offered: true })).toEqual({});
    expect(
      installationPackGraphics({ choice: 'opengl', offered: true, forOther: 'vulkan' }),
    ).toEqual({ pc: 'opengl', phone: 'vulkan' });
    expect(installationPackGraphics({ choice: 'opengl', forOther: 'vulkan' }, true)).toEqual({
      phone: 'opengl',
      pc: 'vulkan',
    });
  });
});
