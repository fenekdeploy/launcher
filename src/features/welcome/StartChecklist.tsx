import { onPhone } from '../instances/onPhone';
import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import type { AppSnapshot, OnboardingTask, SettingsPatch } from '../../lib/contracts';
import { progressPercent } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { defaultPlayer, hasPlayer, playerName } from '../accounts/players';
import styles from './Start.module.css';

/** A step of «Where to start»: the first two are read from the launcher itself. */
export type StartTask = 'nick' | 'install' | OnboardingTask;

interface Row {
  task: StartTask;
  done: boolean;
  title: string;
  text: string;
  action: string;
  progress: number | null;
}

function rows(snapshot: AppSnapshot): Row[] {
  const t = strings.welcome.checklist;
  const { account, instances, settings } = snapshot;
  const named = hasPlayer(account, null);
  const ready = instances.find((instance) => instance.health === 'ready');
  const running = snapshot.activeOperation;
  const loading =
    ready === undefined && running?.kind === 'install'
      ? instances.find((instance) => instance.id === running.instanceId)
      : undefined;
  const percent = loading === undefined ? null : progressPercent(snapshot.operationProgress);
  const done = (task: OnboardingTask) => settings.onboarding.done.includes(task);
  return [
    {
      task: 'nick',
      done: named,
      title: t.nickTitle,
      text: named ? t.nickDone({ name: isolate(playerName(defaultPlayer(account))) }) : t.nickTodo,
      action: t.openAccounts,
      progress: null,
    },
    {
      task: 'install',
      done: ready !== undefined,
      title: t.installTitle,
      text:
        ready !== undefined
          ? t.installDone({ name: isolate(ready.displayName) })
          : loading !== undefined
            ? t.installLoading({ name: isolate(loading.displayName), percent: percent ?? 0 })
            : t.installTodo,
      action: t.openInstallations,
      progress: loading === undefined ? null : (percent ?? 0),
    },
    {
      task: 'mod',
      done: done('mod'),
      title: t.modTitle,
      text: t.modText,
      action: t.openMods,
      progress: null,
    },
    {
      task: 'skin',
      done: done('skin'),
      title: t.skinTitle,
      text: t.skinText,
      action: t.tryOn,
      progress: null,
    },
    {
      task: 'world',
      done: done('world'),
      title: t.worldTitle,
      text: t.worldText,
      action: t.openWorlds,
      progress: null,
    },
    {
      task: 'theme',
      done: done('theme'),
      title: t.themeTitle,
      text: t.themeText,
      action: t.chooseTheme,
      progress: null,
    },
  ];
}

/**
 * «Where to start» above the feed after the welcome: six first things, each
 * marked done as it is done. It is one line that opens into every step; Hide puts it
 * away for good.
 */
export function StartChecklist({
  snapshot,
  onGo,
}: {
  snapshot: AppSnapshot;
  /** Opens the screen where the task is done. */
  onGo: (task: StartTask) => void;
}) {
  const t = strings.welcome.checklist;
  const hide = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const onHide = () => {
    if (!hide.pending) void hide.run({ onboarding: { checklist: false } });
  };
  const list = rows(snapshot);
  const count = list.filter((row) => row.done).length;
  const counted = t.count({ done: count, count: list.length });
  const left = list.find((row) => !row.done);
  const [open, setOpen] = useState(false);
  const problem = hide.error !== null && <Notice tone="danger">{hide.error}</Notice>;

  // One line: how far, the next thing and its button; a press on the line opens every
  // step.
  const listId = useId();
  return (
    <>
      <section className={styles.strip} aria-label={t.title}>
        <div className={styles.stripHead}>
          {left === undefined ? (
            <span className={styles.stripToggle}>
              <span className={styles.check}>
                <Icon name="check" size={14} />
              </span>
              <strong>{t.allDone}</strong>
            </span>
          ) : (
            <button
              type="button"
              className={styles.stripToggle}
              aria-expanded={open}
              aria-controls={listId}
              onClick={() => {
                setOpen(!open);
              }}
            >
              <span className={styles.check}>
                <Icon name="checklist" size={14} />
              </span>
              <strong>{t.title}</strong>
              <span className={styles.bar} aria-hidden="true">
                <span style={{ inlineSize: `${String((count / list.length) * 100)}%` }} />
              </span>
              <span className={styles.count}>{counted}</span>
              <Icon
                name="chev"
                size={16}
                className={[styles.chev, open && styles.chevOpen].filter(Boolean).join(' ')}
              />
            </button>
          )}
          {left !== undefined && !open && !onPhone() && (
            <span className={styles.stripLeft}>
              {left.progress === null ? t.left({ task: left.title }) : left.text}
            </span>
          )}
          <span className={styles.stripTools}>
            {left !== undefined &&
              !open &&
              !(onPhone() && left.progress === null) &&
              (left.progress === null ? (
                <Button
                  size="small"
                  onClick={() => {
                    onGo(left.task);
                  }}
                >
                  {left.action}
                </Button>
              ) : (
                <ProgressBar
                  className={styles.stripProgress}
                  value={left.progress}
                  label={left.text}
                />
              ))}
            <Button
              size="small"
              variant="ghost"
              aria-label={t.hideShort}
              title={t.hideShort}
              aria-disabled={hide.pending || undefined}
              onClick={onHide}
            >
              <Icon name="x" size={16} />
            </Button>
          </span>
        </div>
        {/* A phone: the next thing as one wide line to tap, under the title. */}
        {onPhone() && left !== undefined && !open && left.progress === null && (
          <button
            type="button"
            className={styles.nextRow}
            title={left.action}
            onClick={() => {
              onGo(left.task);
            }}
          >
            <span className={styles.nextTitle}>{left.title}</span>
            <span className={styles.nextAction}>{left.action}</span>
            <Icon name="chevr" size={16} mirror className={styles.nextChev} />
          </button>
        )}
        {open && left !== undefined && (
          <ul id={listId} className={styles.tasks}>
            {list.map((row) => (
              <li
                key={row.task}
                className={[styles.task, row.done && styles.done].filter(Boolean).join(' ')}
              >
                {row.done ? (
                  <span className={styles.check}>
                    <Icon name="check" size={14} />
                  </span>
                ) : (
                  <span className={styles.todo} aria-hidden="true" />
                )}
                <span className={styles.text}>
                  <strong>{row.title}</strong>
                  {row.progress !== null && <ProgressBar value={row.progress} label={row.text} />}
                  <span>{row.text}</span>
                </span>
                {!row.done && row.progress === null && (
                  <Button
                    size="small"
                    onClick={() => {
                      onGo(row.task);
                    }}
                  >
                    {row.action}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
      </section>
      {problem}
    </>
  );
}
