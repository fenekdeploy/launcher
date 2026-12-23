import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import { Icon } from '../components/Icon';
import styles from './App.module.css';
import { usePhoneBack } from './useBackCloses';

/** One entry of a menu: an item to choose, or a separator between groups. */
export type MenuItem =
  | {
      kind: 'item';
      key: string;
      label: string;
      /** A quiet line under the label: what choosing it does. */
      hint?: string;
      /** It removes or ends something: drawn in the danger color. */
      danger?: boolean;
      current?: boolean;
      /** A switch rather than an action: whether it is on. */
      checked?: boolean;
      /** Unread count badge drawn at the inline end of the item (e.g. review replies). */
      badge?: number;
      onSelect: () => void;
    }
  | { kind: 'separator'; key: string };

interface MoreMenuProps {
  /** The button's text, e.g. "More" or "More: Screenshots". */
  label: string;
  /** The current screen is one of the menu's. */
  current: boolean;
  entries: readonly MenuItem[];
  /** The button's name for assistive technology, when its text alone does not say it. */
  ariaLabel?: string;
  /** The button's look, in place of a tab of the main menu. */
  buttonClassName?: string | undefined;
  /** The ▾ after the text. */
  caret?: boolean;
  /** Something new waits in the menu (an answer to a review): a dot, and this text for screen readers. */
  news?: string | null;
  /** Told each time the menu opens. */
  onOpen?: () => void;
  /** An icon before the text, as in the rail. */
  icon?: ReactNode;
  /** Only the icon shows; the text is the button's name and tooltip (a phone). */
  iconOnly?: boolean;
  /** Where the list opens, in place of under the button. */
  menuClassName?: string | undefined;
}

/**
 * A menu button (WAI-ARIA "menu button" pattern) in the main window: Enter,
 * Space, ArrowDown or a click opens it on the first item, ArrowUp on the last;
 * arrows, Home and End move between items; Escape, Tab or a click elsewhere
 * closes it.
 */
export function MoreMenu({
  label,
  current,
  entries,
  ariaLabel,
  buttonClassName,
  caret = true,
  news = null,
  onOpen,
  icon = null,
  iconOnly = false,
  menuClassName,
}: MoreMenuProps) {
  const id = useId();
  const buttonId = `${id}-button`;
  const menuId = `${id}-menu`;
  const rootRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([]);
  // A press on the button is under way: WebKit on macOS moves focus off the open
  // menu on such a press (buttons take no focus from the mouse there), and that blur
  // must not close the menu before the click toggles it. (Presses in the menu itself
  // keep focus where it is.)
  const pressing = useRef(false);
  /** The focused item while open; null while closed. */
  const [active, setActive] = useState<number | null>(null);
  const open = active !== null;
  const items = entries.filter((entry) => entry.kind === 'item');
  const last = items.length - 1;

  useEffect(() => {
    if (active !== null) itemRefs.current[active]?.focus();
  }, [active]);

  // Keep the list inside the visible area: flip upward when opening below would pass the
  // bottom of the window or scrolling container (e.g. a sticky bar above the launch bar),
  // and shift horizontally when near an inline edge (a phone or right-to-left layout).
  const menuRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const menu = menuRef.current;
    const button = buttonRef.current;
    if (!open || menu === null) return;
    const margin = 8;
    menu.style.transform = '';
    menu.style.top = '';
    menu.style.bottom = '';
    menu.style.maxHeight = '';
    menu.style.overflowY = '';

    const fixed = getComputedStyle(menu).position === 'fixed';
    let leftLimit = margin;
    let rightLimit = window.innerWidth - margin;
    if (!fixed && button !== null) {
      let topLimit = margin;
      let bottomLimit = window.innerHeight - margin;
      let parent = menu.parentElement;
      while (parent !== null && parent !== document.body && parent !== document.documentElement) {
        const cs = getComputedStyle(parent);
        const overflowY = cs.overflowY;
        const overflowX = cs.overflowX;
        const clipsY =
          overflowY === 'auto' ||
          overflowY === 'scroll' ||
          overflowY === 'hidden' ||
          overflowY === 'clip';
        const clipsX =
          overflowX === 'auto' ||
          overflowX === 'scroll' ||
          overflowX === 'hidden' ||
          overflowX === 'clip';
        if (clipsY || clipsX) {
          const rect = parent.getBoundingClientRect();
          if (clipsY && rect.height >= 120) {
            topLimit = Math.max(topLimit, rect.top + margin);
            bottomLimit = Math.min(bottomLimit, rect.bottom - margin);
          }
          if (clipsX && rect.width >= 200) {
            leftLimit = Math.max(leftLimit, rect.left + margin);
            rightLimit = Math.min(rightLimit, rect.right - margin);
          }
        }
        // A fixed container (e.g. the Friends drawer mounted under the sidebar rail) breaks
        // out of its DOM ancestors' overflow clipping, so stop after checking it.
        if (cs.position === 'fixed') break;
        parent = parent.parentElement;
      }
      const box = menu.getBoundingClientRect();
      const btn = button.getBoundingClientRect();
      if (box.bottom > bottomLimit) {
        const spaceAbove = btn.top - topLimit;
        const spaceBelow = bottomLimit - btn.bottom;
        if (spaceAbove > spaceBelow) {
          menu.style.top = 'auto';
          menu.style.bottom = 'calc(100% + var(--space-2))';
          if (box.height > spaceAbove && spaceAbove > 0) {
            menu.style.maxHeight = `${String(Math.floor(spaceAbove))}px`;
            menu.style.overflowY = 'auto';
          }
        } else if (box.height > spaceBelow && spaceBelow > 0) {
          menu.style.maxHeight = `${String(Math.floor(spaceBelow))}px`;
          menu.style.overflowY = 'auto';
        }
      }
    }

    const box = menu.getBoundingClientRect();
    const shift =
      box.left < leftLimit
        ? leftLimit - box.left
        : box.right > rightLimit
          ? rightLimit - box.right
          : 0;
    if (shift !== 0) menu.style.transform = `translateX(${String(shift)}px)`;
  }, [open, entries.length]);

  const close = (refocus: boolean) => {
    setActive(null);
    if (refocus) buttonRef.current?.focus();
  };
  usePhoneBack(
    open,
    () => {
      close(true);
    },
    'popup',
  );

  const openAt = (index: number) => {
    if (!open) onOpen?.();
    setActive(index);
  };

  useEffect(() => {
    const released = () => {
      if (!pressing.current) return;
      pressing.current = false;
      // After the click, if any: a press dragged off the button clicks nothing, and a
      // menu left open with focus outside it would not hear its keys.
      window.setTimeout(() => {
        const root = rootRef.current;
        if (root === null || root.querySelector('[role="menu"]') === null) return;
        if (!root.contains(document.activeElement)) setActive(null);
      }, 0);
    };
    const dropped = () => {
      pressing.current = false;
    };
    document.addEventListener('pointerup', released, true);
    document.addEventListener('pointercancel', released, true);
    // A context menu takes the release; the page never sees it.
    document.addEventListener('contextmenu', dropped, true);
    window.addEventListener('blur', dropped);
    return () => {
      document.removeEventListener('pointerup', released, true);
      document.removeEventListener('pointercancel', released, true);
      document.removeEventListener('contextmenu', dropped, true);
      window.removeEventListener('blur', dropped);
    };
  }, []);

  // A press anywhere outside the menu and its button closes it.
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (event.target instanceof Node && rootRef.current?.contains(event.target)) return;
      setActive(null);
      buttonRef.current?.focus();
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
    };
  }, [open]);

  const onButtonKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    switch (event.key) {
      case 'Enter':
      case ' ':
      case 'ArrowDown':
        // Handled here so the browser's own click does not toggle it again.
        event.preventDefault();
        openAt(0);
        break;
      case 'ArrowUp':
        event.preventDefault();
        openAt(last);
        break;
      case 'Escape':
        if (open) {
          event.preventDefault();
          close(true);
        }
        break;
    }
  };

  const choose = (index: number) => {
    close(true);
    items[index]?.onSelect();
  };

  const onMenuKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const at = active ?? 0;
    switch (event.key) {
      case 'ArrowDown':
        event.preventDefault();
        setActive(at >= last ? 0 : at + 1);
        break;
      case 'ArrowUp':
        event.preventDefault();
        setActive(at <= 0 ? last : at - 1);
        break;
      case 'Home':
        event.preventDefault();
        setActive(0);
        break;
      case 'End':
        event.preventDefault();
        setActive(last);
        break;
      case 'Enter':
      case ' ':
        event.preventDefault();
        choose(at);
        break;
      case 'Escape':
        event.preventDefault();
        close(true);
        break;
      case 'Tab':
        // Tab moves on from the button, as if the menu had not been open.
        close(true);
        break;
    }
  };

  return (
    <div
      className={styles.menuRoot}
      ref={rootRef}
      onPointerDown={(event) => {
        if (event.button === 0) pressing.current = true;
      }}
      onBlur={(event) => {
        // Focus moving to another element (the palette after Ctrl+K, say) closes the
        // menu. Focus leaving the window has no target and keeps it open: Windows UI
        // Automation, which the package smoke test drives the menu with, does that.
        // So does a press on the button, which its own click handles.
        const to = event.relatedTarget;
        if (!open || pressing.current) return;
        if (to instanceof Node && !event.currentTarget.contains(to)) setActive(null);
      }}
    >
      <button
        ref={buttonRef}
        id={buttonId}
        type="button"
        className={buttonClassName ?? styles.navItem}
        aria-label={ariaLabel ?? (iconOnly && icon !== null ? label : undefined)}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-current={current ? 'page' : undefined}
        title={icon === null ? undefined : label}
        onClick={() => {
          if (open) close(false);
          else openAt(0);
        }}
        onKeyDown={onButtonKeyDown}
        onKeyUp={(event) => {
          // Space clicks on release; it already opened the menu on press.
          if (event.key === ' ') event.preventDefault();
        }}
      >
        {icon}
        {icon === null ? label : !iconOnly && <span className={styles.navLabel}>{label}</span>}
        {news !== null && (
          <>
            <span className={styles.newsDot} aria-hidden="true" />
            <span className={styles.visuallyHidden}>{news}</span>
          </>
        )}
        {caret && (
          <span className={styles.caret} aria-hidden="true">
            ▾
          </span>
        )}
      </button>
      {open && (
        <div
          ref={menuRef}
          id={menuId}
          role="menu"
          aria-labelledby={buttonId}
          className={[styles.menu, menuClassName].filter(Boolean).join(' ')}
          onMouseDown={(event) => {
            // A press in the menu (an item, its padding, a separator) leaves focus on
            // the item that has it, so the keys keep working; the click chooses.
            event.preventDefault();
          }}
          onKeyDown={onMenuKeyDown}
          onKeyUp={(event) => {
            if (event.key === ' ') event.preventDefault();
          }}
        >
          {entries.map((entry) => {
            if (entry.kind === 'separator') {
              return <div key={entry.key} role="separator" className={styles.menuSeparator} />;
            }
            const at = items.indexOf(entry);
            return (
              <button
                key={entry.key}
                ref={(node) => {
                  itemRefs.current[at] = node;
                }}
                type="button"
                role={entry.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
                aria-checked={entry.checked}
                tabIndex={-1}
                className={[
                  styles.menuItem,
                  entry.danger === true && styles.menuDanger,
                  ((entry.badge !== undefined && entry.badge > 0) || entry.checked !== undefined) &&
                    styles.menuItemWithBadge,
                ]
                  .filter(Boolean)
                  .join(' ')}
                aria-current={entry.current === true ? 'page' : undefined}
                onClick={() => {
                  choose(at);
                }}
                onPointerEnter={() => {
                  setActive(at);
                }}
              >
                {entry.hint === undefined ? (
                  <span>{entry.label}</span>
                ) : (
                  <span>
                    <span className={styles.menuLabel}>{entry.label}</span>
                    <span className={styles.menuHint}>{entry.hint}</span>
                  </span>
                )}
                {entry.checked === true && <Icon name="check" size={16} />}
                {entry.badge !== undefined && entry.badge > 0 && (
                  <span className={styles.menuBadge} aria-hidden="true">
                    {entry.badge > 99 ? '99+' : entry.badge}
                  </span>
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
