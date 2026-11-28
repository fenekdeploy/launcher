import { useState } from 'react';
import { Confirm } from '../../components/Confirm';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Switch } from '../../components/Switch';
import type { GamepadRecord, InstanceSummary } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import a11y from '../../components/a11y.module.css';
import { OptionRow } from '../instances/OptionRow';
import rows from '../instances/Rows.module.css';
import { gamepadBlocked, useGamepad } from './gamepad';

const t = strings.gamepad;

/** The controller mods by the names the core keeps. */
const MOD_NAMES: Record<string, string> = {
  controlify: 'Controlify',
  midnightcontrols: 'MidnightControls',
  controllable: 'Controllable',
  lambdacontrols: 'LambdaControls',
};

function modName(record: GamepadRecord): string {
  return MOD_NAMES[record.part] ?? record.part;
}

/**
 * "Gamepad" on the installation page: one switch that brings a controller mod
 * from the catalog (and Fabric, where the installation has no loader), and takes back
 * exactly that.
 */
export function GamepadCard({ instance }: { instance: InstanceSummary }) {
  const id = instance.id;
  const pad = useGamepad();
  const [asking, setAsking] = useState(false);
  const on = useCommand((requestId: string) => ipc.gamepadOn({ instanceId: id }, requestId));
  const off = useCommand((requestId: string) => ipc.gamepadOff({ instanceId: id }, requestId));
  const pending = on.pending || off.pending;
  const error = on.error ?? off.error;
  const record = instance.gamepad;
  const blocked = record === null ? gamepadBlocked(instance) : null;
  const vanilla = instance.loader === null;
  const locked = instance.busy || pending;

  const turnOn = () => {
    off.reset();
    void on.run();
  };
  const change = (want: boolean) => {
    if (locked) return;
    if (!want) {
      on.reset();
      setAsking(false);
      void off.run();
    } else if (vanilla) {
      setAsking(true);
    } else {
      turnOn();
    }
  };

  let status: string;
  if (on.pending) status = t.turningOn;
  else if (off.pending) status = t.turningOff;
  else if (record !== null) status = t.ready({ mod: modName(record) });
  else if (blocked === 'optifine') status = t.noOptifine;
  else if (blocked === 'no_mod') status = t.noMod;
  else status = vanilla ? t.needsFabric : t.off;

  const mods = record?.mods ?? [];
  // One quiet line: what is there now, or why it cannot be; the rest waits behind "?".
  const line = locked || record !== null || blocked !== null ? status : null;
  return (
    <OptionRow
      icon="gamepad"
      title={t.title}
      titleId={`gamepad-${id}`}
      line={line}
      end={
        <Switch
          label={<span className={a11y.visuallyHidden}>{t.switch}</span>}
          checked={record !== null || on.pending}
          disabled={blocked !== null}
          pending={locked}
          onChange={change}
        />
      }
      after={
        <>
          {asking && record === null && (
            <Confirm
              label={t.title}
              text={t.addFabric}
              action={t.add}
              actionVariant="primary"
              cancel={t.cancel}
              pending={on.pending}
              held={instance.busy}
              onYes={() => {
                setAsking(false);
                turnOn();
              }}
              onNo={() => {
                setAsking(false);
              }}
            />
          )}
          {error !== null && <Notice tone="danger">{error}</Notice>}
        </>
      }
    >
      <p>{t.intro}</p>
      {record === null && blocked === null && <p className={rows.line}>{status}</p>}
      {record !== null && (
        <ul className={rows.list}>
          {record.there === true && (
            <li>
              <Icon name="check" size={16} />
              <span>{t.there({ mod: modName(record) })}</span>
            </li>
          )}
          {mods.length > 0 && (
            <li>
              <Icon name="check" size={16} />
              <span>{t.added({ list: mods.map((m) => `${m.title} ${m.number}`).join(', ') })}</span>
            </li>
          )}
          {record.loaderAdded === true && (
            <li>
              <Icon name="check" size={16} />
              <span>{t.fabricAdded}</span>
            </li>
          )}
          <li>
            <Icon name="sliders" size={16} />
            <span>{t.settingsInGame}</span>
          </li>
        </ul>
      )}
      {blocked === null && (
        <p className={rows.line} role="status">
          {pad !== null ? t.connected({ name: isolate(pad) }) : t.notSeen}
        </p>
      )}
    </OptionRow>
  );
}
