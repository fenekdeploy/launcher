import type { InstanceSummary, PhoneRendererChoice } from '../../lib/contracts';
import { strings } from '../../lib/strings';

const t = strings.details;

export type PhoneRendererMismatch = 'mobilegluesLegacy' | null;

/** Whether this installation offers the built-in Android OpenGL renderer selector. */
export function phoneRendererOffered(instance: InstanceSummary): boolean {
  if (instance.graphics.offered === true || instance.graphics.phone === true) return false;
  return (
    (instance.phoneRenderer !== null && instance.phoneRenderer !== undefined) ||
    (instance.zink !== null && instance.zink !== undefined)
  );
}

/** Whether Zink (signed Mesa/Turnip) is offered alongside the built-in translators. */
export function zinkOfferedFor(instance: InstanceSummary): boolean {
  return instance.zink !== null && instance.zink !== undefined;
}

/** Effective Android OpenGL renderer choice, honoring legacy `zink` snapshots. */
export function effectivePhoneRenderer(instance: InstanceSummary): PhoneRendererChoice {
  if (instance.phoneRenderer !== null && instance.phoneRenderer !== undefined) {
    return instance.phoneRenderer;
  }
  return instance.zink === true ? 'zink' : 'auto';
}

/** Whether the game still draws with OpenGL's fixed pipeline: before 1.17 (Java below
 * 16), and Cleanroom and lwjgl3ify, which run such games on a newer Java. */
function fixedPipeline(instance: Pick<InstanceSummary, 'javaMajor' | 'java' | 'loader'>): boolean {
  const javaMajor = instance.javaMajor ?? instance.java?.major ?? null;
  return (
    (javaMajor !== null && javaMajor < 16) ||
    instance.loader?.kind === 'cleanroom' ||
    instance.loader?.kind === 'lwjgl3ify'
  );
}

/**
 * Whether GL4ES is offered: it gives OpenGL 2.1, and 1.17 and newer ask for 3.2 and end
 * on their first shader, so only a game of the fixed pipeline gets the choice (the core
 * reads a kept GL4ES choice as Auto on any other game). Offered too while the game's
 * Java is not known yet.
 */
export function gl4esOfferedFor(
  instance: Pick<InstanceSummary, 'javaMajor' | 'java' | 'loader'>,
): boolean {
  const javaMajor = instance.javaMajor ?? instance.java?.major ?? null;
  return javaMajor === null || fixedPipeline(instance);
}

/**
 * Non-blocking compatibility warning when a manual renderer conflicts with the pack's
 * OpenGL pipeline (1.16 and older, Cleanroom and lwjgl3ify need OpenGL 2.1).
 */
export function phoneRendererMismatch(
  choice: PhoneRendererChoice,
  instance: Pick<InstanceSummary, 'javaMajor' | 'java' | 'loader'>,
): PhoneRendererMismatch {
  return choice === 'mobileglues' && fixedPipeline(instance) ? 'mobilegluesLegacy' : null;
}

/** Display label for a built-in Android OpenGL renderer choice. */
export function phoneRendererLabel(choice: PhoneRendererChoice): string {
  switch (choice) {
    case 'auto':
      return t.phoneRendererAuto;
    case 'mobileglues':
      return t.phoneRendererMobileglues;
    case 'gl4es':
      return t.phoneRendererGl4es;
    case 'zink':
      return t.zinkName;
  }
}
