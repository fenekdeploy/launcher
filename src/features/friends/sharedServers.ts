import type { ServerTag } from '../../lib/contracts';
import { feedProblem, ipc, monitorProblem } from '../../lib/ipc';
import { sharedNumber, type SharedServer } from '../../lib/serverShare';

/** What a card shows of a shared server, read by its number. */
export interface ServerFacts {
  name: string;
  address: string;
  icon: string | null;
  up: boolean | null;
  online: number | null;
  max: number | null;
  /** The version Play starts: the ad's own, or the catalog server's newest. */
  version: string;
  oldest: string;
  newest: string;
  /** Every version it lets in, newest first; at least the one Play starts. */
  versions: string[];
  tags: ServerTag[];
  licensed: boolean | null;
}

/** How long a server read stays fresh for the cards of this run. */
const KEEP_MS = 5 * 60_000;

/** Reads this run, by number: several cards of one server ask once. */
const reads = new Map<string, { at: number; facts: Promise<ServerFacts | null> }>();

/** Forgets the reads of this run (tests start afresh). */
export function forgetSharedServers() {
  reads.clear();
}

/** An ad among the live ads of the Servers tab, then of the feed; null when gone. */
async function adFacts(id: string): Promise<ServerFacts | null> {
  for (const place of ['servers', 'feed'] as const) {
    let ads;
    try {
      ({ ads } = await ipc.feedServerAds(place, false));
    } catch (failure) {
      // The feed off: no ads are read, and the card says the server is not listed.
      if (feedProblem(failure) === 'disabled') return null;
      throw failure;
    }
    const ad = ads.find((one) => one.id === id);
    if (ad !== undefined) {
      return {
        name: ad.name,
        address: ad.address,
        icon: ad.icon,
        up: ad.up,
        online: ad.online,
        max: ad.max,
        version: ad.version,
        oldest: ad.versions.at(-1) ?? ad.version,
        newest: ad.versions[0] ?? ad.version,
        versions: ad.versions.length > 0 ? ad.versions : [ad.version],
        tags: ad.tags,
        licensed: ad.licensed,
      };
    }
  }
  return null;
}

async function listingFacts(id: string): Promise<ServerFacts | null> {
  try {
    const { server, versions } = await ipc.monitorServer(id);
    return {
      name: server.name,
      address: server.address,
      icon: server.icon,
      up: server.up,
      online: server.online,
      max: server.max,
      version: server.newest,
      oldest: server.oldest,
      newest: server.newest,
      versions: versions.length > 0 ? versions : [server.newest],
      tags: server.tags,
      licensed: server.licensed,
    };
  } catch (failure) {
    if (monitorProblem(failure) === 'not_found') return null;
    throw failure;
  }
}

export function factsOf(server: SharedServer, again: boolean): Promise<ServerFacts | null> {
  const key = sharedNumber(server);
  const now = Date.now();
  const known = reads.get(key);
  if (!again && known !== undefined && now - known.at < KEEP_MS) return known.facts;
  const facts = server.kind === 'ad' ? adFacts(server.id) : listingFacts(server.id);
  reads.set(key, { at: now, facts });
  facts.catch(() => {
    if (reads.get(key)?.facts === facts) reads.delete(key);
  });
  return facts;
}
