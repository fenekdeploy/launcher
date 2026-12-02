import { type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { usePhoneBack } from '../app/useBackCloses';
import { Icon } from './Icon';
import { strings } from '../lib/strings';
import styles from './HelpTip.module.css';

interface HelpTipProps {
  /** What the explanation is about, such as the field's label: the button is named
   * "Explanation: <label>", apart from the control it explains. Without it, "Explanation". */
  label?: string | undefined;
  /** One or two sentences: what happens, or what a word means. */
  children: ReactNode;
  /**
   * A control of its own in place of the "?": a button that cannot act now says why
   * on hover, focus or a press.
   * It gets these props; it stays focusable, so it is `aria-disabled`, not `disabled`.
   */
  trigger?: ((props: TipTriggerProps) => ReactNode) | undefined;
}

/** What a `trigger` control takes from its tip. */
export interface TipTriggerProps {
  'aria-describedby': string | undefined;
  onClick: () => void;
  onFocus: () => void;
  onBlur: () => void;
}

/**
 * A "?" beside a heading, a line or a button: the explanation opens on
 * a press or on hover and focus, and closes on Escape, a press elsewhere or when the
 * pointer and focus leave. The screen shows the action; the words wait here.
 */
export function HelpTip({ label, children, trigger }: HelpTipProps) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [pinned, setPinned] = useState(false);
  const root = useRef<HTMLSpanElement>(null);
  const bubble = useRef<HTMLSpanElement>(null);
  const [place, setPlace] = useState<{ top: number; left: number } | null>(null);
  usePhoneBack(
    open,
    () => {
      setOpen(false);
      setPinned(false);
    },
    'popup',
  );

  // The bubble lies over the whole window, under the "?" (above it when there is no room
  // below), and never past the window's edges: a "?" near a side or inside a box that
  // cuts what spills out still shows all of its words.
  useLayoutEffect(() => {
    if (!open) return;
    const button = root.current;
    const shown = bubble.current;
    if (button === null || shown === null) return;
    const at = button.getBoundingClientRect();
    const { width, height } = shown.getBoundingClientRect();
    const room = window.innerWidth;
    const gap = 4;
    const edge = 8;
    const left = Math.min(Math.max(at.left + at.width / 2 - width / 2, edge), room - width - edge);
    const below = at.bottom + gap;
    const top =
      below + height > window.innerHeight - edge && at.top - gap - height >= edge
        ? at.top - gap - height
        : below;
    setPlace({ top, left: Math.max(left, edge) });
  }, [open, children]);

  useEffect(() => {
    if (!open) return;
    const away = (event: PointerEvent) => {
      const target = event.target as Node;
      if (root.current?.contains(target) !== true && bubble.current?.contains(target) !== true) {
        setOpen(false);
        setPinned(false);
      }
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        // The tip takes this Escape: the dialog it sits in stays open.
        event.preventDefault();
        setOpen(false);
        setPinned(false);
      }
    };
    // A scroll or a resize moves the "?" away from its words: they close.
    const moved = (event: Event) => {
      if (event.target instanceof Node && bubble.current?.contains(event.target)) return;
      setOpen(false);
      setPinned(false);
    };
    document.addEventListener('pointerdown', away);
    document.addEventListener('keydown', escape);
    window.addEventListener('scroll', moved, true);
    window.addEventListener('resize', moved);
    return () => {
      document.removeEventListener('pointerdown', away);
      document.removeEventListener('keydown', escape);
      window.removeEventListener('scroll', moved, true);
      window.removeEventListener('resize', moved);
    };
  }, [open]);
  const triggerProps: TipTriggerProps = {
    'aria-describedby': open ? id : undefined,
    onClick: () => {
      setPinned(!pinned || !open);
      setOpen(!pinned || !open);
    },
    onFocus: () => {
      setOpen(true);
    },
    onBlur: () => {
      if (!pinned) setOpen(false);
    },
  };
  return (
    <span
      ref={root}
      className={styles.tip}
      onPointerEnter={() => {
        setOpen(true);
      }}
      onPointerLeave={() => {
        if (!pinned) setOpen(false);
      }}
    >
      {trigger === undefined ? (
        <button
          type="button"
          className={styles.button}
          aria-label={label === undefined ? strings.helpTip : strings.helpTipFor({ name: label })}
          aria-expanded={open}
          {...triggerProps}
        >
          <Icon name="help" size={16} />
        </button>
      ) : (
        trigger(triggerProps)
      )}
      {open &&
        createPortal(
          <span
            ref={bubble}
            id={id}
            role="tooltip"
            className={styles.bubble}
            style={{
              top: place?.top ?? 0,
              left: place?.left ?? 0,
              visibility: place === null ? 'hidden' : undefined,
            }}
          >
            {children}
          </span>,
          document.body,
        )}
    </span>
  );
}
