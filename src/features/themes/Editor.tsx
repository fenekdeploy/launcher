import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { PickList } from '../../components/PickList';
import { Screen } from '../../components/Screen';
import { Segmented } from '../../components/Segmented';
import forms from '../../components/forms.module.css';
import type { Corners, GroundKind, OwnTheme, RailKind } from '../../lib/contracts';
import { numberLocale, strings } from '../../lib/strings';
import { ColourPicker } from '../instances/icons/ColourPicker';
import { NAME_MAX, nameOk } from './code';
import { useUnsaved } from '../../lib/unsaved';
import { ShareDialog } from './CodeDialogs';
import { LauncherPreview } from './Preview';
import {
  ACCENTS,
  accentAdjusted,
  accentPair,
  ownLook,
  PRESETS,
  shapeTokens,
  themeFrom,
  themeTokens,
  weakestPair,
} from './palette';
import styles from './Themes.module.css';

const t = strings.themes;

const RAILS: readonly RailKind[] = ['base', 'accent', 'graphite', 'ground'];
const GROUNDS: readonly GroundKind[] = ['base', 'neutral', 'warm', 'cold'];
const CORNERS: readonly Corners[] = ['soft', 'sharp', 'pixel'];

/** The parts of a theme the preview's numbers open, in their numbers' order. */
type Part = 'rail' | 'ground' | 'accent' | 'corners';
const PARTS: readonly Part[] = ['rail', 'ground', 'accent', 'corners'];

/** A part's name, read when shown: the interface's language can change. */
function partName(part: Part): string {
  switch (part) {
    case 'rail':
      return t.rail;
    case 'ground':
      return t.ground;
    case 'accent':
      return t.accent;
    case 'corners':
      return t.corners;
  }
}

const SPOTS: Record<Part, string> = {
  rail: styles.spotRail ?? '',
  ground: styles.spotGround ?? '',
  accent: styles.spotAccent ?? '',
  corners: styles.spotCorners ?? '',
};

function same(a: OwnTheme, b: OwnTheme): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** "5.4 : 1" in the interface's numbers. */
function ratio(value: number): string {
  return `${value.toLocaleString(numberLocale(), { maximumFractionDigits: 1, minimumFractionDigits: 1 })} : 1`;
}

/** The ready accent a theme has, or undefined for an own colour. */
function accentOf(theme: OwnTheme) {
  return ACCENTS.find(
    (accent) => accent.light === theme.accentLight && accent.dark === theme.accentDark,
  );
}

function accentName(theme: OwnTheme): string {
  const accent = accentOf(theme);
  return accent === undefined ? t.ownColour : t.accents[accent.key];
}

/** What a part is set to, in words. */
function partValue(part: Part, theme: OwnTheme): string {
  switch (part) {
    case 'rail':
      return t.rails[theme.rail];
    case 'ground':
      return t.grounds[theme.ground];
    case 'accent':
      return accentName(theme);
    case 'corners':
      return t.cornerKinds[theme.corners];
  }
}

/** One thing the draft has changed from the theme as it was, and how to put it back. */
interface Change {
  key: string;
  label: string;
  value: string;
  revert: Partial<OwnTheme>;
}

function changes(draft: OwnTheme, initial: OwnTheme): Change[] {
  const list: Change[] = [];
  if (draft.name.trim() !== initial.name.trim()) {
    list.push({
      key: 'name',
      label: t.name,
      value: draft.name.trim(),
      revert: { name: initial.name },
    });
  }
  if (draft.base !== initial.base) {
    list.push({
      key: 'base',
      label: t.base,
      value: t.presets[draft.base],
      revert: { base: initial.base },
    });
  }
  if (draft.accentLight !== initial.accentLight || draft.accentDark !== initial.accentDark) {
    list.push({
      key: 'accent',
      label: t.accent,
      value: accentName(draft),
      revert: { accentLight: initial.accentLight, accentDark: initial.accentDark },
    });
  }
  if (draft.rail !== initial.rail) {
    list.push({
      key: 'rail',
      label: t.rail,
      value: t.rails[draft.rail],
      revert: { rail: initial.rail },
    });
  }
  if (draft.ground !== initial.ground) {
    list.push({
      key: 'ground',
      label: t.ground,
      value: t.grounds[draft.ground],
      revert: { ground: initial.ground },
    });
  }
  if (draft.corners !== initial.corners) {
    list.push({
      key: 'corners',
      label: t.corners,
      value: t.cornerKinds[draft.corners],
      revert: { corners: initial.corners },
    });
  }
  return list;
}

interface EditorProps {
  initial: OwnTheme;
  isNew: boolean;
  /** The launcher shows its dark look now: the preview starts on that look. */
  dark: boolean;
  disabled: boolean;
  pending: boolean;
  error: string | null;
  /** Keeps the theme; true when it was kept. */
  onSave: (theme: OwnTheme) => Promise<boolean>;
  onLeave: () => void;
  onDelete: () => void;
}

/**
 * An own theme, edited right on a large preview: numbers on the preview (and
 * the lines of the list beside it) open a small panel for the rail, the ground, the
 * accent or the corners. Beside it: what changed, each with a way back, and the text
 * contrast of both looks. Leaving with changes asks whether to keep them.
 */
export function ThemeEditor({
  initial,
  isNew,
  dark,
  disabled,
  pending,
  error,
  onSave,
  onLeave,
  onDelete,
}: EditorProps) {
  const formId = useId();
  const nameId = useId();
  const nameHintId = useId();
  const baseId = useId();
  const panelTitleId = useId();
  const [draft, setDraft] = useState(initial);
  const [trying, setTrying] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [sharing, setSharing] = useState(false);
  const [previewDark, setPreviewDark] = useState(dark);
  const [open, setOpen] = useState<Part | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  const panel = useRef<HTMLDivElement>(null);
  const dirty = !same(draft, initial);
  const changed = isNew || dirty;
  const nameValid = nameOk(draft.name);
  const shown: OwnTheme =
    trying === null
      ? draft
      : { ...draft, accentLight: accentPair(trying).light, accentDark: accentPair(trying).dark };
  const set = (patch: Partial<OwnTheme>) => {
    setDraft((now) => ({ ...now, ...patch }));
  };
  const save = async () => {
    if (!nameValid) return;
    await onSave({ ...draft, name: draft.name.trim() });
  };
  // Leaving another way (the sidebar, search, the window's close) asks too (ui-2-8).
  useUnsaved(dirty, {
    save: async () => {
      if (!nameValid) return false;
      return onSave({ ...draft, name: draft.name.trim() });
    },
    discard: () => {
      setDraft(initial);
    },
  });
  const leave = () => {
    if (dirty) {
      setAsking(true);
    } else {
      onLeave();
    }
  };
  const toggle = (part: Part, from: HTMLElement) => {
    if (open === part) {
      setOpen(null);
      return;
    }
    opener.current = from;
    setTrying(null);
    setOpen(part);
  };
  const closePanel = () => {
    setOpen(null);
    setTrying(null);
    opener.current?.focus();
  };

  // The panel takes the focus when it opens: its chosen choice, or its first.
  useEffect(() => {
    if (open === null) return;
    const root = panel.current;
    const target =
      root?.querySelector<HTMLElement>('input:checked, [aria-pressed="true"]') ??
      root?.querySelector<HTMLElement>('input, button');
    target?.focus();
  }, [open]);

  const onPanelKey = (event: KeyboardEvent<HTMLDivElement>) => {
    // The colour panel inside closes on its own Escape first.
    if (event.key === 'Escape' && !event.defaultPrevented) {
      // Handled here: the gamepad's B then does not also leave the editor.
      event.preventDefault();
      event.stopPropagation();
      closePanel();
    }
  };

  const look = ownLook(shown, previewDark);
  const contrast = [false, true].map((isDark) => ({
    isDark,
    weakest: weakestPair(themeTokens(ownLook(shown, isDark), isDark)),
  }));
  const adjusted = [false, true].some(
    (isDark) => accentAdjusted(ownLook(shown, isDark), isDark) !== null,
  );
  const swatchOn = accentOf(draft);
  const nameLength = Array.from(draft.name).length;
  const diff = isNew ? [] : changes(draft, initial);

  const partSwatch = (part: Part, theme: OwnTheme = shown): string => {
    const partLook = ownLook(theme, previewDark);
    switch (part) {
      case 'rail':
        return partLook.rail;
      case 'ground':
        return partLook.bg;
      case 'accent':
        return partLook.accent;
      case 'corners':
        return partLook.surface;
    }
  };

  const choices = <K extends 'rail' | 'ground' | 'corners'>(
    part: K,
    values: readonly OwnTheme[K][],
    label: (value: OwnTheme[K]) => string,
  ) => (
    <div className={styles.partChoices} role="radiogroup" aria-labelledby={panelTitleId}>
      {values.map((value) => {
        const picture = { ...shown, [part]: value };
        return (
          <label key={value} className={styles.partChoice}>
            <input
              type="radio"
              className={styles.partRadio}
              name={`${formId}-${part}`}
              checked={draft[part] === value}
              disabled={disabled}
              onChange={() => {
                set({ [part]: value });
              }}
            />
            <span
              className={styles.partSwatch}
              style={
                part === 'corners'
                  ? {
                      background: partSwatch('ground'),
                      borderRadius: shapeTokens(value as Corners, 'normal')['--radius-md'],
                    }
                  : { background: partSwatch(part, picture) }
              }
              aria-hidden="true"
            />
            <span>{label(value)}</span>
          </label>
        );
      })}
    </div>
  );

  return (
    <Screen
      title={isNew ? t.newTitle : t.editTitle}
      onBack={() => {
        if (open !== null) {
          closePanel();
          return false;
        }
        if (dirty) {
          setAsking(true);
          return false;
        }
        onLeave();
      }}
      top={
        <button type="button" className={styles.back} onClick={leave}>
          <Icon name="back" size={18} mirror />
          {t.title}
        </button>
      }
      actions={
        <>
          {isNew ? (
            <Button
              variant="ghost"
              disabled={!nameValid}
              onClick={() => {
                setSharing(true);
              }}
            >
              <Icon name="share" size={18} />
              {t.share}
            </Button>
          ) : (
            <MoreMenu
              label={t.more}
              ariaLabel={t.more}
              icon={<Icon name="more" size={18} />}
              caret={false}
              current={false}
              buttonClassName={styles.headMenu}
              entries={[
                {
                  kind: 'item',
                  key: 'share',
                  label: t.share,
                  onSelect: () => {
                    if (nameValid) setSharing(true);
                  },
                },
                { kind: 'separator', key: 'gap' },
                {
                  kind: 'item',
                  key: 'delete',
                  label: t.delete,
                  danger: true,
                  onSelect: () => {
                    if (!disabled) onDelete();
                  },
                },
              ]}
            />
          )}
          <Button onClick={leave}>{t.cancel}</Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            disabled={disabled || !nameValid || !changed}
            aria-busy={pending || undefined}
          >
            {t.save}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className={styles.bar}
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div className={styles.barField}>
          <label className={styles.barLabel} htmlFor={nameId}>
            {t.name}
          </label>
          <input
            id={nameId}
            className={[forms.input, styles.nameInput].join(' ')}
            value={draft.name}
            disabled={disabled}
            autoComplete="off"
            spellCheck={false}
            aria-invalid={nameValid ? undefined : true}
            aria-describedby={nameHintId}
            onChange={(event) => {
              set({ name: Array.from(event.currentTarget.value).slice(0, NAME_MAX).join('') });
            }}
          />
          <span id={nameHintId} className={nameValid ? styles.hint : styles.problem}>
            {nameValid
              ? t.nameCount({ count: nameLength, max: NAME_MAX })
              : t.nameProblem({ max: NAME_MAX })}
          </span>
        </div>
        <div className={styles.barField}>
          <span className={styles.barLabel} id={baseId}>
            {t.base}
          </span>
          <PickList
            labelledBy={baseId}
            className={styles.basePick}
            value={draft.base}
            disabled={disabled}
            options={PRESETS.map((preset) => ({
              value: preset.name,
              text: t.presets[preset.name],
              label: (
                <span className={styles.baseOption}>
                  <span
                    className={styles.baseChip}
                    style={{ background: preset.light.rail, borderColor: preset.light.mark }}
                    aria-hidden="true"
                  />
                  {t.presets[preset.name]}
                </span>
              ),
            }))}
            onChange={(name) => {
              const found = PRESETS.find((preset) => preset.name === name);
              if (found !== undefined) set(themeFrom(found.name));
            }}
          />
        </div>
        <div className={[styles.barField, styles.barLook].join(' ')}>
          <span className={styles.barLabel} aria-hidden="true">
            {t.previewLook}
          </span>
          <Segmented
            label={t.previewLook}
            compact
            options={[
              { value: 'light', label: t.lightLook },
              { value: 'dark', label: t.darkLook },
            ]}
            value={previewDark ? 'dark' : 'light'}
            onChange={(value) => {
              setPreviewDark(value === 'dark');
            }}
          />
        </div>
      </form>

      {error !== null && <Notice tone="danger">{error}</Notice>}

      <div className={styles.studio}>
        <div className={styles.stage}>
          <LauncherPreview look={look} dark={previewDark} corners={shown.corners} large />
          {PARTS.map((part, index) => (
            <button
              key={part}
              type="button"
              className={[styles.spot, SPOTS[part]].join(' ')}
              aria-label={t.partFor({ part: partName(part) })}
              aria-expanded={open === part}
              aria-haspopup="dialog"
              disabled={disabled}
              onClick={(event) => {
                toggle(part, event.currentTarget);
              }}
            >
              {index + 1}
            </button>
          ))}
          {open !== null && (
            <div
              ref={panel}
              className={[styles.partPanel, open === 'rail' && styles.partPanelStart]
                .filter(Boolean)
                .join(' ')}
              role="dialog"
              aria-labelledby={panelTitleId}
              onKeyDown={onPanelKey}
            >
              <div className={styles.partHead}>
                <span className={styles.partNumber} aria-hidden="true">
                  {PARTS.indexOf(open) + 1}
                </span>
                <h3 className={styles.partTitle} id={panelTitleId}>
                  {partName(open)}
                </h3>
                <span className={styles.partNow}>{partValue(open, shown)}</span>
                <button
                  type="button"
                  className={styles.partClose}
                  aria-label={t.close}
                  title={t.close}
                  onClick={closePanel}
                >
                  <Icon name="x" size={16} />
                </button>
              </div>
              {open === 'accent' && (
                <>
                  <div className={styles.swatches} role="group" aria-labelledby={panelTitleId}>
                    {ACCENTS.map((accent) => (
                      <button
                        key={accent.key}
                        type="button"
                        className={styles.accentSwatch}
                        style={{ background: previewDark ? accent.dark : accent.light }}
                        title={t.accents[accent.key]}
                        aria-label={t.accents[accent.key]}
                        aria-pressed={swatchOn === accent}
                        disabled={disabled}
                        onClick={() => {
                          set({ accentLight: accent.light, accentDark: accent.dark });
                        }}
                      />
                    ))}
                    <ColourPicker
                      value={previewDark ? draft.accentDark : draft.accentLight}
                      pressed={swatchOn === undefined}
                      disabled={disabled}
                      onTry={setTrying}
                      onChoose={(colour) => {
                        setTrying(null);
                        const pair = accentPair(colour);
                        set({ accentLight: pair.light, accentDark: pair.dark });
                      }}
                    />
                  </div>
                  {adjusted && <p className={styles.hint}>{t.adjusted}</p>}
                </>
              )}
              {open === 'rail' && choices('rail', RAILS, (rail) => t.rails[rail])}
              {open === 'ground' && choices('ground', GROUNDS, (ground) => t.grounds[ground])}
              {open === 'corners' &&
                choices('corners', CORNERS, (corners) => t.cornerKinds[corners])}
            </div>
          )}
        </div>

        <div className={styles.aside}>
          <section className={styles.box} aria-labelledby={`${formId}-parts`}>
            <h3 className={styles.boxTitle} id={`${formId}-parts`}>
              {t.parts}
            </h3>
            <ul className={styles.partList}>
              {PARTS.map((part, index) => (
                <li key={part}>
                  <button
                    type="button"
                    className={styles.partRow}
                    aria-expanded={open === part}
                    aria-haspopup="dialog"
                    disabled={disabled}
                    onClick={(event) => {
                      toggle(part, event.currentTarget);
                    }}
                  >
                    <span className={styles.partNumber} aria-hidden="true">
                      {index + 1}
                    </span>
                    <span className={styles.partWords}>
                      <span className={styles.partLabel}>{partName(part)}</span>
                      <span className={styles.partValue}>{partValue(part, shown)}</span>
                    </span>
                    <span
                      className={styles.partDot}
                      style={{ background: partSwatch(part) }}
                      aria-hidden="true"
                    />
                  </button>
                </li>
              ))}
            </ul>
            <p className={styles.hint}>{t.spotHint}</p>
          </section>

          {diff.length > 0 && (
            <section className={styles.box} aria-labelledby={`${formId}-changed`}>
              <h3 className={styles.boxTitle} id={`${formId}-changed`}>
                {t.changed}
              </h3>
              <ul className={styles.changeList}>
                {diff.map((change) => (
                  <li key={change.key} className={styles.change}>
                    <span className={styles.changeText}>
                      <span className={styles.changeLabel}>{change.label}</span>
                      <bdi className={styles.changeValue}>{change.value}</bdi>
                    </span>
                    <Button
                      variant="ghost"
                      size="small"
                      disabled={disabled}
                      aria-label={t.revertFor({ part: change.label })}
                      onClick={() => {
                        set(change.revert);
                      }}
                    >
                      {t.revert}
                    </Button>
                  </li>
                ))}
              </ul>
            </section>
          )}

          <section className={styles.box} aria-labelledby={`${formId}-contrast`}>
            <h3 className={styles.boxTitle} id={`${formId}-contrast`}>
              {t.contrastTitle}
            </h3>
            <p className={styles.readable}>
              <span className={styles.readableDot} aria-hidden="true" />
              {t.readable({ ratio: ratio(Math.min(...contrast.map((look) => look.weakest))) })}
            </p>
            <dl className={styles.contrastList}>
              {contrast.map(({ isDark, weakest }) => (
                <div key={String(isDark)} className={styles.contrastRow}>
                  <dt>{isDark ? t.darkLook : t.lightLook}</dt>
                  <dd>{ratio(weakest)}</dd>
                </div>
              ))}
            </dl>
          </section>
        </div>
      </div>

      {sharing && (
        <ShareDialog
          theme={{ ...draft, name: draft.name.trim() }}
          onClose={() => {
            setSharing(false);
          }}
        />
      )}
      {asking && (
        <Dialog
          title={t.unsavedTitle}
          onClose={() => {
            setAsking(false);
          }}
        >
          <p>{t.unsavedText}</p>
          <div className={dialog.actions}>
            <Button
              variant="primary"
              size="small"
              disabled={disabled || !nameValid}
              onClick={() => {
                setAsking(false);
                void save();
              }}
            >
              {t.save}
            </Button>
            <Button size="small" onClick={onLeave}>
              {t.discard}
            </Button>
            <Button
              size="small"
              onClick={() => {
                setAsking(false);
              }}
            >
              {t.stay}
            </Button>
          </div>
        </Dialog>
      )}
    </Screen>
  );
}
