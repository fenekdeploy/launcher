import { useId } from 'react';
import { Choice } from '../../../components/Choice';
import { Field } from '../../../components/Field';
import { Icon } from '../../../components/Icon';
import { Switch } from '../../../components/Switch';
import forms from '../../../components/forms.module.css';
import type { ServerTag } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';
import {
  LANGS,
  MAX_NAME,
  MAX_TAGS,
  MAX_TEXT,
  TAG_ICONS,
  TAG_KEYS,
  type Fields,
  type Lang,
} from './monitor';
import styles from './Monitor.module.css';

const a = strings.monitor.add;
const m = strings.monitor;
const s = strings.feed.serverAd;

/** A version select over the releases, keeping a version the list lacks. */
function VersionSelect({
  id,
  value,
  releases,
  disabled,
  describedBy,
  onChange,
}: {
  id: string;
  value: string;
  releases: readonly string[];
  disabled: boolean;
  describedBy?: string | undefined;
  onChange: (version: string) => void;
}) {
  return (
    <select
      id={id}
      className={forms.select}
      value={value}
      disabled={disabled}
      aria-describedby={describedBy}
      onChange={(event) => {
        onChange(event.target.value);
      }}
    >
      {value !== '' && !releases.includes(value) && <option value={value}>{value}</option>}
      {releases.map((release) => (
        <option key={release} value={release}>
          {release}
        </option>
      ))}
    </select>
  );
}

/** What a server says about itself: the same fields to add one and to edit it. */
export function ServerFields({
  fields,
  releases,
  disabled,
  versionsHint,
  onChange,
}: {
  fields: Fields;
  releases: readonly string[];
  disabled: boolean;
  /** Under the versions: where they came from, when the check filled them in. */
  versionsHint?: string | undefined;
  onChange: (change: Partial<Fields>) => void;
}) {
  const langsId = useId();
  const tagsId = useId();
  const full = fields.tags.length >= MAX_TAGS;
  return (
    <div className={styles.fields}>
      <Field
        label={a.name}
        hint={a.counted({ count: Array.from(fields.name).length, max: MAX_NAME })}
      >
        {(props) => (
          <input
            {...props}
            className={forms.input}
            value={fields.name}
            maxLength={MAX_NAME}
            disabled={disabled}
            autoComplete="off"
            spellCheck={false}
            dir="auto"
            onChange={(event) => {
              onChange({ name: event.target.value.slice(0, MAX_NAME) });
            }}
          />
        )}
      </Field>
      <Field
        label={a.text}
        hint={a.textCounted({ count: Array.from(fields.text).length, max: MAX_TEXT })}
      >
        {(props) => (
          <textarea
            {...props}
            className={[forms.input, styles.textarea].join(' ')}
            value={fields.text}
            maxLength={MAX_TEXT}
            rows={3}
            disabled={disabled}
            dir="auto"
            onChange={(event) => {
              onChange({ text: event.target.value.slice(0, MAX_TEXT) });
            }}
          />
        )}
      </Field>
      <div className={forms.row}>
        <Field label={a.from}>
          {({ id, ...rest }) => (
            <VersionSelect
              id={id}
              describedBy={rest['aria-describedby']}
              value={fields.from}
              releases={releases}
              disabled={disabled}
              onChange={(from) => {
                onChange({ from });
              }}
            />
          )}
        </Field>
        <Field label={a.to}>
          {({ id, ...rest }) => (
            <VersionSelect
              id={id}
              describedBy={rest['aria-describedby']}
              value={fields.to}
              releases={releases}
              disabled={disabled}
              onChange={(to) => {
                onChange({ to });
              }}
            />
          )}
        </Field>
      </div>
      {versionsHint !== undefined && <p className={styles.filled}>{versionsHint}</p>}
      <fieldset className={[forms.choices, styles.inline].join(' ')} aria-labelledby={langsId}>
        <legend id={langsId}>{a.langs}</legend>
        {LANGS.map((lang: Lang) => (
          <Choice
            key={lang}
            type="checkbox"
            title={m.langs[lang]}
            checked={fields.langs.includes(lang)}
            disabled={disabled}
            onChange={(event) => {
              onChange({
                langs: event.target.checked
                  ? LANGS.filter((one) => one === lang || fields.langs.includes(one))
                  : fields.langs.filter((one) => one !== lang),
              });
            }}
          />
        ))}
      </fieldset>
      <div className={styles.group} role="group" aria-labelledby={tagsId}>
        <p id={tagsId} className={styles.groupTitle}>
          {a.tags}
          <span className={styles.muted}>
            {a.counted({ count: fields.tags.length, max: MAX_TAGS })}
          </span>
        </p>
        <div className={styles.kindChips}>
          {TAG_KEYS.map((tag: ServerTag) => {
            const on = fields.tags.includes(tag);
            return (
              <button
                key={tag}
                type="button"
                className={styles.kindChip}
                aria-pressed={on}
                disabled={disabled || (!on && full)}
                onClick={() => {
                  onChange({
                    tags: on
                      ? fields.tags.filter((one) => one !== tag)
                      : TAG_KEYS.filter((one) => one === tag || fields.tags.includes(one)),
                  });
                }}
              >
                <Icon name={TAG_ICONS[tag]} size={16} />
                <span>{s.tags[tag]}</span>
              </button>
            );
          })}
        </div>
      </div>
      <Switch
        label={a.modded}
        checked={fields.modded}
        disabled={disabled}
        onChange={(modded) => {
          onChange({ modded });
        }}
      />
    </div>
  );
}
