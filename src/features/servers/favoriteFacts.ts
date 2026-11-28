import { ipc } from '../../lib/ipc';
import type { SharedServer } from '../../lib/serverShare';
import { factsOf, type ServerFacts } from '../friends/sharedServers';
import { moveFavorite, updateFavorite, type Favorite } from './favorites';
import { FIRST_QUERY, SEARCH_MAX_LENGTH } from './monitor/monitor';

/** A catalog server at exactly this address, or null. */
async function listingAt(address: string): Promise<SharedServer | null> {
  if (address.length > SEARCH_MAX_LENGTH) return null;
  try {
    const page = await ipc.monitorPage({ ...FIRST_QUERY, search: address });
    const wanted = address.toLowerCase();
    const found = page.servers.find((one) => one.address.toLowerCase() === wanted);
    return found === undefined ? null : { kind: 'listing', id: found.id };
  } catch {
    // The catalog cannot say: the server stays as it was kept.
    return null;
  }
}

/**
 * What a favourite's card shows, as the ads or the catalog say it now; null when the
 * server is in neither. An ad that ended is looked up in the catalog by its address
 * and kept by the catalog's number from then on. The name and address it has now are
 * kept with the favourite, so a server that goes away is still found by them.
 */
export async function favoriteFacts(
  favorite: Favorite,
  again: boolean,
): Promise<ServerFacts | null> {
  let server = favorite.server;
  let facts = await factsOf(server, again);
  if (facts === null && server.kind === 'ad') {
    const listing = await listingAt(favorite.address);
    if (listing !== null) {
      facts = await factsOf(listing, again);
      if (facts !== null) {
        moveFavorite(server, listing);
        server = listing;
      }
    }
  }
  if (facts !== null) updateFavorite(server, facts.name, facts.address);
  return facts;
}
