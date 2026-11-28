// An invite to the server the game is on: an ordinary chat message
// that reads well as text and that the launcher turns into a card with "Join".
//
//   🎮 invite play.example.com:25565 1.21.1 fabric
//   🎮 invite code@play.example.com:25565 26.4 fabric
//
// From 26.4 the address may carry the server's connection code and parameters
// the card shows the host and port, Join takes the whole address. The
// address and version come from another player, so they are checked here for
// the card and again by the core before anything starts.

import type { InstanceSummary, LoaderKind } from '../../lib/contracts';
import { validServerAddress } from '../../lib/serverAddress';

export interface Invite {
  /** `host:port`, or from 26.4 `code@host:port?k=v` */
  server: string;
  version: string;
  /** The mod loader the inviting game runs, or null for vanilla. */
  loader: LoaderKind | null;
}

const PREFIX = '🎮 invite ';
const LOADERS: readonly LoaderKind[] = ['fabric', 'quilt', 'forge', 'neoforge', 'optifine'];
const VERSION = /^[0-9A-Za-z._+-]{1,40}$/;

/** A server address with its port, as the game reports it (adds a code). */
export function validServer(server: string): boolean {
  return /:\d{1,5}(\?|$)/.test(server) && validServerAddress(server);
}

export function inviteBody(invite: Invite): string {
  return `${PREFIX}${invite.server} ${invite.version}${invite.loader === null ? '' : ` ${invite.loader}`}`;
}

/** The invite in a message, or null when the message is just text. */
export function parseInvite(body: string): Invite | null {
  if (!body.startsWith(PREFIX)) return null;
  const parts = body.slice(PREFIX.length).split(' ');
  if (parts.length < 2 || parts.length > 3) return null;
  const [server, version, loader] = parts as [string, string, string | undefined];
  if (!validServer(server) || !VERSION.test(version)) return null;
  if (loader !== undefined && !(LOADERS as readonly string[]).includes(loader)) return null;
  return { server, version, loader: (loader as LoaderKind | undefined) ?? null };
}

/** Installations that can join: the same Minecraft version, the same loader first. */
export function installationsFor(invite: Invite, instances: InstanceSummary[]): InstanceSummary[] {
  const same = instances.filter((i) => i.versionId === invite.version && i.health === 'ready');
  const loaderOf = (i: InstanceSummary) => i.loader?.kind ?? null;
  return [
    ...same.filter((i) => loaderOf(i) === invite.loader),
    ...same.filter((i) => loaderOf(i) !== invite.loader),
  ];
}
