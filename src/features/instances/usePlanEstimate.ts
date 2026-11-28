import { useEffect, useState } from 'react';
import type { LoaderChoice, PlanSummary } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/** How long the choice rests before its download is counted. */
const SETTLE_MS = 400;

/** The plans counted this run, by choice: a choice seen before shows its last count at
 * once while it is counted again, so the summary does not empty and fill. */
const counted = new Map<string, PlanSummary>();

/** Forgets the plans counted this run (tests start afresh). */
export function forgetPlans() {
  counted.clear();
}

export interface PlanEstimate {
  /** The plan for the current choice; null while it is counted or could not be. */
  plan: PlanSummary | null;
  /** Counting failed (offline, the catalog is down): the size is shown as unknown. */
  failed: boolean;
}

/**
 * What a new installation downloads, counted by itself once the version and loader
 * rest: an answer for an earlier choice is dropped.
 */
export function usePlanEstimate(
  versionId: string,
  loader: LoaderChoice | null,
  ready: boolean,
): PlanEstimate {
  const key = ready && versionId !== '' ? JSON.stringify([versionId, loader]) : '';
  const [found, setFound] = useState<{ key: string; plan: PlanSummary | null } | null>(null);
  useEffect(() => {
    if (key === '') return;
    let current = true;
    const timer = window.setTimeout(() => {
      const [version, chosen] = JSON.parse(key) as [string, LoaderChoice | null];
      ipc
        .previewInstallPlan(version, chosen)
        .then((plan) => {
          counted.set(key, plan);
          if (current) setFound({ key, plan });
        })
        .catch(() => {
          if (current) setFound({ key, plan: null });
        });
    }, SETTLE_MS);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [key]);
  const answer = found?.key === key ? found : null;
  if (answer === null)
    return { plan: (key === '' ? undefined : counted.get(key)) ?? null, failed: false };
  return { plan: answer.plan, failed: answer.plan === null };
}
