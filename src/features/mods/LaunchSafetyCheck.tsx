import { useEffect, useState } from 'react';
import { ipc } from '../../lib/ipc';
import { onSafetyLaunchQuestion, type SafetyLaunchQuestion } from '../../lib/launchCheck';
import { ModSafetyDialog } from './ModSafetyDialog';

/**
 * Global pre-launch safety gate mounted alongside `LaunchCheck` in `App.tsx`:
 * intercepts blocked or structurally risky local files placed directly into `mods/`.
 */
export function LaunchSafetyCheck() {
  const [question, setQuestion] = useState<SafetyLaunchQuestion | null>(null);
  useEffect(() => onSafetyLaunchQuestion(setQuestion), []);
  if (question === null) return null;

  const sha1s = question.prompt.files.map((file) => file.sha1);

  return (
    <ModSafetyDialog
      mode="prelaunch"
      prompt={question.prompt}
      onClose={() => {
        question.answer(false);
      }}
      onResolve={async (action) => {
        if (action === 'cancel') {
          question.answer(false);
          return;
        }
        await ipc.modsSafetyResolvePrelaunch(question.prompt.instanceId, action, sha1s);
        question.answer(true);
      }}
    />
  );
}
