import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from 'react';
import { OptionRow } from '../OptionRow';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import type {
  InstanceSummary,
  KeyAction,
  KeyConflict,
  KeyConflictsView,
} from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { actionName, isModifierKey, keyFromButton, keyFromCode, keyLabel } from './keyNames';
import styles from './KeyConflicts.module.css';

const t = strings.keyConflicts;

/** Installations whose conflicts were counted as shown in this run of the launcher. */
const counted = new Set<string>();

function ownerName(action: KeyAction): string | null {
  return action.vanilla ? t.minecraft : action.owner;
}

/** Text of another direction kept whole inside a line (Unicode isolates): a left-to-right
 * mod's name in a right-to-left line. */
function isolated(text: string): string {
  return `\u2068${text}\u2069`;
}

/** Who has a key already: `“New waypoint” (Xaero's Minimap)`. */
function takenList(taken: readonly KeyAction[]): string {
  return taken
    .map((action) => {
      const name = isolated(actionName(action));
      const owner = ownerName(action);
      return owner === null ? t.takenName({ name }) : t.takenItem({ name, owner: isolated(owner) });
    })
    .join(', ');
}

type Modifier = 'CONTROL' | 'SHIFT' | 'ALT';

/** The row that waits for a key, or shows who has the key it caught. */
type Editing =
  | { action: string; step: 'press' }
  | {
      action: string;
      step: 'taken';
      key: string;
      modifier: Modifier | null;
      taken: KeyAction[];
    };

/** "Press a key": catches the next key or mouse button; Esc cancels. */
function Catcher({
  modifiers,
  onKey,
  onCancel,
}: {
  modifiers: boolean;
  onKey: (key: string, modifier: Modifier | null) => void;
  onCancel: () => void;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  // A modifier key pressed alone is the key itself once it is let go.
  const held = useRef<string | null>(null);
  useEffect(() => {
    ref.current?.focus();
  }, []);
  const modifierOf = (event: KeyboardEvent | MouseEvent): Modifier | null => {
    if (!modifiers) return null;
    if (event.ctrlKey) return 'CONTROL';
    if (event.shiftKey) return 'SHIFT';
    if (event.altKey) return 'ALT';
    return null;
  };
  return (
    <span className={styles.catching}>
      <span className={styles.muted}>{t.escCancels}</span>
      <button
        ref={ref}
        type="button"
        className={styles.catcher}
        onKeyDown={(event) => {
          // The dialog's own Escape and Tab never see a key caught here.
          event.preventDefault();
          event.stopPropagation();
          if (event.repeat) return;
          if (event.code === 'Escape' || event.key === 'Escape') {
            onCancel();
            return;
          }
          if (isModifierKey(event.code)) {
            held.current = event.code;
            return;
          }
          held.current = null;
          const key = keyFromCode(event.code);
          if (key !== null) onKey(key, modifierOf(event));
        }}
        onKeyUp={(event) => {
          event.preventDefault();
          if (held.current !== event.code) return;
          held.current = null;
          const key = keyFromCode(event.code);
          if (key !== null) onKey(key, null);
        }}
        onMouseDown={(event) => {
          event.preventDefault();
          const key = keyFromButton(event.button);
          if (key !== null) onKey(key, modifierOf(event));
        }}
        onContextMenu={(event) => {
          event.preventDefault();
        }}
        onBlur={onCancel}
      >
        {t.press}
      </button>
    </span>
  );
}

function Row({
  action,
  editing,
  view,
  locked,
  onEdit,
  onCancel,
  onSet,
  onClear,
}: {
  action: KeyAction;
  editing: Editing | null;
  view: KeyConflictsView;
  locked: boolean;
  onEdit: () => void;
  onCancel: () => void;
  onSet: (key: string, modifier: Modifier | null, anyway: boolean) => void;
  onClear: () => void;
}) {
  const name = actionName(action);
  const owner = ownerName(action);
  const mine = editing !== null && editing.action === action.id ? editing : null;
  return (
    <li className={styles.row}>
      <div className={styles.line}>
        <span className={styles.action}>
          <span>{name}</span>
          {owner !== null && <span className={styles.muted}>{owner}</span>}
        </span>
        {mine?.step === 'press' ? (
          <Catcher
            modifiers={view.modifiers}
            onKey={(key, modifier) => {
              onSet(key, modifier, false);
            }}
            onCancel={onCancel}
          />
        ) : mine?.step === 'taken' ? (
          <kbd className={styles.cap}>{keyLabel(mine.key, mine.modifier)}</kbd>
        ) : (
          <span className={styles.buttons}>
            <Button
              size="small"
              variant="ghost"
              aria-label={t.clearFor({ name })}
              aria-disabled={locked || undefined}
              onClick={() => {
                if (!locked) onClear();
              }}
            >
              {t.clear}
            </Button>
            <Button
              size="small"
              aria-label={t.changeFor({ name })}
              aria-disabled={locked || undefined}
              onClick={() => {
                if (!locked) onEdit();
              }}
            >
              {t.change}
            </Button>
          </span>
        )}
      </div>
      {mine?.step === 'taken' && (
        <div className={styles.taken}>
          <p className={styles.takenText} role="status">
            <Icon name="warn" size={16} />
            <span>
              {t.taken({
                key: isolated(keyLabel(mine.key, mine.modifier)),
                list: takenList(mine.taken),
              })}
            </span>
          </p>
          <span className={styles.takenButtons}>
            <Button size="small" onClick={onEdit}>
              {t.other}
            </Button>
            <Button
              size="small"
              variant="primary"
              aria-disabled={locked || undefined}
              onClick={() => {
                if (!locked) onSet(mine.key, mine.modifier, true);
              }}
            >
              {t.anyway}
            </Button>
          </span>
        </div>
      )}
    </li>
  );
}

function Group({
  conflict,
  children,
  locked,
  onFine,
}: {
  conflict: KeyConflict;
  children: ReactNode;
  locked: boolean;
  onFine: () => void;
}) {
  const label = keyLabel(conflict.key, conflict.modifier);
  return (
    <li className={styles.group}>
      <div className={styles.groupHead}>
        <kbd className={styles.cap}>{label}</kbd>
        <Button
          size="small"
          variant="ghost"
          aria-label={t.fineFor({ key: label })}
          aria-disabled={locked || undefined}
          onClick={() => {
            if (!locked) onFine();
          }}
        >
          {t.fine}
        </Button>
      </div>
      <ul className={styles.rows}>{children}</ul>
    </li>
  );
}

/** The list by key: change, clear, "Not in the way". */
function ConflictsDialog({
  instanceId,
  view,
  running,
  onView,
  onClose,
}: {
  instanceId: string;
  view: KeyConflictsView;
  running: boolean;
  onView: (view: KeyConflictsView) => void;
  onClose: () => void;
}) {
  const [editing, setEditing] = useState<Editing | null>(null);
  const [pending, setPending] = useState(false);
  // "Done" takes the focus: a stray Enter changes no key.
  const done = useRef<HTMLButtonElement>(null);
  const [error, setError] = useState<string | null>(null);
  const locked = running || view.running || view.locked || pending;

  const run = async (work: () => Promise<void>) => {
    if (pending) return;
    setPending(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(describeIpcError(e));
    } finally {
      setPending(false);
    }
  };

  const set = (action: string, key: string | null, modifier: Modifier | null, anyway: boolean) =>
    run(async () => {
      const answer = await ipc.keySet({
        instanceId,
        action,
        key,
        modifier,
        anyway,
      });
      if (answer.view !== null) {
        setEditing(null);
        onView(answer.view);
      } else if (key !== null) {
        setEditing({ action, step: 'taken', key, modifier, taken: answer.taken });
      }
    });

  return (
    <Dialog title={t.title} onClose={onClose} wide initialFocus={done}>
      <div className={styles.dialog}>
        {running || view.running ? (
          <Notice tone="info">{t.runningHint}</Notice>
        ) : view.locked ? (
          <Notice tone="info">{t.lockedHint}</Notice>
        ) : (
          <p className={styles.muted}>{t.intro}</p>
        )}
        {view.conflicts.length === 0 ? (
          <p>{t.none}</p>
        ) : (
          <ul className={styles.groups}>
            {view.conflicts.map((conflict) => (
              <Group
                key={`${conflict.key}:${conflict.modifier ?? ''}`}
                conflict={conflict}
                locked={locked}
                onFine={() => {
                  void run(async () => {
                    setEditing(null);
                    onView(
                      await ipc.keyFine({
                        instanceId,
                        key: conflict.key,
                        modifier: conflict.modifier,
                      }),
                    );
                  });
                }}
              >
                {conflict.actions.map((action) => (
                  <Row
                    key={action.id}
                    action={action}
                    editing={editing}
                    view={view}
                    locked={locked}
                    onEdit={() => {
                      setError(null);
                      setEditing({ action: action.id, step: 'press' });
                    }}
                    onCancel={() => {
                      setEditing((now) =>
                        now?.action === action.id && now.step === 'press' ? null : now,
                      );
                    }}
                    onSet={(key, modifier, anyway) => {
                      void set(action.id, key, modifier, anyway);
                    }}
                    onClear={() => {
                      setEditing(null);
                      void set(action.id, null, null, false);
                    }}
                  />
                ))}
              </Group>
            ))}
          </ul>
        )}
        {view.fine > 0 && <p className={styles.muted}>{t.fineCount({ count: view.fine })}</p>}
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={styles.foot}>
          <Button ref={done} variant="primary" onClick={onClose}>
            {t.done}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/**
 * "Key conflicts: 3" under an installation's facts, only while one key does
 * two things in its game; "View" opens the list by key. Shown for an installed one.
 */
export function KeyConflictsCard({
  instance,
  running,
}: {
  instance: InstanceSummary;
  running: boolean;
}) {
  const [view, setView] = useState<KeyConflictsView | null>(null);
  const [open, setOpen] = useState(false);
  const id = instance.id;
  const lastPlayed = instance.lastPlayedAt;

  useEffect(() => {
    let live = true;
    ipc.keyConflicts(id).then(
      (answer) => {
        if (live) setView(answer);
      },
      () => {
        if (live) setView(null);
      },
    );
    return () => {
      live = false;
    };
  }, [id, running, lastPlayed]);

  const count = view?.conflicts.length ?? 0;
  useEffect(() => {
    if (count > 0 && !counted.has(id)) {
      counted.add(id);
      void ipc.keyConflictsShown().catch(() => undefined);
    }
  }, [count, id]);

  if (view === null || (count === 0 && !open)) return null;
  const busy = running || view.running;
  return (
    <OptionRow
      icon="warn"
      warn
      title={t.line({ count })}
      titleId={`keys-${id}`}
      end={
        <Button
          size="small"
          onClick={() => {
            setOpen(true);
          }}
        >
          {t.view}
        </Button>
      }
      after={
        open && (
          <ConflictsDialog
            instanceId={id}
            view={view}
            running={running}
            onView={setView}
            onClose={() => {
              setOpen(false);
            }}
          />
        )
      }
    >
      <p>{busy ? t.runningHint : t.lineHint}</p>
    </OptionRow>
  );
}
