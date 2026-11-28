import { useCallback, useEffect, useState, type ReactNode } from 'react';
import type { AppSnapshot, FavReady, FeedUpdatesCard } from '../../lib/contracts';
import { ipc, onFavWaits, onFeedModUpdates } from '../../lib/ipc';
import { readyOf } from '../mods/favs/waits';
import { WaitsCard } from './WaitsCard';
import { Cell } from './Card';
import { ModUpdatesCard, PackUpdateCard, type HideScope } from './ModUpdatesCard';

/** What the player's own cards can open. */
export interface PersonalActions {
  /** Opens the Mods tab of an installation. */
  onOpenMods: (instanceId: string) => void;
  /** Starts the game of an installation. */
  onPlay: (instanceId: string) => void;
  /** Opens the favourites' "Waiting for a version", with this installation chosen. */
  onOpenWaits?: ((instanceId: string | null) => void) | undefined;
}

/**
 * The feed's cards about the player's own installations: asked for when the
 * feed shows, again on Refresh and when the connection returns; a round of checks
 * the core runs after that sends fresh ones. Nothing when they are off.
 */
export function usePersonalCells(
  snapshot: AppSnapshot,
  refreshes: number,
  { onOpenMods, onPlay, onOpenWaits }: PersonalActions,
): ReactNode[] {
  const on = snapshot.settings.feed.modUpdates;
  const online = snapshot.network !== 'offline';
  const [cards, setCards] = useState<FeedUpdatesCard[]>([]);
  // Versions waited for in the favourites that came out (stage 4).
  const [ready, setReady] = useState<FavReady[]>([]);

  useEffect(() => {
    let live = true;
    ipc
      .modsFavWaits(false)
      .then((found) => {
        if (live) setReady(readyOf(found));
      })
      .catch(() => {
        // No data folder yet, or the core is not there (tests): nothing to show.
      });
    const unlisten = onFavWaits((found) => {
      setReady(readyOf(found));
    });
    return () => {
      live = false;
      unlisten();
    };
  }, [online, refreshes]);

  const load = useCallback(() => {
    ipc
      .feedModUpdates()
      .then((found) => {
        setCards(Array.isArray(found) ? found : []);
      })
      .catch(() => {
        setCards([]);
      });
  }, []);

  useEffect(() => {
    if (on) load();
  }, [on, online, refreshes, load]);

  useEffect(() => {
    if (!on) return;
    return onFeedModUpdates((found) => {
      setCards(Array.isArray(found) ? found : []);
    });
  }, [on]);

  const hide = (instanceId: string, scope: HideScope) => {
    // Gone at once; the core keeps it hidden.
    setCards((now) => now.filter((card) => card.instanceId !== instanceId));
    void ipc.feedHideModUpdates({ instanceId, scope }).catch(() => undefined);
  };
  const turnOff = () => {
    void ipc.setAppSettings({ feed: { modUpdates: false } }).catch(() => undefined);
  };

  const cells: ReactNode[] = [];
  if (ready.length > 0) {
    cells.push(
      <Cell key="fav-waits">
        <WaitsCard
          ready={ready}
          instances={snapshot.instances}
          selected={snapshot.settings.selectedInstanceId}
          onOpen={onOpenWaits}
          onHide={() => {
            const versions = ready.map((r) => r.versionId);
            setReady([]);
            void ipc.modsFavWaitsHide(versions).catch(() => undefined);
          }}
        />
      </Cell>,
    );
  }
  // Turned off: none, whatever was asked before.
  for (const card of on ? cards : []) {
    const instance = snapshot.instances.find((i) => i.id === card.instanceId);
    if (instance === undefined) continue;
    const held = instance.busy || snapshot.currentRun?.instanceId === instance.id;
    const actions = {
      card,
      instance,
      held,
      onOpenMods,
      onPlay,
      onHide: hide,
      onTurnOff: turnOff,
      onChanged: load,
    };
    if (card.updates.length > 0 || card.keptAt !== null) {
      cells.push(
        <Cell key={`updates:${card.instanceId}`}>
          <ModUpdatesCard {...actions} />
        </Cell>,
      );
    }
    if (card.pack !== null) {
      cells.push(
        <Cell key={`pack:${card.instanceId}`}>
          <PackUpdateCard {...actions} pack={card.pack} />
        </Cell>,
      );
    }
  }
  return cells;
}
