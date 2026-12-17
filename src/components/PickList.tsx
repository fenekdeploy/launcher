import {
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';
import { usePhoneBack } from '../app/useBackCloses';
import { onPhone } from '../lib/phone';
import { Icon } from './Icon';
import forms from './forms.module.css';
import styles from './PickList.module.css';

/** One choice of a pick list: what it shows, icons included, and its words. */
export interface PickOption {
  value: string;
  /** What the list and the button show. Icons in it are hidden from assistive
   * technology: `text` says what they mean. */
  label: ReactNode;
  /** The choice in words: its name for assistive technology and the button's tooltip. */
  text: string;
  /** What the closed button shows in place of `label`, where it has less room. */
  face?: ReactNode;
}

interface PickListProps {
  /** The element whose text names the list (a label). */
  labelledBy: string;
  value: string;
  options: readonly PickOption[];
  disabled?: boolean;
  onChange: (value: string) => void;
  className?: string | undefined;
}

/** Where the open list stands: fixed to the window, under or over its button. */
interface Place {
  top: number;
  start: number;
  minWidth: number;
}

/** The most the list is tall before it scrolls, in pixels (16rem). */
const LIST_MAX = 256;

/** The least the list is wide, in pixels (10rem). */
const LIST_MIN = 160;

/**
 * A list to choose one of, like a select, whose choices can show icons (the WAI-ARIA
 * select-only combobox): the focus stays on the button, the arrows, Home and End move
 * through the choices, Enter or Space takes one, Escape or a click elsewhere closes it.
 * The list opens over the page, under the button or over it where there is no room.
 */
export function PickList({
  labelledBy,
  value,
  options,
  disabled = false,
  onChange,
  className,
}: PickListProps) {
  const id = useId();
  const listId = `${id}-list`;
  const optionId = (index: number) => `${id}-option-${String(index)}`;
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [place, setPlace] = useState<Place | null>(null);
  const chosen = Math.max(
    0,
    options.findIndex((option) => option.value === value),
  );
  const current = options[chosen];

  const show = (at: number) => {
    if (disabled || options.length === 0) return;
    setActive(Math.min(Math.max(at, 0), options.length - 1));
    setOpen(true);
  };
  const close = useCallback(() => {
    setOpen(false);
    setPlace(null);
  }, []);
  usePhoneBack(open, close, 'popup');
  const take = (index: number) => {
    const option = options[index];
    close();
    if (option !== undefined && option.value !== value) onChange(option.value);
  };

  // Placed once drawn, when its height is known: under the button, or over it when
  // the window has no room below (the launch bar's list opens upward).
  useLayoutEffect(() => {
    if (!open || button.current === null) return;
    const rect = button.current.getBoundingClientRect();
    const height = Math.min(list.current?.offsetHeight ?? LIST_MAX, LIST_MAX);
    const below = window.innerHeight - rect.bottom;
    // A phone keeps its tab bar at the foot: a list low on the screen opens upward.
    const down = onPhone() ? below >= height + 8 && below >= rect.top : below >= height + 8;
    const top = down || below >= rect.top ? rect.bottom + 4 : rect.top - height - 4;
    const rtl = getComputedStyle(button.current).direction === 'rtl';
    // As wide as its button, and never narrower than a name needs (a head-only button on
    // a phone); kept inside the window.
    const minWidth = Math.max(rect.width, LIST_MIN);
    const width = Math.max(minWidth, list.current?.offsetWidth ?? 0);
    const start = rtl ? window.innerWidth - rect.right : rect.left;
    setPlace({
      top: Math.max(4, top),
      start: Math.max(4, Math.min(start, window.innerWidth - width - 4)),
      minWidth,
    });
  }, [open]);

  // A press elsewhere, a scroll of the page or a resize closes it.
  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (button.current?.contains(target) || list.current?.contains(target)) return;
      close();
    };
    const scrolled = (event: Event) => {
      if (event.target instanceof Node && list.current?.contains(event.target)) return;
      close();
    };
    document.addEventListener('pointerdown', outside);
    window.addEventListener('scroll', scrolled, true);
    window.addEventListener('resize', close);
    return () => {
      document.removeEventListener('pointerdown', outside);
      window.removeEventListener('scroll', scrolled, true);
      window.removeEventListener('resize', close);
    };
  }, [open, close]);

  // The active choice stays in sight as the arrows move through a long list.
  useEffect(() => {
    if (!open) return;
    const row = document.getElementById(optionId(active));
    if (row !== null && typeof row.scrollIntoView === 'function') {
      row.scrollIntoView({ block: 'nearest' });
    }
  });

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const last = options.length - 1;
    if (!open) {
      if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(event.key)) {
        event.preventDefault();
        show(chosen);
      } else if (event.key === 'Home' || event.key === 'End') {
        event.preventDefault();
        show(event.key === 'Home' ? 0 : last);
      }
      return;
    }
    switch (event.key) {
      case 'ArrowDown':
        event.preventDefault();
        setActive((now) => Math.min(now + 1, last));
        break;
      case 'ArrowUp':
        event.preventDefault();
        if (event.altKey) take(active);
        else setActive((now) => Math.max(now - 1, 0));
        break;
      case 'Home':
      case 'PageUp':
        event.preventDefault();
        setActive(0);
        break;
      case 'End':
      case 'PageDown':
        event.preventDefault();
        setActive(last);
        break;
      case 'Enter':
      case ' ':
        event.preventDefault();
        take(active);
        break;
      case 'Escape':
        event.preventDefault();
        event.stopPropagation();
        close();
        break;
      case 'Tab':
        close();
        break;
    }
  };

  return (
    <>
      <button
        ref={button}
        type="button"
        role="combobox"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-labelledby={labelledBy}
        aria-activedescendant={open ? optionId(active) : undefined}
        disabled={disabled}
        title={current?.text}
        className={[forms.select, styles.button, className].filter(Boolean).join(' ')}
        onClick={() => {
          if (open) close();
          else show(chosen);
        }}
        onKeyDown={onKeyDown}
      >
        <span className={styles.value}>{current?.face ?? current?.label}</span>
        <Icon name="down" size={16} turns className={styles.arrow} />
      </button>
      {open &&
        createPortal(
          <ul
            ref={list}
            id={listId}
            role="listbox"
            aria-labelledby={labelledBy}
            className={styles.list}
            style={{
              insetBlockStart: place?.top ?? 0,
              insetInlineStart: place?.start ?? 0,
              minInlineSize: place?.minWidth,
              visibility: place === null ? 'hidden' : undefined,
            }}
          >
            {options.map((option, index) => (
              <li
                key={option.value}
                id={optionId(index)}
                role="option"
                aria-selected={index === chosen}
                aria-label={option.text}
                data-active={index === active || undefined}
                className={styles.option}
                onPointerMove={() => {
                  if (index !== active) setActive(index);
                }}
                onPointerDown={(event) => {
                  // The focus stays on the button.
                  event.preventDefault();
                }}
                onClick={() => {
                  take(index);
                  button.current?.focus();
                }}
              >
                {option.label}
                {index === chosen && <Icon name="check" size={16} className={styles.tick} />}
              </li>
            ))}
          </ul>,
          document.body,
        )}
    </>
  );
}
