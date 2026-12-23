import { type ReactNode, useId, useMemo, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialogStyles from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import forms from '../../components/forms.module.css';
import { onPhone } from '../../lib/phone';
import { LANGUAGES, language, strings } from '../../lib/strings';
import langStyles from '../settings/LanguageSettings.module.css';
import settingsStyles from '../settings/SettingsView.module.css';
import styles from './VideoLanguagesPicker.module.css';

/** Maximum languages a player may select at once (matches core `MAX_VIDEO_LANGUAGES`). */
export const MAX_VIDEO_LANGUAGES = 8;

function localizedName(display: Intl.DisplayNames | null, tag: string, own: string): string | null {
  if (display === null) return null;
  try {
    const name = display.of(tag);
    return name !== undefined && name.toLowerCase() !== own.toLowerCase() ? name : null;
  } catch {
    return null;
  }
}

/**
 * Feed videos and streams by language: the chosen languages in a line, and a dialog
 * that picks them from every catalog language. None chosen follows the interface.
 */
export function VideoLanguagesPicker({
  selected,
  disabled,
  pending,
  reset,
  onChange,
}: {
  selected: readonly string[];
  disabled: boolean;
  pending: boolean;
  /** "Reset" to the interface language, at the end of the line. */
  reset?: ReactNode;
  onChange: (next: string[]) => void;
}) {
  const t = strings.feedSettings;
  const [open, setOpen] = useState(false);
  const currentTag = language();
  const currentName = LANGUAGES.find((l) => l.tag === currentTag)?.name ?? currentTag;
  const busy = disabled || pending;
  // A phone keeps the line to one row: the button is its pencil alone.
  const phone = onPhone();

  const remove = (tag: string) => {
    if (busy) return;
    onChange(selected.filter((item) => item !== tag));
  };

  return (
    <div className={styles.line}>
      <div className={styles.chips} aria-label={t.videoLanguagesTitle}>
        {selected.length === 0 ? (
          <span className={styles.chipQuiet}>
            {t.videoLangAsInterface({ language: currentName })}
          </span>
        ) : (
          selected.map((tag) => {
            const info = LANGUAGES.find((l) => l.tag === tag);
            const label = info?.name ?? tag;
            return (
              <span key={tag} className={styles.chip}>
                <span lang={tag} dir={info?.dir}>
                  {label}
                </span>
                <button
                  type="button"
                  className={styles.chipRemove}
                  disabled={disabled}
                  aria-disabled={pending || undefined}
                  aria-label={t.videoLangRemove({ name: label })}
                  onClick={() => {
                    remove(tag);
                  }}
                >
                  <Icon name="x" size={12} />
                </button>
              </span>
            );
          })
        )}
      </div>
      <Button
        size="small"
        disabled={disabled}
        aria-label={phone ? t.videoLangChange : undefined}
        title={phone ? t.videoLangChange : undefined}
        onClick={() => {
          setOpen(true);
        }}
      >
        {phone ? <Icon name="edit" size={16} /> : t.videoLangChange}
      </Button>
      {reset}
      {open && (
        <LanguagesDialog
          selected={selected}
          busy={busy}
          pending={pending}
          onChange={onChange}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </div>
  );
}

function LanguagesDialog({
  selected,
  busy,
  pending,
  onChange,
  onClose,
}: {
  selected: readonly string[];
  busy: boolean;
  pending: boolean;
  onChange: (next: string[]) => void;
  onClose: () => void;
}) {
  const t = strings.feedSettings;
  const searchId = useId();
  const [query, setQuery] = useState('');
  // Chosen first, in the order they stood when the dialog opened: rows do not jump.
  const [firstOrder] = useState(() => [...selected]);
  const currentTag = language();

  const display = useMemo(() => {
    try {
      return new Intl.DisplayNames([currentTag], { type: 'language' });
    } catch {
      return null;
    }
  }, [currentTag]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const matched = LANGUAGES.filter((l) => {
      if (q === '') return true;
      const local = (localizedName(display, l.tag, l.name) ?? '').toLowerCase();
      return (
        l.name.toLowerCase().includes(q) || l.tag.toLowerCase().includes(q) || local.includes(q)
      );
    });
    if (q !== '') return matched;
    return [
      ...matched.filter((l) => firstOrder.includes(l.tag)),
      ...matched.filter((l) => !firstOrder.includes(l.tag)),
    ];
  }, [query, firstOrder, display]);

  const atLimit = selected.length >= MAX_VIDEO_LANGUAGES;

  const toggle = (tag: string) => {
    if (busy) return;
    if (selected.includes(tag)) onChange(selected.filter((item) => item !== tag));
    else if (!atLimit) onChange([...selected, tag]);
  };

  return (
    <Dialog title={t.videoLanguagesTitle} onClose={onClose} wide screen>
      <div className={[langStyles.search, styles.searchWrap].join(' ')}>
        <Icon name="search" size={16} />
        <input
          id={searchId}
          type="search"
          className={forms.input}
          value={query}
          placeholder={t.videoLangSearch({ count: LANGUAGES.length })}
          aria-label={t.videoLangSearch({ count: LANGUAGES.length })}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
        />
      </div>
      <div className={styles.listScroll}>
        {filtered.length === 0 ? (
          <p className={settingsStyles.hint}>
            {strings.settings.languages.nothing({ query: query.trim() })}
          </p>
        ) : (
          <div className={styles.rows} role="group" aria-label={t.videoLanguagesTitle}>
            {filtered.map((item) => {
              const checked = selected.includes(item.tag);
              const local = localizedName(display, item.tag, item.name);
              return (
                <label key={item.tag} className={styles.row}>
                  <input
                    type="checkbox"
                    checked={checked}
                    disabled={!checked && atLimit}
                    aria-disabled={pending || undefined}
                    onChange={() => {
                      toggle(item.tag);
                    }}
                  />
                  <span className={styles.own} lang={item.tag} dir={item.dir}>
                    {item.name}
                  </span>
                  {local !== null && <span className={styles.here}>{local}</span>}
                </label>
              );
            })}
          </div>
        )}
      </div>
      <div className={[dialogStyles.actions, styles.foot].join(' ')}>
        <span className={atLimit ? styles.limitNote : dialogStyles.hint}>
          {atLimit
            ? t.videoLangLimit({ max: MAX_VIDEO_LANGUAGES })
            : t.videoLangPicked({ count: selected.length, max: MAX_VIDEO_LANGUAGES })}
        </span>
        <Button variant="primary" size="small" onClick={onClose}>
          {t.videoLangDone}
        </Button>
      </div>
    </Dialog>
  );
}
