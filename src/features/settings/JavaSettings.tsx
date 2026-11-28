import { useId } from 'react';
import { Choice } from '../../components/Choice';
import { Fact, Facts } from '../../components/Facts';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ResetButton } from '../../components/ResetButton';
import { useSettingsDefaults } from '../../lib/useSettingsDefaults';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, JavaProvider, SettingsView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { javaLabel } from './javaLabel';
import { onPhone } from '../instances/onPhone';
import { PhoneJavas } from './PhoneJavas';
import styles from './SettingsView.module.css';

const t = strings.settings;
const providers: JavaProvider[] = ['mojang', 'temurin'];

/** Runtime source for new installations, and the Java each installation uses. */
export function JavaSettings({
  settings,
  instances,
}: {
  settings: SettingsView;
  instances: InstanceSummary[];
}) {
  const update = useCommand((requestId: string, javaProvider: JavaProvider) =>
    ipc.setAppSettings({ javaProvider }, requestId),
  );
  const headingId = useId();
  // "Reset" applies at once, as the choice does.
  const factory = useSettingsDefaults();

  return (
    <>
      {/* A phone has its own four Javas, no source to choose. */}
      {onPhone() ? (
        <PhoneJavas instances={instances} />
      ) : (
        <Panel
          title={t.javaProvider}
          help={t.javaApplies}
          level={3}
          headingId={headingId}
          asideAtTitle
          aside={
            factory !== null &&
            settings.javaProvider !== factory.javaProvider && (
              <ResetButton
                value={t.javaProviders[factory.javaProvider]}
                disabled={!settings.writable}
                pending={update.pending}
                onReset={() => {
                  void update.run(factory.javaProvider);
                }}
              />
            )
          }
        >
          <fieldset
            className={forms.choices}
            aria-labelledby={headingId}
            disabled={!settings.writable}
            aria-busy={update.pending || undefined}
          >
            {providers.map((provider) => (
              <Choice
                key={provider}
                type="radio"
                name="javaProvider"
                value={provider}
                checked={settings.javaProvider === provider}
                title={t.javaProviders[provider]}
                tip={t.javaProviderHints[provider]}
                onChange={() => {
                  // A change being saved: the choices wait for it but keep the focus.
                  if (!update.pending) void update.run(provider);
                }}
              />
            ))}
          </fieldset>
          {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
        </Panel>
      )}
      <Panel title={t.javaInstalled} level={3}>
        {instances.length === 0 ? (
          <p className={styles.hint}>{t.noInstallations}</p>
        ) : (
          <Facts>
            {instances.map((instance) => (
              <Fact key={instance.id} term={<bdi>{instance.displayName}</bdi>}>
                {javaLabel(instance)}
              </Fact>
            ))}
          </Facts>
        )}
      </Panel>
    </>
  );
}
