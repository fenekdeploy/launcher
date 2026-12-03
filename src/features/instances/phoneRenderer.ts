import type { InstanceSummary, PhoneRendererChoice } from '../../lib/contracts';
import { strings } from '../../lib/strings';

const t = strings.details;

export type PhoneRendererMismatch = 'gl4esModern' | 'mobilegluesLegacy' | null;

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

/**
 * Non-blocking compatibility warning when a manual renderer conflicts with the pack's
 * OpenGL pipeline (1.17+ needs OpenGL 3.2+ core; 1.16/Cleanroom/lwjgl3ify need OpenGL 2.1).
 */
export function phoneRendererMismatch(
  choice: PhoneRendererChoice,
  instance: Pick<InstanceSummary, 'javaMajor' | 'java' | 'loader'>,
): PhoneRendererMismatch {
  const javaMajor = instance.javaMajor ?? instance.java?.major ?? null;
  const fixedPipeline =
    instance.loader?.kind === 'cleanroom' || instance.loader?.kind === 'lwjgl3ify';
  if (choice === 'gl4es' && javaMajor !== null && javaMajor >= 17 && !fixedPipeline) {
    return 'gl4esModern';
  }
  if (choice === 'mobileglues' && (javaMajor === 8 || fixedPipeline)) {
    return 'mobilegluesLegacy';
  }
  return null;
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
