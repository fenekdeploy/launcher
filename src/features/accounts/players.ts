import type { AccountSummary, MicrosoftAccount, ProfileRef } from '../../lib/contracts';
import { strings } from '../../lib/strings';

/** Who plays: a Microsoft account, a demo player name, the launcher account, or no one
 * yet: the player sets their own name first, nobody plays as "Player". */
export type Player =
  | { kind: 'microsoft'; account: MicrosoftAccount }
  | { kind: 'notoken'; name: string }
  | { kind: 'launcher'; name: string }
  | { kind: 'none' };

/** The account or profile `ref` names, if it still exists. */
export function lookup(account: AccountSummary, ref: ProfileRef | null): Player | null {
  if (ref === null) return null;
  if (ref.kind === 'microsoft') {
    const found = account.accounts.find((a) => a.profileId === ref.id);
    return found === undefined ? null : { kind: 'microsoft', account: found };
  }
  if (ref.kind === 'launcher') {
    const own = account.launcherAccount;
    return own.id === ref.id && own.nick !== null ? { kind: 'launcher', name: own.nick } : null;
  }
  const found = account.notokenProfiles.find((p) => p.id === ref.id);
  return found === undefined ? null : { kind: 'notoken', name: found.name };
}

/** The default player of new and unassigned installations; no one before a name is set. */
export function defaultPlayer(account: AccountSummary): Player {
  return lookup(account, account.defaultProfile) ?? { kind: 'none' };
}

/** Whether the installation has someone to play as: its own player, else the default. */
export function hasPlayer(account: AccountSummary, profile: ProfileRef | null): boolean {
  return lookup(account, profile) !== null || lookup(account, account.defaultProfile) !== null;
}

/** The player's name alone. */
export function playerName(player: Player): string {
  switch (player.kind) {
    case 'microsoft':
      return player.account.profileName;
    case 'none':
      return strings.accounts.noPlayer;
    default:
      return player.name;
  }
}

/** The player in words, "Default: …" for the default: what a PlayerTag shows. */
export function playerText(player: Player, isDefault = false): string {
  const label = playerLabel(player);
  return isDefault ? strings.accounts.playAsDefault({ name: label }) : label;
}

export function playerLabel(player: Player): string {
  switch (player.kind) {
    case 'microsoft':
      return strings.accounts.microsoftLabel({ name: player.account.profileName });
    case 'launcher':
      return strings.accounts.launcherLabel({ name: player.name });
    case 'notoken':
      return strings.accounts.notokenLabel({ name: player.name });
    case 'none':
      return strings.accounts.noPlayer;
  }
}

export function sameProfile(a: ProfileRef | null, b: ProfileRef | null): boolean {
  return a?.kind === b?.kind && a?.id === b?.id;
}

/** What the chosen play mode means, or why offline cannot be chosen. */
export function playModeHint(offline: boolean, allowed: boolean): string {
  const a = strings.accounts;
  return !allowed ? a.offlineNeedsOwner : offline ? a.offlineHint : a.demoHint;
}
