import { useEffect, useState } from 'react';
import { MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import buttonStyles from '../../components/Button.module.css';
import { Icon } from '../../components/Icon';
import type { FenekAct, InstanceSummary } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { gameLabel } from '../instances/loaderLabel';
import styles from './Friends.module.css';
import {
  type ActContext,
  type ActDone,
  type ActHands,
  actLook,
  actPick,
  namedInstance,
  runAct,
} from './fenekActions';

const t = strings.friends.fenek.act;

type Stage =
  | { step: 'ready' }
  | { step: 'busy' }
  | { step: 'done'; done: ActDone }
  | { step: 'failed'; why: string };

/**
 * What one of Fenek's answers offers to do: what pressing does and where, then
 * "Do it"; once done, what changed and "Undo" while the chat is open, which brings the
 * card back. The launcher checks the action again when it is pressed; one that cannot be
 * done says why, without a button.
 *
 * An action about an installation starts on the one chosen by Play; its name on the card
 * opens the others to choose from. An install offers only the installations the project
 * fits, and asks to choose one when the chosen one is not among them.
 */
export function FenekActCard({
  act,
  context,
  instances,
  hands,
}: {
  act: FenekAct;
  context: ActContext;
  /** Every installation of the launcher. */
  instances: readonly InstanceSummary[];
  hands: ActHands;
}) {
  const [stage, setStage] = useState<Stage>({ step: 'ready' });
  const [picked, setPicked] = useState(() => namedInstance(act, instances, context.instance));
  const pick = actPick(act, context);
  const [fitting, setFitting] = useState<readonly InstanceSummary[] | null>(null);
  const { project } = context;
  useEffect(() => {
    if (pick !== 'fitting' || project === null) return;
    let live = true;
    hands.fitting(project).then(
      (found) => {
        if (live) setFitting(found);
      },
      () => {
        if (live) setFitting([]);
      },
    );
    return () => {
      live = false;
    };
    // Looked up once for the card.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const choices = pick === 'any' ? instances : pick === 'fitting' ? (fitting ?? []) : [];
  const instance =
    pick === null ? context.instance : (choices.find((i) => i.id === picked?.id) ?? null);
  const ctx = { ...context, instance };
  const look = actLook(act, ctx);
  const looking = pick === 'fitting' && fitting === null;
  const busy = stage.step === 'busy' || looking;

  const run = () => {
    setStage({ step: 'busy' });
    runAct(act, ctx, hands).then(
      (done) => {
        if (done !== null) {
          void ipc.statsFenek('act_done', act.kind).catch(() => undefined);
        }
        setStage(done === null ? { step: 'ready' } : { step: 'done', done });
      },
      (e: unknown) => {
        setStage({ step: 'failed', why: describeIpcError(e) });
      },
    );
  };

  const undo = (done: ActDone) => {
    if (done.undo === null) return;
    setStage({ step: 'busy' });
    done.undo().then(
      () => {
        void ipc.statsFenek('act_undo').catch(() => undefined);
        setStage({ step: 'ready' });
      },
      (e: unknown) => {
        setStage({ step: 'failed', why: describeIpcError(e) });
      },
    );
  };

  if (stage.step === 'done') {
    const { done } = stage;
    return (
      <div className={styles.fenekAct} role="status">
        <Icon name="check" size={20} className={styles.fenekActDone} />
        <span className={styles.fenekActText}>
          <span className={styles.fenekActWhat} dir="auto">
            {done.what}
          </span>
          <span className={styles.fenekActWhere}>{t.done}</span>
        </span>
        {done.undo !== null && (
          <Button
            size="small"
            variant="ghost"
            onClick={() => {
              undo(done);
            }}
          >
            {t.undo}
          </Button>
        )}
      </div>
    );
  }

  const none =
    pick === null || looking || choices.length > 0
      ? null
      : pick === 'fitting'
        ? t.installNoneFits({ title: project?.title ?? '' })
        : t.noInstallations;
  const blocked = stage.step === 'failed' ? stage.why : (none ?? look.blocked);
  const entries = choices.map((choice) => ({
    kind: 'item' as const,
    key: choice.id,
    label: choice.displayName,
    hint: gameLabel(choice),
    current: choice.id === instance?.id,
    onSelect: () => {
      setPicked(choice);
      setStage({ step: 'ready' });
    },
  }));
  const choosing = pick !== null && !looking && instance === null && choices.length > 0;
  // The installation's name opens the others when there are others.
  const switchable =
    stage.step !== 'failed' && none === null && instance !== null && choices.length > 1;
  const where = switchable ? (
    <>
      {look.blocked !== null && `${look.blocked} · `}
      <MoreMenu
        label={look.where}
        current={false}
        caret={false}
        entries={entries}
        buttonClassName={styles.fenekActPlace}
      />
    </>
  ) : (
    (blocked ?? look.where)
  );
  return (
    <div className={styles.fenekAct}>
      <Icon name={look.icon} size={20} className={styles.fenekActIcon} />
      <span className={styles.fenekActText}>
        <span className={styles.fenekActWhat} dir="auto">
          {look.what}
        </span>
        {where !== '' && (
          <span
            className={styles.fenekActWhere}
            dir="auto"
            role={blocked !== null ? 'alert' : undefined}
          >
            {where}
          </span>
        )}
      </span>
      {none !== null && pick === 'fitting' && project !== null && (
        <Button
          size="small"
          onClick={() => {
            hands.openProject(project);
          }}
        >
          {t.openProject}
        </Button>
      )}
      {choosing && (
        <MoreMenu
          label={t.chooseInstallation}
          current={false}
          entries={entries}
          buttonClassName={`${buttonStyles.button ?? ''} ${buttonStyles.primary ?? ''} ${buttonStyles.small ?? ''}`}
        />
      )}
      {none === null && !choosing && look.blocked === null && (
        <Button
          size="small"
          variant="primary"
          disabled={busy}
          aria-busy={busy || undefined}
          onClick={run}
        >
          {t.doIt}
        </Button>
      )}
    </div>
  );
}
