import type { ReactNode } from 'react';
import type { AppSnapshot } from '../../lib/contracts';
import { Cell } from './Card';
import { ServersTile } from './ServersTile';
import { useServerAds } from './useServerAds';

/** Servers in the tile: the first with its text and Play, then six rows. */
export const TILE_SIZE = 7;

/** What the servers tile can open. */
export interface ServersTileActions {
  /** The Servers tab, at a server of the list, or at its top. */
  onOpenServers: (adId: string | null) => void;
}

/**
 * The Servers tab's list as one tile of the feed: the
 * same ads of the place `servers` in the service's order, repeated here, not a place of
 * its own. The first place with its text and Play, six more rows that open the server
 * on the tab, and More servers… First under All, after outages and invites; nothing
 * when the service has none or cannot be reached.
 */
export function useServersTile(
  snapshot: AppSnapshot,
  refreshes: number,
  { onOpenServers }: ServersTileActions,
): ReactNode[] {
  const ads = useServerAds('servers', TILE_SIZE, refreshes);
  const [first, ...rest] = ads;
  if (first === undefined) return [];
  return [
    <Cell key="servers">
      <ServersTile first={first} rest={rest} snapshot={snapshot} onOpenServers={onOpenServers} />
    </Cell>,
  ];
}
