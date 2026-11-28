import type { IconChoice, InstanceSummary } from '../../../lib/contracts';
import { useIconSource } from '../icons/iconSources';
import { isInstallIconKey, lookOf, type IconLook } from '../icons/installIcon';

/** How the installation looks with the draft's picture; undefined while it has none. */
export function useDraftLook(
  instance: InstanceSummary,
  icon: IconChoice | null,
  tried: string | null = null,
): IconLook | undefined {
  const shared = useIconSource(instance.id);
  if (icon === null && tried === null) return undefined;
  const source = shared ?? {
    id: instance.id,
    versionId: instance.versionId,
    loader: instance.loader,
    icon: instance.icon,
    pack: null,
    packProject: null,
    picture: null,
  };
  if (icon?.kind === 'picture') return { kind: 'image', src: `data:image/png;base64,${icon.png}` };
  const now = icon?.kind === 'auto' ? lookOf({ ...source, icon: null }) : lookOf(source);
  if (icon?.kind === 'art' && isInstallIconKey(icon.key)) {
    return { kind: 'art', key: icon.key, ground: tried ?? icon.ground };
  }
  if (tried !== null && now.kind === 'art') return { ...now, ground: tried };
  return now;
}
