import { useId, useMemo, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import forms from '../../components/forms.module.css';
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
 * Multi-language selector for feed videos and streams across all catalog languages.
 * An empty list means "follow the interface language".
 */
export function VideoLanguagesPicker({
  selected,
  disabled,
  pending,
  onChange,
}: {
  selected: readonly string[];
  disabled: boolean;
  pending: boolean;
  onChange: (next: string[]) => void;
}) {
  const t = strings.feedSettings;
  const searchId = useId();
  const [query, setQuery] = useState('');
  const [customOpen, setCustomOpen] = useState(selected.length > 0);
  const currentTag = language();
  const currentInfo = LANGUAGES.find((l) => l.tag === currentTag) ?? LANGUAGES[0];
  const currentName = currentInfo?.name ?? currentTag;
  const isCustom = customOpen || selected.length > 0;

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
      ...matched.filter((l) => selected.includes(l.tag)),
      ...matched.filter((l) => !selected.includes(l.tag)),
    ];
  }, [query, selected, display]);

  const atLimit = selected.length >= MAX_VIDEO_LANGUAGES;
  const busy = disabled || pending;

  const toggle = (tag: string) => {
    if (busy) return;
    if (selected.includes(tag)) {
      onChange(selected.filter((item) => item !== tag));
    } else if (!atLimit) {
      onChange([...selected, tag]);
    }
  };

  return (
    <>
      <div className={styles.modeRow}>
        <Button
          size="small"
          variant={!isCustom ? 'primary' : 'ghost'}
          disabled={disabled}
          aria-disabled={pending || undefined}
          onClick={() => {
            if (busy) return;
            setCustomOpen(false);
            if (selected.length > 0) onChange([]);
          }}
        >
          {t.videoLangInterface({ language: currentName })}
        </Button>
        <Button
          size="small"
          variant={isCustom ? 'primary' : 'ghost'}
          disabled={disabled}
          aria-disabled={pending || undefined}
          onClick={() => {
            if (busy) return;
            setCustomOpen(true);
            if (selected.length === 0) {
              const initial = LANGUAGES.some((l) => l.tag === currentTag) ? currentTag : 'en';
              onChange([initial]);
            }
          }}
        >
          {t.videoLangCustom({ count: selected.length })}
        </Button>
      </div>

      {isCustom ? (
        <>
          <div className={styles.chips} aria-label={t.videoLanguagesTitle}>
            {selected.length === 0 ? (
              <span className={settingsStyles.hint}>
                {t.videoLangEmpty({ language: currentName })}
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
                        toggle(tag);
                      }}
                    >
                      <Icon name="x" size={12} />
                    </button>
                  </span>
                );
              })
            )}
          </div>

          <div className={styles.pickerBox}>
            <div className={[langStyles.search, styles.searchWrap].join(' ')}>
              <Icon name="search" size={16} />
              <input
                id={searchId}
                type="search"
                className={forms.input}
                value={query}
                disabled={disabled}
                placeholder={t.videoLangSearch({ count: LANGUAGES.length })}
                aria-label={t.videoLangSearch({ count: LANGUAGES.length })}
                onChange={(event) => {
                  setQuery(event.target.value);
                }}
              />
            </div>
            {atLimit && (
              <p className={styles.limitNote}>{t.videoLangLimit({ max: MAX_VIDEO_LANGUAGES })}</p>
            )}
            <div className={styles.gridScroll}>
              {filtered.length === 0 ? (
                <p className={settingsStyles.hint}>
                  {strings.settings.languages.nothing({ query: query.trim() })}
                </p>
              ) : (
                <div className={langStyles.grid} role="group" aria-label={t.videoLanguagesTitle}>
                  {filtered.map((item) => {
                    const checked = selected.includes(item.tag);
                    const local = localizedName(display, item.tag, item.name);
                    const cantAdd = !checked && atLimit;
                    return (
                      <button
                        key={item.tag}
                        type="button"
                        role="checkbox"
                        aria-checked={checked}
                        disabled={disabled || cantAdd}
                        aria-disabled={pending || undefined}
                        className={[langStyles.card, styles.cardCompact].join(' ')}
                        onClick={() => {
                          toggle(item.tag);
                        }}
                      >
                        <span className={langStyles.own} lang={item.tag} dir={item.dir}>
                          {item.name}
                        </span>
                        {local !== null && <span className={langStyles.here}>{local}</span>}
                        {checked && (
                          <span className={langStyles.mark} aria-hidden="true">
                            <Icon name="check" size={14} />
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
        </>
      ) : (
        <p className={settingsStyles.hint}>{t.videoLangInterfaceNote({ language: currentName })}</p>
      )}
    </>
  );
}
