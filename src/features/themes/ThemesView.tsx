import { onPhone } from '../instances/onPhone';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import { Switch } from '../../components/Switch';
import { type MenuItem, MoreMenu } from '../../app/MoreMenu';
import type {
  Appearance,
  AppearancePatch,
  AppSnapshot,
  Corners,
  OwnTheme,
  Theme,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { markStep } from '../../lib/onboarding';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { NAME_MAX } from './code';
import { PasteDialog, ShareDialog } from './CodeDialogs';
import { ThemeEditor } from './Editor';
import { MiniTheme } from './Preview';
import { type Look, lookOf, lookStyle, ownLook, ownTheme, PRESETS, themeFrom } from './palette';
import { useDark } from './useDark';
import styles from './Themes.module.css';

const t = strings.themes;

/** The most own themes kept (`appearance::OWN_THEMES_MAX`). */
export const OWN_MAX = 30;
/** How long a deleted theme can be brought back. */
const UNDO_MS = 10_000;

const MODES: readonly Theme[] = ['light', 'dark', 'system'];

/** A new id for an own theme. */
function newId(): string {
  return crypto.randomUUID();
}

/** "Name (copy)", cut to fit the name's length. */
function copyName(name: string): string {
  const suffix = t.copySuffix;
  const room = NAME_MAX - Array.from(suffix).length;
  return `${Array.from(name).slice(0, Math.max(1, room)).join('').trimEnd()}${suffix}`;
}

/** What a theme was, to bring it back after Delete. */
interface Removed {
  theme: OwnTheme;
  at: number;
  inUse: boolean;
}

/**
 * "More → Themes": light or dark, the ready themes, the player's own ones with their
 * editor and codes, and what holds for every theme.
 */
export function ThemesView({ snapshot }: { snapshot: AppSnapshot }) {
  const settings = snapshot.settings;
  const appearance = settings.appearance;
  const dark = useDark(settings.theme);
  const disabled = !settings.writable;
  const update = useCommand((requestId: string, patch: Parameters<typeof ipc.setAppSettings>[0]) =>
    ipc.setAppSettings(patch, requestId),
  );
  const save = (patch: AppearancePatch) =>
    update.run({ appearance: patch }).then((done) => {
      if (done !== undefined && patch.palette !== undefined) markStep('theme');
      return done;
    });

  const [editing, setEditing] = useState<{ theme: OwnTheme; isNew: boolean } | null>(null);
  const [sharing, setSharing] = useState<OwnTheme | null>(null);
  const [pasting, setPasting] = useState(false);
  const [removed, setRemoved] = useState<Removed | null>(null);
  const undoTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(
    () => () => {
      clearTimeout(undoTimer.current);
    },
    [],
  );

  const modeName = useId();
  const own = appearance.themes;
  const full = own.length >= OWN_MAX;

  const startNew = () => {
    const current = own.find((theme) => `own:${theme.id}` === appearance.palette);
    const start = current
      ? { ...current, name: copyName(current.name) }
      : {
          ...themeFrom(PRESETS.find((p) => p.name === appearance.palette)?.name ?? 'verstak'),
          name: t.newName,
        };
    setEditing({ theme: { ...start, id: newId() }, isNew: true });
  };

  const remove = (theme: OwnTheme) => {
    const at = own.findIndex((item) => item.id === theme.id);
    const inUse = appearance.palette === `own:${theme.id}`;
    void save({ themes: own.filter((item) => item.id !== theme.id) }).then((done) => {
      if (done === undefined) return;
      setRemoved({ theme, at, inUse });
      clearTimeout(undoTimer.current);
      undoTimer.current = setTimeout(() => {
        setRemoved(null);
      }, UNDO_MS);
    });
  };

  const bringBack = (gone: Removed) => {
    const themes = [...own];
    themes.splice(Math.min(gone.at, themes.length), 0, gone.theme);
    clearTimeout(undoTimer.current);
    setRemoved(null);
    void save(gone.inUse ? { themes, palette: `own:${gone.theme.id}` } : { themes });
  };

  const copy = (theme: OwnTheme) => {
    void save({ themes: [...own, { ...theme, id: newId(), name: copyName(theme.name) }] });
  };

  if (editing !== null) {
    return (
      <ThemeEditor
        key={editing.theme.id}
        initial={editing.theme}
        isNew={editing.isNew}
        dark={dark}
        disabled={disabled}
        pending={update.pending}
        error={update.error}
        onSave={async (theme) => {
          const themes = editing.isNew
            ? [...own, theme]
            : own.map((item) => (item.id === theme.id ? theme : item));
          // A theme just made or changed is the one shown.
          const done = await save({ themes, palette: `own:${theme.id}` });
          if (done !== undefined) setEditing(null);
          return done !== undefined;
        }}
        onLeave={() => {
          update.reset();
          setEditing(null);
        }}
        onDelete={() => {
          const theme = own.find((item) => item.id === editing.theme.id);
          setEditing(null);
          if (theme) remove(theme);
        }}
      />
    );
  }

  const current = ownTheme(appearance);
  const currentCorners = current?.corners;
  const lightNow = lookOf(appearance, false);
  const darkNow = lookOf(appearance, true);
  const currentName =
    current === null
      ? t.presets[PRESETS.find((p) => p.name === appearance.palette)?.name ?? 'verstak']
      : current.name;

  return (
    <Screen
      title={t.title}
      aside={<HelpTip label={t.title}>{t.lead}</HelpTip>}
      actions={
        <>
          <Button
            disabled={disabled || full}
            aria-label={onPhone() ? t.pasteCode : undefined}
            title={onPhone() ? t.pasteCode : undefined}
            onClick={() => {
              setPasting(true);
            }}
          >
            <Icon name="import" size={18} />
            {!onPhone() && t.pasteCode}
          </Button>
        </>
      }
    >
      {removed !== null && (
        <Notice tone="info">
          <span className={styles.noticeLine}>
            {t.deleted({ name: removed.theme.name })}
            <Button
              size="small"
              onClick={() => {
                bringBack(removed);
              }}
            >
              {t.undo}
            </Button>
          </span>
        </Notice>
      )}
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}

      <div className={styles.layout}>
        <div className={styles.main}>
          <fieldset className={styles.modes} aria-busy={update.pending || undefined}>
            <legend className={styles.groupTitle}>{t.mode}</legend>
            <div className={styles.modeCards}>
              {MODES.map((mode) => (
                <label key={mode} className={styles.modeCard}>
                  <span className={styles.modePicture}>
                    {mode === 'system' ? (
                      <>
                        <MiniTheme look={lightNow} dark={false} corners={currentCorners} />
                        <span className={styles.modeHalf}>
                          <MiniTheme look={darkNow} dark corners={currentCorners} />
                        </span>
                      </>
                    ) : (
                      <MiniTheme
                        look={mode === 'dark' ? darkNow : lightNow}
                        dark={mode === 'dark'}
                        corners={currentCorners}
                      />
                    )}
                  </span>
                  <span className={styles.modeText}>
                    <input
                      type="radio"
                      name={modeName}
                      className={styles.modeInput}
                      checked={settings.theme === mode}
                      disabled={disabled}
                      onChange={() => {
                        if (!update.pending) void update.run({ theme: mode });
                      }}
                    />
                    <span className={styles.modeWords}>
                      <span className={styles.modeName}>{strings.settings.themes[mode]}</span>
                    </span>
                  </span>
                </label>
              ))}
            </div>
          </fieldset>

          <section className={styles.group} aria-labelledby="themes-ready">
            {/* The "?" follows the heading, outside it, so the heading's name stays its words. */}
            <div className={styles.groupHead}>
              <h3 id="themes-ready" className={styles.groupTitle}>
                {t.ready}
              </h3>
              <HelpTip label={t.ready}>{t.readyNote}</HelpTip>
            </div>
            <ul className={styles.tiles}>
              {PRESETS.map((preset) => {
                const on = appearance.palette === preset.name;
                return (
                  <li key={preset.name} className={styles.cell}>
                    <Tile
                      name={t.presets[preset.name]}
                      light={preset.light}
                      dark={preset.dark}
                      on={on}
                      disabled={disabled}
                      onPick={() => {
                        if (!on) void save({ palette: preset.name });
                      }}
                    />
                  </li>
                );
              })}
            </ul>
          </section>

          <section className={styles.group} aria-labelledby="themes-own">
            <h3 id="themes-own" className={styles.groupTitle}>
              {t.own}
              <span className={styles.groupNote}>
                {t.ownCount({ count: own.length, max: OWN_MAX })}
              </span>
            </h3>
            <ul className={styles.tiles}>
              {own.map((theme) => {
                const on = appearance.palette === `own:${theme.id}`;
                const entries: MenuItem[] = [
                  {
                    kind: 'item',
                    key: 'edit',
                    label: t.edit,
                    onSelect: () => {
                      setEditing({ theme, isNew: false });
                    },
                  },
                  {
                    kind: 'item',
                    key: 'share',
                    label: t.share,
                    onSelect: () => {
                      setSharing(theme);
                    },
                  },
                  ...(full
                    ? []
                    : [
                        {
                          kind: 'item' as const,
                          key: 'copy',
                          label: t.copy,
                          onSelect: () => {
                            copy(theme);
                          },
                        },
                      ]),
                  { kind: 'separator', key: 'sep' },
                  {
                    kind: 'item',
                    key: 'delete',
                    label: t.delete,
                    danger: true,
                    onSelect: () => {
                      remove(theme);
                    },
                  },
                ];
                return (
                  <li key={theme.id} className={styles.cell}>
                    <Tile
                      name={<bdi className={styles.cardText}>{theme.name}</bdi>}
                      light={ownLook(theme, false)}
                      dark={ownLook(theme, true)}
                      corners={theme.corners}
                      on={on}
                      disabled={disabled}
                      onPick={() => {
                        if (!on) void save({ palette: `own:${theme.id}` });
                      }}
                    />
                    {!disabled && (
                      <span className={styles.cardMenu}>
                        <MoreMenu
                          label={t.menuFor({ name: theme.name })}
                          ariaLabel={t.menuFor({ name: theme.name })}
                          icon={<Icon name="more" size={18} />}
                          caret={false}
                          current={false}
                          buttonClassName={styles.menuButton}
                          entries={entries}
                        />
                      </span>
                    )}
                  </li>
                );
              })}
              {!full && (
                <li className={styles.cell}>
                  <button
                    type="button"
                    className={styles.create}
                    disabled={disabled}
                    onClick={startNew}
                  >
                    <Icon name="plus" size={20} />
                    {t.create}
                  </button>
                </li>
              )}
            </ul>
            {full && <p className={styles.hint}>{t.full({ max: OWN_MAX })}</p>}
          </section>
        </div>

        <aside className={styles.aside}>
          <section className={[styles.box, styles.nowBox].join(' ')} aria-labelledby="themes-now">
            <MiniTheme
              look={dark ? darkNow : lightNow}
              dark={dark}
              corners={currentCorners}
              className={styles.nowMini}
            />
            <p className={styles.nowText}>
              <span id="themes-now" className={styles.nowLabel}>
                {t.now}
              </span>
              <bdi className={styles.nowName}>{currentName}</bdi>
            </p>
            {current === null ? (
              <Button disabled={disabled || full} onClick={startNew}>
                <Icon name="copy" size={18} />
                {t.makeOwn}
              </Button>
            ) : (
              <Button
                disabled={disabled}
                onClick={() => {
                  setEditing({ theme: current, isNew: false });
                }}
              >
                <Icon name="edit" size={18} />
                {t.edit}
              </Button>
            )}
          </section>
          <ForEveryTheme
            appearance={appearance}
            disabled={disabled}
            pending={update.pending}
            save={save}
          />
        </aside>
      </div>

      {sharing !== null && (
        <ShareDialog
          theme={sharing}
          onClose={() => {
            setSharing(null);
          }}
        />
      )}
      {pasting && (
        <PasteDialog
          full={full}
          onAdd={async (shared) => {
            const theme = { ...shared, id: newId() };
            const done = await save({ themes: [...own, theme], palette: `own:${theme.id}` });
            if (done !== undefined) setPasting(false);
            return done !== undefined;
          }}
          error={update.error}
          onClose={() => {
            setPasting(false);
          }}
        />
      )}
    </Screen>
  );
}

/**
 * A theme as a paint sample: its rail with its name on top, then a band of the light
 * look and a band of the dark one, each with its text and its Play.
 */
function Tile({
  name,
  light,
  dark,
  corners,
  on,
  disabled,
  onPick,
}: {
  name: ReactNode;
  light: Look;
  dark: Look;
  corners?: Corners | undefined;
  on: boolean;
  disabled: boolean;
  onPick: () => void;
}) {
  return (
    <button
      type="button"
      className={styles.tile}
      aria-pressed={on}
      disabled={disabled}
      onClick={onPick}
    >
      <span className={styles.tileTop} style={lookStyle(light, false, corners)}>
        <span className={styles.tileMark} aria-hidden="true" />
        <span className={styles.tileName}>{name}</span>
        {on && (
          <span className={styles.tileOn} aria-hidden="true">
            <Icon name="check" size={14} />
          </span>
        )}
      </span>
      {[false, true].map((isDark) => (
        <span
          key={String(isDark)}
          className={styles.tileBand}
          style={lookStyle(isDark ? dark : light, isDark, corners)}
          aria-hidden="true"
        >
          <span className={styles.tileSample}>{t.sample}</span>
          <span className={styles.tilePlay}>{t.play}</span>
        </span>
      ))}
    </button>
  );
}

/** Text size, density, animations, contrast and snow: these are no theme's, so a
 * friend's code never changes them. */
function ForEveryTheme({
  appearance,
  disabled,
  pending,
  save,
}: {
  appearance: Appearance;
  disabled: boolean;
  pending: boolean;
  save: (patch: AppearancePatch) => Promise<unknown>;
}) {
  return (
    <section className={styles.box} aria-labelledby="themes-every">
      <h3 id="themes-every" className={styles.boxTitle}>
        {t.every}
      </h3>
      <div className={styles.panel}>
        <div className={styles.option}>
          <span className={styles.label}>{t.textSize}</span>
          <Segmented
            label={t.textSize}
            options={(['small', 'normal', 'large'] as const).map((size) => ({
              value: size,
              label: t.textSizes[size],
            }))}
            value={appearance.textSize}
            fill
            compact
            disabled={disabled}
            pending={pending}
            onChange={(textSize) => void save({ textSize })}
          />
        </div>
        <div className={styles.option}>
          <span className={styles.label}>{t.density}</span>
          <Segmented
            label={t.density}
            options={(['normal', 'compact'] as const).map((density) => ({
              value: density,
              label: t.densities[density],
            }))}
            value={appearance.density}
            fill
            compact
            disabled={disabled}
            pending={pending}
            onChange={(density) => void save({ density })}
          />
        </div>
        <Switch
          label={t.motion}
          hint={t.motionHint}
          checked={appearance.motion}
          disabled={disabled}
          pending={pending}
          onChange={(motion) => void save({ motion })}
        />
        <Switch
          label={t.contrast}
          hint={t.contrastHint}
          checked={appearance.highContrast}
          disabled={disabled}
          pending={pending}
          onChange={(highContrast) => void save({ highContrast })}
        />
        <Switch
          label={t.snow}
          hint={t.snowHint}
          checked={appearance.snow}
          disabled={disabled}
          pending={pending}
          onChange={(snow) => void save({ snow })}
        />
      </div>
    </section>
  );
}
