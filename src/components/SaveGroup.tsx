import { useCallback, useMemo, useRef, useState, type ReactNode } from 'react';
import { useUnsaved } from '../lib/unsaved';
import { SaveBar } from './SaveBar';
import { GroupContext, type PartActions, type PartState, type Registry } from './saveGroupContext';

/**
 * The forms of one settings section with one Save: each form keeps its own
 * values and says whether they changed; the bar under them saves every changed form in
 * order, stopping at the first that fails, and leaving the section asks first.
 */
export function SaveGroup({
  children,
  disabled = false,
}: {
  children: ReactNode;
  /** Saving cannot happen now (settings are read only). */
  disabled?: boolean;
}) {
  const [parts, setParts] = useState<Record<string, PartState>>({});
  // In the order the forms came: the order they save in.
  const actions = useRef(new Map<string, PartActions>());
  const [saving, setSaving] = useState(false);
  // A second press while one save runs waits for nothing: it is the same save.
  const running = useRef(false);

  const saveAll = useCallback(async () => {
    if (running.current) return false;
    running.current = true;
    setSaving(true);
    try {
      for (const part of actions.current.values()) {
        if (!(await part.save())) return false;
      }
      return true;
    } finally {
      running.current = false;
      setSaving(false);
    }
  }, []);
  const discardAll = useCallback(() => {
    for (const part of actions.current.values()) part.discard();
  }, []);

  const registry = useMemo<Registry>(
    () => ({
      set: (id, state) => {
        setParts((now) => {
          const before = now[id];
          if (
            before?.dirty === state.dirty &&
            before.pending === state.pending &&
            before.error === state.error
          )
            return now;
          return { ...now, [id]: state };
        });
      },
      actions: (id, part) => {
        actions.current.set(id, part);
      },
      remove: (id) => {
        actions.current.delete(id);
        setParts((now) => {
          if (!(id in now)) return now;
          const rest = { ...now };
          Reflect.deleteProperty(rest, id);
          return rest;
        });
      },
      saveAll,
    }),
    [saveAll],
  );

  const states = Object.values(parts);
  const dirty = states.some((part) => part.dirty);
  const pending = saving || states.some((part) => part.pending);
  const error = states.find((part) => part.error !== null)?.error ?? null;
  useUnsaved(dirty, { save: saveAll, discard: discardAll });

  return (
    <GroupContext.Provider value={registry}>
      {children}
      <SaveBar
        dirty={dirty}
        pending={pending}
        error={error}
        disabled={disabled}
        onSave={() => {
          void saveAll();
        }}
        onDiscard={discardAll}
      />
    </GroupContext.Provider>
  );
}
