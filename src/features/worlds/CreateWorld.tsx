import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type {
  WorldsDifficulty,
  WorldsGameMode,
  WorldsModSources,
  WorldsPreset,
  WorldsRoom,
  WorldsSettings,
  WorldsVersionChoice,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Dialog } from '../../components/Dialog';
import { ModsChoice } from './ModsChoice';
import { EulaCheck } from './EulaCheck';
import { worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';
import { markStep } from '../../lib/onboarding';
import { onPhone } from '../instances/onPhone';

const MODES: WorldsGameMode[] = ['survival', 'creative', 'adventure'];
const DIFFICULTIES: WorldsDifficulty[] = ['peaceful', 'easy', 'normal', 'hard'];
const PRESETS: WorldsPreset[] = ['normal', 'flat', 'large_biomes', 'amplified'];
/** Players a new world lets in at once: up to the core's 20-player limit. */
const PLAYER_COUNTS = [2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 15, 20];

const DEFAULTS: WorldsSettings = {
  seed: '',
  preset: 'normal',
  difficulty: 'normal',
  gameMode: 'survival',
  hardcore: false,
  pvp: true,
  maxPlayers: 5,
};

interface Props {
  onClose: () => void;
  /** Its room, or null: it waits for its mods in the list of rooms. */
  onCreated: (room: WorldsRoom | null) => void;
  /** Opens with mods chosen, from this installation when it fits: the one made for it. */
  initialSource?: string | null | undefined;
  /** A new installation with a mod loader, or the catalog's modpacks; the dialog comes
   * back once one is ready. */
  onNeedMods?: ((way: 'create' | 'pack') => void) | undefined;
}

const NO_SOURCES: WorldsModSources = { fit: [], unfit: [] };

/** A new world on this computer and its room; the EULA is accepted here. */
export function CreateWorld({ onClose, onCreated, initialSource = null, onNeedMods }: Props) {
  const t = strings.worlds.form;
  const [versions, setVersions] = useState<WorldsVersionChoice[]>([]);
  const [snapshots, setSnapshots] = useState(false);
  /** The versions of our own list with a server, after Mojang's. */
  const [special, setSpecial] = useState(false);
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [minecraft, setMinecraft] = useState('');
  const [sources, setSources] = useState<WorldsModSources | null>(null);
  /** A world with mods: from one of the installations that fit. */
  const [withMods, setWithMods] = useState(initialSource !== null);
  /** The installation whose mods the world takes; empty for the first that fits. */
  const [from, setFrom] = useState(initialSource ?? '');
  const [settings, setSettings] = useState<WorldsSettings>(DEFAULTS);
  const [eula, setEula] = useState(true);
  const [busy, setBusy] = useState(false);
  // Description, world type, seed, players and the version lists wait folded away.
  const [more, setMore] = useState(false);
  const moreId = useId();
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void ipc
      .worldsVersions(snapshots, special)
      .then((list) => {
        setVersions(list);
        setMinecraft((current) =>
          list.some((v) => v.id === current) ? current : (list[0]?.id ?? ''),
        );
      })
      .catch(() => undefined);
  }, [snapshots, special]);

  useEffect(() => {
    void ipc
      .worldsModSources()
      .then((found) => {
        setSources({
          fit: Array.isArray(found.fit) ? found.fit : [],
          unfit: Array.isArray(found.unfit) ? found.unfit : [],
        });
      })
      .catch(() => {
        setSources(NO_SOURCES);
      });
  }, []);

  const fit = sources?.fit ?? [];
  const source = withMods ? (fit.find((s) => s.instanceId === from) ?? fit[0] ?? null) : null;
  const mojang = versions.filter((v) => v.name === null);
  const ours = versions.filter((v) => v.name !== null);
  // A world with mods plays its installation's version; with none to take, no version.
  const version = withMods ? (source?.minecraft ?? '') : minecraft;

  const set = <K extends keyof WorldsSettings>(key: K, value: WorldsSettings[K]) => {
    setSettings((current) => ({ ...current, [key]: value }));
  };

  const submit = () => {
    if (!eula || name.trim() === '' || version === '') return;
    setBusy(true);
    setError(null);
    void (async () => {
      try {
        const room = await ipc.worldsCreate({
          name: name.trim(),
          description: description.trim(),
          minecraft: version,
          settings,
          instanceId: source?.instanceId ?? null,
        });
        if (room !== null) {
          if (room.world !== null) await ipc.worldsAcceptEula(room.world);
          markStep('world');
        }
        onCreated(room);
      } catch (e: unknown) {
        setError(worldsErrorText(e));
        setBusy(false);
      }
    })();
  };

  return (
    <Dialog title={strings.worlds.create} onClose={onClose} wide screen help={t.keptHint}>
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <Field label={t.name}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              value={name}
              maxLength={64}
              required
              onChange={(e) => {
                setName(e.target.value);
              }}
            />
          )}
        </Field>
        <ModsChoice
          sources={sources}
          withMods={withMods}
          chosen={source?.instanceId ?? null}
          onWithMods={setWithMods}
          onChoose={setFrom}
          onNeedMods={onNeedMods}
        />
        <div className={[forms.row, styles.gameRow].join(' ')}>
          <Field label={t.version}>
            {(props) => (
              <select
                {...props}
                className={forms.select}
                value={version}
                disabled={withMods}
                onChange={(e) => {
                  setMinecraft(e.target.value);
                }}
              >
                {!withMods ? (
                  <>
                    {mojang.map((v) => (
                      <option key={v.id} value={v.id}>
                        {v.id}
                      </option>
                    ))}
                    {ours.length > 0 && (
                      <optgroup label={t.specialGroup}>
                        {ours.map((v) => (
                          <option key={v.id} value={v.id}>
                            {v.name}
                          </option>
                        ))}
                      </optgroup>
                    )}
                  </>
                ) : (
                  <option value={version}>
                    {source === null ? t.noVersion : t.fromInstallation({ version })}
                  </option>
                )}
              </select>
            )}
          </Field>
          <Field label={t.gameMode}>
            {(props) => (
              <select
                {...props}
                className={forms.select}
                value={settings.gameMode}
                onChange={(e) => {
                  set('gameMode', e.target.value as WorldsGameMode);
                }}
              >
                {MODES.map((m) => (
                  <option key={m} value={m}>
                    {t.modes[m]}
                  </option>
                ))}
              </select>
            )}
          </Field>
          <Field label={t.difficulty}>
            {(props) => (
              <select
                {...props}
                className={forms.select}
                value={settings.difficulty}
                onChange={(e) => {
                  set('difficulty', e.target.value as WorldsDifficulty);
                }}
              >
                {DIFFICULTIES.map((d) => (
                  <option key={d} value={d}>
                    {t.difficulties[d]}
                  </option>
                ))}
              </select>
            )}
          </Field>
        </div>
        <button
          type="button"
          className={styles.moreToggle}
          aria-expanded={more}
          aria-controls={moreId}
          onClick={() => {
            setMore(!more);
          }}
        >
          {t.moreSettings}
          <Icon name="chev" size={18} turns />
        </button>
        {more && (
          <div id={moreId} className={styles.form}>
            <Field label={t.description}>
              {(props) => (
                <textarea
                  {...props}
                  className={forms.input}
                  value={description}
                  maxLength={500}
                  rows={2}
                  onChange={(e) => {
                    setDescription(e.target.value);
                  }}
                />
              )}
            </Field>
            <div className={[forms.row, styles.seedRow].join(' ')}>
              <Field label={t.preset}>
                {(props) => (
                  <select
                    {...props}
                    className={forms.select}
                    value={settings.preset}
                    onChange={(e) => {
                      set('preset', e.target.value as WorldsPreset);
                    }}
                  >
                    {PRESETS.map((p) => (
                      <option key={p} value={p}>
                        {t.presets[p]}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
              <Field label={t.seed}>
                {(props) => (
                  <input
                    {...props}
                    className={forms.input}
                    value={settings.seed}
                    maxLength={64}
                    placeholder={t.seedHint}
                    onChange={(e) => {
                      set('seed', e.target.value);
                    }}
                  />
                )}
              </Field>
              <Field label={t.maxPlayers}>
                {(props) => (
                  <select
                    {...props}
                    className={forms.select}
                    value={settings.maxPlayers}
                    onChange={(e) => {
                      set('maxPlayers', Number(e.target.value));
                    }}
                  >
                    {PLAYER_COUNTS.map((count) => (
                      <option key={count} value={count}>
                        {count}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
            </div>
            {settings.maxPlayers > 10 && <p className={styles.muted}>{t.maxPlayersHigh}</p>}
            <label className={styles.check}>
              <input
                type="checkbox"
                checked={settings.hardcore}
                onChange={(e) => {
                  set('hardcore', e.target.checked);
                }}
              />
              {t.hardcore}
            </label>
            <label className={styles.check}>
              <input
                type="checkbox"
                checked={settings.pvp}
                onChange={(e) => {
                  set('pvp', e.target.checked);
                }}
              />
              {t.pvp}
            </label>
            {!withMods && (
              <label className={styles.check}>
                <input
                  type="checkbox"
                  checked={snapshots}
                  onChange={(e) => {
                    setSnapshots(e.target.checked);
                  }}
                />
                {t.snapshots}
              </label>
            )}
            {!withMods && snapshots && <Notice tone="warning">{t.snapshotsNote}</Notice>}
            {!withMods && (
              <label className={styles.check}>
                <input
                  type="checkbox"
                  checked={special}
                  onChange={(e) => {
                    setSpecial(e.target.checked);
                  }}
                />
                {t.special}
              </label>
            )}
            {!withMods && special && <Notice tone="warning">{t.specialNote}</Notice>}
          </div>
        )}
        <EulaCheck checked={eula} onChange={setEula} />
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={[forms.actions, styles.createActions].join(' ')}>
          {!onPhone() && <Button onClick={onClose}>{strings.worlds.cancel}</Button>}
          <Button
            type="submit"
            variant="primary"
            disabled={busy || !eula || name.trim() === '' || version === ''}
          >
            {busy ? t.creating : t.submit}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
