import { useId, useMemo, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Icon } from '../../../components/Icon';
import forms from '../../../components/forms.module.css';
import { languageInfo, localizedLanguageName } from '../../../lib/languageName';
import { LANGUAGES, language, strings } from '../../../lib/strings';
import langStyles from '../../settings/LanguageSettings.module.css';
import monitorStyles from './Monitor.module.css';
import { MAX_LANGS } from './monitor';
import styles from './ServerLangsPicker.module.css';

const a = strings.monitor.add;
const f = strings.feedSettings;

/**
 * Compact server language selector: shows chosen language chips with an "+ Add language"
 * button that opens a searchable dialog over all catalog languages (up to MAX_LANGS).
 */
export function ServerLangsPicker({
  selected,
  disabled,
  onChange,
}: {
  selected: readonly string[];
  disabled: boolean;
  onChange: (next: string[]) => void;
}) {
  const titleId = useId();
  const searchId = useId();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const currentTag = language();
  const atLimit = selected.length >= MAX_LANGS;

  const display = useMemo(() => {
    try {
      return new Intl.DisplayNames([currentTag], { type: 'language' });
    } catch {
      return null;
    }
  }, [currentTag]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const matched = LANGUAGES.filter((item) => {
      if (q === '') return true;
      const local = (localizedLanguageName(display, item.tag, item.name) ?? '').toLowerCase();
      return (
        item.name.toLowerCase().includes(q) ||
        item.tag.toLowerCase().includes(q) ||
        local.includes(q)
      );
    });
    if (q !== '') return matched;
    return [
      ...matched.filter((item) => selected.includes(item.tag)),
      ...matched.filter((item) => !selected.includes(item.tag)),
    ];
  }, [query, selected, display]);

  const toggle = (tag: string) => {
    if (disabled) return;
    if (selected.includes(tag)) {
      onChange(selected.filter((item) => item !== tag));
    } else if (!atLimit) {
      onChange([...selected, tag]);
    }
  };

  return (
    <div className={monitorStyles.group} role="group" aria-labelledby={titleId}>
      <p id={titleId} className={monitorStyles.groupTitle}>
        {a.langs}
        <span className={monitorStyles.muted}>
          {a.counted({ count: selected.length, max: MAX_LANGS })}
        </span>
      </p>
      <div className={styles.chips}>
        {selected.map((tag) => {
          const info = languageInfo(tag);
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
                aria-label={f.videoLangRemove({ name: label })}
                onClick={() => {
                  toggle(tag);
                }}
              >
                <Icon name="x" size={12} />
              </button>
            </span>
          );
        })}
        <Button
          variant="secondary"
          size="small"
          disabled={disabled}
          onClick={() => {
            setQuery('');
            setOpen(true);
          }}
        >
          <Icon name="plus" size={14} />
          {a.addLang}
        </Button>
      </div>

      {open && (
        <Dialog
          title={a.langs}
          wide
          cross
          onClose={() => {
            setOpen(false);
          }}
        >
          <div className={styles.dialogBody}>
            <div className={[langStyles.search, styles.searchWrap].join(' ')}>
              <Icon name="search" size={16} />
              <input
                id={searchId}
                type="search"
                className={forms.input}
                value={query}
                placeholder={f.videoLangSearch({ count: LANGUAGES.length })}
                aria-label={f.videoLangSearch({ count: LANGUAGES.length })}
                onChange={(event) => {
                  setQuery(event.target.value);
                }}
              />
            </div>
            {atLimit && <p className={styles.limitNote}>{f.videoLangLimit({ max: MAX_LANGS })}</p>}
            <div className={styles.gridScroll}>
              {filtered.length === 0 ? (
                <p className={styles.muted}>
                  {strings.settings.languages.nothing({ query: query.trim() })}
                </p>
              ) : (
                <div className={langStyles.grid} role="group" aria-label={a.langs}>
                  {filtered.map((item) => {
                    const checked = selected.includes(item.tag);
                    const local = localizedLanguageName(display, item.tag, item.name);
                    const cantAdd = !checked && atLimit;
                    return (
                      <button
                        key={item.tag}
                        type="button"
                        role="checkbox"
                        aria-checked={checked}
                        disabled={disabled || cantAdd}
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
            <div className={styles.dialogFoot}>
              <span className={styles.muted}>
                {a.counted({ count: selected.length, max: MAX_LANGS })}
              </span>
              <Button
                variant="primary"
                size="small"
                onClick={() => {
                  setOpen(false);
                }}
              >
                {a.done}
              </Button>
            </div>
          </div>
        </Dialog>
      )}
    </div>
  );
}
