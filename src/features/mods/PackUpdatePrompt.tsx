import { useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, ModsChanges } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPackQuestion, type PackQuestion } from '../../lib/launchCheck';
import { strings } from '../../lib/strings';
import { PackChanges } from './PackChanges';
import { PackDialog } from './PackDialog';
import styles from './Mods.module.css';

/**
 * "The modpack was updated" (stage 3): Play of an installation whose pack has a new
 * version by its code asks once per version, with what it changes. "Update and play"
 * puts it in and starts; "Play as it is" starts as it is and is not asked about this version
 * again. With "Update without asking" on, the update starts at once. "First on a
 * duplicate" puts the update into a duplicate made first and starts that one;
 * the installation the player chose stays as it was.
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
  const [updating, setUpdating] = useState(due.auto);
  const [onDuplicate, setOnDuplicate] = useState(false);

  useEffect(() => {
    if (due.auto) return undefined;
    let live = true;
    ipc
      .modsPackChanges(instance.id, due.version.id)
      .then((found) => {
        if (live) setChanges(found);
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
    if (auto !== due.auto) {
      void ipc.modsPackAnswer({ instanceId: instance.id, auto }).catch(() => undefined);
    }
    setUpdating(true);
  };
  // After an update that moved the pack to another Minecraft version or loader, the
  // installation needs an install: it starts, and Play is pressed again after it. A
  // duplicate the update went into is selected and plays in place of the original.
  const updated = (id: string) => {
    const other = id !== instance.id;
    ipc
      .getAppSnapshot()
      .then(async (snapshot) => {
        const now = snapshot.instances.find((i) => i.id === id);
        if (other) {
          question.answer(false);
          await ipc.setAppSettings({ selectedInstanceId: id });
          if (now !== undefined && now.health === 'not_installed') await ipc.installInstance(id);
          else await ipc.launchGame(id);
        } else if (now !== undefined && now.health === 'not_installed') {
          void ipc.installInstance(instance.id).catch(() => undefined);
          question.answer(false);
        } else {
          question.answer(true);
        }
      })
      .catch(() => {
        question.answer(!other);
      });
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
        onClose={() => {
          question.answer(false);
        }}
        onDone={updated}
      />
    );
  }

  return (
    <Dialog
      title={t.title}
      describedBy={hintId}
      onClose={() => {
        question.answer(false);
      }}
    >
      <p id={hintId}>{t.hint({ name: instance.displayName })}</p>
      {changes === null && <p role="status">{t.loading}</p>}
      {changes === 'failed' && <Notice tone="info">{t.unknown}</Notice>}
      {changes !== null && changes !== 'failed' && <PackChanges changes={changes} />}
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
        <Button
          size="small"
          onClick={() => {
            setOnDuplicate(true);
            update();
          }}
        >
          {strings.duplicateInstance.firstOnDuplicate}
        </Button>
      </div>
    </Dialog>
  );
}
