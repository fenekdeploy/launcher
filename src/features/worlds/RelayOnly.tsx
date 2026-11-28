import { useId, useState } from 'react';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Switch } from '../../components/Switch';
import a11y from '../../components/a11y.module.css';
import type { SettingsView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

interface Props {
  settings: SettingsView;
}

/**
 * The relay-only privacy mode (W10): worlds connect through relay.lapi.sh
 * only, so other players never learn this computer's address. The switch sits
 * by the title; one line says what it does, and More says what the relay still
 * sees.
 */
export function RelayOnly({ settings }: Props) {
  const t = strings.worlds.privacy;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [more, setMore] = useState(false);
  const moreId = useId();

  return (
    <Panel
      title={t.title}
      icon={<Icon name="shield" size={18} />}
      level={3}
      aside={
        <Switch
          label={<span className={a11y.visuallyHidden}>{t.relayOnly}</span>}
          checked={settings.worldsRelayOnly}
          disabled={!settings.writable}
          pending={busy}
          onChange={(on) => {
            setBusy(true);
            setError(null);
            ipc
              .setAppSettings({ worldsRelayOnly: on })
              .catch((e: unknown) => {
                setError(worldsErrorText(e));
              })
              .finally(() => {
                setBusy(false);
              });
          }}
        />
      }
    >
      <p className={styles.privacyText}>
        {t.short}{' '}
        <button
          type="button"
          className={styles.link}
          aria-expanded={more}
          aria-controls={moreId}
          onClick={() => {
            setMore((open) => !open);
          }}
        >
          {more ? t.less : t.more}
        </button>
      </p>
      <p id={moreId} className={styles.privacyText} hidden={!more}>
        {t.relayOnlyHint}
      </p>
      {error !== null && <Notice tone="danger">{error}</Notice>}
    </Panel>
  );
}
