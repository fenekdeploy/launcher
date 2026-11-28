import type { WorldsRoom, WorldsRoomIcon } from '../../lib/contracts';
import type { InstallIconKey } from '../instances/icons/art';
import { autoKey, isInstallIconKey, type IconLook } from '../instances/icons/installIcon';

/** A ground the interface paints: `#rrggbb` in lowercase, never anything a style could read
 * otherwise. */
export const GROUND = /^#[0-9a-f]{6}$/;

/** A room's picture as the service sent it, when the interface can draw it. */
export function drawable(icon: WorldsRoomIcon | null | undefined): WorldsRoomIcon | null {
  return icon != null && isInstallIconKey(icon.key) && GROUND.test(icon.ground) ? icon : null;
}

/** The pixel picture the launcher gives a room nobody chose one for: by its id. */
export function ownKey(room: Pick<WorldsRoom, 'id' | 'minecraft'>): InstallIconKey {
  return autoKey({ id: room.id, versionId: room.minecraft, loader: null });
}

/** What a room shows: the picture its managers chose, else one the launcher picks. */
export function roomLook(room: Pick<WorldsRoom, 'id' | 'minecraft' | 'icon'>): IconLook {
  const icon = drawable(room.icon);
  return icon === null
    ? { kind: 'art', key: ownKey(room), ground: null }
    : { kind: 'art', key: icon.key as InstallIconKey, ground: icon.ground };
}
