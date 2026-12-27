import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
} from 'react';
import { createPortal } from 'react-dom';
import { Icon } from '../../../components/Icon';
import { ipc } from '../../../lib/ipc';
import { language, strings } from '../../../lib/strings';
import { erased, layoutsFor, shifted, SIGNS, typed } from './layouts';
import styles from './PadKeyboard.module.css';

const t = strings.padKeyboard;

type Field = HTMLInputElement | HTMLTextAreaElement;

/** What the pad's buttons other than A and B do on the keyboard (`pad-key` events). */
export type KeyboardAction = 'erase' | 'space' | 'done' | 'caretBack' | 'caretOn';

/** The field's caret, or null where the field has none (an email or number field). */
function selection(field: Field): [number | null, number | null] {
  try {
    return [field.selectionStart, field.selectionEnd];
  } catch {
    return [null, null];
  }
}

function setCaret(field: Field, at: number) {
  try {
    field.setSelectionRange(at, at);
  } catch {
    // Email and number fields have no caret to set.
  }
}

/** Puts `value` in the field so React hears it, as typing would. */
function write(field: Field, value: string) {
  const proto =
    field instanceof HTMLTextAreaElement
      ? HTMLTextAreaElement.prototype
      : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(field, value);
  field.dispatchEvent(new Event('input', { bubbles: true }));
}

function show(element: HTMLElement) {
  element.focus({ preventScroll: true, focusVisible: true });
  element.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}

/**
 * The launcher's own keyboard for a gamepad (stage 7). A on a text field asks for
 * it (`pad-keyboard`); it types into that field where its caret is, as keys would, so
 * the field's own checks and limits hold. B closes it; X erases, Y types a space, LB and
 * RB move the caret, Menu is Enter.
 */
export function PadKeyboard() {
  const [field, setField] = useState<Field | null>(null);
  const [shift, setShift] = useState(false);
  const [signs, setSigns] = useState(false);
  const [which, setWhich] = useState(0);
  // Where the caret is drawn: `caret` as of the last change.
  const [shownCaret, setShownCaret] = useState(0);
  const caret = useRef(0);
  const panel = useRef<HTMLDivElement>(null);
  const layouts = layoutsFor(language());
  const layout = layouts[which % layouts.length] ?? layouts[0];

  // A text field asks for the keyboard.
  useEffect(() => {
    const open = (event: Event) => {
      const target = event.target;
      if (!(target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)) return;
      if (target.readOnly || target.disabled) return;
      caret.current = selection(target)[1] ?? target.value.length;
      setShownCaret(caret.current);
      setSigns(target instanceof HTMLInputElement && ['number', 'tel'].includes(target.type));
      setShift(false);
      setField(target);
      // Counted without the field or what is typed: `deck:pad_keyboard`.
      void ipc.statsPadPart('pad_keyboard').catch(() => undefined);
    };
    document.addEventListener('pad-keyboard', open);
    return () => {
      document.removeEventListener('pad-keyboard', open);
    };
  }, []);

  // The first key takes the focus; a field that went away takes the keyboard with it.
  useEffect(() => {
    if (field === null) return;
    const first = panel.current?.querySelector<HTMLElement>('[data-key]');
    if (first) show(first);
    const gone = window.setInterval(() => {
      if (!field.isConnected) setField(null);
    }, 500);
    return () => {
      window.clearInterval(gone);
    };
  }, [field]);

  if (field === null || layout === undefined) return null;
  const target: Field = field;

  const close = (refocus = true) => {
    setField(null);
    if (refocus && target.isConnected) show(target);
  };
  const edit = (next: { value: string; caret: number }) => {
    write(target, next.value);
    caret.current = Math.min(next.caret, target.value.length);
    setCaret(target, caret.current);
    setShownCaret(caret.current);
  };
  const type = (text: string) => {
    const [, end] = selection(target);
    const at = end === null ? null : caret.current;
    edit(typed(target.value, at, at, text, target.maxLength));
    setShift(false);
  };
  const erase = () => {
    const [, end] = selection(target);
    const at = end === null ? null : caret.current;
    edit(erased(target.value, at, at));
  };
  const move = (by: number) => {
    caret.current = Math.min(Math.max(0, caret.current + by), target.value.length);
    setCaret(target, caret.current);
    setShownCaret(caret.current);
  };
  const done = () => {
    if (target instanceof HTMLTextAreaElement) {
      type('\n');
      return;
    }
    close();
    const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    target.dispatchEvent(enter);
    // As Enter in a field does: its form is sent, with its own checks.
    if (!enter.defaultPrevented && target.form !== null) target.form.requestSubmit();
  };
  const act = (action: KeyboardAction) => {
    if (action === 'erase') erase();
    else if (action === 'space') type(' ');
    else if (action === 'done') done();
    else move(action === 'caretBack' ? -1 : 1);
  };

  const rows = signs ? SIGNS : layout.rows;
  const secret = target instanceof HTMLInputElement && target.type === 'password';
  const value = target.value;
  const at = Math.min(shownCaret, value.length);
  const text = (part: string) => (secret ? '•'.repeat(Array.from(part).length) : part);
  const name = target.getAttribute('aria-label') ?? target.labels?.[0]?.textContent.trim() ?? '';
  const nextLayout = layouts[(which + 1) % layouts.length];

  return createPortal(
    <div
      ref={panel}
      className={styles.panel}
      role="dialog"
      aria-modal="true"
      aria-label={t.label}
      data-pad-keys
      data-over-dialogs
      onKeyDown={(event: ReactKeyboardEvent) => {
        if (event.key !== 'Escape') return;
        event.preventDefault();
        event.stopPropagation();
        close();
      }}
    >
      <div className={styles.line}>
        <span className={styles.name} dir="auto">
          {name !== '' ? name : target.placeholder}
        </span>
        <output className={styles.value} dir="auto" aria-live="polite">
          {text(value.slice(0, at))}
          <span className={styles.caret} aria-hidden="true" />
          {text(value.slice(at))}
        </output>
      </div>
      <div className={styles.keys} dir="ltr">
        {rows.map((row, index) => (
          <div key={index} className={styles.row}>
            {row.map((key) => {
              const shown = shifted(key, shift);
              return (
                <button
                  key={key}
                  type="button"
                  className={styles.key}
                  data-key
                  onClick={() => {
                    type(shown);
                  }}
                >
                  {shown}
                </button>
              );
            })}
          </div>
        ))}
        <div className={styles.row}>
          <button
            type="button"
            className={[styles.key, styles.wide].join(' ')}
            aria-pressed={shift}
            aria-label={t.shift}
            title={t.shift}
            disabled={signs}
            onClick={() => {
              setShift((now) => !now);
            }}
          >
            <Icon name="up" size={18} />
          </button>
          <button
            type="button"
            className={[styles.key, styles.wide].join(' ')}
            aria-pressed={signs}
            onClick={() => {
              setSigns((now) => !now);
            }}
          >
            {signs ? t.letters : t.signs}
          </button>
          {layouts.length > 1 && nextLayout !== undefined && (
            <button
              type="button"
              className={styles.key}
              aria-label={t.language({ mark: nextLayout.mark })}
              title={t.language({ mark: nextLayout.mark })}
              onClick={() => {
                setWhich((now) => now + 1);
                setSigns(false);
              }}
            >
              {nextLayout.mark}
            </button>
          )}
          <button
            type="button"
            className={[styles.key, styles.space].join(' ')}
            onClick={() => {
              type(' ');
            }}
          >
            {t.space}
          </button>
          <button
            type="button"
            className={[styles.key, styles.wide].join(' ')}
            aria-label={t.erase}
            title={t.erase}
            onClick={erase}
          >
            <Icon name="back" size={18} />
          </button>
          <button
            type="button"
            className={[styles.key, styles.wide, styles.done].join(' ')}
            onClick={done}
          >
            {t.done}
          </button>
        </div>
      </div>
      <PadKeys onAction={act} panel={panel} />
    </div>,
    document.body,
  );
}

/** Hears the pad's other buttons: the gamepad mode sends them to the open keyboard as
 * `pad-key` events. */
function PadKeys({
  onAction,
  panel,
}: {
  onAction: (action: KeyboardAction) => void;
  panel: RefObject<HTMLDivElement | null>;
}) {
  const latest = useRef(onAction);
  useEffect(() => {
    latest.current = onAction;
  });
  useEffect(() => {
    const element = panel.current;
    if (element === null) return;
    const listener = (event: Event) => {
      const action = (event as CustomEvent<KeyboardAction>).detail;
      latest.current(action);
    };
    element.addEventListener('pad-key', listener);
    return () => {
      element.removeEventListener('pad-key', listener);
    };
  }, [panel]);
  return null;
}
