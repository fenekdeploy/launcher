import { useState } from 'react';
import { Button } from '../../../components/Button';
import { HelpTip } from '../../../components/HelpTip';
import { Panel } from '../../../components/Panel';
import { Switch } from '../../../components/Switch';
import { strings } from '../../../lib/strings';
import { openBigScreen } from '../bigscreen/request';
import { allowPadMode, padModeAllowed } from './padMode';
import { allowPadSounds, padSoundsAllowed } from './padSounds';
import styles from '../../settings/SettingsView.module.css';

const t = strings.padMode;

/** Settings → General: whether a gamepad may drive the launcher, its sounds, and the
 * big screen. */
export function PadModeSettings() {
  const [allowed, setAllowed] = useState(padModeAllowed);
  const [sounds, setSounds] = useState(padSoundsAllowed);
  return (
    <Panel title={t.settingsTitle} level={3}>
      <Switch
        label={t.settingsSwitch}
        hint={t.settingsHint}
        checked={allowed}
        onChange={(on) => {
          allowPadMode(on);
          setAllowed(on);
        }}
      />
      <Switch
        label={t.soundsSwitch}
        hint={t.soundsHint}
        checked={sounds}
        disabled={!allowed}
        onChange={(on) => {
          allowPadSounds(on);
          setSounds(on);
        }}
      />
      <div className={styles.withTip}>
        <Button size="small" onClick={openBigScreen}>
          {t.openBigScreen}
        </Button>
        <HelpTip label={t.openBigScreen}>{t.bigScreenHint}</HelpTip>
      </div>
    </Panel>
  );
}
