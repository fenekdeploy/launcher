import { useContext, useEffect, useId, useLayoutEffect, useRef } from 'react';
import { GroupContext, type PartActions, type PartState } from './saveGroupContext';

/**
 * One form of a section's SaveGroup: tells the bar whether it changed, is saving or
 * failed, and gives it Save and Discard. Returns what Enter in a field does.
 */
export function useSavePart(
  state: PartState,
  part: PartActions,
): { submit: () => void; inGroup: boolean } {
  const registry = useContext(GroupContext);
  const id = useId();
  const latest = useRef(part);
  useLayoutEffect(() => {
    latest.current = part;
  });
  useLayoutEffect(() => {
    if (registry === null) return;
    registry.actions(id, {
      save: () => latest.current.save(),
      discard: () => {
        latest.current.discard();
      },
    });
    return () => {
      registry.remove(id);
    };
  }, [registry, id]);
  const { dirty, pending, error } = state;
  useEffect(() => {
    registry?.set(id, { dirty, pending, error });
  }, [registry, id, dirty, pending, error]);
  return {
    submit: () => {
      if (registry === null) void latest.current.save();
      else void registry.saveAll();
    },
    inGroup: registry !== null,
  };
}
