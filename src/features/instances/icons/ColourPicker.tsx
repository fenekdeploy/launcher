import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { numberLocale, strings } from '../../../lib/strings';
import styles from './InstanceIconForm.module.css';

import { COLOURS, COLUMNS, hexHsl, hslHex, readHex } from './colours';

const t = strings.installIcons;

const SLIDERS: readonly {
  key: 'hue' | 'saturation' | 'lightness';
  max: number;
  text: (value: number) => string;
}[] = [
  { key: 'hue', max: 359, text: (value) => `${value.toLocaleString(numberLocale())}°` },
  {
    key: 'saturation',
    max: 100,
    text: (value) => (value / 100).toLocaleString(numberLocale(), { style: 'percent' }),
  },
  {
    key: 'lightness',
    max: 100,
    text: (value) => (value / 100).toLocaleString(numberLocale(), { style: 'percent' }),
  },
];

/** Arrow keys move through the colours. */
const STEPS: Record<string, number | undefined> = {
  ArrowRight: 1,
  ArrowLeft: -1,
  ArrowDown: COLUMNS,
  ArrowUp: -COLUMNS,
};

/** Where the fine sliders start when no colour is set. */
const START: Hsl = [215, 50, 50];

/** Hue in degrees, saturation and lightness in percent, as the sliders hold them. */
type Hsl = [number, number, number];

function hslOf(colour: string | null): Hsl {
  if (colour === null) return START;
  const [h, s, l] = hexHsl(colour);
  return [Math.round(h) % 360, Math.round(s * 100), Math.round(l * 100)];
}

interface ColourPickerProps {
  /** The colour shown now, `#rrggbb`, or null for the theme's. */
  value: string | null;
  /** The saved colour is one of none of the six offered first. */
  pressed: boolean;
  disabled?: boolean;
  /** A colour tried on: shown in the preview, not saved. Null puts it back. */
  onTry: (colour: string | null) => void;
  onChoose: (colour: string) => void;
}

/**
 * Any colour for a ground: a palette button that opens the launcher's own
 * panel of colours in rows from pale to deep, sliders for hue, saturation and
 * lightness that reach every colour, and a field for a colour's code. A colour
 * pointed at, focused or slid to is tried on; a press on a colour, Enter or Done
 * saves it. Escape or a press outside closes it and puts the preview back.
 *
 * The panel opens under the nearest positioned box around the picker, from its start:
 * the row holding the picker is `position: relative`.
 */
export function ColourPicker({
  value,
  pressed,
  disabled = false,
  onTry,
  onChoose,
}: ColourPickerProps) {
  const panelId = useId();
  const codeId = useId();
  const [open, setOpen] = useState(false);
  const [code, setCode] = useState(value ?? '');
  const [hsl, setHsl] = useState<Hsl>(() => hslOf(value));
  const wrap = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const typed = readHex(code);
  const known = value !== null && COLOURS.includes(value);

  const close = (focusBack: boolean) => {
    setOpen(false);
    onTry(null);
    if (focusBack) button.current?.focus();
  };
  const choose = (colour: string) => {
    setOpen(false);
    onChoose(colour);
    button.current?.focus();
  };

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (!(event.target instanceof Node) || wrap.current?.contains(event.target) !== true) {
        setOpen(false);
        onTry(null);
      }
    };
    document.addEventListener('pointerdown', outside, true);
    return () => {
      document.removeEventListener('pointerdown', outside, true);
    };
  }, [open, onTry]);

  return (
    <div
      ref={wrap}
      className={styles.picker}
      onKeyDown={(event) => {
        if (event.key === 'Escape' && open) {
          event.preventDefault();
          event.stopPropagation();
          close(true);
        }
      }}
    >
      <button
        ref={button}
        type="button"
        className={styles.paletteButton}
        title={t.anyColour}
        aria-label={t.anyColour}
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        aria-pressed={pressed}
        disabled={disabled}
        onClick={() => {
          if (open) {
            close(false);
          } else {
            setCode(value ?? '');
            setHsl(hslOf(value));
            setOpen(true);
          }
        }}
      >
        <Icon name="palette" size={18} />
      </button>
      {open && (
        <div id={panelId} role="dialog" aria-label={t.anyColour} className={styles.panel}>
          <div
            className={styles.colours}
            style={{ gridTemplateColumns: `repeat(${String(COLUMNS)}, 1.25rem)` }}
            onPointerLeave={() => {
              onTry(typed);
            }}
            onKeyDown={(event) => {
              const step = STEPS[event.key];
              if (step === undefined) return;
              const cells = Array.from(
                event.currentTarget.querySelectorAll<HTMLButtonElement>('button'),
              );
              const at = cells.findIndex((cell) => cell === document.activeElement);
              if (at < 0) return;
              event.preventDefault();
              // Right to left, the arrows follow what is seen.
              const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
              const by = Math.abs(step) === 1 && rtl ? -step : step;
              cells[Math.min(cells.length - 1, Math.max(0, at + by))]?.focus();
            }}
          >
            {COLOURS.map((colour) => (
              <button
                key={colour}
                type="button"
                className={styles.colourCell}
                style={{ background: colour }}
                aria-label={colour}
                aria-pressed={value === colour}
                // The saved colour takes focus when the panel opens, else the code.
                autoFocus={value === colour}
                onPointerEnter={() => {
                  onTry(colour);
                }}
                onFocus={() => {
                  onTry(colour);
                }}
                onClick={() => {
                  choose(colour);
                }}
              />
            ))}
          </div>
          <div className={styles.fine} role="group" aria-label={t.fineColour}>
            {SLIDERS.map((slider, at) => {
              const now = hsl[at] ?? 0;
              return (
                <label key={slider.key} className={styles.slider}>
                  <span className={styles.sliderLabel}>{t[slider.key]}</span>
                  <input
                    type="range"
                    className={styles.range}
                    min={0}
                    max={slider.max}
                    step={1}
                    value={now}
                    style={{ accentColor: typed ?? undefined }}
                    aria-valuetext={slider.text(now)}
                    onChange={(event) => {
                      const next: Hsl = [...hsl];
                      next[at] = Number(event.currentTarget.value);
                      const colour = hslHex(next[0], next[1] / 100, next[2] / 100);
                      setHsl(next);
                      setCode(colour);
                      onTry(colour);
                    }}
                  />
                  <span className={styles.sliderValue} aria-hidden="true">
                    {slider.text(now)}
                  </span>
                </label>
              );
            })}
          </div>
          {/* No form: the picker stands inside the theme editor's own. */}
          <div className={styles.code}>
            <span
              className={styles.codeSwatch}
              style={{ background: typed ?? 'transparent' }}
              aria-hidden="true"
            />
            <label htmlFor={codeId} className={styles.codeLabel}>
              {t.colourCode}
            </label>
            <input
              id={codeId}
              className={styles.codeInput}
              value={code}
              maxLength={7}
              placeholder="#rrggbb"
              dir="ltr"
              spellCheck={false}
              autoComplete="off"
              aria-invalid={code !== '' && typed === null ? true : undefined}
              autoFocus={!known}
              onKeyDown={(event) => {
                if (event.key !== 'Enter') return;
                // Enter saves the colour, never the form around the picker.
                event.preventDefault();
                if (typed !== null) choose(typed);
              }}
              onChange={(event) => {
                const next = event.currentTarget.value.slice(0, 7);
                const colour = readHex(next);
                setCode(next);
                if (colour !== null) setHsl(hslOf(colour));
                onTry(colour);
              }}
            />
            <Button
              variant="primary"
              disabled={typed === null}
              onClick={() => {
                if (typed !== null) choose(typed);
              }}
            >
              {t.colourDone}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
