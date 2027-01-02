import { useId, useState } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { Segmented } from '../../../components/Segmented';
import { Switch } from '../../../components/Switch';
import type {
  GameMode,
  GameRuleName,
  SaveDifficulty,
  WorldGameRules,
  WorldRules,
  WorldRulesChange,
  WorldRulesValues,
} from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { useCommand } from '../../../lib/useCommand';
import { whenText } from './saveLine';
import styles from './Saves.module.css';

const t = strings.details.saves;

const DIFFICULTIES: readonly SaveDifficulty[] = ['peaceful', 'easy', 'normal', 'hard'];
const MODES: readonly GameMode[] = ['survival', 'creative', 'adventure', 'spectator'];
/** The game rules the block shows, in this order. */
const GAME_RULES: readonly GameRuleName[] = [
  'keepInventory',
  'daylightCycle',
  'weatherCycle',
  'mobGriefing',
  'fireSpread',
  'immediateRespawn',
];

function valuesOf(rules: WorldRulesValues): WorldRulesValues {
  const { difficulty, locked, hardcore, cheats, mode, gameRules } = rules;
  return { difficulty, locked, hardcore, cheats, mode, gameRules };
}

function same(a: WorldRulesValues, b: WorldRulesValues): boolean {
  return (
    a.difficulty === b.difficulty &&
    a.locked === b.locked &&
    a.hardcore === b.hardcore &&
    a.cheats === b.cheats &&
    a.mode === b.mode &&
    GAME_RULES.every((name) => a.gameRules[name] === b.gameRules[name])
  );
}

/** The game rules that put `now` back to `target`; none when nothing differs. */
function rulesBack(
  target: WorldGameRules,
  now: WorldGameRules,
): Partial<Record<GameRuleName, boolean>> | null {
  const back: Partial<Record<GameRuleName, boolean>> = {};
  for (const name of GAME_RULES) {
    const was = target[name];
    if (was !== null && now[name] !== null && was !== now[name]) back[name] = was;
  }
  return Object.keys(back).length === 0 ? null : back;
}

/** The change that puts `now` back to `target`. A hardcore world takes Hard and keeps
 * its lock, so neither is sent to make one hardcore again. */
function undoOf(target: WorldRulesValues, now: WorldRulesValues): WorldRulesChange {
  const gameRules = rulesBack(target.gameRules, now.gameRules);
  return {
    ...(target.hardcore ? {} : { difficulty: target.difficulty }),
    ...(target.locked === null || target.hardcore || now.hardcore !== target.hardcore
      ? {}
      : { locked: target.locked }),
    ...(target.cheats === null ? {} : { cheats: target.cheats }),
    ...(target.mode === null || now.mode === null ? {} : { mode: target.mode }),
    ...(target.hardcore === now.hardcore ? {} : { hardcore: target.hardcore }),
    ...(gameRules === null ? {} : { gameRules }),
  };
}

/**
 * A world's rules in its details: the difficulty, its lock, cheats and the
 * player's mode, written into its files at once, as every switch of the launcher
 * applies. A hardcore world stays on Hard without a lock switch (the game locks it)
 * and can be made normal survival. A world before 1.8 has the installation's
 * difficulty. Everything waits while the installation's game or a task runs
 * (`disabled`) or another program has the world open. "Put it back" returns to the
 * rules the launcher kept before its first change of the last 7 days.
 */
export function SaveRules({
  instanceId,
  save,
  initial,
  disabled,
  onChange,
}: {
  instanceId: string;
  /** The world's folder in `saves`. */
  save: string;
  initial: WorldRules;
  /** The installation's game or another task runs. */
  disabled: boolean;
  /** The rules as written after a change. */
  onChange: (rules: WorldRules) => void;
}) {
  const headingId = useId();
  const [rules, setRules] = useState(initial);
  const [changed, setChanged] = useState(false);
  const command = useCommand((requestId: string, change: WorldRulesChange, back: boolean) =>
    ipc.saveSetRules(instanceId, save, change, back, requestId),
  );
  const shut = disabled || rules.inUse;
  const target = rules.earlier ?? (changed ? valuesOf(initial) : null);
  const canUndo = target !== null && !same(target, valuesOf(rules));
  const shownRules = GAME_RULES.filter((name) => rules.gameRules[name] !== null);

  const apply = (change: WorldRulesChange, back = false) => {
    void command.run(change, back).then((after) => {
      if (after === undefined) return;
      setRules(after);
      setChanged(!back);
      onChange(after);
    });
  };

  return (
    <section className={styles.rules} aria-labelledby={headingId}>
      <h3 id={headingId} className={styles.rulesHeading}>
        <Icon name="gauge" size={18} />
        {rules.mode === null && shownRules.length === 0 ? t.rules.title : t.rules.titleRules}
      </h3>
      {rules.inUse && <Notice tone="warning">{t.rules.inUse}</Notice>}
      {!rules.inUse && disabled && <Notice tone="info">{t.busy}</Notice>}
      <div className={styles.rulesPart}>
        <span className={styles.rulesLabel}>{t.rules.difficulty}</span>
        <Segmented<SaveDifficulty>
          label={t.rules.difficulty}
          fill
          value={rules.hardcore ? 'hard' : rules.difficulty}
          disabled={shut || rules.hardcore}
          pending={command.pending}
          options={DIFFICULTIES.map((d) => ({ value: d, label: t.difficulties[d] }))}
          onChange={(difficulty) => {
            apply({ difficulty });
          }}
        />
        {rules.hardcore && <p className={styles.rulesHint}>{t.rules.hardcore}</p>}
        {!rules.hardcore && rules.layout === 'options' && (
          <p className={styles.rulesHint}>{t.rules.optionsHint}</p>
        )}
        {rules.hardcore && (
          <div>
            <Button
              size="small"
              disabled={shut}
              aria-disabled={command.pending || undefined}
              onClick={() => {
                if (command.pending) return;
                apply({ hardcore: false, ...(rules.mode === null ? {} : { mode: 'survival' }) });
              }}
            >
              <Icon name="sword" size={16} />
              {t.rules.makeNormal}
            </Button>
          </div>
        )}
      </div>
      {!rules.hardcore && rules.locked !== null && (
        <Switch
          label={t.rules.lock}
          hint={t.rules.lockHint}
          checked={rules.locked}
          disabled={shut}
          pending={command.pending}
          onChange={(locked) => {
            apply({ locked });
          }}
        />
      )}
      {rules.cheats !== null && (
        <Switch
          label={t.rules.cheats}
          hint={t.rules.cheatsHint}
          checked={rules.cheats}
          disabled={shut}
          pending={command.pending}
          onChange={(cheats) => {
            apply({ cheats });
          }}
        />
      )}
      {rules.mode !== null && (
        <div className={styles.rulesPart}>
          <span className={styles.rulesLabel}>{t.rules.mode}</span>
          <Segmented<GameMode>
            label={t.rules.mode}
            fill
            className={styles.modes}
            value={rules.mode}
            disabled={shut}
            pending={command.pending}
            options={MODES.map((m) => ({ value: m, label: t.modes[m] }))}
            onChange={(mode) => {
              apply({ mode });
            }}
          />
          <p className={styles.rulesHint}>{t.rules.modeHint}</p>
        </div>
      )}
      {shownRules.length > 0 && (
        <details className={styles.gameRules}>
          <summary>{t.rules.gameRules}</summary>
          <div className={styles.gameRulesList}>
            <p className={styles.rulesHint}>{t.rules.gameRulesHint}</p>
            {shownRules.map((name) => (
              <Switch
                key={name}
                label={t.rules.ruleNames[name]}
                checked={rules.gameRules[name] === true}
                disabled={shut}
                pending={command.pending}
                onChange={(on) => {
                  apply({ gameRules: { [name]: on } });
                }}
              />
            ))}
          </div>
        </details>
      )}
      {command.error !== null && <Notice tone="danger">{command.error}</Notice>}
      {canUndo && (
        <div className={styles.rulesDone} role="status">
          <span className={styles.rulesWritten}>
            <Icon name="check" size={16} />
            {changed || rules.earlier === null
              ? t.rules.written
              : t.rules.earlier({ when: whenText(rules.earlier.at) })}
          </span>
          <Button
            variant="ghost"
            size="small"
            disabled={shut}
            aria-disabled={command.pending || undefined}
            onClick={() => {
              if (!command.pending) apply(undoOf(target, valuesOf(rules)), true);
            }}
          >
            <Icon name="undo" size={16} />
            {t.rules.undo}
          </Button>
        </div>
      )}
    </section>
  );
}
