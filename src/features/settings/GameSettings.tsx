import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Switch } from '../../components/Switch';
import a11y from '../../components/a11y.module.css';
import forms from '../../components/forms.module.css';
import type {
  GameLanguage,
  GameLanguages,
  GameSettingsChoice,
  InstanceSummary,
  SettingsPatch,
  SettingsView,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './SettingsView.module.css';

const t = strings.settings.gameSettings;

type Group = Exclude<keyof GameSettingsChoice, 'on' | 'from' | 'lang'>;
const languageName = (l: GameLanguage) => `${l.name} (${l.region})`;

/**
 * "Game language": the launcher's own until the player picks another, here or
 * in the game itself.
 */
export function GameLanguageField({ settings }: { settings: SettingsView }) {
  const [list, setList] = useState<GameLanguages | null>(null);
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  useEffect(() => {
    let live = true;
    void ipc
      .gameLanguages()
      .then((got) => {
        if (live) setList(got);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [settings.language]);
  const chosen = settings.gameSettings.lang ?? '';
  const own = list?.languages.find((l) => l.code === list.launcher);
  return (
    <Panel>
      <Field label={t.gameLanguage} hint={t.gameLanguageHint}>
        {(props) => (
          <select
            {...props}
            className={[forms.select, styles.gameLanguage].join(' ')}
            value={chosen}
            disabled={!settings.writable || list === null}
            aria-busy={update.pending || undefined}
            onChange={(event) => {
              if (!update.pending) void update.run({ gameSettings: { lang: event.target.value } });
            }}
          >
            <option value="">
              {own === undefined
                ? t.gameLanguageLauncherNone
                : t.gameLanguageLauncher({ name: own.name })}
            </option>
            {/* A code the list no longer has still shows. */}
            {chosen !== '' && list !== null && !list.languages.some((l) => l.code === chosen) && (
              <option value={chosen}>{chosen}</option>
            )}
            {list?.languages.map((l) => (
              <option key={l.code} value={l.code}>
                {languageName(l)}
              </option>
            ))}
          </select>
        )}
      </Field>
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
    </Panel>
  );
}

const groups: readonly Group[] = [
  'controls',
  'sound',
  'language',
  'interface',
  'servers',
  'gamepad',
];

/**
 * Settings → Game: the game's own settings every installation shares, the
 * groups of them, and the installation they were taken from. Graphics and worlds stay
 * each installation's own.
 */
export function GameSettings({
  settings,
  instances,
}: {
  settings: SettingsView;
  instances: readonly InstanceSummary[];
}) {
  const choice = settings.gameSettings;
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const [picking, setPicking] = useState(false);
  const [pick, setPick] = useState('');
  const pickId = useId();
  const disabled = !settings.writable;
  const save = (patch: Partial<GameSettingsChoice>) => {
    if (!update.pending) void update.run({ gameSettings: patch });
  };
  const source = instances.find((i) => i.id === choice.from);
  const others = instances.filter((i) => i.id !== choice.from && !i.ownGameSettings);

  return (
    <>
      <Panel>
        <Switch
          label={t.title}
          checked={choice.on}
          disabled={disabled}
          pending={update.pending}
          onChange={(on) => {
            save({ on });
          }}
        />
        {choice.on && (
          <div className={styles.indent}>
            {groups.map((group) => (
              <Choice
                key={group}
                type="checkbox"
                title={t.groups[group]}
                checked={choice[group]}
                disabled={disabled}
                aria-disabled={update.pending || undefined}
                onChange={(event) => {
                  save({ [group]: event.target.checked });
                }}
              />
            ))}
            {picking ? (
              <div className={forms.actions}>
                <label htmlFor={pickId} className={a11y.visuallyHidden}>
                  {t.pickLabel}
                </label>
                <select
                  id={pickId}
                  className={forms.select}
                  value={pick}
                  onChange={(event) => {
                    setPick(event.target.value);
                  }}
                >
                  {others.map((i) => (
                    <option key={i.id} value={i.id}>
                      {i.displayName}
                    </option>
                  ))}
                </select>
                <Button
                  variant="primary"
                  size="small"
                  disabled={disabled || pick === ''}
                  aria-disabled={update.pending || undefined}
                  onClick={() => {
                    if (update.pending) return;
                    void update.run({ gameSettings: { from: pick } }).then((done) => {
                      if (done !== undefined) setPicking(false);
                    });
                  }}
                >
                  {t.take}
                </Button>
                <Button
                  variant="ghost"
                  size="small"
                  onClick={() => {
                    setPicking(false);
                  }}
                >
                  {t.cancel}
                </Button>
              </div>
            ) : (
              <div className={forms.actions}>
                <span className={styles.saved}>
                  {source === undefined ? t.fromNone : t.from({ name: source.displayName })}
                </span>
                {others.length > 0 && (
                  <Button
                    variant="ghost"
                    size="small"
                    disabled={disabled}
                    onClick={() => {
                      setPick(others[0]?.id ?? '');
                      setPicking(true);
                    }}
                  >
                    {t.change}
                  </Button>
                )}
              </div>
            )}
          </div>
        )}
        {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
      </Panel>
    </>
  );
}
