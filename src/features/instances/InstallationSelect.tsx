import { useState, type Ref } from 'react';
import forms from '../../components/forms.module.css';
import type { InstanceLabel, InstanceSummary } from '../../lib/contracts';
import { numberLocale, strings } from '../../lib/strings';
import { gameLabel } from './loaderLabel';
import { sections } from './shelf';
import styles from './InstallationSelect.module.css';

interface Props {
  id: string;
  label: string;
  /** The first choice, for no installation in particular ("None", "All installations");
   * without it one installation is always chosen. */
  none?: string | undefined;
  instances: readonly InstanceSummary[];
  value: string | null;
  onChange: (instanceId: string | null) => void;
  selectRef?: Ref<HTMLSelectElement> | undefined;
  /** As wide as its longest choice, in a toolbar: a name is never cut off (right to left the
   * cut would take the start of a left-to-right name). */
  fit?: boolean;
  /** The player's labels: a second choice narrows the list to one of them. */
  labels?: readonly InstanceLabel[] | undefined;
}

const ts = strings.instances.shelf;

function compare(): (a: string, b: string) => number {
  try {
    return new Intl.Collator(numberLocale(), { numeric: true, sensitivity: 'base' }).compare;
  } catch {
    return new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' }).compare;
  }
}

/**
 * An installation chosen beside its label: each one by its name and game, under its
 * group when there are groups. With labels in use a choice of label beside it
 * narrows the list; the chosen installation always stays in it.
 */
export function InstallationSelect({
  id,
  label,
  none,
  instances,
  value,
  onChange,
  selectRef,
  fit = false,
  labels = [],
}: Props) {
  const [chosenLabel, setChosenLabel] = useState('');
  const offered = labels.filter((l) => instances.some((i) => i.labels.includes(l.id)));
  const filter = offered.some((l) => l.id === chosenLabel) ? chosenLabel : '';
  const shown =
    filter === ''
      ? instances
      : instances.filter((i) => i.labels.includes(filter) || i.id === value);
  const parts = sections(shown, compare());
  const grouped = parts.length > 1 || (parts[0] !== undefined && parts[0].group !== '');
  const option = (i: InstanceSummary) => (
    <option key={i.id} value={i.id}>
      {i.displayName} ({gameLabel(i)})
    </option>
  );

  return (
    <div className={[styles.installation, fit && styles.fit].filter(Boolean).join(' ')}>
      <label htmlFor={id}>{label}</label>
      <select
        id={id}
        ref={selectRef}
        className={forms.select}
        value={value ?? ''}
        onChange={(event) => {
          onChange(event.target.value === '' ? null : event.target.value);
        }}
      >
        {none !== undefined && <option value="">{none}</option>}
        {grouped
          ? parts.map(({ group, items }) => (
              <optgroup key={group.toLowerCase()} label={group === '' ? ts.noGroup : group}>
                {items.map(option)}
              </optgroup>
            ))
          : shown.map(option)}
      </select>
      {offered.length > 0 && (
        <select
          className={[forms.select, styles.labels].join(' ')}
          aria-label={ts.selectLabel}
          value={filter}
          onChange={(event) => {
            setChosenLabel(event.target.value);
          }}
        >
          <option value="">{ts.allLabels}</option>
          {offered.map((l) => (
            <option key={l.id} value={l.id}>
              {l.name}
            </option>
          ))}
        </select>
      )}
    </div>
  );
}
