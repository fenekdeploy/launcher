import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { usePhoneBack } from '../../../app/useBackCloses';
import { ProgressBar } from '../../../components/ProgressBar';
import { Button } from '../../../components/Button';
import { Field } from '../../../components/Field';
import { Icon, type IconName } from '../../../components/Icon';
import { InstanceTile } from '../../../components/InstanceTile';
import { Loading } from '../../../components/Loading';
import { Notice } from '../../../components/Notice';
import { Segmented } from '../../../components/Segmented';
import { Tag } from '../../../components/Tag';
import forms from '../../../components/forms.module.css';
import type {
  ApprovalRequest,
  InstanceSummary,
  ModsMood,
  ModsMoodBlock,
  ModsMoodChoice,
  ModsMoodProgress,
  ModsMoodSkipped,
  ModsMoods,
} from '../../../lib/contracts';
import { formatBytes, gameVersionName } from '../../../lib/format';
import { describeIpcError, ipc, onModsMoodProgress } from '../../../lib/ipc';
import { appStore } from '../../../lib/store';
import { strings } from '../../../lib/strings';
import { ProjectIcon } from '../../mods/CatalogTile';
import create from '../CreateInstance.module.css';
import { GROUNDS, autoKey } from '../icons/installIcon';
import {
  blockedBy,
  fit,
  MIN_BLOCKS,
  rulesOf,
  surprise,
  toggle,
  totals,
  type Blocked,
  type Rules,
} from './selection';
import { defaultMoodName, moodIcon, moodPicture, noteOf, titleOf, useMoods } from './useMoods';
import styles from './MoodBuilder.module.css';

const t = strings.instances.moods;
const metered = strings.metered;
const MIB = 1024 * 1024;
/** The core accepts 1–64 characters (src-tauri/src/validation.rs). */
const NAME_MAX_LENGTH = 64;

/**
 * Where making the installation is: the set checked (and, on a metered connection,
 * asked about), the installation made, its mods put in; stopped by an error, or done
 * with some mods left out.
 */
type Run =
  | { step: 'idle' }
  | { step: 'checking' }
  | { step: 'asking'; key: string; approval: ApprovalRequest }
  | { step: 'creating' }
  | { step: 'installing'; instance: InstanceSummary; choice: ModsMoodChoice }
  | { step: 'stopped'; instance: InstanceSummary; choice: ModsMoodChoice }
  | { step: 'done'; instance: InstanceSummary; skipped: ModsMoodSkipped[] };

/** A choice as it is compared: the same blocks in the same order. */
function keyOf(choice: ModsMoodChoice): string {
  return JSON.stringify([choice.game, choice.mood, choice.blocks]);
}

/** While these, the choice and the way back are locked. */
function isBusy(run: Run): boolean {
  return run.step === 'checking' || run.step === 'creating' || run.step === 'installing';
}

/** After these, the installation exists: the choice no longer changes it. */
function isMade(
  run: Run,
): run is Extract<Run, { step: 'installing' } | { step: 'stopped' } | { step: 'done' }> {
  return run.step === 'installing' || run.step === 'stopped' || run.step === 'done';
}

interface MoodBuilderProps {
  /** The mood chosen on the screen that opened the page. */
  initialMood?: string | null;
  /** How many blocks at most: fewer on a computer with little memory. */
  maxBlocks: number;
  /** Closes the page; with the new installation's ID after creating one. */
  onDone: (createdId?: string) => void;
}

/**
 * An installation by mood, as a page like the new-installation one: one
 * outlined card with the game version, the mood and its blocks of mods (the base always
 * in, three or four blocks chosen, the other moods' blocks folded under "More"), and
 * beside it what the installation will be, with its name and Create.
 */
export function MoodBuilder({ initialMood = null, maxBlocks, onDone }: MoodBuilderProps) {
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const [game, setGame] = useState<string | null>(null);
  const { data, pending, error, retry } = useMoods(game);
  // The way back waits while the installation is made and its mods go in.
  const [locked, setLocked] = useState(false);
  usePhoneBack(
    true,
    () => {
      if (locked) return false;
      onDone();
    },
    'subscreen',
  );

  // The page replaces what was on screen: start reading it from its title.
  useEffect(() => {
    headingRef.current?.focus();
  }, []);

  return (
    <section className={create.page} aria-labelledby={headingId}>
      <header className={create.header}>
        <button
          type="button"
          className={create.back}
          aria-label={strings.createForm.back}
          title={strings.createForm.back}
          aria-disabled={locked || undefined}
          onClick={() => {
            if (!locked) onDone();
          }}
        >
          <Icon name="back" size={18} className={create.backIcon} />
        </button>
        <span className={styles.headText}>
          <h2 id={headingId} ref={headingRef} tabIndex={-1} className={create.title}>
            {t.title}
          </h2>
          <span className={styles.lead}>{t.lead}</span>
        </span>
      </header>
      {data === null ? (
        error === null ? (
          <Loading label={strings.loaders.loading} />
        ) : (
          <div className={styles.problem}>
            <Notice tone="danger">{t.failed}</Notice>
            <Button onClick={retry}>
              <Icon name="refresh" size={16} />
              {strings.createForm.retry}
            </Button>
          </div>
        )
      ) : (
        <Builder
          // Another mood list (an answer for another game) keeps the choice made.
          data={data}
          busy={pending}
          initialMood={initialMood}
          maxBlocks={maxBlocks}
          onGame={setGame}
          onLocked={setLocked}
          onDone={onDone}
        />
      )}
    </section>
  );
}

function Builder({
  data,
  busy,
  initialMood,
  maxBlocks,
  onGame,
  onLocked,
  onDone,
}: {
  data: ModsMoods;
  busy: boolean;
  initialMood: string | null;
  maxBlocks: number;
  onGame: (game: string) => void;
  onLocked: (locked: boolean) => void;
  onDone: (createdId?: string) => void;
}) {
  const moodsId = useId();
  const blocksId = useId();
  const moreId = useId();
  const [moodKey, setMoodKey] = useState<string | null>(initialMood);
  /** The blocks ticked; null is the mood's preset. */
  const [ticked, setTicked] = useState<string[] | null>(null);
  /** The blocks "Surprise me" chose last: counted when they are made as chosen. */
  const [surprised, setSurprised] = useState<string | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const [typedName, setTypedName] = useState('');
  const [run, setRun] = useState<Run>({ step: 'idle' });
  const [failure, setFailure] = useState<string | null>(null);
  const [progress, setProgress] = useState<ModsMoodProgress | null>(null);
  // One installation however often Create is pressed; a new one after a refusal.
  const createRequest = useRef(crypto.randomUUID());
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  const locked = isBusy(run);
  const made = isMade(run);
  const madeId = made ? run.instance.id : null;
  useEffect(() => {
    onLocked(locked);
  }, [locked, onLocked]);
  useEffect(() => {
    if (madeId === null) return undefined;
    return onModsMoodProgress((p) => {
      if (p.instanceId === madeId) setProgress(p);
    });
  }, [madeId]);

  /** Puts the set's mods into the installation made for it. */
  const apply = (instance: InstanceSummary, choice: ModsMoodChoice) => {
    setFailure(null);
    setProgress(null);
    setRun({ step: 'installing', instance, choice });
    ipc
      .modsApplyMood({ instanceId: instance.id, ...choice })
      .then((report) => {
        if (!live.current) return;
        // What is in already (a second try) is no news.
        const skipped = report.skipped.filter((s) => s.reason !== 'there');
        if (skipped.length === 0) onDone(instance.id);
        else setRun({ step: 'done', instance, skipped });
      })
      .catch((e: unknown) => {
        if (!live.current) return;
        setFailure(describeIpcError(e));
        setRun({ step: 'stopped', instance, choice });
      });
  };

  /** Checks the set (asking first on a metered connection), makes the installation
   * with its loader, then puts the mods in. */
  const start = async (choice: ModsMoodChoice, displayName: string) => {
    setFailure(null);
    const key = keyOf(choice);
    if (!(run.step === 'asking' && run.key === key)) {
      setRun({ step: 'checking' });
      try {
        const plan = await ipc.modsMoodPlan(choice);
        if (!live.current) return;
        if (plan.approval !== null) {
          setRun({ step: 'asking', key, approval: plan.approval });
          return;
        }
      } catch (e) {
        if (!live.current) return;
        setFailure(describeIpcError(e));
        setRun({ step: 'idle' });
        return;
      }
    }
    setRun({ step: 'creating' });
    let instance: InstanceSummary;
    try {
      instance = await ipc.modsCreateMoodInstance(
        { ...choice, displayName, surprise: surprised === JSON.stringify(choice.blocks) },
        createRequest.current,
      );
    } catch (e) {
      // A recorded failure would be replayed for the same request.
      createRequest.current = crypto.randomUUID();
      if (!live.current) return;
      setFailure(describeIpcError(e));
      setRun({ step: 'idle' });
      return;
    }
    appStore.refresh();
    // The mood's picture and the selection are niceties: the installation stands
    // without them.
    const picture = moodPicture(choice.mood);
    if (picture !== null) {
      await ipc
        .setInstanceIcon({
          instanceId: instance.id,
          icon: { kind: 'art', key: picture, ground: GROUNDS[0] },
        })
        .catch(() => undefined);
    }
    await ipc.setAppSettings({ selectedInstanceId: instance.id }).catch(() => undefined);
    if (live.current) apply(instance, choice);
  };

  const rules = rulesOf(data, maxBlocks);
  const byKey = new Map(data.blocks.map((b) => [b.key, b]));
  const mood = data.moods.find((m) => m.key === moodKey) ?? null;
  // What is chosen, as the rules and this game's blocks let it.
  const chosen = fit(
    (ticked ?? mood?.preset ?? []).filter((key) => byKey.has(key)),
    rules,
  );
  const own = (mood?.blocks ?? []).flatMap((key) => byKey.get(key) ?? []);
  const groups = otherGroups(data, mood);
  const otherCount = groups.reduce((n, g) => n + g.blocks.length, 0);
  const sum = totals(data, chosen);
  const loaderName = strings.loaders.names[data.loader];
  const name = typedName.trim() === '' ? defaultMoodName(mood, data.game) : typedName.trim();
  const ready = mood !== null && chosen.length >= MIN_BLOCKS && !busy && !made;
  // A download asked about is the one for this choice only.
  const asking =
    run.step === 'asking' &&
    mood !== null &&
    run.key === keyOf({ game: data.game, mood: mood.key, blocks: chosen })
      ? run.approval
      : null;
  const look = {
    kind: 'art' as const,
    key:
      moodPicture(mood?.key ?? null) ??
      autoKey({ id: 'new', versionId: data.game, loader: { kind: data.loader } }),
    ground: null,
  };

  const chooseMood = (key: string) => {
    setMoodKey(key);
    setTicked(null);
  };
  const tick = (key: string) => {
    setTicked(toggle(chosen, key, rules));
  };

  return (
    <form
      className={create.layout}
      onSubmit={(event) => {
        event.preventDefault();
        if (!ready || locked) return;
        void start({ game: data.game, mood: mood.key, blocks: chosen }, name);
      }}
    >
      <div className={[create.card, styles.card].join(' ')} aria-busy={busy || undefined}>
        <div className={styles.gameRow}>
          <span className={styles.label} id={`${moodsId}-game`}>
            {t.game}
          </span>
          <Segmented
            label={t.game}
            compact
            options={data.games.map((g) => ({ value: g.game, label: g.game }))}
            value={data.game}
            pending={busy}
            disabled={locked || made}
            onChange={onGame}
          />
        </div>

        <fieldset className={styles.step} disabled={locked || made}>
          <legend className={styles.stepTitle}>{t.moodStep}</legend>
          <div
            role="radiogroup"
            aria-label={t.moodStep}
            className={mood === null ? styles.moods : styles.moodChips}
          >
            {data.moods.map((m) => (
              <MoodChoice
                key={m.key}
                mood={m}
                name={moodsId}
                compact={mood !== null}
                checked={m.key === mood?.key}
                onChoose={chooseMood}
              />
            ))}
          </div>
          {mood !== null && <p className={styles.moodNote}>{noteOf(mood)}</p>}
        </fieldset>

        <fieldset
          className={styles.step}
          aria-describedby={`${blocksId}-hint`}
          disabled={locked || made}
        >
          <legend className={styles.visuallyHidden}>{t.blocksStep}</legend>
          <div className={styles.stepHead}>
            <span className={styles.stepTitle} aria-hidden="true">
              {t.blocksStep}
            </span>
            <span id={`${blocksId}-hint`} className={styles.muted}>
              {t.blocksHint({ min: MIN_BLOCKS, max: rules.max })}
            </span>
            {mood !== null && (
              <Button
                size="small"
                variant="ghost"
                className={styles.surprise}
                onClick={() => {
                  const picked = surprise(
                    mood.blocks.filter((k) => byKey.has(k)),
                    rules,
                    chosen,
                  );
                  setTicked(picked);
                  setSurprised(JSON.stringify(picked));
                }}
              >
                <Icon name="die" size={16} />
                {t.surprise}
              </Button>
            )}
          </div>

          <div className={styles.base}>
            <span className={styles.baseIcon} aria-hidden="true">
              <Icon name="layers" size={20} />
            </span>
            <span className={styles.baseText}>
              <strong>{t.baseTitle}</strong>
              {data.base.projects.length > 0 && (
                <span className={styles.muted} dir="auto">
                  {data.base.projects.join(', ')}
                </span>
              )}
            </span>
            <span className={styles.baseEnd}>
              <Tag tone="success">{t.always}</Tag>
              <span className={styles.meta}>
                {t.mods({ count: data.base.mods })} · {formatBytes(data.base.size)}
              </span>
            </span>
          </div>

          {mood === null ? (
            <p className={styles.empty}>{t.pickMood}</p>
          ) : (
            <BlockGrid blocks={own} chosen={chosen} rules={rules} byKey={byKey} onTick={tick} />
          )}

          {otherCount > 0 && (
            <div className={styles.more}>
              <button
                type="button"
                className={styles.moreButton}
                aria-expanded={moreOpen}
                aria-controls={moreId}
                onClick={() => {
                  setMoreOpen((open) => !open);
                }}
              >
                <Icon name="chev" size={18} turns />
                <span>{t.more}</span>
                <span className={styles.count}>{otherCount}</span>
              </button>
              <div id={moreId} hidden={!moreOpen} className={styles.groups}>
                {groups.map((group) => (
                  <section
                    key={group.mood?.key ?? ''}
                    className={styles.group}
                    aria-label={group.mood === null ? t.more : titleOf(group.mood)}
                  >
                    {group.mood !== null && (
                      <h4 className={styles.groupTitle}>
                        <Icon name={moodIcon(group.mood)} size={16} />
                        {titleOf(group.mood)}
                      </h4>
                    )}
                    <BlockGrid
                      blocks={group.blocks}
                      chosen={chosen}
                      rules={rules}
                      byKey={byKey}
                      onTick={tick}
                    />
                  </section>
                ))}
              </div>
            </div>
          )}
        </fieldset>
      </div>

      <aside className={create.summary} aria-label={t.summary}>
        <div className={create.preview}>
          <InstanceTile id="new" size={56} look={look} />
          <span className={create.previewText}>
            <strong className={create.previewName} dir="auto">
              {name}
            </strong>
            <bdi className={create.muted} dir="ltr">
              {`Minecraft ${gameVersionName(data.game)} · ${loaderName}`}
            </bdi>
          </span>
        </div>
        <ul className={create.facts}>
          <Fact
            icon="boxes"
            title={t.chosen({ count: chosen.length, max: rules.max })}
            hint={mood !== null && chosen.length < MIN_BLOCKS ? t.noneChosen : t.chosenHint}
            live
          />
          <Fact icon="mods" title={t.mods({ count: sum.mods })} hint={t.modsHint} live />
          <Fact
            icon="downloads"
            title={strings.instances.start.about({ size: formatBytes(sum.size) })}
            hint={t.sizeHint}
            live
          />
          <Fact
            icon="wrench"
            title={t.loader({ loader: loaderName })}
            hint={t.loaderHint({ game: gameVersionName(data.game) })}
          />
        </ul>
        <Field label={t.name} hint={t.nameOptional}>
          {(props) => (
            <input
              {...props}
              className={forms.input}
              value={typedName}
              placeholder={defaultMoodName(mood, data.game)}
              maxLength={NAME_MAX_LENGTH}
              autoComplete="off"
              spellCheck={false}
              dir="auto"
              disabled={locked || made}
              onChange={(event) => {
                setTypedName(event.target.value.slice(0, NAME_MAX_LENGTH));
              }}
            />
          )}
        </Field>
        {asking !== null && <Approval approval={asking} />}
        {run.step === 'installing' && (
          <div role="status" className={styles.progress}>
            <span>
              {progress === null
                ? strings.mods.add.starting
                : t.installing({ done: progress.done, total: progress.total })}
            </span>
            {progress !== null && progress.total > 0 && (
              <ProgressBar max={progress.total} value={progress.done} label={t.progress} />
            )}
          </div>
        )}
        {run.step === 'stopped' && <Notice tone="info">{t.stopped}</Notice>}
        {run.step === 'done' && (
          <Notice tone="warning">
            <p>{t.skipped({ count: run.skipped.length })}</p>
            <ul className={styles.skipped}>
              {run.skipped.map((item, i) => (
                <li key={`${String(i)}-${item.title}`} dir="auto">
                  {item.title}
                </li>
              ))}
            </ul>
          </Notice>
        )}
        {failure !== null && <Notice tone="danger">{failure}</Notice>}
        <div className={create.summaryFoot}>
          {run.step === 'installing' ? (
            <Button
              size="large"
              className={create.create}
              onClick={() => {
                void ipc.modsCancel(run.instance.id).catch(() => undefined);
              }}
            >
              {strings.mods.add.stop}
            </Button>
          ) : run.step === 'stopped' ? (
            <>
              <Button
                variant="primary"
                size="large"
                className={create.create}
                onClick={() => {
                  apply(run.instance, run.choice);
                }}
              >
                <Icon name="refresh" size={18} />
                {t.retry}
              </Button>
              <Button
                className={create.create}
                onClick={() => {
                  onDone(run.instance.id);
                }}
              >
                {t.open}
              </Button>
            </>
          ) : run.step === 'done' ? (
            <Button
              variant="primary"
              size="large"
              className={create.create}
              onClick={() => {
                onDone(run.instance.id);
              }}
            >
              {t.open}
            </Button>
          ) : (
            <Button
              variant="primary"
              size="large"
              type="submit"
              className={create.create}
              aria-disabled={locked || !ready || undefined}
            >
              <Icon name="plus" size={18} />
              {run.step === 'checking'
                ? t.checking
                : run.step === 'creating'
                  ? t.creating
                  : asking !== null
                    ? t.createAnyway
                    : t.create}
            </Button>
          )}
        </div>
      </aside>
    </form>
  );
}

/** The other moods' blocks for "More": each under the first other mood that has it. */
function otherGroups(
  data: ModsMoods,
  mood: ModsMood | null,
): { mood: ModsMood | null; blocks: ModsMoodBlock[] }[] {
  const shown = new Set(mood?.blocks ?? []);
  const groups: { mood: ModsMood | null; blocks: ModsMoodBlock[] }[] = [];
  if (mood === null) return groups;
  for (const other of data.moods) {
    if (other.key === mood.key) continue;
    const blocks = data.blocks.filter((b) => other.blocks.includes(b.key) && !shown.has(b.key));
    for (const b of blocks) shown.add(b.key);
    if (blocks.length > 0) groups.push({ mood: other, blocks });
  }
  const rest = data.blocks.filter((b) => !shown.has(b.key));
  if (rest.length > 0) groups.push({ mood: null, blocks: rest });
  return groups;
}

function MoodChoice({
  mood,
  name,
  compact,
  checked,
  onChoose,
}: {
  mood: ModsMood;
  name: string;
  compact: boolean;
  checked: boolean;
  onChoose: (key: string) => void;
}) {
  const noteId = useId();
  return (
    <label className={compact ? styles.moodChip : styles.mood}>
      <input
        type="radio"
        name={name}
        className={styles.hiddenInput}
        checked={checked}
        aria-describedby={compact ? undefined : noteId}
        onChange={() => {
          onChoose(mood.key);
        }}
      />
      <span className={styles.moodIcon} aria-hidden="true">
        <Icon name={moodIcon(mood)} size={compact ? 16 : 20} />
      </span>
      <span className={styles.moodText}>
        <span className={styles.moodTitle}>{titleOf(mood)}</span>
        {!compact && (
          <span id={noteId} className={styles.moodLine}>
            {noteOf(mood)}
          </span>
        )}
      </span>
    </label>
  );
}

function BlockGrid({
  blocks,
  chosen,
  rules,
  byKey,
  onTick,
}: {
  blocks: ModsMoodBlock[];
  chosen: readonly string[];
  rules: Rules;
  byKey: ReadonlyMap<string, ModsMoodBlock>;
  onTick: (key: string) => void;
}) {
  return (
    <ul className={styles.blocks}>
      {blocks.map((block) => (
        <li key={block.key}>
          <BlockTile
            block={block}
            checked={chosen.includes(block.key)}
            blocked={blockedBy(block.key, chosen, rules)}
            byKey={byKey}
            max={rules.max}
            onTick={onTick}
          />
        </li>
      ))}
    </ul>
  );
}

function BlockTile({
  block,
  checked,
  blocked,
  byKey,
  max,
  onTick,
}: {
  block: ModsMoodBlock;
  checked: boolean;
  blocked: Blocked | null;
  byKey: ReadonlyMap<string, ModsMoodBlock>;
  max: number;
  onTick: (key: string) => void;
}) {
  const id = useId();
  const title = titleOf(block);
  const other = (key: string) => {
    const found = byKey.get(key);
    return found === undefined ? key : titleOf(found);
  };
  let reason: string | null = null;
  if (blocked?.kind === 'world') reason = t.blockedWorld({ name: other(blocked.by) });
  else if (blocked?.kind === 'apart') reason = t.blockedApart({ name: other(blocked.by) });
  else if (blocked?.kind === 'max') reason = t.blockedMax({ max });
  const described = [`${id}-note`, `${id}-meta`, reason === null ? null : `${id}-why`]
    .filter(Boolean)
    .join(' ');
  return (
    <label
      className={styles.block}
      data-checked={checked || undefined}
      data-blocked={blocked !== null || undefined}
      title={block.projects.join(', ')}
    >
      <ProjectIcon
        hit={{ icon: block.picture, title, slug: block.key }}
        className={styles.blockPicture}
      />
      <span className={styles.blockText}>
        <span className={styles.blockTitle}>{title}</span>
        <span id={`${id}-note`} className={styles.blockNote}>
          {noteOf(block)}
        </span>
        <span id={`${id}-meta`} className={styles.blockMeta}>
          <span className={styles.meta}>
            {t.mods({ count: block.mods })} · {formatBytes(block.size)}
          </span>
          {block.world && (
            <span title={t.newWorldHint}>
              <Tag tone="warning">{t.newWorld}</Tag>
              <span className={styles.visuallyHidden}>{t.newWorldHint}</span>
            </span>
          )}
        </span>
        {reason !== null && (
          <span id={`${id}-why`} className={styles.reason}>
            <Icon name="info" size={14} />
            {reason}
          </span>
        )}
      </span>
      <input
        type="checkbox"
        className={styles.check}
        checked={checked}
        disabled={blocked !== null}
        aria-describedby={described}
        onChange={() => {
          onTick(block.key);
        }}
      />
    </label>
  );
}

/** On a metered connection, what the set downloads and why it asks first. */
function Approval({ approval }: { approval: ApprovalRequest }) {
  return (
    <Notice tone="warning">
      <p>
        <strong>{metered.approvalTitle({ size: formatBytes(approval.bytes) })}</strong>
      </p>
      <p>
        {approval.reason === 'over_limit'
          ? metered.approvalOverLimit({
              size: formatBytes(approval.bytes),
              used: formatBytes(approval.monthBytes),
              limit: formatBytes(approval.monthlyLimitMib * MIB),
            })
          : metered.approvalLarge({ files: approval.files, size: formatBytes(approval.bytes) })}
      </p>
    </Notice>
  );
}

function Fact({
  icon,
  title,
  hint,
  live = false,
}: {
  icon: IconName;
  title: ReactNode;
  hint: ReactNode;
  /** Changes as the choice changes: told to screen readers politely. */
  live?: boolean;
}) {
  return (
    <li className={create.fact}>
      <span className={create.factIcon} aria-hidden="true">
        <Icon name={icon} size={18} />
      </span>
      <span className={create.factText} aria-live={live ? 'polite' : undefined}>
        <strong>{title}</strong>
        <span className={create.muted}>{hint}</span>
      </span>
    </li>
  );
}
