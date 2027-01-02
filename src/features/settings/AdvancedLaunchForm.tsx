import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { useSavePart } from '../../components/useSavePart';
import forms from '../../components/forms.module.css';
import type {
  AdvancedLaunchOptions,
  AdvancedLaunchView,
  InstanceSummary,
  LaunchCommandKind,
  LaunchPriority,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { localizeError, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { MAX_COMMAND, MAX_NAME, MAX_VALUE, MAX_VARIABLES, nameProblem } from './advancedLaunch';
import styles from './AdvancedLaunch.module.css';

const t = strings.settings.advancedLaunch;

const EMPTY: AdvancedLaunchOptions = {
  priority: 'normal',
  gamemode: false,
  discreteGpu: false,
  env: [],
  preLaunch: '',
  postExit: '',
  wrapper: '',
};

const PRIORITIES: LaunchPriority[] = ['normal', 'aboveNormal', 'high'];

function isEmpty(options: AdvancedLaunchOptions): boolean {
  return JSON.stringify(options) === JSON.stringify(EMPTY);
}

/** The options as the core keeps them: trimmed, without empty rows. */
function normalized(options: AdvancedLaunchOptions): AdvancedLaunchOptions {
  return {
    ...options,
    env: options.env
      .filter((v) => v.name.trim() !== '' || v.value !== '')
      .map((v) => ({ name: v.name.trim(), value: v.value })),
    preLaunch: options.preLaunch.trim(),
    postExit: options.postExit.trim(),
    wrapper: options.wrapper.trim(),
  };
}

/** What a waiting kind is, as the notice shows it. */
function waitingText(options: AdvancedLaunchOptions, kind: LaunchCommandKind): string {
  return kind === 'env' ? options.env.map((v) => `${v.name}=${v.value}`).join('\n') : options[kind];
}

/**
 * "Advanced launch" of one installation: the priority on Windows, GameMode
 * and the discrete card on Linux, environment variables, commands before the launch
 * and after the exit, and a wrapper. Kept by the core on this computer only, never
 * in the installation. New or changed commands and variables take effect only after
 * the player's yes in the launcher's own dialog, which the core opens and answers:
 * nothing this form sends can confirm them.
 * Keyed by instance id by the parent.
 */
export function AdvancedLaunchForm({
  instance,
  level = 3,
  startOpen = false,
}: {
  instance: InstanceSummary;
  level?: 3 | 4;
  /** Shown already opened: the installation's "For the experienced" opened it. */
  startOpen?: boolean;
}) {
  const [view, setView] = useState<AdvancedLaunchView | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [draft, setDraft] = useState<AdvancedLaunchOptions | null>(null);
  const [open, setOpen] = useState(startOpen);
  const [confirming, setConfirming] = useState(false);
  const [confirmError, setConfirmError] = useState<string | null>(null);
  const headingId = useId();
  const save = useCommand((requestId: string, options: AdvancedLaunchOptions) =>
    ipc.setAdvancedLaunch({ instanceId: instance.id, options }, requestId),
  );

  useEffect(() => {
    let live = true;
    ipc
      .advancedLaunch(instance.id)
      .then((loaded) => {
        // A mock or an old core may answer nothing: then the panel stays away.
        if (!live || (loaded as AdvancedLaunchView | null) === null) return;
        setView(loaded);
        // Opened when something is set; asked for opened, it stays open.
        if (!isEmpty(loaded.options)) setOpen(true);
      })
      .catch((error: unknown) => {
        if (live) setLoadError(localizeError(error as { message: string }));
      });
    return () => {
      live = false;
    };
  }, [instance.id]);

  const saved = view?.options ?? EMPTY;
  const values = draft ?? saved;
  const dirty = draft !== null && JSON.stringify(normalized(draft)) !== JSON.stringify(saved);
  const names = values.env.map((v) => v.name);
  const problems = values.env.map((v, index) =>
    nameProblem(
      v.name,
      names.filter((_, other) => other !== index),
    ),
  );
  const invalid = problems.some((p) => p !== null);
  const busy = instance.busy;

  const edit = (patch: Partial<AdvancedLaunchOptions>) => {
    if (save.pending) return;
    setDraft({ ...values, ...patch });
  };

  /** The launcher's own dialog for what waits; the core keeps only its yes. */
  const ask = async () => {
    if (confirming) return;
    setConfirming(true);
    setConfirmError(null);
    try {
      setView(await ipc.confirmAdvancedLaunch(instance.id));
    } catch (error: unknown) {
      setConfirmError(localizeError(error as { message: string }));
    } finally {
      setConfirming(false);
    }
  };

  /** The bar's Save: what is new or changed is asked about right after. */
  const submit = async (): Promise<boolean> => {
    if (!dirty) return true;
    if (save.pending || busy || invalid) return false;
    const result = await save.run(normalized(values));
    if (result === undefined) return false;
    setView(result);
    setDraft(null);
    if (result.unconfirmed.length > 0) void ask();
    return true;
  };

  const part = useSavePart(
    { dirty, pending: save.pending, error: save.error },
    {
      save: submit,
      discard: () => {
        setDraft(null);
        save.reset();
      },
    },
  );

  if (loadError !== null) {
    return (
      <Panel title={t.title} level={level}>
        <Notice tone="danger">{loadError}</Notice>
      </Panel>
    );
  }
  if (view === null) return null;
  const offered = view.offered;
  const waiting = dirty ? [] : view.unconfirmed;

  if (!open) {
    return (
      <Panel title={t.title} level={level} headingId={headingId}>
        <div className={styles.actions}>
          <Button
            onClick={() => {
              setOpen(true);
            }}
          >
            <Icon name="sliders" size={16} />
            {t.show}
          </Button>
        </div>
      </Panel>
    );
  }

  const command = (kind: Exclude<LaunchCommandKind, 'env'>, label: string, placeholder: string) => (
    <Field label={label}>
      {(props) => (
        <input
          {...props}
          className={forms.input}
          dir="ltr"
          spellCheck={false}
          autoComplete="off"
          maxLength={MAX_COMMAND}
          placeholder={placeholder}
          value={values[kind]}
          disabled={busy}
          readOnly={save.pending}
          onChange={(event) => {
            edit({ [kind]: event.target.value });
          }}
        />
      )}
    </Field>
  );

  return (
    <Panel title={t.title} level={level} headingId={headingId}>
      <form
        className={forms.form}
        onSubmit={(event) => {
          event.preventDefault();
          part.submit();
        }}
      >
        <fieldset
          className={styles.fields}
          disabled={busy}
          aria-labelledby={headingId}
          aria-busy={save.pending || undefined}
        >
          {offered.priority && (
            <Field label={t.priority}>
              {(props) => (
                <select
                  {...props}
                  className={forms.select}
                  value={values.priority}
                  aria-disabled={save.pending || undefined}
                  onChange={(event) => {
                    edit({ priority: event.target.value as LaunchPriority });
                  }}
                >
                  {PRIORITIES.map((p) => (
                    <option key={p} value={p}>
                      {t.priorities[p]}
                    </option>
                  ))}
                </select>
              )}
            </Field>
          )}
          {(offered.gamemode || values.gamemode || offered.discreteGpu || values.discreteGpu) && (
            <div className={styles.checks}>
              {(offered.gamemode || values.gamemode) && (
                <Choice
                  type="checkbox"
                  title={t.gamemode}
                  checked={values.gamemode}
                  onChange={(event) => {
                    edit({ gamemode: event.target.checked });
                  }}
                />
              )}
              {(offered.discreteGpu || values.discreteGpu) && (
                <Choice
                  type="checkbox"
                  title={t.discreteGpu}
                  checked={values.discreteGpu}
                  onChange={(event) => {
                    edit({ discreteGpu: event.target.checked });
                  }}
                />
              )}
            </div>
          )}
          <div className={styles.group} role="group" aria-labelledby={`${headingId}-env`}>
            <span id={`${headingId}-env`} className={styles.label}>
              {t.env}
            </span>
            {values.env.map((v, index) => (
              // Rows have no ids of their own; the index is their place in the list.
              <div key={index} className={styles.envRow}>
                <div className={styles.envFields}>
                  <input
                    className={forms.input}
                    dir="ltr"
                    spellCheck={false}
                    autoComplete="off"
                    maxLength={MAX_NAME}
                    aria-label={t.envName}
                    aria-invalid={problems[index] !== null || undefined}
                    placeholder={t.envNamePlaceholder}
                    value={v.name}
                    readOnly={save.pending}
                    onChange={(event) => {
                      const env = values.env.slice();
                      env[index] = { ...v, name: event.target.value };
                      edit({ env });
                    }}
                  />
                  <input
                    className={forms.input}
                    dir="ltr"
                    spellCheck={false}
                    autoComplete="off"
                    maxLength={MAX_VALUE}
                    aria-label={t.envValue({ name: v.name.trim() })}
                    value={v.value}
                    readOnly={save.pending}
                    onChange={(event) => {
                      const env = values.env.slice();
                      env[index] = { ...v, value: event.target.value };
                      edit({ env });
                    }}
                  />
                  <Button
                    className={styles.remove}
                    aria-label={t.remove({ name: v.name.trim() })}
                    title={t.remove({ name: v.name.trim() })}
                    onClick={() => {
                      edit({ env: values.env.filter((_, other) => other !== index) });
                    }}
                  >
                    <Icon name="x" size={16} />
                  </Button>
                </div>
                {problems[index] !== null && (
                  <ErrorLine className={styles.problem}>{problems[index]}</ErrorLine>
                )}
              </div>
            ))}
            {values.env.length < MAX_VARIABLES && (
              <div className={styles.actions}>
                <Button
                  onClick={() => {
                    edit({ env: [...values.env, { name: '', value: '' }] });
                  }}
                >
                  <Icon name="plus" size={16} />
                  {t.add}
                </Button>
              </div>
            )}
          </div>
          {command('preLaunch', t.preLaunch, t.placeholder)}
          {command('postExit', t.postExit, t.placeholder)}
          {offered.wrapper && command('wrapper', t.wrapper, 'mangohud')}
        </fieldset>
        {waiting.length > 0 && (
          <Notice tone="warning">
            <p>{t.waiting}</p>
            {waiting.map((kind) => (
              <div key={kind} className={styles.asked}>
                <span className={styles.label}>{t.kinds[kind]}</span>
                <code className={styles.code} dir="ltr">
                  {waitingText(view.options, kind)}
                </code>
              </div>
            ))}
            {confirmError !== null && <p className={styles.problem}>{confirmError}</p>}
            <div className={styles.actions}>
              <Button
                size="small"
                aria-disabled={save.pending || confirming || undefined}
                onClick={() => {
                  if (!save.pending) void ask();
                }}
              >
                {t.review}
              </Button>
            </div>
          </Notice>
        )}
        <p className={styles.hint}>{t.local}</p>
        {save.error !== null && !part.inGroup && <Notice tone="danger">{save.error}</Notice>}
        {!part.inGroup && (
          <div className={styles.actions}>
            <Button
              variant="primary"
              type="submit"
              disabled={busy || !dirty || invalid}
              aria-disabled={save.pending || undefined}
            >
              {t.save}
            </Button>
          </div>
        )}
        {/* Enter in a field saves the section, as the bar's Save does. */}
        {part.inGroup && <button type="submit" hidden />}
      </form>
    </Panel>
  );
}
