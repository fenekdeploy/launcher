import { Button } from '../../components/Button';
import { Panel } from '../../components/Panel';
import { Switch } from '../../components/Switch';
import { strings } from '../../lib/strings';
import { ServerIcon } from '../servers/ServerIcon';
import { setAlwaysAsk, untrust, useTrusted } from '../servers/trusted';
import styles from './TrustedServers.module.css';
import { shownServerAddress } from '../../lib/serverAddress';

const t = strings.settings;

/**
 * "Join servers right away": the catalog servers a link joins at once, with
 * the build each was trusted for. Remove takes one off; "Always ask" asks for
 * all and keeps the list. Shown once there is one.
 */
export function TrustedServers() {
  const { list, ask } = useTrusted();
  if (list.length === 0) return null;
  return (
    <Panel title={t.trustedTitle} level={3} count={list.length}>
      <ul className={styles.list}>
        {list.map((one) => (
          <li key={one.server} className={styles.row}>
            <ServerIcon name={one.name} icon={null} size="small" />
            <span className={styles.text}>
              <span className={styles.name}>
                <bdi>{one.name}</bdi>
                <span className={styles.address} dir="ltr">
                  {shownServerAddress(one.address)}
                </span>
              </span>
              <bdi className={styles.build}>{one.buildName}</bdi>
            </span>
            <Button
              variant="secondary"
              size="small"
              aria-label={t.trustedRemoveLabel({ name: one.name })}
              onClick={() => {
                untrust(one.server);
              }}
            >
              {t.trustedRemove}
            </Button>
          </li>
        ))}
      </ul>
      <Switch label={t.alwaysAsk} checked={ask} onChange={setAlwaysAsk} />
    </Panel>
  );
}
