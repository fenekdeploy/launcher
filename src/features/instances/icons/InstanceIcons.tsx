import { useEffect, useMemo, useState, type ReactNode } from 'react';
import type { InstanceIconExtras, InstanceSummary } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { setGameCoverDrawer } from '../../../lib/gameCover';
import { drawCover } from './gameCover';
import { IconSources } from './iconSources';

/**
 * What every installation's picture is drawn from: the snapshot, and the modpack
 * icons and own pictures the core reads from disk. Those are read again when an
 * installation comes or goes, changes its picture or finishes an install.
 */
export function InstanceIconsProvider({
  instances,
  children,
}: {
  instances: readonly InstanceSummary[];
  children: ReactNode;
}) {
  const [extras, setExtras] = useState<ReadonlyMap<string, InstanceIconExtras>>(new Map());
  const key = instances
    .map((i) => `${i.id}:${i.health}:${i.icon?.kind === 'picture' ? i.icon.sha256 : ''}`)
    .join('|');
  useEffect(() => {
    let live = true;
    Promise.resolve()
      .then(() => ipc.instanceIconExtras())
      .then(
        (list) => {
          if (live && Array.isArray(list)) setExtras(new Map(list.map((e) => [e.instanceId, e])));
        },
        // Without them every installation still has its pixel picture.
        () => undefined,
      );
    return () => {
      live = false;
    };
  }, [key]);
  const sources = useMemo(
    () =>
      new Map(
        instances.map((i) => [
          i.id,
          {
            id: i.id,
            versionId: i.versionId,
            loader: i.loader,
            // eslint-disable-next-line @typescript-eslint/no-unnecessary-condition -- an older core sends none
            icon: i.icon ?? null,
            pack: extras.get(i.id)?.pack ?? null,
            packProject: extras.get(i.id)?.packProject ?? null,
            picture: extras.get(i.id)?.picture ?? null,
          },
        ]),
      ),
    [instances, extras],
  );
  // A phone's game screen shows the picture while the game starts (`lib/gameCover.ts`).
  useEffect(() => {
    setGameCoverDrawer((id) => {
      const source = sources.get(id);
      return source === undefined ? Promise.resolve(null) : drawCover(source);
    });
    return () => {
      setGameCoverDrawer(null);
    };
  }, [sources]);
  return <IconSources.Provider value={sources}>{children}</IconSources.Provider>;
}
