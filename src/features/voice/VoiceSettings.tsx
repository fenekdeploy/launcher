import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ResetButton } from '../../components/ResetButton';
import resetStyles from '../../components/ResetButton.module.css';
import { useSettingsDefaults } from '../../lib/useSettingsDefaults';
import { Segmented } from '../../components/Segmented';
import { Switch } from '../../components/Switch';
import forms from '../../components/forms.module.css';
import type {
  SettingsPatch,
  SettingsView,
  VoiceActivation,
  VoiceDevice,
  VoiceDevices,
  VoiceProblem,
  VoiceSettingsPatch,
} from '../../lib/contracts';
import { ipc, voiceProblem } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { voiceProblemText } from './callText';
import { buttonName, keyLabel, keyName } from './pushKey';
import { useVoice } from './useVoice';
import styles from './Voice.module.css';

const t = strings.voice.settings;
const tv = strings.voice;

/** The ways the microphone opens. */
const activations: readonly VoiceActivation[] = ['voice', 'push', 'always'];
const phoneActivations: readonly VoiceActivation[] = ['voice', 'always'];
/** The meter's floor, dBFS: the threshold's lowest setting. */
const FLOOR_DB = -80;
/** A slider saves this long after it stops moving, ms. */
const SETTLE_MS = 400;

const onMac = () =>
  typeof navigator !== 'undefined' && /Macintosh|Mac OS X/i.test(navigator.userAgent);

const share = (db: number) => Math.min(100, Math.max(0, ((db - FLOOR_DB) / -FLOOR_DB) * 100));

/** A slider that shows its value at once and saves once it rests. */
function useSettled(value: number, save: (value: number) => void) {
  const [shown, setShown] = useState(value);
  const timer = useRef<number | null>(null);
  // The value moved to and not saved yet.
  const pending = useRef(value);
  const latest = useRef(save);
  useEffect(() => {
    latest.current = save;
  });
  // A value saved elsewhere shows unless this slider is moving.
  useEffect(() => {
    if (timer.current === null) setShown(value);
  }, [value]);
  // Leaving the screen before the slider rested saves where it was left, at once.
  useEffect(
    () => () => {
      if (timer.current === null) return;
      window.clearTimeout(timer.current);
      timer.current = null;
      latest.current(pending.current);
    },
    [],
  );
  const change = (next: number) => {
    setShown(next);
    pending.current = next;
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      timer.current = null;
      latest.current(next);
    }, SETTLE_MS);
  };
  return [shown, change] as const;
}

function DeviceChoice({
  label,
  devices,
  value,
  disabled,
  pending,
  onChange,
}: {
  label: string;
  devices: readonly VoiceDevice[] | null;
  value: string | null;
  disabled: boolean;
  pending: boolean;
  onChange: (id: string) => void;
}) {
  const known = devices?.some((d) => d.id === value) ?? true;
  return (
    <Field label={label}>
      {(props) => (
        <select
          {...props}
          className={[forms.select, styles.wide].join(' ')}
          value={value ?? ''}
          disabled={disabled}
          aria-busy={pending || devices === null || undefined}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        >
          <option value="">{t.systemDefault}</option>
          {value !== null && !known && (
            <option value={value}>{t.deviceGone({ name: value })}</option>
          )}
          {devices?.map((device) => (
            <option key={device.id} value={device.id}>
              {device.name}
            </option>
          ))}
        </select>
      )}
    </Field>
  );
}

/** A voice key binding: shown as a key cap, chosen by pressing it (Escape cancels). */
function KeyChoice({
  label,
  value,
  disabled,
  hint,
  showMacHint = false,
  onChoose,
  onClear,
}: {
  label: string;
  value: string | null;
  disabled: boolean;
  hint?: string;
  showMacHint?: boolean;
  onChoose: (name: string) => void;
  onClear?: () => void;
}) {
  const [listening, setListening] = useState(false);
  const labelId = useId();
  const choose = useRef(onChoose);
  useEffect(() => {
    choose.current = onChoose;
  });
  useEffect(() => {
    if (!listening) return;
    const done = (name: string | null) => {
      setListening(false);
      if (name !== null) choose.current(name);
    };
    const key = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.code === 'Escape') done(null);
      else {
        const name = keyName(event.code);
        if (name !== null) done(name);
      }
    };
    const mouse = (event: MouseEvent) => {
      const name = buttonName(event.button);
      if (name === null) return;
      event.preventDefault();
      done(name);
    };
    const away = () => {
      setListening(false);
    };
    window.addEventListener('keydown', key, true);
    window.addEventListener('mousedown', mouse, true);
    window.addEventListener('blur', away);
    return () => {
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('mousedown', mouse, true);
      window.removeEventListener('blur', away);
    };
  }, [listening]);
  return (
    <div className={styles.sliderRow} role="group" aria-labelledby={labelId}>
      <span className={styles.label} id={labelId}>
        {label}
      </span>
      <div className={styles.check}>
        <kbd className={styles.keyCap} data-listening={listening || undefined} aria-live="polite">
          {listening ? t.pushKeyListening : value === null ? '—' : keyLabel(value)}
        </kbd>
        <Button
          size="small"
          aria-pressed={listening}
          disabled={disabled}
          onClick={() => {
            setListening(!listening);
          }}
        >
          {value === null ? t.pushKeyChoose : t.pushKeyChange}
        </Button>
        {onClear !== undefined && value !== null && (
          <Button size="small" variant="ghost" disabled={disabled} onClick={onClear}>
            {t.keyClear}
          </Button>
        )}
      </div>
      {hint !== undefined && <span className={styles.quiet}>{hint}</span>}
      {showMacHint && <span className={styles.quiet}>{t.pushKeyMac}</span>}
    </div>
  );
}

/** Settings → Voice: devices and volumes, the microphone check, how the
 * microphone opens, noise suppression and calls through the server only. */
export function VoiceSettings({ settings }: { settings: SettingsView }) {
  const voice = settings.voice;
  const { state } = useVoice();
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const [devices, setDevices] = useState<VoiceDevices | null>(null);
  const [testProblem, setTestProblem] = useState<VoiceProblem | null>(null);
  const [testAsked, setTestAsked] = useState(false);
  const disabled = !settings.writable;
  const thresholdId = useId();
  const inputId = useId();
  const outputId = useId();
  // "Reset" applies at once, as every choice here does.
  const factory = useSettingsDefaults()?.voice ?? null;
  const save = (patch: VoiceSettingsPatch) => {
    void update.run({ voice: patch });
  };
  const [inputVolume, setInputVolume] = useSettled(voice.inputVolume, (inputVolume) => {
    save({ inputVolume });
  });
  const [outputVolume, setOutputVolume] = useSettled(voice.outputVolume, (outputVolume) => {
    save({ outputVolume });
  });
  const [threshold, setThreshold] = useSettled(voice.thresholdDb, (thresholdDb) => {
    save({ thresholdDb });
  });

  useEffect(() => {
    let live = true;
    void ipc
      .voiceDevices()
      .then((found) => {
        if (live) setDevices(found);
      })
      .catch(() => {
        if (live) setDevices({ inputs: [], outputs: [] });
      });
    return () => {
      live = false;
    };
  }, []);

  // The check ends when the section closes.
  const testing = state.testing;
  const stillTesting = useRef(false);
  const stopOnLeave = useRef(false);
  useEffect(() => {
    // The core stopped the check itself (a call began, the device went): no longer asked.
    if (stillTesting.current && !testing) setTestAsked(false);
    stillTesting.current = testing;
  }, [testing]);
  useEffect(() => {
    stopOnLeave.current = testing || testAsked;
  }, [testing, testAsked]);
  useEffect(
    () => () => {
      if (stopOnLeave.current) void ipc.voiceTest(false).catch(() => undefined);
    },
    [],
  );

  const phone = onPhone();
  const mac = !phone && onMac();
  const shownActivations = phone ? phoneActivations : activations;
  const activeActivation: VoiceActivation =
    phone && voice.activation === 'push' ? 'voice' : voice.activation;
  const inCall = state.room !== null;
  const test = (on: boolean) => {
    setTestProblem(null);
    setTestAsked(on);
    void ipc.voiceTest(on).catch((e: unknown) => {
      setTestAsked(false);
      setTestProblem(voiceProblem(e));
    });
  };
  const problem = testProblem ?? (testing ? state.problem : null);
  const level = testing ? share(state.levelDb) : 0;

  return (
    <>
      <Panel title={t.devices}>
        <div className={styles.row}>
          <DeviceChoice
            label={t.microphone}
            devices={devices?.inputs ?? null}
            value={voice.input}
            disabled={disabled}
            pending={update.pending}
            onChange={(input) => {
              save({ input });
            }}
          />
          <DeviceChoice
            label={t.speakers}
            devices={devices?.outputs ?? null}
            value={voice.output}
            disabled={disabled}
            pending={update.pending}
            onChange={(output) => {
              save({ output });
            }}
          />
        </div>
        <div className={styles.sliderRow}>
          <span className={resetStyles.labelled}>
            <span className={styles.label} id={inputId}>
              {t.inputVolume}
            </span>
            {factory !== null && inputVolume !== factory.inputVolume && (
              <ResetButton
                value={tv.percent({ value: factory.inputVolume })}
                disabled={disabled}
                onReset={() => {
                  setInputVolume(factory.inputVolume);
                }}
              />
            )}
          </span>
          <span className={styles.slider}>
            <Icon name="mic" size={16} />
            <input
              aria-labelledby={inputId}
              type="range"
              min={0}
              max={200}
              step={5}
              value={inputVolume}
              disabled={disabled}
              aria-valuetext={tv.percent({ value: inputVolume })}
              onChange={(event) => {
                setInputVolume(Number(event.target.value));
              }}
            />
            <span className={styles.value}>{tv.percent({ value: inputVolume })}</span>
          </span>
        </div>
        <div className={styles.sliderRow}>
          <span className={resetStyles.labelled}>
            <span className={styles.label} id={outputId}>
              {t.outputVolume}
            </span>
            {factory !== null && outputVolume !== factory.outputVolume && (
              <ResetButton
                value={tv.percent({ value: factory.outputVolume })}
                disabled={disabled}
                onReset={() => {
                  setOutputVolume(factory.outputVolume);
                }}
              />
            )}
          </span>
          <span className={styles.slider}>
            <Icon name="volume" size={16} />
            <input
              aria-labelledby={outputId}
              type="range"
              min={0}
              max={200}
              step={5}
              value={outputVolume}
              disabled={disabled}
              aria-valuetext={tv.percent({ value: outputVolume })}
              onChange={(event) => {
                setOutputVolume(Number(event.target.value));
              }}
            />
            <span className={styles.value}>{tv.percent({ value: outputVolume })}</span>
          </span>
        </div>
        <div className={styles.check}>
          <Button
            size="small"
            aria-pressed={testing || testAsked}
            aria-disabled={inCall || undefined}
            onClick={() => {
              if (!inCall) test(!(testing || testAsked));
            }}
          >
            <Icon name={testing ? 'micOff' : 'mic'} size={16} />
            {testing || testAsked ? t.stopTest : t.test}
          </Button>
          {inCall ? (
            <span className={styles.quiet}>{t.testInCall}</span>
          ) : (
            <HelpTip label={t.test}>{t.testHint}</HelpTip>
          )}
        </div>
        {problem !== null && (
          <div className={styles.settingsProblem}>
            <Notice tone="danger">{voiceProblemText(problem)}</Notice>
          </div>
        )}
      </Panel>
      <Panel
        title={t.activation}
        asideAtTitle
        aside={
          factory !== null &&
          activeActivation !== factory.activation && (
            <ResetButton
              value={t.activations[factory.activation]}
              disabled={disabled}
              pending={update.pending}
              onReset={() => {
                save({ activation: factory.activation });
              }}
            />
          )
        }
      >
        <Segmented
          label={t.activation}
          options={shownActivations.map((value) => ({ value, label: t.activations[value] }))}
          value={activeActivation}
          disabled={disabled}
          pending={update.pending}
          compact
          onChange={(activation) => {
            save({ activation });
          }}
        />
        {!phone && activeActivation === 'push' && (
          <>
            <KeyChoice
              label={t.pushKey}
              value={voice.pushKey}
              disabled={disabled}
              hint={t.pushKeyHint}
              showMacHint={mac}
              onChoose={(pushKey) => {
                save({ pushKey });
              }}
            />
            {voice.pushKey === null && (
              <div className={styles.settingsProblem}>
                <Notice tone="warning">{t.pushKeyNone}</Notice>
              </div>
            )}
            {state.keyWindowOnly && (
              <div className={styles.settingsProblem}>
                <Notice tone="warning">{t.keyWindowOnly}</Notice>
              </div>
            )}
          </>
        )}
        {activeActivation === 'voice' && (
          <div className={styles.sliderRow}>
            <span className={styles.labelRow}>
              <span className={styles.label} id={thresholdId}>
                {t.threshold}
              </span>
              <HelpTip label={t.threshold}>{t.thresholdHint}</HelpTip>
            </span>
            <div
              className={styles.meter}
              role="meter"
              aria-label={t.level}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(level)}
            >
              <span className={styles.meterLevel} style={{ inlineSize: `${String(level)}%` }} />
              <span
                className={styles.meterMark}
                style={{ insetInlineStart: `${String(share(threshold))}%` }}
              />
            </div>
            <span className={styles.slider}>
              <input
                type="range"
                min={FLOOR_DB}
                max={0}
                step={1}
                value={threshold}
                disabled={disabled}
                aria-labelledby={thresholdId}
                aria-valuetext={t.thresholdValue({ value: threshold })}
                onChange={(event) => {
                  setThreshold(Number(event.target.value));
                }}
              />
            </span>
          </div>
        )}
        <Switch
          label={t.noise}
          hint={t.noiseHint}
          checked={voice.noiseSuppression}
          disabled={disabled}
          pending={update.pending}
          onChange={(noiseSuppression) => {
            save({ noiseSuppression });
          }}
        />
        <Switch
          label={t.autoGain}
          hint={t.autoGainHint}
          checked={voice.autoGain}
          disabled={disabled}
          pending={update.pending}
          onChange={(autoGain) => {
            save({ autoGain });
          }}
        />
      </Panel>
      {!phone && (
        <Panel title={t.hotkeys}>
          <KeyChoice
            label={t.muteKey}
            value={voice.muteKey}
            disabled={disabled}
            onChoose={(muteKey) => {
              save({ muteKey });
            }}
            onClear={() => {
              save({ muteKey: '' });
            }}
          />
          <KeyChoice
            label={t.deafenKey}
            value={voice.deafenKey}
            disabled={disabled}
            onChoose={(deafenKey) => {
              save({ deafenKey });
            }}
            onClear={() => {
              save({ deafenKey: '' });
            }}
          />
          <span className={styles.quiet}>{t.hotkeysHint}</span>
          {mac && activeActivation !== 'push' && (
            <span className={styles.quiet}>{t.pushKeyMac}</span>
          )}
          {state.keyWindowOnly &&
            activeActivation !== 'push' &&
            (voice.muteKey !== null || voice.deafenKey !== null) && (
              <div className={styles.settingsProblem}>
                <Notice tone="warning">{t.keyWindowOnly}</Notice>
              </div>
            )}
        </Panel>
      )}
      <Panel title={t.network}>
        <Switch
          label={t.relayOnly}
          hint={t.relayOnlyHint}
          checked={voice.relayOnly}
          disabled={disabled}
          pending={update.pending}
          onChange={(relayOnly) => {
            save({ relayOnly });
          }}
        />
      </Panel>
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
    </>
  );
}
