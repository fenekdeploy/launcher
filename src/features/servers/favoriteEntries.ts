import type { GameServer } from '../../lib/contracts';
import { sharedNumber } from '../../lib/serverShare';
import type { Favorite } from './favorites';
import { gameKey, type GameList } from './gameServers';

/**
 * One line of "Favourites": a bookmarked server of the ads or the catalog, or a server
 * of the game's own list that we know nothing more of.
 */
export type FavoriteEntry =
  | { kind: 'favorite'; key: string; favorite: Favorite }
  | { kind: 'game'; key: string; server: GameServer };

/**
 * The lines in order: the game's shared list as it is, a server we have a
 * bookmark for shown once with what the catalog says of it; then the bookmarks the
 * game's list lacks, newest first.
 */
export function favoriteEntries(list: readonly Favorite[], game: GameList): FavoriteEntry[] {
  const byAddress = new Map<string, Favorite>();
  for (const favorite of list) {
    const key = gameKey(favorite.address);
    if (!byAddress.has(key)) byAddress.set(key, favorite);
  }
  const entries: FavoriteEntry[] = [];
  const seen = new Set<string>();
  if (game.on) {
    for (const server of game.servers) {
      const address = gameKey(server.address);
      const favorite = byAddress.get(address);
      const key = favorite === undefined ? `game:${address}` : sharedNumber(favorite.server);
      if (seen.has(key)) continue;
      seen.add(key);
      entries.push(
        favorite === undefined
          ? { kind: 'game', key, server }
          : { kind: 'favorite', key, favorite },
      );
    }
  }
  for (const favorite of list) {
    const key = sharedNumber(favorite.server);
    if (seen.has(key)) continue;
    seen.add(key);
    entries.push({ kind: 'favorite', key, favorite });
  }
  return entries;
}
