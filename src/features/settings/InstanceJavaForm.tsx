import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ResetButton } from '../../components/ResetButton';
import { useSavePart } from '../../components/useSavePart';
import { useDraft } from '../../lib/useDraft';
import { useFocusBack } from '../../components/useFocusBack';
import forms from '../../components/forms.module.css';
import type {
  InstanceSummary,
  JavaCheck,
  JavaChoice,
  JavaIssue,
  JavaProvider,
  PhoneJavaChoice,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { useShownError } from '../../lib/useShownError';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { javaLabel } from './javaLabel';
import { onPhone } from '../instances/onPhone';
import styles from './SettingsView.module.css';

const t = strings.settings.instanceJava;
const tp = strings.settings.instanceJava.phone;
const providers: JavaProvider[] = ['mojang', 'temurin'];
/** The longest JVM options the core takes (`MAX_JVM_ARGUMENTS_CHARS`). */
const JVM_ARGUMENTS_MAX_LENGTH = 4000;
type Mode = JavaProvider | 'custom';

function issueText(issue: JavaIssue, required: number, arch: string): string {
  return issue === 'older'
    ? t.issues.older({ required })
    : issue === 'newer'
      ? t.issues.newer({ required })
      : t.issues.architecture({ arch });
}

/**
 * Which Java one installation runs: the private runtime from a chosen
 * source, or the user's own Java after a compatibility check whose warnings the
 * user may accept. Also the extra JVM options. Keyed by instance id by the parent.
 */
export function InstanceJavaForm({
  instance,
  level = 3,
  defaultProvider,
}: {
  instance: InstanceSummary;
  /** The panel's heading level: 4 under an installation's own settings title. */
  level?: 3 | 4;
  /** The source in Settings → Java: what "Reset" puts back. */
  defaultProvider?: JavaProvider | undefined;
}) {
  const mode0: Mode =
    instance.customJava !== null
      ? 'custom'
      : // Nothing installed or chosen yet: the install takes the source in Settings → Java.
        (instance.javaProvider ?? instance.java?.provider ?? defaultProvider ?? 'mojang');
  // A phone has its own four Javas: "Java on the phone" instead of a source.
  const phone = onPhone();
  const saved = {
    mode: mode0,
    path: instance.customJava?.path ?? '',
    args: instance.jvmArguments,
    // The phone's Java chosen for the installation; null is Auto.
    phoneMajor: instance.javaMajor,
  };
  const draft = useDraft(saved);
  const { mode, path, args, phoneMajor } = draft.values;
  const [phoneChoice, setPhoneChoice] = useState<PhoneJavaChoice | null>(null);
  useEffect(() => {
    if (!phone) return;
    let live = true;
    // Before its first install an installation has nothing to offer yet.
    void ipc
      .phoneJavaChoice(instance.id)
      .then((choice) => {
        if (live) setPhoneChoice(choice);
      })
      .catch(() => {
        if (live) setPhoneChoice(null);
      });
    return () => {
      live = false;
    };
  }, [phone, instance.id, instance.java?.major]);
  // A check whose warnings wait for the user's answer.
  const [pendingCheck, setPendingCheck] = useState<JavaCheck | null>(null);
  const [lastCheck, setLastCheck] = useState<JavaCheck | null>(null);
  const picking = useShownError();
  const check = useCommand((_requestId: string, javaPath: string) =>
    ipc.checkJava(instance.id, javaPath),
  );
  // Every value sent is an argument: useCommand keeps a request ID only for
  // a retry with the same ones.
  const save = useCommand(
    (requestId: string, java: JavaChoice, jvmArguments: string, accept: boolean) =>
      ipc.setInstanceJava(
        { instanceId: instance.id, java, jvmArguments, acceptIssues: accept },
        requestId,
      ),
  );
  const repair = useCommand((requestId: string) => ipc.repairInstance(instance.id, requestId));
  // The phone's Java: kept, then put in by a repair.
  const phoneJava = useCommand((requestId: string, major: number | null) =>
    ipc
      .useLauncherJava({ instanceId: instance.id, major }, requestId)
      .then(() => ipc.repairInstance(instance.id)),
  );
  // A newer Java chosen for the mods (a crash fix): back to the version's own.
  const ownJava = useCommand((requestId: string) =>
    ipc
      .useLauncherJava({ instanceId: instance.id, major: null }, requestId)
      .then(() => ipc.repairInstance(instance.id)),
  );
  const installed = instance.java !== null;
  // While an installation runs nothing changes. While a check or a save goes, the
  // controls wait for it but keep the focus (a disabled control drops it).
  const busy = instance.busy;
  const working = check.pending || save.pending || phoneJava.pending;
  const headingId = useId();
  const pathHintId = useId();
  // The warnings wait for an answer: the focus goes to Cancel, and back to the path
  // once they are answered.
  const cancelWarnings = useRef<HTMLButtonElement>(null);
  const pathField = useRef<HTMLInputElement>(null);
  useFocusBack(pendingCheck !== null, cancelWarnings, pathField);

  const edit = (patch: Partial<typeof saved>) => {
    if (working) return;
    draft.set(patch);
    setPendingCheck(null);
  };

  const store = async (java: JavaChoice, accept: boolean): Promise<boolean> => {
    setPendingCheck(null);
    const sent = { ...draft.values };
    const result = await save.run(java, sent.args, accept);
    if (result === undefined) return false;
    draft.settle(sent);
    return true;
  };

  /** The bar's Save: a Java with warnings stops here and waits for the answer. */
  const submit = async (): Promise<boolean> => {
    if (!draft.dirty) return true;
    if (working || busy) return false;
    if (phone) {
      const sent = { ...draft.values };
      if (sent.args !== saved.args) {
        const result = await save.run({ kind: 'managed', provider: 'mojang' }, sent.args, false);
        if (result === undefined) return false;
      }
      if (sent.phoneMajor !== saved.phoneMajor) {
        const result = await phoneJava.run(sent.phoneMajor);
        if (result === undefined) return false;
      }
      draft.settle(sent);
      return true;
    }
    if (mode !== 'custom') return store({ kind: 'managed', provider: mode }, false);
    const checked = await check.run(path.trim());
    if (!checked) return false;
    setLastCheck(checked);
    if (checked.issues.length > 0) {
      setPendingCheck(checked);
      return false;
    }
    return store({ kind: 'custom', path: checked.path }, false);
  };
  const part = useSavePart(
    { dirty: draft.dirty, pending: working, error: save.error ?? check.error ?? phoneJava.error },
    {
      save: submit,
      discard: () => {
        draft.discard();
        setPendingCheck(null);
        save.reset();
        check.reset();
        phoneJava.reset();
      },
    },
  );
  // "Reset" for Java: the launcher's own runtime from the source in Settings → Java.
  const auto = defaultProvider ?? 'mojang';

  const shown = pendingCheck ?? lastCheck;
  // The saved Java's accepted warnings, while that Java is still the one shown.
  const accepted =
    mode === 'custom' && instance.customJava?.path === path.trim()
      ? instance.customJava.accepted
      : [];
  const required = shown?.requiredMajor ?? instance.java?.major ?? 0;

  return (
    <Panel
      title={t.title}
      level={level}
      headingId={headingId}
      help={phone ? undefined : t.managedHint}
    >
      <form
        className={forms.form}
        onSubmit={(event) => {
          event.preventDefault();
          part.submit();
        }}
      >
        <div className={styles.actions}>
          <p>{t.now({ value: javaLabel(instance) })}</p>
          {phone && phoneMajor !== null && (
            <ResetButton
              value={tp.autoNone}
              disabled={busy}
              pending={working}
              onReset={() => {
                edit({ phoneMajor: null });
              }}
            />
          )}
          {!phone && mode !== auto && (
            <ResetButton
              value={t.managed({ provider: strings.settings.javaProviders[auto] })}
              disabled={busy}
              pending={working}
              onReset={() => {
                draft.drop('path');
                edit({ mode: auto });
              }}
            />
          )}
        </div>
        {phone && phoneChoice !== null && (
          <fieldset
            className={forms.choices}
            disabled={busy}
            aria-labelledby={headingId}
            aria-busy={working || undefined}
          >
            <Choice
              type="radio"
              name={`phone-java-${instance.id}`}
              value="auto"
              checked={phoneMajor === null}
              title={phoneChoice.auto === null ? tp.autoNone : tp.auto({ major: phoneChoice.auto })}
              tip={tp.autoHint}
              onChange={() => {
                edit({ phoneMajor: null });
              }}
            />
            {phoneChoice.newer.map((major) => (
              <Choice
                key={major}
                type="radio"
                name={`phone-java-${instance.id}`}
                value={String(major)}
                checked={phoneMajor === major}
                title={tp.major({ major })}
                onChange={() => {
                  edit({ phoneMajor: major });
                }}
              />
            ))}
            {phoneChoice.newer.length > 0 && (
              <p className={[styles.hint, styles.indent].join(' ')}>{tp.newerHint}</p>
            )}
            <p className={styles.hint}>{tp.applies}</p>
          </fieldset>
        )}
        {!phone && (
          <fieldset
            className={forms.choices}
            disabled={busy}
            aria-labelledby={headingId}
            aria-busy={working || undefined}
          >
            {/* Both private runtimes share what they mean: said once, by the heading. */}
            <div className={styles.block}>
              {providers.map((provider) => (
                <Choice
                  key={provider}
                  type="radio"
                  name={`java-${instance.id}`}
                  value={provider}
                  checked={mode === provider}
                  title={t.managed({ provider: strings.settings.javaProviders[provider] })}
                  onChange={() => {
                    edit({ mode: provider });
                  }}
                />
              ))}
            </div>
            <Choice
              type="radio"
              name={`java-${instance.id}`}
              value="custom"
              checked={mode === 'custom'}
              disabled={!installed}
              title={t.custom}
              hint={installed ? undefined : t.installFirst}
              tip={installed ? t.customHint : undefined}
              onChange={() => {
                edit({ mode: 'custom' });
              }}
            />
          </fieldset>
        )}
        {!phone && mode === 'custom' && (
          // Under "My own Java", which it belongs to: the path and Browse… side by side.
          <div className={styles.indent}>
            <div className={styles.inlineRow}>
              <Field label={t.path}>
                {(props) => (
                  <input
                    {...props}
                    ref={pathField}
                    aria-describedby={pathHintId}
                    className={[forms.input, styles.pathInput].join(' ')}
                    dir="ltr"
                    spellCheck={false}
                    value={path}
                    disabled={busy}
                    readOnly={working}
                    onChange={(event) => {
                      edit({ path: event.target.value });
                    }}
                  />
                )}
              </Field>
              <Button
                disabled={busy}
                aria-disabled={working || undefined}
                onClick={() => {
                  if (working) return;
                  picking.clear();
                  void ipc
                    .pickJavaFile(strings.windowTitles.pickJava)
                    .then((picked) => {
                      if (picked !== null) edit({ path: picked });
                    })
                    .catch(picking.catcher);
                }}
              >
                {t.browse}
              </Button>
            </div>
            <p id={pathHintId} className={styles.hint}>
              {t.pathHint}
            </p>
          </div>
        )}
        {mode === 'custom' && shown !== null && shown.path === path.trim() && (
          <p className={styles.hint} role="status">
            {t.checked({
              version: shown.javaVersion,
              vendor: shown.vendor ?? t.unknownVendor,
              arch: shown.arch,
              required: shown.requiredMajor,
            })}
          </p>
        )}
        {check.pending && (
          <p className={styles.hint} role="status">
            {t.checking}
          </p>
        )}
        {picking.error !== null && <Notice tone="danger">{picking.error}</Notice>}
        {pendingCheck !== null && (
          <Notice tone="warning">
            {pendingCheck.issues.map((issue) => (
              <p key={issue}>{issueText(issue, pendingCheck.requiredMajor, pendingCheck.arch)}</p>
            ))}
            <p>{t.confirm}</p>
            <div className={styles.actions}>
              <Button
                variant="primary"
                size="small"
                aria-disabled={working || undefined}
                onClick={() => {
                  if (!working) void store({ kind: 'custom', path: pendingCheck.path }, true);
                }}
              >
                {t.useAnyway}
              </Button>
              <Button
                ref={cancelWarnings}
                size="small"
                onClick={() => {
                  setPendingCheck(null);
                }}
              >
                {strings.createForm.cancel}
              </Button>
            </div>
          </Notice>
        )}
        {pendingCheck === null && accepted.length > 0 && (
          <Notice tone="warning">
            <p>{t.accepted}</p>
            {accepted.map((issue) => (
              <p key={issue}>{issueText(issue, required, shown?.arch ?? '')}</p>
            ))}
          </Notice>
        )}
        <Field
          label={t.jvmArguments}
          hint={t.jvmHint}
          reset={
            args !== '' && (
              <ResetButton
                value={strings.unsaved.empty}
                disabled={busy}
                pending={working}
                onReset={() => {
                  edit({ args: '' });
                }}
              />
            )
          }
        >
          {(props) => (
            <input
              {...props}
              className={forms.input}
              dir="ltr"
              spellCheck={false}
              maxLength={JVM_ARGUMENTS_MAX_LENGTH}
              value={args}
              disabled={busy}
              readOnly={working}
              onChange={(event) => {
                edit({ args: event.target.value });
              }}
            />
          )}
        </Field>
        {!phone && instance.javaMajor !== null && instance.customJava === null && (
          <Notice tone="info">
            <p>{t.forMods({ major: instance.javaMajor })}</p>
            <div className={styles.actions}>
              <Button
                size="small"
                disabled={instance.busy}
                aria-disabled={ownJava.pending || undefined}
                onClick={() => {
                  if (!ownJava.pending) void ownJava.run();
                }}
              >
                {t.versionJava}
              </Button>
            </div>
            {ownJava.error !== null && <p>{ownJava.error}</p>}
          </Notice>
        )}
        {!phone && instance.javaProvider !== null && installed && (
          <Notice tone="info">
            <p>
              {t.pendingSwitch({ provider: strings.settings.javaProviders[instance.javaProvider] })}
            </p>
            <div className={styles.actions}>
              <Button
                size="small"
                disabled={instance.busy}
                aria-disabled={repair.pending || undefined}
                onClick={() => {
                  if (!repair.pending) void repair.run();
                }}
              >
                {t.repairNow}
              </Button>
            </div>
            {repair.error !== null && <p>{repair.error}</p>}
          </Notice>
        )}
        {/* Enter in a field saves the section, as the bar's Save does. */}
        <button type="submit" hidden />
      </form>
    </Panel>
  );
}
