import { useRef } from 'react';
import type { InstanceSummary, LoaderChoice } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { useCommand } from '../../lib/useCommand';
import type { InstallIconKey } from './icons/art';
import { GROUNDS } from './icons/installIcon';

/** What a new installation is made of on the new-installation page and the empty screen. */
export interface NewInstallation {
  name: string;
  versionId: string;
  loader: LoaderChoice | null;
  /** A pixel picture chosen; null keeps the launcher's own. */
  picture: InstallIconKey | null;
  /** Fenek Skins in the game. */
  launcherSkins: boolean;
  /** LiteLoader next to Forge; only offered where it runs there. */
  liteloader?: boolean;
}

/**
 * Creates an installation, gives it its picture and Fenek Skins, makes it the
 * chosen one and starts its install: "Create and download". A retry after a later
 * step failed does not create a second installation.
 */
export function useCreateInstallation() {
  // The installation made for these choices, when a later step failed.
  const made = useRef<{ key: string; instance: InstanceSummary } | null>(null);
  return useCommand(async (requestId: string, choice: NewInstallation) => {
    const liteloader = choice.liteloader === true;
    const key = JSON.stringify([choice.name, choice.versionId, choice.loader, liteloader]);
    let instance = made.current?.key === key ? made.current.instance : null;
    if (instance === null) {
      instance = await ipc.createInstance(
        {
          displayName: choice.name,
          versionId: choice.versionId,
          loader: choice.loader,
          ...(liteloader ? { liteloader } : {}),
        },
        requestId,
      );
      made.current = { key, instance };
    }
    const id = instance.id;
    // The picture and the skins are niceties: the installation stands without them.
    if (choice.picture !== null) {
      await ipc
        .setInstanceIcon({
          instanceId: id,
          icon: { kind: 'art', key: choice.picture, ground: GROUNDS[0] },
        })
        .catch(() => undefined);
    }
    if (choice.launcherSkins !== instance.launcherSkins) {
      const updated = await ipc
        .updateInstanceSettings({
          instanceId: id,
          maxHeapMib: instance.maxHeapMib,
          resolution: instance.resolution,
          launcherSkins: choice.launcherSkins,
        })
        .catch(() => null);
      // A retry compares with what the installation holds now, not as it was made.
      if (updated !== null) {
        instance = updated;
        made.current = { key, instance };
      }
    }
    await ipc.setAppSettings({ selectedInstanceId: id });
    // The page gives way to the list, where its install shows.
    await ipc.installInstance(id);
    made.current = null;
    return instance;
  });
}
