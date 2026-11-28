// The editor's colour: a square of saturation and value, a strip of hue, the HEX
// and the opacity. Our own small picker, so it looks the same in every webview.
import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from 'react';
import forms from '../../../components/forms.module.css';
import type { Messages } from '../../../lib/strings';
import { type Hsv, hsvOf, rgbOf } from './color';
import { type Rgba, hexOf, parseHex } from './picture';
import styles from './Editor.module.css';

type Texts = Messages['accounts']['skins']['editor'];

const SQUARE_W = 192;
const SQUARE_H = 128;
const STRIP_H = 14;

interface Props {
  texts: Pick<Texts, 'shade' | 'hue' | 'hex'> & { opacity?: string };
  color: Rgba;
  onChange: (color: Rgba) => void;
  /** Colours without see-through ("Create"'s parts): no opacity, always solid. */
  opaque?: boolean;
}

function same(a: Rgba, b: Rgba): boolean {
  return a.r === b.r && a.g === b.g && a.b === b.b && a.a === b.a;
}

export function ColorPicker({ texts: t, color, onChange, opaque = false }: Props) {
  // The hue is kept here: a grey or black has none of its own, and moving the square
  // through one must not throw the strip back to red.
  const [hsv, setHsv] = useState<Hsv>(() => hsvOf(color));
  const [hex, setHex] = useState(() => hexOf({ ...color, a: 255 }));
  const square = useRef<HTMLCanvasElement>(null);
  const strip = useRef<HTMLCanvasElement>(null);
  const sent = useRef<Rgba>(color);

  // A colour from outside (a swatch, the picker tool) moves the controls.
  useEffect(() => {
    if (same(color, sent.current)) return;
    sent.current = color;
    const next = hsvOf(color);
    setHsv((h) => (next.s === 0 || next.v === 0 ? { ...next, h: h.h } : next));
    setHex(hexOf({ ...color, a: 255 }));
  }, [color]);

  useEffect(() => {
    const canvas = square.current;
    const c = canvas?.getContext('2d');
    if (canvas == null || c == null) return;
    const image = c.createImageData(SQUARE_W, SQUARE_H);
    for (let y = 0; y < SQUARE_H; y++) {
      for (let x = 0; x < SQUARE_W; x++) {
        const p = rgbOf({ h: hsv.h, s: x / (SQUARE_W - 1), v: 1 - y / (SQUARE_H - 1) });
        const i = (y * SQUARE_W + x) * 4;
        image.data[i] = p.r;
        image.data[i + 1] = p.g;
        image.data[i + 2] = p.b;
        image.data[i + 3] = 255;
      }
    }
    c.putImageData(image, 0, 0);
  }, [hsv.h]);

  useEffect(() => {
    const canvas = strip.current;
    const c = canvas?.getContext('2d');
    if (canvas == null || c == null) return;
    const image = c.createImageData(SQUARE_W, 1);
    for (let x = 0; x < SQUARE_W; x++) {
      const p = rgbOf({ h: (x / (SQUARE_W - 1)) * 360, s: 1, v: 1 });
      image.data.set([p.r, p.g, p.b, 255], x * 4);
    }
    for (let y = 0; y < STRIP_H; y++) c.putImageData(image, 0, y);
  }, []);

  const send = (next: Hsv, a = opaque ? 255 : color.a) => {
    setHsv(next);
    const rgb = rgbOf(next, a);
    setHex(hexOf({ ...rgb, a: 255 }));
    sent.current = rgb;
    onChange(rgb);
  };

  const fromSquare = (e: PointerEvent<HTMLCanvasElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const s = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
    const v = 1 - Math.min(1, Math.max(0, (e.clientY - r.top) / r.height));
    send({ h: hsv.h, s, v });
  };
  const fromStrip = (e: PointerEvent<HTMLCanvasElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const h = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * 360;
    send({ ...hsv, h: Math.min(359.9, h) });
  };

  // The arrow keys move the square and the strip too, a step at a time.
  const squareKey = (e: KeyboardEvent<HTMLCanvasElement>) => {
    const d = e.shiftKey ? 0.1 : 0.02;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [-d, 0],
      ArrowRight: [d, 0],
      ArrowUp: [0, d],
      ArrowDown: [0, -d],
    };
    const m = moves[e.key];
    if (m === undefined) return;
    const rtl = getComputedStyle(e.currentTarget).direction === 'rtl';
    const ds = rtl ? -m[0] : m[0];
    const saturation = Math.min(1, Math.max(0, hsv.s + ds));
    const value = Math.min(1, Math.max(0, hsv.v + m[1]));
    // At the square's edge the key passes on, so a gamepad's focus can leave it.
    if (saturation === hsv.s && value === hsv.v) return;
    e.preventDefault();
    send({ h: hsv.h, s: saturation, v: value });
  };
  const stripKey = (e: KeyboardEvent<HTMLCanvasElement>) => {
    const d = e.shiftKey ? 30 : 5;
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    const sign = e.key === 'ArrowRight' ? 1 : -1;
    const h = Math.min(359.9, Math.max(0, hsv.h + sign * d));
    // At the strip's end the key passes on, as at the square's edge.
    if (h === hsv.h) return;
    e.preventDefault();
    send({ ...hsv, h });
  };

  const down = (
    e: PointerEvent<HTMLCanvasElement>,
    handler: (e: PointerEvent<HTMLCanvasElement>) => void,
  ) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    handler(e);
  };
  const move = (
    e: PointerEvent<HTMLCanvasElement>,
    handler: (e: PointerEvent<HTMLCanvasElement>) => void,
  ) => {
    if ((e.buttons & 1) === 1) handler(e);
  };

  return (
    <div className={styles.picker}>
      {/* The square and strip run left to right in every language, as colour does. */}
      <div className={styles.pickerArea} dir="ltr">
        <canvas
          ref={square}
          width={SQUARE_W}
          height={SQUARE_H}
          className={styles.pickerSquare}
          role="slider"
          tabIndex={0}
          aria-label={t.shade}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(hsv.v * 100)}
          aria-valuetext={`${String(Math.round(hsv.s * 100))}%, ${String(Math.round(hsv.v * 100))}%`}
          onKeyDown={squareKey}
          onPointerDown={(e) => {
            down(e, fromSquare);
          }}
          onPointerMove={(e) => {
            move(e, fromSquare);
          }}
        />
        <span
          className={styles.pickerMark}
          style={{
            insetInlineStart: `${String(hsv.s * 100)}%`,
            insetBlockStart: `${String((1 - hsv.v) * 100)}%`,
          }}
          aria-hidden="true"
        />
      </div>
      <div className={styles.pickerArea} dir="ltr">
        <canvas
          ref={strip}
          width={SQUARE_W}
          height={STRIP_H}
          className={styles.pickerStrip}
          role="slider"
          tabIndex={0}
          aria-label={t.hue}
          aria-valuemin={0}
          aria-valuemax={360}
          aria-valuenow={Math.round(hsv.h)}
          onKeyDown={stripKey}
          onPointerDown={(e) => {
            down(e, fromStrip);
          }}
          onPointerMove={(e) => {
            move(e, fromStrip);
          }}
        />
        <span
          className={styles.pickerMark}
          style={{ insetInlineStart: `${String((hsv.h / 360) * 100)}%`, insetBlockStart: '50%' }}
          aria-hidden="true"
        />
      </div>
      <div className={styles.row}>
        <span
          className={styles.pickerNow}
          style={{
            background: hexOf({ ...color, a: 255 }),
            opacity: Math.max(0.15, color.a / 255),
          }}
          aria-hidden="true"
        />
        <label className={styles.row}>
          <span>{t.hex}</span>
          <input
            className={[forms.input, styles.hexInput].join(' ')}
            value={hex}
            maxLength={9}
            spellCheck={false}
            autoComplete="off"
            dir="ltr"
            onChange={(e) => {
              const value = e.target.value.trim().slice(0, 9);
              setHex(value);
              const parsed = parseHex(value.startsWith('#') ? value : `#${value}`);
              if (parsed === null) return;
              const next = hsvOf(parsed);
              const a = opaque ? 255 : value.replace('#', '').length === 8 ? parsed.a : color.a;
              setHsv((h) => (next.s === 0 || next.v === 0 ? { ...next, h: h.h } : next));
              const rgb = { ...parsed, a };
              sent.current = rgb;
              onChange(rgb);
            }}
            onBlur={() => {
              setHex(hexOf({ ...color, a: 255 }));
            }}
          />
        </label>
      </div>
      {!opaque && (
        <label className={styles.row}>
          <span>{t.opacity}</span>
          <input
            type="range"
            min={0}
            max={255}
            value={color.a}
            onChange={(e) => {
              send(hsv, Math.min(255, Math.max(0, Math.round(Number(e.target.value)))));
            }}
          />
          <span className={styles.num}>{Math.round((color.a / 255) * 100)}%</span>
        </label>
      )}
    </div>
  );
}
