import type { ModsYours, ModsYoursChoice, ModsYoursPick } from '../../lib/contracts';

/** The picks the window starts with: what the launcher suggests for each own mod. */
export function startYours(yours: readonly ModsYours[]): Record<string, ModsYoursChoice> {
  return Object.fromEntries(yours.map((y) => [y.path, y.pick]));
}

/** The picks as the update takes them: a kept mod with a version for the new Minecraft
 * takes it. */
export function yoursPicks(
  yours: readonly ModsYours[],
  picked: Record<string, ModsYoursChoice>,
): ModsYoursPick[] {
  return yours.map((y) => {
    const pick = picked[y.path] ?? y.pick;
    return pick === 'keep' && y.to !== null
      ? { path: y.path, pick, to: y.to }
      : { path: y.path, pick };
  });
}
