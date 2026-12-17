import { useId } from 'react';
import { Notice } from '../../components/Notice';
import a11y from '../../components/a11y.module.css';
import { type PickOption, PickList } from '../../components/PickList';
import type { AccountSummary, InstanceSummary, ProfileRef } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { onPhone } from '../../lib/phone';
import { PlayerFace, PlayerTag } from '../accounts/PlayerTag';
import { useMicrosoftHeads } from '../accounts/useMicrosoftHeads';
import { useOwnSkin } from '../skins/useOwnSkin';
import { type Player, defaultPlayer, lookup, playerText, sameProfile } from '../accounts/players';
import styles from './Instances.module.css';

const a = strings.accounts;

function encode(profile: ProfileRef | null): string {
  return profile === null ? '' : `${profile.kind}:${profile.id}`;
}

function decode(value: string): ProfileRef | null {
  if (value === '') return null;
  const [kind, ...rest] = value.split(':');
  const id = rest.join(':');
  if (kind === 'microsoft' || kind === 'launcher') return { kind, id };
  return { kind: 'notoken', id };
}

/** Chooses who plays one installation: the default, an account or a demo profile. */
export function PlayAs({
  instance,
  account,
  compact = false,
  label,
}: {
  instance: InstanceSummary;
  account: AccountSummary;
  /** In one line, as in the launch bar. */
  compact?: boolean;
  /** The list's name, only for assistive technology, where a row already shows whose
   * it is (the Accounts screen's installations). */
  label?: string;
}) {
  const labelId = useId();
  const choose = useCommand((requestId: string, profile: ProfileRef | null) =>
    ipc.setInstanceProfile(instance.id, profile, requestId),
  );
  // A profile that no longer exists, or the default itself, shows as the default;
  // the default player is not listed a second time.
  const isDefault = (ref: ProfileRef) => sameProfile(ref, account.defaultProfile);
  const current =
    lookup(account, instance.profile) === null ||
    (instance.profile !== null && isDefault(instance.profile))
      ? null
      : instance.profile;
  const launcher = account.launcherAccount;
  // The launch bar shows the chosen player's head: their own skin, a Microsoft head, or
  // the fennec for a name without a skin.
  const ownSkin = useOwnSkin(compact ? launcher.nick : null);
  const heads = useMicrosoftHeads(compact ? account.accounts : []);
  const face = (player: Player, first: boolean) => (
    <PlayerFace
      player={player}
      isDefault={first}
      texture={player.kind === 'launcher' ? ownSkin : null}
      head={player.kind === 'microsoft' ? (heads.get(player.account.profileId) ?? null) : null}
      headOnly={onPhone()}
    />
  );
  const option = (value: string, player: Player, first = false): PickOption => ({
    value,
    label: <PlayerTag player={player} isDefault={first} />,
    text: playerText(player, first),
    ...(compact && player.kind !== 'none' ? { face: face(player, first) } : {}),
  });
  const options: PickOption[] = [
    option('', defaultPlayer(account), true),
    ...(launcher.id !== null &&
    launcher.nick !== null &&
    !isDefault({ kind: 'launcher', id: launcher.id })
      ? [option(`launcher:${launcher.id}`, { kind: 'launcher', name: launcher.nick })]
      : []),
    ...account.accounts
      .filter((item) => !isDefault({ kind: 'microsoft', id: item.profileId }))
      .map((item) => option(`microsoft:${item.profileId}`, { kind: 'microsoft', account: item })),
    ...account.notokenProfiles
      .filter((item) => !isDefault({ kind: 'notoken', id: item.id }))
      .map((item) => option(`notoken:${item.id}`, { kind: 'notoken', name: item.name })),
  ];
  return (
    <div className={compact ? styles.playAsCompact : styles.playAs}>
      <span id={labelId} className={label === undefined ? undefined : a11y.visuallyHidden}>
        {label ?? a.playAs}
      </span>
      <PickList
        labelledBy={labelId}
        className={compact ? styles.playAsButton : undefined}
        value={encode(current)}
        options={options}
        disabled={choose.pending}
        onChange={(value) => void choose.run(decode(value))}
      />
      {choose.error !== null && <Notice tone="danger">{choose.error}</Notice>}
    </div>
  );
}
