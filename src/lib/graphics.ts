import type { FrameSample, GraphicsBackend, GraphicsRecord, PackGraphics } from './contracts';

/** The backends by their own names, the same in every language. */
export const backendNames: Record<GraphicsBackend, string> = {
  opengl: 'OpenGL',
  vulkan: 'Vulkan',
};

/** Stutters a minute. */
function stutterRate(sample: FrameSample): number {
  return sample.stutters / Math.max(sample.seconds / 60, 1);
}

/**
 * The backend to suggest in "Smooth play": both were measured the same way
 * (with or without it), one is more than 15% faster on average frames and no worse on
 * stutters, and the installation does not run on it already.
 */
export function fasterBackend(graphics: GraphicsRecord): GraphicsBackend | null {
  const { opengl, vulkan } = graphics;
  if (graphics.offered !== true || opengl === undefined || vulkan === undefined) return null;
  if (opengl.smooth !== vulkan.smooth) return null;
  const pairs: [GraphicsBackend, FrameSample, FrameSample][] = [
    ['vulkan', vulkan, opengl],
    ['opengl', opengl, vulkan],
  ];
  const found = pairs.find(
    ([, fast, slow]) => fast.fps * 100 > slow.fps * 115 && stutterRate(fast) <= stutterRate(slow),
  );
  if (found === undefined) return null;
  const [backend] = found;
  const choice = graphics.choice ?? 'game';
  if (choice === backend || (choice === 'game' && graphics.last === backend)) return null;
  return backend;
}

/** A modpack's graphics in words, or `null` when it sets none. */
export function packGraphicsWords(
  graphics: PackGraphics | undefined,
  game: string,
  words: { pc: (v: { pc: string }) => string; phone: (v: { pc: string; phone: string }) => string },
): string | null {
  if (graphics === undefined || (graphics.pc === undefined && graphics.phone === undefined)) {
    return null;
  }
  const pc = graphics.pc === undefined ? game : backendNames[graphics.pc];
  return graphics.phone === undefined || graphics.phone === graphics.pc
    ? words.pc({ pc })
    : words.phone({ pc, phone: backendNames[graphics.phone] });
}

/** What an installation passes on to its modpack: its own choice where the
 * game has one, and the author's for the other kind of device. */
export function installationPackGraphics(record: GraphicsRecord, phone = false): PackGraphics {
  const own =
    (record.offered === true || phone) && record.choice !== undefined && record.choice !== 'game'
      ? record.choice
      : undefined;
  const pack: PackGraphics = {};
  const [here, there] = phone ? (['phone', 'pc'] as const) : (['pc', 'phone'] as const);
  if (own !== undefined) pack[here] = own;
  if (record.forOther !== undefined) pack[there] = record.forOther;
  return pack;
}
