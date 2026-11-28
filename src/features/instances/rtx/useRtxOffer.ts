import { useCallback, useEffect, useState } from 'react';
import type { LoaderVersion, RtxOffer, RtxVersion } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';

const t = strings.rtx;

/** What was read this run: the page and the entry come back at once while it asks anew. */
let kept: RtxOffer | null = null;

/** Forgets what was read (tests start afresh). */
export function forgetRtxOffer() {
  kept = null;
}

/** What this computer can run and what RTX Remix's install brings. */
export function useRtxOffer() {
  const [offer, setOffer] = useState<RtxOffer | null>(kept);
  const [failure, setFailure] = useState<{ attempt: number; text: string } | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let live = true;
    ipc
      .rtxCheck()
      .then((answer) => {
        kept = answer;
        if (live) setOffer(answer);
      })
      .catch((e: unknown) => {
        if (live) setFailure({ attempt, text: describeIpcError(e) });
      });
    return () => {
      live = false;
    };
  }, [attempt]);
  const retry = useCallback(() => {
    setAttempt((n) => n + 1);
  }, []);
  const error = offer === null && failure?.attempt === attempt ? failure.text : null;
  return { offer, error, retry };
}

/** `0.16.14` → [0, 16, 14]; anything but digits counts as 0. */
function parts(version: string): number[] {
  return version.split(/[.+-]/).map((p) => (/^\d+$/.test(p) ? Number(p) : 0));
}

/** Whether `version` is `lowest` or newer. */
export function atLeast(version: string, lowest: string): boolean {
  const a = parts(version);
  const b = parts(lowest);
  for (let i = 0; i < Math.max(a.length, b.length); i += 1) {
    const x = a[i] ?? 0;
    const y = b[i] ?? 0;
    if (x !== y) return x > y;
  }
  return true;
}

/** The Fabric Loader to install: the recommended one if new enough, else the newest
 * stable one that is. */
export function pickLoader(versions: readonly LoaderVersion[], lowest: string): string | null {
  const fit = versions.filter((v) => v.stable && atLeast(v.id, lowest));
  return (fit.find((v) => v.recommended) ?? fit[0])?.id ?? null;
}

/** What the player chose on the page. */
export interface RtxChoice {
  version: string;
  materials: boolean;
  world: boolean;
  reports: boolean;
}

/** The release by its version; the newest when it is not offered. */
export function versionOf(offer: RtxOffer, version: string): RtxVersion | undefined {
  return offer.versions.find((v) => v.version === version) ?? offer.versions[0];
}

/** What the install downloads for this choice, bytes: the mod unless it is here, and
 * the pack and the world the player keeps. */
export function downloadOf(release: RtxVersion, materials: boolean, world: boolean): number {
  return (
    (release.downloaded ? 0 : release.downloadBytes) +
    (materials ? (release.materialsBytes ?? 0) : 0) +
    (world ? (release.worldBytes ?? 0) : 0)
  );
}

/** "0.1.1 · newest" for the newest release, the version alone for the others. */
export function versionOptions(offer: RtxOffer) {
  return offer.versions.map((v, i) => ({
    value: v.version,
    label: i === 0 ? t.versionNewest({ version: v.version }) : v.version,
  }));
}
