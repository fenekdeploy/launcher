import { hasPlayer } from '../features/accounts/players';
import type { AppSnapshot, HintScreen, Onboarding, OnboardingTask } from './contracts';
import { ipc } from './ipc';

/**
 * The welcome at the first start: open until it is gone through, while nobody
 * is set to play or there is no installation. Someone who already plays here never
 * sees it.
 */
export function welcomeOpen(snapshot: AppSnapshot): boolean {
  const { settings } = snapshot;
  if (!settings.writable || settings.onboarding.welcomeDone) return false;
  return !hasPlayer(snapshot.account, null) || snapshot.instances.length === 0;
}

/** The first start as the core last sent it; the app keeps it up to date. */
let known: Onboarding | null = null;

export function noteOnboarding(onboarding: Onboarding | null): void {
  known = onboarding;
}

/**
 * Marks a step of «Where to start» done while the list is shown. Only a
 * convenience: a failure is let go, and the step can be done again.
 */
export function markStep(task: OnboardingTask): void {
  if (known === null || !known.checklist || known.done.includes(task)) return;
  known = { ...known, done: [...known.done, task] };
  void ipc.setAppSettings({ onboarding: { done: task } }).catch(() => undefined);
}

/** A one-time hint was read; unknown before the core first answers. */
export function hintSeen(screen: HintScreen): boolean {
  return known?.hintsSeen.includes(screen) ?? false;
}

/** Marks a one-time hint read. Only a convenience: a failure shows it again. */
export function markHint(screen: HintScreen): void {
  if (known?.hintsSeen.includes(screen) === true) return;
  if (known !== null) known = { ...known, hintsSeen: [...known.hintsSeen, screen] };
  void ipc.setAppSettings({ onboarding: { hintSeen: screen } }).catch(() => undefined);
}
