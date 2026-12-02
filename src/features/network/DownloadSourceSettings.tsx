import { useId } from 'react';
import { Choice } from '../../components/Choice';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ResetButton } from '../../components/ResetButton';
import { Switch } from '../../components/Switch';
import { useSettingsDefaults } from '../../lib/useSettingsDefaults';
import type { DownloadSource, SettingsPatch, SettingsView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './Network.module.css';
import { sourceNames } from './sourceNames';

const t = strings.mirror;
const choices: DownloadSource[] = ['automatic', 'mirror_first', 'origin_only'];

/** The public mirror of game files the launcher may use, by its own name. */
export const PUBLIC_MIRROR = 'BMCLAPI';

/** Where downloads come from: origins, the launcher's mirror, or both, and
 * whether a public mirror of game files may help. */
export function DownloadSourceSettings({
  settings,
  mirroredHosts,
  publicMirror,
}: {
  settings: SettingsView;
  mirroredHosts: string[];
  /** A public mirror served files lately. */
  publicMirror: boolean;
}) {
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const togglePublic = useCommand((requestId: string, on: boolean) =>
    ipc.setAppSettings({ publicMirrors: on }, requestId),
  );
  // "Original sites only" turns the public mirrors off too.
  const originOnly = settings.downloadSource === 'origin_only';
  const mirrored = sourceNames(mirroredHosts);
  const headingId = useId();
  // "Reset" applies at once, as the choice does.
  const factory = useSettingsDefaults();

  return (
    <Panel
      title={t.title}
      help={t.checked}
      level={3}
      headingId={headingId}
      asideAtTitle
      aside={
        factory !== null &&
        settings.downloadSource !== factory.downloadSource && (
          <ResetButton
            value={t.sources[factory.downloadSource]}
            disabled={!settings.writable}
            pending={update.pending}
            onReset={() => {
              void update.run({ downloadSource: factory.downloadSource });
            }}
          />
        )
      }
    >
      <fieldset
        className={styles.choices}
        aria-labelledby={headingId}
        disabled={!settings.writable}
        aria-busy={update.pending || undefined}
      >
        {choices.map((choice) => (
          <Choice
            key={choice}
            type="radio"
            name="downloadSource"
            value={choice}
            checked={settings.downloadSource === choice}
            title={t.sources[choice]}
            tip={t.hints[choice]}
            onChange={() => {
              // A change being saved: the choices wait for it but keep the focus.
              if (!update.pending) void update.run({ downloadSource: choice });
            }}
          />
        ))}
      </fieldset>
      <Switch
        label={t.public}
        hint={originOnly ? t.publicOff : t.publicHint}
        checked={settings.publicMirrors && !originOnly}
        disabled={!settings.writable || originOnly}
        pending={togglePublic.pending}
        onChange={(on) => void togglePublic.run(on)}
      />
      {mirrored.length > 0 && (
        <Notice tone="info" dismissKey="network.mirrorInUse">
          {t.inUse({ sites: mirrored.join(', ') })}
        </Notice>
      )}
      {publicMirror && !originOnly && settings.publicMirrors && (
        <Notice tone="info" dismissKey="network.publicMirrorInUse">
          {t.publicInUse({ name: PUBLIC_MIRROR })}
        </Notice>
      )}
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
      {togglePublic.error !== null && <Notice tone="danger">{togglePublic.error}</Notice>}
    </Panel>
  );
}
