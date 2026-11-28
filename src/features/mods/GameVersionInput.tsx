import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import forms from '../../components/forms.module.css';
import { strings } from '../../lib/strings';
import styles from './Catalog.module.css';
import { knownReleases, versionsMatching } from './gameVersions';

const ON_CHOSEN = -2;

interface Props {
  id: string;
  value: string;
  /** The installation's version: offered first. */
  own: string | null;
  invalid: boolean;
  describedBy: string | undefined;
  onChange: (text: string) => void;
  /** A version chosen from the list ('' for any): searched at once. */
  onPick: (version: string) => void;
}

/**
 * The catalog's game version: typed, or chosen from a list that opens on a press and
 * narrows as the player types (an ARIA combobox; the focus stays in the field).
 */
export function GameVersionInput({
  id,
  value,
  own,
  invalid,
  describedBy,
  onChange,
  onPick,
}: Props) {
  const t = strings.mods;
  const listId = useId();
  const [open, setOpen] = useState(false);
  // An option's index, or ON_CHOSEN: the version in the field, once the list has it.
  const [active, setActive] = useState(-1);
  const [narrow, setNarrow] = useState(false);
  const [versions, setVersions] = useState<string[]>([]);
  const list = useRef<HTMLUListElement>(null);

  useEffect(() => {
    if (!open) return;
    let live = true;
    void knownReleases().then((found) => {
      if (live) setVersions(found);
    });
    return () => {
      live = false;
    };
  }, [open]);

  const all = own === null || versions.includes(own) ? versions : [own, ...versions];
  // Opened, the list is whole (with "Any", so a chosen version can be taken back); typing
  // narrows it.
  const options = narrow && value.trim() !== '' ? versionsMatching(all, value) : ['', ...all];
  const shown = open && options.length > 0;
  const chosen = options.indexOf(value.trim());
  const current = active === ON_CHOSEN ? chosen : active;

  // The active option stays in view: the chosen one on opening, then as the arrows move it
  // (jsdom has no scrolling).
  useEffect(() => {
    if (!shown || current < 0) return;
    const option = list.current?.children[current];
    if (option !== undefined && typeof option.scrollIntoView === 'function') {
      option.scrollIntoView({ block: 'nearest' });
    }
  }, [shown, current]);

  /** Opens the whole list on the version in the field. */
  const openAll = () => {
    setOpen(true);
    setNarrow(false);
    setActive(ON_CHOSEN);
  };

  const pick = (version: string) => {
    setOpen(false);
    setActive(-1);
    onPick(version);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    switch (event.key) {
      case 'ArrowDown':
      case 'ArrowUp': {
        event.preventDefault();
        if (!shown) {
          openAll();
          return;
        }
        const count = options.length;
        if (current < 0) setActive(event.key === 'ArrowDown' ? 0 : count - 1);
        else setActive((current + (event.key === 'ArrowDown' ? 1 : -1) + count) % count);
        return;
      }
      case 'Enter': {
        const picked = shown && current >= 0 ? options[current] : undefined;
        if (picked === undefined) {
          setOpen(false);
          return;
        }
        // The version, not the form: Enter on a highlighted option chooses it.
        event.preventDefault();
        pick(picked);
        return;
      }
      case 'Escape':
        if (shown) {
          event.preventDefault();
          event.stopPropagation();
          setOpen(false);
          setActive(-1);
        }
        return;
      default:
    }
  };

  const optionId = (index: number) => `${listId}-${String(index)}`;

  return (
    <div className={styles.combo}>
      <input
        id={id}
        className={forms.input}
        role="combobox"
        aria-expanded={shown}
        aria-controls={listId}
        aria-autocomplete="list"
        aria-activedescendant={shown && current >= 0 ? optionId(current) : undefined}
        autoComplete="off"
        spellCheck={false}
        value={value}
        maxLength={40}
        placeholder={t.anyVersion}
        dir="ltr"
        aria-invalid={invalid || undefined}
        aria-describedby={describedBy}
        onClick={() => {
          if (!shown) openAll();
        }}
        onBlur={() => {
          setOpen(false);
          setActive(-1);
        }}
        onKeyDown={onKeyDown}
        onChange={(event) => {
          onChange(event.target.value);
          setOpen(true);
          setNarrow(true);
          setActive(-1);
        }}
      />
      <ul
        ref={list}
        id={listId}
        role="listbox"
        aria-label={t.catalog.versionList}
        className={styles.comboList}
        hidden={!shown}
      >
        {shown &&
          options.map((version, index) => (
            <li
              key={version === '' ? 'any' : version}
              id={optionId(index)}
              role="option"
              aria-selected={index === current}
              className={styles.comboOption}
              data-chosen={index === chosen || undefined}
              // The press keeps the focus in the field, so the list does not close first.
              onMouseDown={(event) => {
                event.preventDefault();
              }}
              onClick={() => {
                pick(version);
              }}
            >
              {version === '' ? (
                t.anyVersion
              ) : (
                <>
                  <span dir="ltr">{version}</span>
                  {version === own && (
                    <span className={styles.comboNote}>{t.catalog.ownVersion}</span>
                  )}
                </>
              )}
            </li>
          ))}
      </ul>
    </div>
  );
}
