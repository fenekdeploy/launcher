import { useState } from 'react';
import { InstanceTile } from '../../components/InstanceTile';
import { Panel } from '../../components/Panel';
import a11y from '../../components/a11y.module.css';
import type { AppSnapshot } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { PlayAs } from '../instances/PlayAs';
import styles from './Accounts.module.css';
import { PlayerTag } from './PlayerTag';
import { defaultPlayer, playerText } from './players';

const s = strings.accounts.installPlayers;
/** Installations listed before "Show all". */
const SHOWN = 6;

/**
 * Who plays which installation (Accounts variant 1), chosen right here as in each
 * installation's settings; the ones without their own player play as the default.
 */
export function InstallPlayers({ snapshot }: { snapshot: AppSnapshot }) {
  const [all, setAll] = useState(false);
  const { instances, account } = snapshot;
  if (instances.length === 0) return null;
  const shown = all ? instances : instances.slice(0, SHOWN);
  return (
    <Panel
      title={s.title}
      level={3}
      aside={
        <span className={styles.fallback}>
          <span aria-hidden="true">{s.fallback}</span>
          <span aria-hidden="true">
            <PlayerTag player={defaultPlayer(account)} isDefault />
          </span>
          <span className={a11y.visuallyHidden}>{playerText(defaultPlayer(account), true)}</span>
        </span>
      }
    >
      <ul className={styles.installs}>
        {shown.map((instance) => (
          <li key={instance.id} className={styles.install}>
            <InstanceTile id={instance.id} size={32} />
            <span className={styles.installName} dir="auto">
              {instance.displayName}
            </span>
            <PlayAs
              instance={instance}
              account={account}
              compact
              label={s.choose({ name: instance.displayName })}
            />
          </li>
        ))}
      </ul>
      {instances.length > SHOWN && (
        <button
          type="button"
          className={styles.link}
          aria-expanded={all}
          onClick={() => {
            setAll((open) => !open);
          }}
        >
          {all ? s.less : s.more({ count: instances.length })}
        </button>
      )}
    </Panel>
  );
}
