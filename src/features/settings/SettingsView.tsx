import { type KeyboardEvent, useId, useRef, useState } from 'react';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import forms from '../../components/forms.module.css';
import type {
  AppSnapshot,
  DuringGameMode,
  SettingsPatch,
  StartView,
  Theme,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { type SettingsSection, language, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { useAppInfo } from '../../app/useAppInfo';
import { DefaultsForm, FirstStartSettings } from './DefaultsForm';
import { GameSettings } from './GameSettings';
import { LanguageSettings } from './LanguageSettings';
import { InstallationForm } from './InstallationForm';
import { LabelsSettings } from './LabelsSettings';
import { InstanceJavaForm } from './InstanceJavaForm';
import { AdvancedLaunchForm } from './AdvancedLaunchForm';
import { InstanceLoaderForm } from './InstanceLoaderForm';
import { DataFolderSettings } from './DataFolderSettings';
import { SteamSettings } from '../steam/SteamSettings';
import { PadModeSettings } from '../gamepad/mode/PadModeSettings';
import { JavaSettings } from './JavaSettings';
import { PrivacySettings } from './PrivacySettings';
import { ParentalSettings } from '../parental/ParentalSettings';
import { UpdateSettings } from '../updates/UpdateSettings';
import { DownloadSourceSettings } from '../network/DownloadSourceSettings';
import { NetworkSettings } from '../network/NetworkSettings';
import { ServerRouteSettings } from '../network/ServerRouteSettings';
import { LeaveComputer } from './LeaveComputer';
import { ResetSettings } from './ResetSettings';
import { TrustedServers } from './TrustedServers';
import { FeedSettings } from '../feed/FeedSettings';
import { SyncSettings } from '../sync/SyncSettings';
import styles from './SettingsView.module.css';
import { gameLabel } from '../instances/loaderLabel';
import { ThemeLine } from '../themes/ThemeLine';
import { SaveGroup } from '../../components/SaveGroup';
import { GroupHead, ResetButton } from '../../components/ResetButton';
import { useSettingsDefaults } from '../../lib/useSettingsDefaults';
import { leaveGuarded } from '../../lib/unsaved';
import { VoiceSettings } from '../voice/VoiceSettings';

interface SettingsViewProps {
  snapshot: AppSnapshot;
  section: SettingsSection;
  onSection: (section: SettingsSection) => void;
  /** Installation to show first in the Installations section. */
  instanceId?: string | null;
  /** Opens "More → Themes". */
  onOpenThemes?: () => void;
}

const t = strings.settings;
const sections: SettingsSection[] = [
  'general',
  'language',
  'feed',
  'voice',
  'game',
  'java',
  'defaults',
  'network',
  'installations',
  'sync',
  'parents',
  'privacy',
  'reset',
];
const themes: Theme[] = ['system', 'light', 'dark'];
const themeIcons = { system: 'sunHalf', light: 'sun', dark: 'moon' } as const;
const modes: DuringGameMode[] = ['unload_and_return', 'keep_open', 'close_launcher'];
/** On a phone the launcher's screen stays behind the game's whatever is chosen. */
const onPhone = typeof navigator !== 'undefined' && navigator.userAgent.includes('Android');
/** What closing the window does; «ask» is only the first close's own question. */
const closes = ['tray', 'quit'] as const;
/** Every start screen, also those the interface does not have yet (they open Installations). */
const startViews: readonly StartView[] = ['feed', 'home', 'mods', 'skins', 'account', 'last'];

/**
 * Every launcher and installation setting, one section at a time (concept A): the
 * sections down the inline start, the chosen one's hint and panels beside them.
 */
export function SettingsView({
  snapshot,
  section,
  onSection,
  instanceId,
  onOpenThemes,
}: SettingsViewProps) {
  const { settings } = snapshot;
  const panelId = useId();
  const tabs = useRef(new Map<SettingsSection, HTMLButtonElement>());

  // The arrows move the focus along the sections; Enter or Space opens one. Opening
  // on every arrow would load each section on the way and drop what was typed.
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
    const steps: Record<string, number> = {
      ArrowDown: 1,
      ArrowUp: -1,
      ArrowRight: rtl ? -1 : 1,
      ArrowLeft: rtl ? 1 : -1,
    };
    let next: number;
    if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = sections.length - 1;
    else {
      const step = steps[event.key];
      if (step === undefined) return;
      next = (index + step + sections.length) % sections.length;
    }
    event.preventDefault();
    const item = sections[next];
    if (item !== undefined) tabs.current.get(item)?.focus();
  };

  return (
    <Screen title={t.title}>
      <div className={styles.layout}>
        <div
          role="tablist"
          aria-label={t.sectionsLabel}
          aria-orientation="vertical"
          className={styles.subnav}
        >
          {sections.map((item, index) => (
            <button
              key={item}
              ref={(node) => {
                if (node === null) tabs.current.delete(item);
                else tabs.current.set(item, node);
              }}
              type="button"
              role="tab"
              id={`${panelId}-${item}`}
              aria-selected={section === item}
              aria-controls={panelId}
              tabIndex={section === item ? 0 : -1}
              className={styles.tab}
              onClick={() => {
                // Changes not saved in this section ask first.
                if (item !== section)
                  leaveGuarded(() => {
                    onSection(item);
                  });
              }}
              onKeyDown={(event) => {
                onKeyDown(event, index);
              }}
            >
              {t.sections[item]}
              {/* In the source language too, so a player who picked a language they cannot read
                  still finds the way back. */}
              {item === 'language' && !language().startsWith('en') && (
                <span className={styles.tabAlso} lang="en">
                  Language
                </span>
              )}
            </button>
          ))}
        </div>
        <div
          role="tabpanel"
          id={panelId}
          aria-labelledby={`${panelId}-${section}`}
          className={styles.content}
        >
          {/* A phone has no Java source to choose. */}
          {section === 'java' && onPhone && (
            <p className={styles.hint}>{t.phoneJava.sectionHint}</p>
          )}
          {!settings.writable && <Notice tone="warning">{t.readOnly}</Notice>}
          {section === 'general' && (
            <GeneralSettings snapshot={snapshot} onOpenThemes={onOpenThemes} />
          )}
          {section === 'language' && <LanguageSettings settings={settings} />}
          {section === 'feed' && <FeedSettings settings={settings} />}
          {section === 'voice' && <VoiceSettings settings={settings} />}
          {section === 'game' && (
            <GameSettings settings={settings} instances={snapshot.instances} />
          )}
          {section === 'java' && (
            <JavaSettings settings={settings} instances={snapshot.instances} />
          )}
          {section === 'defaults' && (
            <SaveGroup disabled={!settings.writable}>
              <DefaultsForm
                settings={settings}
                memory={snapshot.memory}
                instances={snapshot.instances}
              />
              <FirstStartSettings settings={settings} />
            </SaveGroup>
          )}
          {section === 'network' && (
            <SaveGroup disabled={!settings.writable}>
              <NetworkSettings snapshot={snapshot} />
              <DownloadSourceSettings
                settings={settings}
                mirroredHosts={snapshot.mirroredHosts}
                publicMirror={snapshot.publicMirror}
              />
              <ServerRouteSettings settings={settings} route={snapshot.route} />
            </SaveGroup>
          )}
          {section === 'sync' && <SyncSettings account={snapshot.account.launcherAccount} />}
          {section === 'parents' && (
            <ParentalSettings
              view={snapshot.parental}
              familyLink={() => void ipc.openExternal('family_settings').catch(() => undefined)}
            />
          )}
          {section === 'privacy' && <PrivacySettings settings={settings} />}
          {section === 'reset' && <ResetSettings busy={snapshot.activeOperation !== null} />}
          {/* A phone's system removes the app with all it keeps. */}
          {section === 'reset' && !onPhone && (
            <LeaveComputer busy={snapshot.activeOperation !== null} />
          )}
          {section === 'installations' && (
            <InstallationsSettings
              snapshot={snapshot}
              initial={instanceId ?? settings.selectedInstanceId}
            />
          )}
        </div>
      </div>
    </Screen>
  );
}

function GeneralSettings({
  snapshot,
  onOpenThemes,
}: {
  snapshot: AppSnapshot;
  onOpenThemes: (() => void) | undefined;
}) {
  const { settings } = snapshot;
  const { state: info } = useAppInfo();
  // macOS keeps the launcher in its menu bar, not a tray.
  const macos = info.status === 'ready' && (info.info as { os?: string } | null)?.os === 'macos';
  // The launcher's tile in Steam: a computer's only.
  const os = info.status === 'ready' ? ((info.info as { os?: string } | null)?.os ?? null) : null;
  const computer = os !== null && os !== 'android' && os !== 'ios';
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  // Saving takes a moment: the controls wait for it but keep the focus.
  const pending = update.pending;
  const save = (patch: SettingsPatch) => {
    if (!pending) void update.run(patch);
  };
  const disabled = !settings.writable;
  // "Reset" applies at once here, as every choice of this section does.
  const factory = useSettingsDefaults();
  const reset = (shown: boolean, value: string, patch: SettingsPatch) =>
    shown && (
      <ResetButton
        value={value}
        disabled={disabled}
        pending={pending}
        onReset={() => {
          save(patch);
        }}
      />
    );
  const themeId = useId();
  const duringId = useId();

  return (
    <>
      <TrustedServers />
      <Panel>
        <div className={styles.row}>
          <Field
            label={t.startView}
            hint={t.startViewHint}
            reset={
              factory !== null &&
              reset(settings.startView !== factory.startView, t.startViews[factory.startView], {
                startView: factory.startView,
              })
            }
          >
            {(props) => (
              <select
                {...props}
                className={[forms.select, styles.wide].join(' ')}
                value={settings.startView}
                disabled={disabled}
                aria-busy={pending || undefined}
                onChange={(event) => {
                  const startView = startViews.find((item) => item === event.target.value);
                  if (startView !== undefined) save({ startView });
                }}
              >
                {startViews.map((item) => (
                  <option key={item} value={item}>
                    {t.startViews[item]}
                  </option>
                ))}
              </select>
            )}
          </Field>
        </div>
        <div className={styles.field}>
          <GroupHead
            id={themeId}
            label={t.theme}
            reset={
              factory !== null &&
              reset(settings.theme !== factory.theme, t.themes[factory.theme], {
                theme: factory.theme,
              })
            }
          />
          <Segmented
            label={t.theme}
            options={themes.map((theme) => ({
              value: theme,
              label: t.themes[theme],
              icon: themeIcons[theme],
            }))}
            value={settings.theme}
            disabled={disabled}
            pending={pending}
            onChange={(theme) => {
              save({ theme });
            }}
          />
          <ThemeLine appearance={settings.appearance} onOpen={onOpenThemes} />
        </div>
        {!onPhone && (
          <fieldset
            className={forms.choices}
            disabled={disabled}
            aria-busy={pending || undefined}
            aria-labelledby={duringId}
          >
            <GroupHead
              id={duringId}
              label={t.duringGame}
              reset={
                factory !== null &&
                reset(
                  settings.duringGameMode !== factory.duringGameMode,
                  t.duringGameModes[factory.duringGameMode],
                  { duringGameMode: factory.duringGameMode },
                )
              }
            />
            {modes.map((mode) => (
              <label key={mode} className={forms.choice}>
                <input
                  type="radio"
                  name="duringGameMode"
                  value={mode}
                  checked={settings.duringGameMode === mode}
                  onChange={() => {
                    save({ duringGameMode: mode });
                  }}
                />
                {t.duringGameModes[mode]}
              </label>
            ))}
          </fieldset>
        )}
        {onPhone && (
          // A phone keeps the launcher with a notification instead of a tray
          // (stage 6); a choice never made counts as staying.
          <fieldset className={forms.choices} disabled={disabled} aria-busy={pending || undefined}>
            <legend>{t.inBackground}</legend>
            {closes.map((close) => (
              <label key={close} className={forms.choice}>
                <input
                  type="radio"
                  name="inBackground"
                  value={close}
                  checked={(settings.closeWindow === 'quit' ? 'quit' : 'tray') === close}
                  onChange={() => {
                    save({ closeWindow: close });
                  }}
                />
                {t.inBackgrounds[close]}
              </label>
            ))}
          </fieldset>
        )}
        {settings.tray && (
          <fieldset className={forms.choices} disabled={disabled} aria-busy={pending || undefined}>
            <legend>{t.closeWindow}</legend>
            {closes.map((close) => (
              <label key={close} className={forms.choice}>
                <input
                  type="radio"
                  name="closeWindow"
                  value={close}
                  checked={settings.closeWindow === close}
                  onChange={() => {
                    save({ closeWindow: close });
                  }}
                />
                {close === 'tray' && macos ? t.closeWindowsMac.tray : t.closeWindows[close]}
              </label>
            ))}
          </fieldset>
        )}
        <fieldset className={forms.choices} disabled={disabled} aria-busy={pending || undefined}>
          <label className={forms.choice}>
            <input
              type="checkbox"
              checked={settings.askWhenHosting}
              onChange={(event) => {
                save({ askWhenHosting: event.target.checked });
              }}
            />
            {t.askWhenHosting}
          </label>
          {settings.tray && (
            <label className={forms.choice}>
              <input
                type="checkbox"
                checked={settings.startWithSystem}
                onChange={(event) => {
                  save({ startWithSystem: event.target.checked });
                }}
              />
              {macos ? t.startWithSystemMac : t.startWithSystem}
            </label>
          )}
        </fieldset>
        {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
      </Panel>
      {/* A phone has one data folder, in the app's own storage, and no folder dialog. */}
      {!onPhone && <DataFolderSettings busy={snapshot.activeOperation !== null} />}
      <SteamSettings computer={computer} />
      <PadModeSettings />
      <UpdateSettings snapshot={snapshot} />
    </>
  );
}

function InstallationsSettings({
  snapshot,
  initial,
}: {
  snapshot: AppSnapshot;
  initial: string | null;
}) {
  const { instances } = snapshot;
  const [chosen, setChosen] = useState(initial);
  const instance = instances.find((i) => i.id === chosen) ?? instances[0];
  if (instance === undefined) {
    return (
      <Panel>
        <p className={styles.hint}>{t.noInstallations}</p>
      </Panel>
    );
  }

  return (
    <>
      <SaveGroup key={instance.id}>
        <Panel>
          <Field label={t.installation}>
            {(props) => (
              <select
                {...props}
                className={[forms.select, styles.long].join(' ')}
                value={instance.id}
                onChange={(event) => {
                  const next = event.target.value;
                  // Changes not saved for this installation ask first.
                  leaveGuarded(() => {
                    setChosen(next);
                  });
                }}
              >
                {instances.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.displayName} · {gameLabel(item)}
                  </option>
                ))}
              </select>
            )}
          </Field>
          <InstallationForm
            instance={instance}
            memory={snapshot.memory}
            defaults={snapshot.settings}
          />
        </Panel>
        {instance.loader !== null && (
          <InstanceLoaderForm
            instance={instance}
            loader={instance.loader}
            queued={snapshot.queue.some((q) => q.instanceId === instance.id)}
          />
        )}
        <InstanceJavaForm instance={instance} defaultProvider={snapshot.settings.javaProvider} />
        {/* Not on a phone: the core keeps it for a computer only. */}
        {!onPhone && <AdvancedLaunchForm key={instance.id} instance={instance} />}
      </SaveGroup>
      {/* Kept at once, outside the Save bar. */}
      <LabelsSettings
        labels={snapshot.settings.instanceLabels}
        instances={instances}
        writable={snapshot.settings.writable}
      />
    </>
  );
}
