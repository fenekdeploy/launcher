import { useEffect, useState } from 'react';
import { strings } from '../../../lib/strings';
import { glyphOf, type PadAction } from './padInput';
import styles from './PadHints.module.css';
import { usePadMode } from './padMode';
import { KEYS, MOVABLE, PAGES, topModal } from './useGamepadMode';

const t = strings.padMode;

const FACE = new Set(['A', 'B', 'X', 'Y', '✕', '○', '□', '△']);

function Glyph({ text }: { text: string }) {
  return (
    <span className={FACE.has(text) ? styles.face : styles.shoulder} aria-hidden="true">
      {text}
    </span>
  );
}

/** Where the focus is, as far as the pad's buttons care. */
interface Place {
  /** A dialog is open: the shoulders and Menu do not change the screen. */
  modal: boolean;
  /** The dialog turns pictures with the shoulders. */
  pages: boolean;
  /** The focus is on a row that View and up or down move. */
  move: boolean;
  /** The launcher's keyboard is open. */
  keyboard: boolean;
  /** The big screen is shown. */
  big: boolean;
}

function placeNow(): Place {
  const modal = topModal();
  const focused = document.activeElement;
  return {
    modal: modal !== null,
    pages: modal !== null && (modal.matches(PAGES) || modal.querySelector(PAGES) !== null),
    move: focused instanceof HTMLElement && focused.closest(MOVABLE) !== null,
    keyboard: modal?.matches(KEYS) === true,
    big: document.querySelector('[data-big-screen]') !== null,
  };
}

function samePlace(a: Place, b: Place) {
  return (
    a.modal === b.modal &&
    a.pages === b.pages &&
    a.move === b.move &&
    a.keyboard === b.keyboard &&
    a.big === b.big
  );
}

/** The place, again whenever the focus moves while the mode is on. */
function usePlace(on: boolean): Place {
  const [place, setPlace] = useState(placeNow);
  useEffect(() => {
    if (!on) return;
    const update = () => {
      const next = placeNow();
      setPlace((now) => (samePlace(now, next) ? now : next));
    };
    update();
    document.addEventListener('focusin', update);
    document.addEventListener('focusout', update);
    return () => {
      document.removeEventListener('focusin', update);
      document.removeEventListener('focusout', update);
    };
  }, [on]);
  return place;
}

/**
 * The row of what the pad's buttons do, at the foot of the window while the
 * gamepad mode is on: the buttons as this pad prints them, and only those that do
 * something where the focus is.
 */
export function PadHints() {
  const { on, layout } = usePadMode();
  const place = usePlace(on);
  if (!on) return null;
  const glyph = (action: PadAction) => glyphOf(layout, action);
  const shoulders = [glyph('prevSection'), glyph('nextSection')];
  const items: { keys: string[]; label: string }[] = place.keyboard
    ? [
        { keys: [glyph('accept')], label: t.keyType },
        { keys: [glyph('back')], label: t.keyClose },
        { keys: [glyph('more')], label: t.keyErase },
        { keys: [glyph('search')], label: t.keySpace },
        { keys: shoulders, label: t.keyCaret },
        { keys: [glyph('play')], label: t.keyDone },
      ]
    : [
        { keys: [glyph('accept')], label: t.accept },
        { keys: [glyph('back')], label: t.back },
        { keys: [glyph('more')], label: t.more },
        { keys: [glyph('search')], label: t.search },
      ];
  if (!place.keyboard) {
    if (place.move) items.push({ keys: [glyph('view'), '↕'], label: t.move });
    if (!place.modal) items.push({ keys: shoulders, label: t.sections });
    else if (place.pages) items.push({ keys: shoulders, label: t.pages });
    if (!place.modal) items.push({ keys: [glyph('play')], label: t.play });
    if (!place.modal && !place.move)
      items.push({ keys: [glyph('view')], label: place.big ? t.usualView : t.bigScreen });
  }
  return (
    <div className={styles.hints} role="note" aria-label={t.label}>
      {items.map((item) => (
        <span key={item.label} className={styles.item}>
          {item.keys.map((text) => (
            <Glyph key={text} text={text} />
          ))}
          <span>{item.label}</span>
        </span>
      ))}
    </div>
  );
}
