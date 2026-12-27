import { useEffect, useState } from 'react';
import type { SafetyPrompt } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onSafetyLaunchQuestion, type SafetyLaunchQuestion } from '../../lib/launchCheck';
import { ModSafetyDialog } from './ModSafetyDialog';

/** The question's files split in two asks: the ones the catalog blocks first, then the
 * ones only the structure check flagged, each with its own choices. */
function safetySteps(prompt: SafetyPrompt): SafetyPrompt[] {
  const blocked = prompt.files.filter((file) => file.level === 'blocked');
  const rest = prompt.files.filter((file) => file.level !== 'blocked');
  if (blocked.length === 0 || rest.length === 0) return [prompt];
  const restLevel = rest.some((file) => file.level === 'structuralRisk')
    ? 'structuralRisk'
    : (rest[0]?.level ?? prompt.level);
  return [
    { ...prompt, level: 'blocked', files: blocked },
    { ...prompt, level: restLevel, files: rest },
  ];
}

/**
 * Global pre-launch safety gate mounted alongside `LaunchCheck` in `App.tsx`:
 * intercepts blocked or structurally risky local files placed directly into `mods/`.
 */
export function LaunchSafetyCheck() {
  const [question, setQuestion] = useState<SafetyLaunchQuestion | null>(null);
  const [step, setStep] = useState(0);
  useEffect(
    () =>
      onSafetyLaunchQuestion((next) => {
        setStep(0);
        setQuestion(next);
      }),
    [],
  );
  if (question === null) return null;

  const steps = safetySteps(question.prompt);
  const prompt = steps[Math.min(step, steps.length - 1)] ?? question.prompt;
  const sha1s = prompt.files.map((file) => file.sha1);

  return (
    <ModSafetyDialog
      key={step}
      mode="prelaunch"
      prompt={prompt}
      onClose={() => {
        question.answer(false);
      }}
      onResolve={async (action) => {
        if (action === 'cancel') {
          question.answer(false);
          return;
        }
        await ipc.modsSafetyResolvePrelaunch(prompt.instanceId, action, sha1s);
        if (step + 1 < steps.length) setStep(step + 1);
        else question.answer(true);
      }}
    />
  );
}
