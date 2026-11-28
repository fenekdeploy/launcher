import { useId, useState } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { LabelTag } from '../../../components/LabelTag';
import forms from '../../../components/forms.module.css';
import type { InstanceLabel, LabelColor } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { useCommand } from '../../../lib/useCommand';
import {
  GROUP_MAX_LENGTH,
  LABEL_COLORS,
  LABEL_MAX_LENGTH,
  MAX_LABELS,
  MAX_PER_INSTANCE,
  sameName,
} from '../shelf';
import styles from './InstanceSettings.module.css';

const ts = strings.instances.shelf;

interface Props {
  group: string;
  labels: string[];
  /** The player's labels. */
  known: InstanceLabel[];
  /** Groups other installations are in, to choose from. */
  groups: string[];
  readOnly: boolean;
  onGroup: (group: string) => void;
  onLabels: (labels: string[]) => void;
}

/**
 * An installation's group and labels, under its name and picture. Both wait
 * for Save with the rest of the settings; a new label is kept at once, so it can be
 * chosen here.
 */
export function ShelfFields({ group, labels, known, groups, readOnly, onGroup, onLabels }: Props) {
  const groupId = useId();
  const listId = useId();
  const labelsId = useId();
  const pickId = useId();
  const nameId = useId();
  const [picking, setPicking] = useState(false);
  const [name, setName] = useState('');
  const [color, setColor] = useState<LabelColor>('green');
  const create = useCommand((requestId: string, label: { name: string; color: LabelColor }) =>
    ipc.setInstanceLabels(
      [...known.map(({ id, name: n, color: c }) => ({ id, name: n, color: c })), label],
      requestId,
    ),
  );
  const carried = labels.flatMap((id) => known.filter((l) => l.id === id));
  const others = known.filter((l) => !labels.includes(l.id));
  const full = carried.length >= MAX_PER_INSTANCE;
  const typed = name.trim();
  const taken = typed !== '' && known.some((l) => sameName(l.name, typed));
  const canCreate = typed !== '' && !taken && !full && known.length < MAX_LABELS && !create.pending;

  const add = async () => {
    if (!canCreate) return;
    const view = await create.run({ name: typed, color });
    if (view === undefined) return;
    const made = view.instanceLabels.find((l) => sameName(l.name, typed));
    setName('');
    if (made !== undefined) onLabels([...labels, made.id]);
  };

  return (
    <div className={styles.columns}>
      <div className={styles.group}>
        <label className={styles.label} htmlFor={groupId}>
          {ts.group}
        </label>
        <input
          id={groupId}
          className={forms.input}
          value={group}
          list={listId}
          maxLength={GROUP_MAX_LENGTH}
          placeholder={ts.groupPlaceholder}
          autoComplete="off"
          spellCheck={false}
          dir="auto"
          readOnly={readOnly}
          onChange={(event) => {
            onGroup(event.target.value.slice(0, GROUP_MAX_LENGTH));
          }}
        />
        <datalist id={listId}>
          {groups.map((g) => (
            <option key={g} value={g} />
          ))}
        </datalist>
      </div>
      <div className={styles.group} role="group" aria-labelledby={labelsId}>
        <span id={labelsId} className={styles.label}>
          {ts.labelsField}
        </span>
        <div className={styles.labelsRow}>
          {carried.map((label) => (
            <LabelTag key={label.id} name={label.name} color={label.color}>
              <button
                type="button"
                className={styles.labelRemove}
                aria-label={ts.removeLabel({ name: label.name })}
                title={ts.removeLabel({ name: label.name })}
                aria-disabled={readOnly || undefined}
                onClick={() => {
                  if (!readOnly) onLabels(labels.filter((id) => id !== label.id));
                }}
              >
                <Icon name="x" size={12} />
              </button>
            </LabelTag>
          ))}
          {!full && (
            <button
              type="button"
              className={styles.labelAdd}
              aria-label={ts.addLabel}
              title={ts.addLabel}
              aria-expanded={picking}
              aria-controls={pickId}
              onClick={() => {
                setPicking((open) => !open);
              }}
            >
              <Icon name="plus" size={16} />
            </button>
          )}
        </div>
        {full && <p className={styles.hint}>{ts.full}</p>}
        {picking && !full && (
          <div id={pickId} className={styles.labelPick}>
            {others.length > 0 && (
              <div className={styles.labelsRow}>
                {others.map((label) => (
                  <button
                    key={label.id}
                    type="button"
                    className={styles.labelChoice}
                    aria-disabled={readOnly || undefined}
                    onClick={() => {
                      if (!readOnly) onLabels([...labels, label.id]);
                    }}
                  >
                    <LabelTag name={label.name} color={label.color} />
                  </button>
                ))}
              </div>
            )}
            {known.length < MAX_LABELS ? (
              <div className={styles.newLabel}>
                <label className={styles.visuallyHidden} htmlFor={nameId}>
                  {ts.labelName}
                </label>
                <input
                  id={nameId}
                  className={[forms.input, styles.newLabelName].join(' ')}
                  value={name}
                  maxLength={LABEL_MAX_LENGTH}
                  placeholder={ts.newLabel}
                  autoComplete="off"
                  spellCheck={false}
                  dir="auto"
                  aria-invalid={taken || undefined}
                  readOnly={create.pending}
                  onChange={(event) => {
                    setName(event.target.value.slice(0, LABEL_MAX_LENGTH));
                  }}
                  onKeyDown={(event) => {
                    // Enter adds the label instead of saving the whole form.
                    if (event.key === 'Enter') {
                      event.preventDefault();
                      void add();
                    }
                  }}
                />
                <div className={styles.swatches} role="radiogroup" aria-label={ts.color}>
                  {LABEL_COLORS.map((option) => (
                    <label key={option} className={styles.swatch} title={ts.colors[option]}>
                      <input
                        type="radio"
                        name={`${nameId}-color`}
                        className={styles.visuallyHidden}
                        checked={color === option}
                        aria-label={ts.colors[option]}
                        onChange={() => {
                          setColor(option);
                        }}
                      />
                      <span className={[styles.swatchDot, styles[`tone-${option}`]].join(' ')} />
                    </label>
                  ))}
                </div>
                <Button
                  size="small"
                  aria-disabled={!canCreate || undefined}
                  onClick={() => {
                    void add();
                  }}
                >
                  {ts.createLabel}
                </Button>
              </div>
            ) : (
              <p className={styles.hint}>{ts.tooMany}</p>
            )}
            {taken && <p className={styles.problem}>{ts.taken}</p>}
            {create.error !== null && <p className={styles.problem}>{create.error}</p>}
          </div>
        )}
      </div>
    </div>
  );
}
