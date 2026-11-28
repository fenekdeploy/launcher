/**
 * The installation's picture for a phone's game screen while the game starts: the
 * lists' picture drawn as a square PNG, which the core keeps beside the installation
 * (`phone_game_cover`, `crate::icons::save_cover`). The pictures are drawn by the
 * installations' feature, which hands its drawer in here (`InstanceIcons.tsx`).
 */
import { onPhone } from './phone';

type Drawer = (instanceId: string) => Promise<string | null>;

let drawer: Drawer | null = null;

export function setGameCoverDrawer(draw: Drawer | null): void {
  drawer = draw;
}

/** The cover as base64 PNG, or null off a phone or when it cannot be drawn. */
export async function gameCover(instanceId: string): Promise<string | null> {
  if (!onPhone() || drawer === null) return null;
  try {
    return await drawer(instanceId);
  } catch {
    return null;
  }
}
