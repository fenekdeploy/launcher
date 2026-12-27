import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, ModsChanges, ModsYoursChoice } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPackQuestion, type PackQuestion } from '../../lib/launchCheck';
import { strings } from '../../lib/strings';
import { PackChanges } from './PackChanges';
import { PackDialog } from './PackDialog';
import { PackYours } from './PackYours';
import { startYours, yoursPicks } from './yoursPicks';
import { onPhone } from '../instances/onPhone';
import styles from './Mods.module.css';

/**
 * "The modpack was updated" (stage 3): Play of an installation whose pack has a new
 * version by its code asks once per version, with what it changes. "Update and play"
 * puts it in and starts; "Play as it is" starts as it is and is not asked about this version
 * again. With "Update without asking" on, the update starts at once, after only
 * the question about risky mods, if it has any. "First on a
 * duplicate" puts the update into a duplicate made first and starts that one;
 * the installation the player chose stays as it was. "Your mods" lists the mods
 * the player added themselves, with what the update does to each.
 */
export function PackUpdatePrompt({ instances }: { instances: InstanceSummary[] }) {
  const [question, setQuestion] = useState<PackQuestion | null>(null);
  useEffect(() => onPackQuestion(setQuestion), []);
  const instance =
    question === null ? undefined : instances.find((i) => i.id === question.instanceId);
  // An installation the window does not have yet starts as it is.
  const missing = question !== null && instance === undefined;
  useEffect(() => {
    if (missing) question.answer(true);
  }, [missing, question]);
  if (question === null || instance === undefined) return null;
  return (
    <Prompt
      key={`${question.instanceId}-${question.due.version.id}`}
      question={question}
      instance={instance}
    />
  );
}

function Prompt({ question, instance }: { question: PackQuestion; instance: InstanceSummary }) {
  const t = strings.mods.packUpdate;
  const hintId = useId();
  const { due } = question;
  const [changes, setChanges] = useState<ModsChanges | 'failed' | null>(null);
  const [auto, setAuto] = useState(due.auto);
  const [updating, setUpdating] = useState(false);
  const [onDuplicate, setOnDuplicate] = useState(false);
  const [yoursPicked, setYoursPicked] = useState<Record<string, ModsYoursChoice>>({});

  // The game starts by itself after the update: the question about risky mods comes now,
  // as before any Play, and once however often the button is pressed.
  const asked = useRef(false);
  const go = useCallback(() => {
    if (asked.current) return;
    asked.current = true;
    void ipc.modsSafeToStart(instance.id).then((safe) => {
      if (safe) setUpdating(true);
      else question.answer(false);
    });
  }, [instance.id, question]);
  useEffect(() => {
    if (due.auto) go();
  }, [due.auto, go]);

  useEffect(() => {
    if (due.auto) return undefined;
    let live = true;
    ipc
      .modsPackChanges(instance.id, due.version.id)
      .then((found) => {
        if (!live) return;
        setChanges(found);
        setYoursPicked(startYours(found.yours));
      })
      .catch(() => {
        if (live) setChanges('failed');
      });
    return () => {
      live = false;
    };
  }, [instance.id, due.version.id, due.auto]);

  const playAsIs = () => {
    // The answer is kept on a best-effort basis: the game starts either way.
    void ipc
      .modsPackAnswer({ instanceId: instance.id, declined: due.version.id, auto })
      .catch(() => undefined)
      .finally(() => {
        question.answer(true);
      });
  };
  const update = () => {
    if (asked.current) return;
    if (auto !== due.auto) {
      void ipc.modsPackAnswer({ instanceId: instance.id, auto }).catch(() => undefined);
    }
    go();
  };
  // The update now runs in Downloads with `launchAfter: true`, so the launcher
  // starts the game automatically once the update (and any new MC/loader) finishes.
  const updated = (id: string) => {
    if (id !== instance.id) {
      void ipc.setAppSettings({ selectedInstanceId: id }).catch(() => undefined);
    }
    question.answer(false);
  };

  if (updating) {
    return (
      <PackDialog
        title={instance.displayName}
        version={due.version}
        updating={instance}
        share={due.code}
        autoStart
        duplicate={onDuplicate}
        yours={
          changes !== null && changes !== 'failed' && changes.yours.length > 0
            ? yoursPicks(changes.yours, yoursPicked)
            : null
        }
        onClose={() => {
          question.answer(false);
        }}
        onDone={updated}
      />
    );
  }

  if (due.auto) return null;
  return (
    <Dialog
      title={t.title}
      describedBy={hintId}
      screen={onPhone()}
      wide={changes !== null && changes !== 'failed' && changes.yours.length > 0}
      onClose={() => {
        question.answer(false);
      }}
    >
      <p id={hintId}>{t.hint({ name: instance.displayName })}</p>
      {changes === null && <p role="status">{t.loading}</p>}
      {changes === 'failed' && <Notice tone="info">{t.unknown}</Notice>}
      {changes !== null && changes !== 'failed' && (
        <>
          <PackChanges changes={changes} />
          <PackYours
            yours={changes.yours}
            game={changes.game?.to ?? null}
            picked={yoursPicked}
            onPick={(path, choice) => {
              setYoursPicked((now) => ({ ...now, [path]: choice }));
            }}
          />
        </>
      )}
      <label className={[forms.choice, styles.packAuto].join(' ')}>
        <input
          type="checkbox"
          checked={auto}
          onChange={(event) => {
            setAuto(event.target.checked);
          }}
        />
        {t.auto}
      </label>
      <div className={dialog.actions}>
        <Button variant="primary" size="small" onClick={update}>
          {t.update}
        </Button>
        <Button size="small" onClick={playAsIs}>
          {t.playAsIs}
        </Button>
      </div>
      <div className={dialog.links}>
        <Button
          variant="ghost"
          size="small"
          onClick={() => {
            if (!asked.current) setOnDuplicate(true);
            update();
          }}
        >
          {strings.duplicateInstance.firstOnDuplicate}
        </Button>
      </div>
    </Dialog>
  );
}
