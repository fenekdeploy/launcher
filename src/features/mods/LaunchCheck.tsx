import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import type { InstanceSummary, ModsSetProblem } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onLaunchQuestion, type LaunchQuestion } from '../../lib/launchCheck';
import { strings } from '../../lib/strings';
import { FixableProblems } from './FixableProblems';
import { Problems } from './Problems';

/**
 * Asks before a launch when the mods' own files say the game may not start
 * put in from the catalog what is missing, start anyway, look at the
 * mods, or not now.
 */
export function LaunchCheck({
  instances,
  onOpenMods,
}: {
  instances: InstanceSummary[];
  onOpenMods: (instanceId: string) => void;
}) {
  const t = strings.mods.launchCheck;
  const [question, setQuestion] = useState<LaunchQuestion | null>(null);
  // The jars read again after mods went in from here, for this question.
  const [now, setNow] = useState<{ for: LaunchQuestion; problems: ModsSetProblem[] } | null>(null);
  useEffect(() => onLaunchQuestion(setQuestion), []);
  if (question === null) return null;
  const problems = now?.for === question ? now.problems : question.problems;
  const instance = instances.find((i) => i.id === question.instanceId);
  const decline = () => {
    question.answer(false);
  };
  const recheck = () => {
    ipc
      .modsCheck(question.instanceId)
      .then((found) => {
        setNow({ for: question, problems: found });
      })
      .catch(() => undefined);
  };
  const clear = problems.length === 0;
  // Only versions known to break the game: their own title, and the button that
  // puts them right starts the game once they are.
  const known = !clear && problems.every((p) => p.kind === 'known_broken');
  const start = () => {
    question.answer(true);
  };
  if (known && instance !== undefined) {
    return (
      <Dialog title={t.knownTitle} onClose={decline} help={t.knownHelp}>
        <FixableProblems
          instance={instance}
          problems={problems}
          plain
          onChanged={() => {
            ipc
              .modsCheck(question.instanceId)
              .then((found) => {
                if (found.length === 0) start();
                else setNow({ for: question, problems: found });
              })
              .catch(() => undefined);
          }}
          known={{
            actions: (
              <>
                <Button size="small" onClick={start}>
                  {t.start}
                </Button>
                <Button variant="ghost" size="small" onClick={decline}>
                  {t.cancel}
                </Button>
              </>
            ),
          }}
        />
      </Dialog>
    );
  }
  return (
    <Dialog title={clear ? t.fixedTitle : t.title} onClose={decline}>
      {clear ? (
        <p className={dialog.hint}>{t.fixed}</p>
      ) : instance === undefined ? (
        <Problems problems={problems} plain />
      ) : (
        <FixableProblems instance={instance} problems={problems} plain onChanged={recheck} />
      )}
      <div className={dialog.actions}>
        <Button
          variant="primary"
          size="small"
          onClick={() => {
            question.answer(true);
          }}
        >
          {clear ? t.play : t.start}
        </Button>
        {!clear && (
          <Button
            size="small"
            onClick={() => {
              question.answer(false);
              onOpenMods(question.instanceId);
            }}
          >
            {t.openMods}
          </Button>
        )}
        <Button variant="ghost" size="small" onClick={decline}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
