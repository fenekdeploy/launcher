import { useState } from 'react';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { strings } from '../../lib/strings';
import { SteamDialog } from './SteamDialog';
import { useSteamState } from './useSteamState';

const t = strings.steam;

/** Settings → General: the launcher's own tile in Steam, where Steam is found. */
export function SteamSettings({ computer }: { computer: boolean }) {
  const { steam, refresh } = useSteamState(computer);
  const [open, setOpen] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  if (steam?.found !== true) return null;
  return (
    <Panel title={t.settingsTitle} level={3} help={t.settingsBody}>
      {steam.launcher && <p>{t.settingsIn}</p>}
      <div>
        <Button
          size="small"
          onClick={() => {
            setMessage(null);
            refresh();
            setOpen(true);
          }}
        >
          {steam.launcher ? t.settingsRemove : t.settingsAdd}
        </Button>
      </div>
      {message !== null && <Notice tone="info">{message}</Notice>}
      {open && (
        <SteamDialog
          target={{
            instanceId: null,
            name: `${strings.brand.name} ${strings.brand.suffix}`,
            label: 'Minecraft: Java Edition',
            mark: { kind: 'launcher' },
          }}
          mode={steam.launcher ? 'remove' : 'add'}
          steam={steam}
          onDone={(text) => {
            setOpen(false);
            setMessage(text);
            refresh();
          }}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </Panel>
  );
}
