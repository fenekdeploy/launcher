import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Confirm } from '../../components/Confirm';
import { LabelTag } from '../../components/LabelTag';
import { Panel } from '../../components/Panel';
import forms from '../../components/forms.module.css';
import type { InstanceLabel, InstanceSummary, LabelColor } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { LABEL_COLORS, LABEL_MAX_LENGTH, sameName, without } from '../instances/shelf';
import styles from './LabelsSettings.module.css';

const ts = strings.instances.shelf;

/**
 * The player's labels of installations: rename, recolour, delete. A change is
 * kept at once; a label is taken off its installations when deleted, after a question
 * that says how many carry it.
 */
export function LabelsSettings({
  labels,
  instances,
  writable,
}: {
  labels: InstanceLabel[];
  instances: readonly InstanceSummary[];
  writable: boolean;
}) {
  const [names, setNames] = useState<Record<string, string>>({});
  const [asking, setAsking] = useState<string | null>(null);
  const baseId = useId();
  const save = useCommand((requestId: string, next: InstanceLabel[]) =>
    ipc.setInstanceLabels(
      next.map(({ id, name, color }) => ({ id, name, color })),
      requestId,
    ),
  );

  const send = async (next: InstanceLabel[]) => {
    if (save.pending || !writable) return;
    await save.run(next);
  };
  const rename = (label: InstanceLabel) => {
    const typed = (names[label.id] ?? label.name).trim();
    setNames((now) => without(now, label.id));
    if (typed === '' || typed === label.name) return;
    if (labels.some((l) => l.id !== label.id && sameName(l.name, typed))) return;
    void send(labels.map((l) => (l.id === label.id ? { ...l, name: typed } : l)));
  };
  const recolor = (label: InstanceLabel, color: LabelColor) => {
    void send(labels.map((l) => (l.id === label.id ? { ...l, color } : l)));
  };

  return (
    <Panel title={ts.manageTitle} level={3}>
      {labels.length === 0 ? (
        <p className={styles.hint}>{ts.manageEmpty}</p>
      ) : (
        <ul className={styles.list}>
          {labels.map((label) => {
            const typed = names[label.id] ?? label.name;
            const taken =
              typed.trim() !== '' &&
              labels.some((l) => l.id !== label.id && sameName(l.name, typed.trim()));
            const carried = instances.filter((i) => i.labels.includes(label.id)).length;
            return (
              <li key={label.id} className={styles.item}>
                <LabelTag name={label.name} color={label.color} className={styles.preview} />
                <input
                  className={[forms.input, styles.name].join(' ')}
                  aria-label={ts.rename({ name: label.name })}
                  value={typed}
                  maxLength={LABEL_MAX_LENGTH}
                  autoComplete="off"
                  spellCheck={false}
                  dir="auto"
                  aria-invalid={taken || typed.trim() === '' || undefined}
                  readOnly={save.pending || !writable}
                  onChange={(event) => {
                    const value = event.target.value.slice(0, LABEL_MAX_LENGTH);
                    setNames((now) => ({ ...now, [label.id]: value }));
                  }}
                  onBlur={() => {
                    rename(label);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter') {
                      event.preventDefault();
                      rename(label);
                    }
                    if (event.key === 'Escape') {
                      setNames((now) => without(now, label.id));
                    }
                  }}
                />
                <select
                  className={[forms.select, styles.color].join(' ')}
                  aria-label={ts.colorOf({ name: label.name })}
                  value={label.color}
                  disabled={!writable}
                  aria-disabled={save.pending || undefined}
                  onChange={(event) => {
                    const color = LABEL_COLORS.find((c) => c === event.target.value);
                    if (color !== undefined) recolor(label, color);
                  }}
                >
                  {LABEL_COLORS.map((color) => (
                    <option key={color} value={color}>
                      {ts.colors[color]}
                    </option>
                  ))}
                </select>
                {asking === label.id ? (
                  <Confirm
                    label={label.name}
                    text={ts.removeAsk({ name: label.name, count: carried })}
                    action={ts.remove}
                    cancel={ts.keep}
                    pending={save.pending}
                    onYes={() => {
                      void send(labels.filter((l) => l.id !== label.id)).then(() => {
                        setAsking(null);
                      });
                    }}
                    onNo={() => {
                      setAsking(null);
                      // Delete takes the focus back once the question is gone.
                      requestAnimationFrame(() => {
                        document.getElementById(`${baseId}-${label.id}`)?.focus();
                      });
                    }}
                  />
                ) : (
                  <Button
                    id={`${baseId}-${label.id}`}
                    size="small"
                    variant="ghost"
                    disabled={!writable}
                    onClick={() => {
                      setAsking(label.id);
                    }}
                  >
                    {ts.remove}
                  </Button>
                )}
                {taken && <p className={styles.problem}>{ts.taken}</p>}
              </li>
            );
          })}
        </ul>
      )}
      {save.error !== null && <p className={styles.problem}>{save.error}</p>}
    </Panel>
  );
}
