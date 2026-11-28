import { useState } from 'react';

type Values = Record<string, string | number | boolean | null>;

/**
 * A form's values against what is saved: only the fields the player touched
 * are held; every other field shows what is saved now, so a change the launcher makes
 * meanwhile (automatic memory, another window) comes through without overwriting what
 * the player typed.
 */
export function useDraft<T extends Values>(saved: T) {
  const [edits, setEdits] = useState<Partial<T>>({});
  // A field that holds what is saved follows it again (typed back, or saved).
  const same = (Object.keys(edits) as (keyof T)[]).filter((key) => edits[key] === saved[key]);
  if (same.length > 0) {
    const rest = { ...edits };
    for (const key of same) Reflect.deleteProperty(rest, key);
    setEdits(rest);
  }
  const values: T = { ...saved, ...edits };
  const changed = (key: keyof T) => key in edits && edits[key] !== saved[key];
  const dirty = (Object.keys(edits) as (keyof T)[]).some(changed);
  return {
    values,
    dirty,
    changed,
    /** Sets fields; one set back to what is saved stops counting as changed. */
    set: (patch: Partial<T>) => {
      setEdits((now) => ({ ...now, ...patch }));
    },
    /** Lets fields follow what is saved again. */
    drop: (...keys: (keyof T)[]) => {
      setEdits((now) => {
        const rest = { ...now };
        for (const key of keys) Reflect.deleteProperty(rest, key);
        return rest;
      });
    },
    discard: () => {
      setEdits({});
    },
    /** After a save: the fields sent follow what is saved again, unless edited since. */
    settle: (sent: Partial<T>) => {
      setEdits((now) => {
        const rest = { ...now };
        for (const key of Object.keys(sent) as (keyof T)[]) {
          if (rest[key] === sent[key]) Reflect.deleteProperty(rest, key);
        }
        return rest;
      });
    },
  };
}
