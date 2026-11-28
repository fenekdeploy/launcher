import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon, type IconName } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import { Switch } from '../../components/Switch';
import a11y from '../../components/a11y.module.css';
import type {
  DriverOffer,
  FrameSample,
  GraphicsBackend,
  InstanceSummary,
  Resolution,
  SmoothNeed,
  SmoothOption,
  SmoothPart,
  SmoothPreview,
  SmoothRecord,
} from '../../lib/contracts';
import { backendNames, fasterBackend } from '../../lib/graphics';
import { ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { listOf, strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './SmoothCard.module.css';
import { DriverButton } from './DriverButton';
import { OptionRow } from './OptionRow';
import { bare, perMinute, smootherLine } from './smoothText';

const t = strings.smooth;

/** A line: the plain words, then the technical part in grey after "·". */
type Item = { key: string; icon: IconName; plain: string; tech: string; tone?: 'undo' | 'next' };

/** The speed mods of the plan's parts, before they are in (their titles once they are). */
const MOD_NAMES: Record<string, string> = {
  renderer: 'Sodium',
  lithium: 'Lithium',
  ferritecore: 'FerriteCore',
  entityculling: 'EntityCulling',
  c2me: 'C2ME',
};

/** The lines of options.txt the plan's `options` parts hold. */
const OPTION_PARTS: Record<string, string> = {
  near: 'simulationDistance',
  distance: 'renderDistance',
};

/** What the card names: the bottleneck, or "spare" for drawing on a computer whose last
 * game did not draw slowly, where nothing was found to hold it back. */
type ShownNeed = SmoothNeed | 'spare';

const NEED_ICONS: Record<ShownNeed, IconName> = {
  cpu: 'boxes',
  gpu: 'image',
  nodriver: 'image',
  memory: 'memory',
  spare: 'gauge',
};

/** A value of options.txt as the game's menu calls it. */
function optionValue(key: string, raw: string): string {
  const value = bare(raw);
  const v = t.values;
  switch (key) {
    case 'graphicsMode':
      return value === '0' ? v.fast : value === '1' ? v.fancy : value === '2' ? v.fabulous : value;
    case 'fancyGraphics':
      return value === 'true' ? v.fancy : value === 'false' ? v.fast : value;
    case 'renderClouds':
      return value === 'true'
        ? v.cloudsOn
        : value === 'fast'
          ? v.cloudsFast
          : value === 'false'
            ? v.cloudsOff
            : value;
    case 'entityShadows':
      return value === 'true' ? v.yes : value === 'false' ? v.no : value;
    case 'maxFps':
      // The game's slider writes 260 for no limit.
      return value === '260' ? v.fpsUnlimited : value;
    case 'particles':
      return value === '0'
        ? v.particlesAll
        : value === '1'
          ? v.particlesDecreased
          : value === '2'
            ? v.particlesMinimal
            : value;
    default:
      return value;
  }
}

function optionName(key: string): string {
  const names: Record<string, string> = t.keys;
  return names[key] ?? key;
}

function changeLine(option: SmoothOption): string {
  const name = optionName(option.key);
  const set = optionValue(option.key, option.set);
  return option.was === null
    ? t.changeNew({ name, set })
    : t.change({ name, was: optionValue(option.key, option.was), set });
}

/** Items of a line, with the commas of the language. */
const joined = listOf;

/** A technical part after "·" starts in lower case, its arrows keep their values. */
function techText(text: string): string {
  const lang = document.documentElement.lang || undefined;
  return (text.charAt(0).toLocaleLowerCase(lang) + text.slice(1)).replace(
    / (→|←) /g,
    '\u00a0$1\u00a0',
  );
}

function partPlain(name: string): string {
  const plain = (t.parts as Record<string, unknown>)[name];
  return name !== 'other' && typeof plain === 'string' ? plain : t.parts.other({ name });
}

/**
 * The window at fewer pixels and at the screen's full ones: two by two on a Mac's
 * Retina, the screen's scale (`percent`) on Windows.
 */
function retinaTech(window: Resolution, percent: number | null): string {
  const size = (scale: number) =>
    `${String(Math.round(window.width * scale))}×${String(Math.round(window.height * scale))}`;
  return percent === null
    ? t.retinaTech({ size: size(1), retina: size(2) })
    : t.retinaTechWindows({ size: size(1), full: size(percent / 100) });
}

function partIcon(name: string): IconName {
  if (name === 'gc') return 'memory';
  if (name === 'retina') return 'image';
  if (name === 'video' || name in OPTION_PARTS) return 'sliders';
  return 'mods';
}

/** A part by its name alone: in the plan, not in yet. */
function planned(name: string, window: Resolution, percent: number | null, tone?: 'next'): Item {
  const mod = MOD_NAMES[name];
  const option = OPTION_PARTS[name];
  const tech =
    mod !== undefined
      ? t.modTech({ count: 1, list: mod })
      : name === 'gc'
        ? t.gcTech
        : name === 'video'
          ? t.videoTech
          : name === 'retina'
            ? retinaTech(window, percent)
            : option !== undefined
              ? techText(optionName(option))
              : name;
  return {
    key: `${tone ?? 'plan'}-${name}`,
    icon: tone === 'next' ? 'clock' : partIcon(name),
    plain: partPlain(name),
    tech,
    ...(tone === undefined ? {} : { tone }),
  };
}

/** A part as it went in: its mods with their versions, its settings before and after. */
function putIn(part: SmoothPart, window: Resolution, percent: number | null): Item {
  const mods = part.mods ?? [];
  const options = part.options ?? [];
  const tech =
    mods.length > 0
      ? t.modTech({
          count: mods.length,
          list: joined(mods.map((m) => `${m.title} ${m.number}`)),
        })
      : part.gc === true
        ? t.gcTech
        : part.retina === true
          ? retinaTech(window, percent)
          : techText(joined(options.map(changeLine)));
  return { key: `in-${part.name}`, icon: 'check', plain: partPlain(part.name), tech };
}

/** Notes on the parts left out, one line each. */
function skippedLines(record: SmoothRecord): string[] {
  const skipped = record.skipped ?? [];
  const names = (reason: string) =>
    joined(skipped.filter((s) => s.reason === reason).map((s) => MOD_NAMES[s.part] ?? s.part));
  const lines: string[] = [];
  if (skipped.some((s) => s.reason === 'no_loader')) lines.push(t.noLoader);
  if (skipped.some((s) => s.reason === 'offline')) lines.push(t.offline);
  if (skipped.some((s) => s.reason === 'no_copy')) lines.push(t.noCopy);
  const there = names('there');
  if (there !== '') lines.push(t.there({ list: there }));
  const none = names('no_version');
  if (none !== '') lines.push(t.noVersion({ list: none }));
  const unchecked = names('not_on_phone');
  if (unchecked !== '') lines.push(t.notOnPhone({ list: unchecked }));
  const away = names('in_the_way');
  if (away !== '') lines.push(t.inTheWay({ list: away }));
  if (skipped.some((s) => s.reason === 'own_gc')) lines.push(t.ownGc);
  if (skipped.some((s) => s.reason === 'light_already')) {
    lines.push(record.tier === 'strong' ? t.strong : t.lightAlready);
  }
  return lines;
}

function Line({ item }: { item: Item }) {
  return (
    <li className={item.tone === undefined ? undefined : styles[item.tone]}>
      <Icon name={item.icon} size={16} />
      <span>
        <strong>{item.plain}</strong>
        {item.tech !== '' && <span className={styles.tech}> · {item.tech}</span>}
      </span>
    </li>
  );
}

function Heading({ text, tip }: { text: string; tip?: string }) {
  return (
    <span className={styles.heading}>
      <strong>{text}</strong>
      {tip !== undefined && <HelpTip label={text}>{tip}</HelpTip>}
    </span>
  );
}

/** Pick, play, take out: the step running now, with its minutes while it counts. */
function Steps({
  minutes,
  trial,
}: {
  minutes: number;
  trial: { done: number; need: number } | null;
}) {
  const texts = [t.steps.pick, t.steps.play({ minutes }), t.steps.undo];
  const at = trial === null ? -1 : 1;
  return (
    <ol className={styles.steps}>
      {texts.map((text, i) => {
        const state = i < at ? 'done' : i === at ? 'now' : 'later';
        const playing = trial !== null && i === 1 ? t.playing(trial) : null;
        return (
          <li key={text} className={styles[state]}>
            <span className={styles.dot} aria-hidden="true">
              {state === 'done' ? <Icon name="check" size={14} /> : i + 1}
            </span>
            <span className={styles.stepText}>
              {playing ?? text}
              {playing !== null && trial !== null && (
                <ProgressBar value={trial.done} max={trial.need} label={playing} />
              )}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

/** Before and now as two bars, with the stutters and the slowest frames under them. */
function Result({
  before,
  after,
  backend,
  resolution,
}: {
  before: FrameSample;
  after: FrameSample;
  backend: GraphicsBackend | null;
  resolution: number | null;
}) {
  const max = Math.max(before.fps, after.fps, 1);
  const ba = (b: number, a: number) => t.beforeAfter({ before: b, after: a });
  const title = backend === null ? t.fps : `${t.fps} · ${backendNames[backend]}`;
  const bar = (label: string, sample: FrameSample, fill: string | undefined) => (
    <>
      <span className={styles.barLabel}>{label}</span>
      <span className={styles.track}>
        <span className={fill} style={{ inlineSize: `${String((sample.fps / max) * 100)}%` }} />
      </span>
      <strong className={styles.barValue}>{sample.fps}</strong>
    </>
  );
  return (
    <div className={styles.result}>
      <Heading text={title} tip={t.compared} />
      <div className={styles.bars}>
        {bar(t.was, before, styles.fillWas)}
        {bar(t.now, after, styles.fillNow)}
      </div>
      <span className={styles.tech}>
        {t.stutters} {ba(perMinute(before), perMinute(after))} · {t.low} {ba(before.low, after.low)}
        {resolution !== null && ` · ${t.atResolution({ percent: resolution })}`}
      </span>
    </div>
  );
}

/** "Vulkan is faster on this computer · Turn on", saved for the installation. */
function Faster({ instance, locked }: { instance: InstanceSummary; locked: boolean }) {
  const backend = fasterBackend(instance.graphics);
  const use = useCommand((requestId: string, choice: GraphicsBackend) =>
    ipc.updateInstanceSettings(
      {
        instanceId: instance.id,
        maxHeapMib: instance.maxHeapMib,
        resolution: instance.resolution,
        graphics: choice,
      },
      requestId,
    ),
  );
  if (backend === null) return null;
  return (
    <>
      <div className={styles.hint}>
        <span>{t.faster({ backend: backendNames[backend] })}</span>
        <Button
          size="small"
          aria-disabled={locked || use.pending || undefined}
          aria-busy={use.pending || undefined}
          onClick={() => {
            if (locked || use.pending) return;
            void use.run(backend);
          }}
        >
          {use.pending ? t.usingFaster : t.useFaster}
        </Button>
      </div>
      {use.error !== null && <Notice tone="danger">{use.error}</Notice>}
    </>
  );
}

/** What the switch would find while it is off: asked of the core once a game. */
function usePreview(instance: InstanceSummary, off: boolean): SmoothPreview | null {
  const [preview, setPreview] = useState<SmoothPreview | null>(null);
  const id = instance.id;
  const at = instance.frames?.at ?? null;
  useEffect(() => {
    if (!off) return;
    let live = true;
    ipc.smoothNeed(id).then(
      (found) => {
        if (live) setPreview(found);
      },
      () => {
        if (live) setPreview(null);
      },
    );
    return () => {
      live = false;
    };
  }, [id, at, off]);
  return off ? preview : null;
}

/**
 * What the computer's graphics driver allows ("Install the driver"), asked once
 * the card shows that the processor draws the picture; none on another computer.
 */
function useDriverOffer(wanted: boolean): DriverOffer | null {
  const [offer, setOffer] = useState<DriverOffer | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    ipc.driverOffer().then(
      (found) => {
        if (live) setOffer(found);
      },
      () => {
        if (live) setOffer(null);
      },
    );
    return () => {
      live = false;
    };
  }, [wanted]);
  return wanted ? offer : null;
}

/**
 * "Smooth play" on the installation page (variant 2): what slows this
 * computer down, what it does about it in plain words with the technical part in grey,
 * the steps it checks while the player plays, and how much smoother the game got.
 */
export function SmoothCard({ instance }: { instance: InstanceSummary }) {
  const [offNote, setOffNote] = useState(false);
  const id = instance.id;
  const on = useCommand((requestId: string) => ipc.smoothOn({ instanceId: id }, requestId));
  const off = useCommand((requestId: string) => ipc.smoothOff({ instanceId: id }, requestId));
  const pending = on.pending || off.pending;
  const error = on.error ?? off.error;
  const frames = instance.frames;
  const record = instance.smooth;
  const preview = usePreview(instance, record === null);
  const locked = instance.busy || pending;
  const phone = onPhone();
  // The backend of the last counted game, on 26.2+.
  const backend = instance.graphics.offered === true ? (instance.graphics.last ?? null) : null;
  const need = record?.need ?? preview?.need ?? null;
  const slow = record !== null ? record.slow === true : preview?.slow === true;
  const shown: ShownNeed | null = need === 'gpu' && !slow ? 'spare' : need;
  const driver = useDriverOffer(need === 'nodriver' && !phone);
  const trial =
    record?.trial === undefined
      ? null
      : { done: Math.floor(record.trial.seconds / 60), need: Math.round(record.trial.need / 60) };
  const minutes = trial?.need ?? 10;
  const before = record?.before ?? null;
  const after = record?.after ?? null;

  let line: string | null;
  if (on.pending) line = t.turningOn;
  else if (off.pending) line = t.turningOff;
  else if (record === null) {
    line =
      frames !== null && !frames.smooth
        ? `${t.nowFps({ fps: frames.fps })}${
            instance.framesResolution === null
              ? ''
              : ` · ${t.atResolution({ percent: instance.framesResolution })}`
          }`
        : null;
  } else if (trial !== null) line = t.checking(trial);
  else line = (before !== null && after !== null ? smootherLine(before, after) : null) ?? t.on;

  // The Windows screen's scale for the fewer-pixels part; null on a Mac.
  const scale = instance.retinaScale ?? null;
  const items: Item[] =
    record === null
      ? (preview?.first ?? []).map((name) => planned(name, instance.resolution, scale))
      : [
          ...(record.parts ?? []).map((part) => putIn(part, instance.resolution, scale)),
          ...(record.gpu === true
            ? [{ key: 'gpu', icon: 'check' as const, plain: t.gpu, tech: t.gpuTech }]
            : []),
          { key: 'quiet', icon: 'check', plain: t.quiet, tech: t.quietTech },
        ];
  const tail: Item[] =
    record === null
      ? []
      : [
          ...(record.removed ?? []).map((gone): Item => ({
            key: `out-${gone.part}`,
            icon: 'undo',
            plain: t.removed({
              name: joined(gone.mods ?? []) || partPlain(gone.part),
            }),
            tech: gone.crashed === true ? t.removedCrash : t.removedTech({ percent: gone.percent }),
            tone: 'undo',
          })),
          ...(record.upcoming ?? []).map((name) => ({
            ...planned(name, instance.resolution, scale, 'next'),
            plain: t.next,
            tech: joined([partPlain(name), planned(name, instance.resolution, scale).tech]),
          })),
        ];
  const notes = record === null ? [] : skippedLines(record);
  const nothing = record !== null && (record.parts ?? []).length === 0;
  // On a phone the technical part opens from the heading's "?".
  const listTip = phone
    ? [...items, ...tail]
        .filter((item) => item.tone === undefined)
        .map((item) => `${item.plain}: ${item.tech}.`)
        .concat(record === null ? [] : [t.backTip])
        .join(' ')
    : t.backTip;

  return (
    <OptionRow
      icon="gauge"
      title={t.title}
      titleId={`smooth-${id}`}
      line={line}
      end={
        <Switch
          label={<span className={a11y.visuallyHidden}>{t.title}</span>}
          checked={record !== null ? !off.pending : on.pending}
          pending={locked}
          onChange={(turnOn) => {
            if (locked) return;
            if (turnOn) {
              setOffNote(false);
              off.reset();
              void on.run();
            } else {
              on.reset();
              void off.run().then((done) => {
                if (done !== undefined) setOffNote(true);
              });
            }
          }}
        />
      }
      after={
        <>
          <Faster instance={instance} locked={locked} />
          {offNote && !pending && record === null && <p className={styles.muted}>{t.turnedOff}</p>}
          {error !== null && <Notice tone="danger">{error}</Notice>}
        </>
      }
    >
      <div className={styles.body}>
        {before !== null && after !== null && (
          <Result
            before={before}
            after={after}
            backend={backend}
            resolution={instance.framesResolution}
          />
        )}
        {trial !== null && <Steps minutes={minutes} trial={trial} />}
        {shown !== null && (
          <div className={styles.need}>
            <Icon name={NEED_ICONS[shown]} size={18} />
            <span>
              <strong>{t.need[shown]}</strong>
              <span className={styles.tech}>
                {' '}
                · {driver?.install === false ? t.noNewerDriver : t.needTech[shown]}
              </span>{' '}
              <HelpTip label={t.need[shown]}>{t.why[shown]}</HelpTip>
            </span>
            {driver?.install === true && <DriverButton offer={driver} />}
          </div>
        )}
        {items.length + tail.length > 0 && (
          <div className={styles.block}>
            <Heading text={record === null ? t.willDo : t.did} tip={listTip} />
            <ul className={styles.list}>
              {[...items, ...tail].map((item) => (
                <Line key={item.key} item={item} />
              ))}
            </ul>
          </div>
        )}
        {notes.length > 0 && (
          <ul className={styles.notes}>
            {notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
        )}
        {nothing && <p className={styles.muted}>{t.nothing}</p>}
        {record === null && (
          <div className={styles.block}>
            <Heading text={t.how} />
            <Steps minutes={minutes} trial={null} />
          </div>
        )}
      </div>
    </OptionRow>
  );
}
