import { useMemo, useState } from 'react';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import forms from '../../components/forms.module.css';
import type { SettingsPatch, SettingsView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { LANGUAGES, language, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { GameLanguageField } from './GameSettings';
import styles from './LanguageSettings.module.css';

const t = strings.settings.languages;

/** A language's name in the interface's language, or null where the system has none. */
function nameIn(display: Intl.DisplayNames | null, tag: string): string | null {
  try {
    return display?.of(tag) ?? null;
  } catch {
    return null;
  }
}

/** Below this share a language's gaps show (in the source language) often enough to say so.
 * Above it the mark would only show the few new texts that wait for their translation,
 * which comes within the hour after a change. */
const SAY_PART_BELOW = 95;

/** Search words: the language's own name, its name now and in the source language, its tag. */
const fold = (s: string) => s.toLocaleLowerCase().normalize('NFKD').replace(/\p{M}/gu, '');

/**
 * "Language": the interface's language as a grid of cards, each in its own name
 * with its name in the current language under it, with a search above for the long list.
 * The game's language comes first: one short field, so both choices are in sight
 * before the long list. A phone shows the cards as one-line rows.
 */
export function LanguageSettings({ settings }: { settings: SettingsView }) {
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const [query, setQuery] = useState('');
  const now = language();
  const list = useMemo(() => {
    const here = (() => {
      try {
        return new Intl.DisplayNames([now], { type: 'language' });
      } catch {
        return null;
      }
    })();
    const english = (() => {
      try {
        return new Intl.DisplayNames(['en'], { type: 'language' });
      } catch {
        return null;
      }
    })();
    const collator = new Intl.Collator(now);
    return LANGUAGES.map((l) => {
      const local = nameIn(here, l.tag);
      const shown = local !== null && fold(local) !== fold(l.name) ? local : null;
      return {
        ...l,
        shown,
        words: fold([l.name, local ?? '', nameIn(english, l.tag) ?? '', l.tag].join(' ')),
        sortBy: local ?? l.name,
      };
    }).sort((a, b) => collator.compare(a.sortBy, b.sortBy));
  }, [now]);
  // The chosen language leads the list, so it is in sight when the section opens.
  const ordered = [
    ...list.filter((l) => l.tag === settings.language),
    ...list.filter((l) => l.tag !== settings.language),
  ];
  const found =
    query.trim() === '' ? ordered : ordered.filter((l) => l.words.includes(fold(query.trim())));
  const disabled = !settings.writable;

  return (
    <>
      <GameLanguageField settings={settings} />
      <Panel title={t.title} count={LANGUAGES.length}>
        <div className={styles.search}>
          <Icon name="search" size={16} />
          <input
            type="search"
            className={forms.input}
            value={query}
            placeholder={t.search}
            aria-label={t.search}
            onChange={(event) => {
              setQuery(event.target.value);
            }}
          />
        </div>
        {found.length === 0 ? (
          <Notice tone="info">{t.nothing({ query: query.trim() })}</Notice>
        ) : (
          <div role="radiogroup" aria-label={t.title} className={styles.grid}>
            {found.map((l) => {
              const chosen = l.tag === settings.language;
              return (
                <button
                  key={l.tag}
                  type="button"
                  role="radio"
                  aria-checked={chosen}
                  disabled={disabled}
                  aria-busy={(chosen && update.pending) || undefined}
                  className={styles.card}
                  onClick={() => {
                    if (!chosen && !update.pending) void update.run({ language: l.tag });
                  }}
                >
                  <span className={styles.own} lang={l.tag} dir={l.dir}>
                    {l.name}
                  </span>
                  {l.shown !== null && <span className={styles.here}>{l.shown}</span>}
                  {l.translated < SAY_PART_BELOW && (
                    <span className={styles.part}>{t.part({ percent: l.translated })}</span>
                  )}
                  {chosen && (
                    <span className={styles.mark} aria-hidden="true">
                      <Icon name="check" size={16} />
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        )}
      </Panel>
    </>
  );
}
