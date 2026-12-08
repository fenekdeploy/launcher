// The parts of "Smooth play" as lines: plain words, then the technical part.
import type { IconName } from '../../components/Icon';
import type { Resolution, SmoothOption, SmoothPart } from '../../lib/contracts';
import { listOf, strings } from '../../lib/strings';
import { bare } from './smoothText';

const t = strings.smooth;

/** A line: the plain words, then the technical part in grey after "·". */
export type Item = {
  key: string;
  icon: IconName;
  plain: string;
  tech: string;
  tone?: 'undo' | 'next';
};

/** The speed mods of the plan's parts, before they are in (their titles once they are). */
export const MOD_NAMES: Record<string, string> = {
  renderer: 'Sodium',
  lithium: 'Lithium',
  ferritecore: 'FerriteCore',
  entityculling: 'EntityCulling',
  c2me: 'C2ME',
};

/** The lines of options.txt the plan's `options` parts hold. */
export const OPTION_PARTS: Record<string, string> = {
  near: 'simulationDistance',
  distance: 'renderDistance',
};

/** A value of options.txt as the game's menu calls it. */
export function optionValue(key: string, raw: string): string {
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

export function optionName(key: string): string {
  const names: Record<string, string> = t.keys;
  return names[key] ?? key;
}

export function changeLine(option: SmoothOption): string {
  const name = optionName(option.key);
  const set = optionValue(option.key, option.set);
  return option.was === null
    ? t.changeNew({ name, set })
    : t.change({ name, was: optionValue(option.key, option.was), set });
}

/** Items of a line, with the commas of the language. */
export const joined = listOf;

/** A technical part after "·" starts in lower case, its arrows keep their values. */
export function techText(text: string): string {
  const lang = document.documentElement.lang || undefined;
  return (text.charAt(0).toLocaleLowerCase(lang) + text.slice(1)).replace(
    / (→|←) /g,
    '\u00a0$1\u00a0',
  );
}

export function partPlain(name: string): string {
  const plain = (t.parts as Record<string, unknown>)[name];
  return name !== 'other' && typeof plain === 'string' ? plain : t.parts.other({ name });
}

/**
 * The window at fewer pixels and at the screen's full ones: two by two on a Mac's
 * Retina, the screen's scale (`percent`) on Windows.
 */
export function retinaTech(window: Resolution, percent: number | null): string {
  const size = (scale: number) =>
    `${String(Math.round(window.width * scale))}×${String(Math.round(window.height * scale))}`;
  return percent === null
    ? t.retinaTech({ size: size(1), retina: size(2) })
    : t.retinaTechWindows({ size: size(1), full: size(percent / 100) });
}

export function partIcon(name: string): IconName {
  if (name === 'retina') return 'image';
  if (name === 'video' || name in OPTION_PARTS) return 'sliders';
  return 'mods';
}

/** A part by its name alone: in the plan, not in yet. */
export function planned(
  name: string,
  window: Resolution,
  percent: number | null,
  tone?: 'next',
): Item {
  const mod = MOD_NAMES[name];
  const option = OPTION_PARTS[name];
  const tech =
    mod !== undefined
      ? t.modTech({ count: 1, list: mod })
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
export function putIn(part: SmoothPart, window: Resolution, percent: number | null): Item {
  const mods = part.mods ?? [];
  const options = part.options ?? [];
  const tech =
    mods.length > 0
      ? t.modTech({
          count: mods.length,
          list: joined(mods.map((m) => `${m.title} ${m.number}`)),
        })
      : part.retina === true
        ? retinaTech(window, percent)
        : techText(joined(options.map(changeLine)));
  return { key: `in-${part.name}`, icon: 'check', plain: partPlain(part.name), tech };
}
