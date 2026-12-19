// Cape constructor ("By parts") for the Create tab: edits cloth pattern,
// banner layers, emblem, border, shading, and colours with live previews and Undo/Redo.
import { type CSSProperties, useEffect, useId, useRef, useState } from 'react';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Segmented } from '../../components/Segmented';
import type { CapeRecipe, DrawnCape, SkinPartChoice } from '../../lib/contracts';
import { useCreateKit } from './createKit';
import { SkinPreview } from './SkinPreview';
import styles from './Skins.module.css';
import type { Texture } from './textures';

type CapeSection = 'cloth' | 'emblem' | 'finish';
type CapeColorKey = 'main' | 'second' | 'trim' | 'mark';

const UNDO_MAX = 30;

const CAPE_SWATCHES: readonly string[] = [
  '#1b2640',
  '#6e1423',
  '#183a2c',
  '#22242a',
  '#331b4d',
  '#16395c',
  '#3d2215',
  '#e8e2d3',
  '#d9b04c',
  '#e53935',
  '#4ad0e8',
  '#58c964',
  '#f7e7b4',
  '#ffffff',
];

const CAPE_SECTIONS: readonly { key: CapeSection }[] = [
  { key: 'cloth' },
  { key: 'emblem' },
  { key: 'finish' },
];

const PLACES = ['top', 'middle', 'bottom'] as const;
const LIGHTS = [0, 1, 2, 3] as const;

function staticCapeTexture(src: string): Texture {
  return { src, kind: 'cape', slim: false, width: 64, height: 32, frames: 1, frameMs: [] };
}

function layerColorOf(recipe: CapeRecipe, idx: number): string {
  const palette = [recipe.second, recipe.trim, recipe.mark];
  return palette[idx % palette.length] ?? recipe.second;
}

/** Applies a part field change on the client to mirror `cape_make::set_part`. */
function applyCapePart(recipe: CapeRecipe, field: string, value: string): CapeRecipe {
  if (field === 'background') return { ...recipe, background: value };
  if (field === 'border') {
    const next = { ...recipe, border: value };
    if (next.animation === 'shine' && next.emblem === 'none' && next.border === 'none') {
      next.animation = 'none';
    }
    return next;
  }
  if (field === 'emblem') {
    const next = { ...recipe, emblem: value };
    if (
      (next.animation === 'pulse' && next.emblem === 'none') ||
      (next.animation === 'shine' && next.emblem === 'none' && next.border === 'none')
    ) {
      next.animation = 'none';
    }
    return next;
  }
  if (field === 'place') return { ...recipe, place: value };
  if (field === 'layer0' || field === 'layer1') {
    const idx = field === 'layer0' ? 0 : 1;
    const layers = [...recipe.layers];
    if (value === 'none') {
      if (idx < layers.length) layers.splice(idx, 1);
      return { ...recipe, layers };
    }
    const existing = layers[idx];
    if (existing !== undefined) {
      layers[idx] = { ...existing, shape: value };
    } else if (idx <= layers.length && layers.length < 3) {
      layers.push({ shape: value, color: layerColorOf(recipe, idx) });
    }
    return { ...recipe, layers };
  }
  return recipe;
}

function currentValueOf(recipe: CapeRecipe, field: string): string {
  if (field === 'background') return recipe.background;
  if (field === 'border') return recipe.border;
  if (field === 'emblem') return recipe.emblem;
  if (field === 'layer0') return recipe.layers[0]?.shape ?? 'none';
  if (field === 'layer1') return recipe.layers[1]?.shape ?? 'none';
  return 'none';
}

function labelForValue(value: string): string {
  return value.replace(/_big$/, '').replace(/_/g, ' ');
}

export function CapeParts({
  n,
  recipe,
  onBack,
  onChange,
  embedded = false,
}: {
  n: number;
  recipe: CapeRecipe;
  onBack: () => void;
  onChange: (recipe: CapeRecipe, drawn: DrawnCape) => void;
  /** When true, omits the outer heading/back bar (used inside a Set's dual editor). */
  embedded?: boolean;
}) {
  const kit = useCreateKit();
  usePhoneBack(!embedded, onBack, 'subscreen');
  const c = kit.texts.create;
  const capeKit = kit.cape ?? null;
  const [section, setSection] = useState<CapeSection>('cloth');
  const [refused, setRefused] = useState<string | null>(null);
  const [past, setPast] = useState<readonly CapeRecipe[]>([]);
  const [ahead, setAhead] = useState<readonly CapeRecipe[]>([]);
  const titleId = useId();

  /** Counts the changes asked: a drawing that comes back after a newer one is dropped. */
  const asked = useRef(0);
  /** An "Undo" or "Redo" is being drawn: another waits for it. */
  const stepping = useRef(false);
  const commit = (next: CapeRecipe, drawn: DrawnCape) => {
    asked.current += 1;
    setPast((was) => [...was, recipe].slice(-UNDO_MAX));
    setAhead([]);
    onChange(next, drawn);
  };

  const redraw = (next: CapeRecipe, tag: string) => {
    if (capeKit === null) return;
    setRefused(null);
    const ask = (asked.current += 1);
    capeKit
      .draw(next, { size: 64, animation: 'none' })
      .then((drawn) => {
        if (ask === asked.current) commit(next, drawn);
      })
      .catch(() => {
        if (ask === asked.current) setRefused(tag);
      });
  };

  const step = (back: boolean) => {
    if (capeKit === null) return;
    const from = back ? past : ahead;
    const to = from[from.length - 1];
    if (to === undefined || stepping.current) return;
    setRefused(null);
    const ask = (asked.current += 1);
    stepping.current = true;
    capeKit
      .draw(to, { size: 64, animation: 'none' })
      .then((drawn) => {
        if (ask !== asked.current) return;
        if (back) {
          setPast(from.slice(0, -1));
          setAhead((was) => [...was, recipe]);
        } else {
          setAhead(from.slice(0, -1));
          setPast((was) => [...was, recipe]);
        }
        onChange(to, drawn);
      })
      .catch(() => undefined)
      .finally(() => {
        stepping.current = false;
      });
  };

  const colorRow = (key: CapeColorKey) => {
    const now = recipe[key].toLowerCase();
    return (
      <div className={styles.composerRow} key={key}>
        <span className={styles.label}>{c.capeColors[key]}</span>
        <div className={styles.swatches} role="group" aria-label={c.capeColors[key]}>
          {CAPE_SWATCHES.map((hex) => (
            <button
              key={hex}
              type="button"
              className={styles.swatch}
              style={{ '--swatch': hex } as CSSProperties}
              aria-label={`${c.capeColors[key]} ${hex}`}
              aria-pressed={now === hex}
              onClick={() => {
                redraw({ ...recipe, [key]: hex }, key);
              }}
            />
          ))}
        </div>
      </div>
    );
  };

  const body = (
    <>
      <Segmented
        label={c.sectionsLabel}
        options={CAPE_SECTIONS.map((s) => ({ value: s.key, label: c.capeSections[s.key] }))}
        value={section}
        onChange={(next) => {
          setRefused(null);
          setSection(next);
        }}
      />
      {section === 'cloth' && (
        <>
          {colorRow('main')}
          {colorRow('second')}
          {(refused === 'main' || refused === 'second') && (
            <p className={styles.hint}>{c.notFit}</p>
          )}
          <CapePartGroup
            field="background"
            label={c.capeGroups.background}
            recipe={recipe}
            onPick={(next, preview) => {
              setRefused(null);
              commit(next, { preview, size: 64, frames: 1, frameMs: [] });
            }}
          />
          <CapePartGroup
            field="layer0"
            label={c.capeGroups.layer0}
            recipe={recipe}
            onPick={(next, preview) => {
              setRefused(null);
              commit(next, { preview, size: 64, frames: 1, frameMs: [] });
            }}
          />
          {recipe.layers.length >= 1 && (
            <CapePartGroup
              field="layer1"
              label={c.capeGroups.layer1}
              recipe={recipe}
              onPick={(next, preview) => {
                setRefused(null);
                commit(next, { preview, size: 64, frames: 1, frameMs: [] });
              }}
            />
          )}
        </>
      )}
      {section === 'emblem' && (
        <>
          {colorRow('mark')}
          {refused === 'mark' && <p className={styles.hint}>{c.notFit}</p>}
          <div className={styles.composerRow}>
            <span className={styles.label}>{c.capeGroups.place}</span>
            <Segmented
              label={c.capeGroups.place}
              compact
              options={PLACES.map((p) => ({ value: p, label: c.capePlaces[p] }))}
              value={recipe.place === 'top' || recipe.place === 'bottom' ? recipe.place : 'middle'}
              onChange={(next) => {
                redraw({ ...recipe, place: next }, 'place');
              }}
            />
          </div>
          <div className={styles.composerRow}>
            <span className={styles.label}>{c.capeGroups.outline}</span>
            <Segmented
              label={c.capeGroups.outline}
              compact
              options={[
                { value: 'on', label: c.capeOutlineOn },
                { value: 'off', label: c.capeOutlineOff },
              ]}
              value={recipe.outline ? 'on' : 'off'}
              onChange={(next) => {
                redraw({ ...recipe, outline: next === 'on' }, 'outline');
              }}
            />
          </div>
          {(refused === 'place' || refused === 'outline') && (
            <p className={styles.hint}>{c.notFit}</p>
          )}
          <CapePartGroup
            field="emblem"
            label={c.capeGroups.emblem}
            recipe={recipe}
            onPick={(next, preview) => {
              setRefused(null);
              commit(next, { preview, size: 64, frames: 1, frameMs: [] });
            }}
          />
        </>
      )}
      {section === 'finish' && (
        <>
          {colorRow('trim')}
          {refused === 'trim' && <p className={styles.hint}>{c.notFit}</p>}
          <div className={styles.composerRow}>
            <span className={styles.label}>{c.capeGroups.light}</span>
            <Segmented
              label={c.capeGroups.light}
              compact
              options={LIGHTS.map((l) => ({
                value: String(l) as '0' | '1' | '2' | '3',
                label: c.capeLights[String(l) as '0' | '1' | '2' | '3'],
              }))}
              value={String(Math.min(3, Math.max(0, recipe.light))) as '0' | '1' | '2' | '3'}
              onChange={(next) => {
                redraw({ ...recipe, light: Number(next) }, 'light');
              }}
            />
          </div>
          <CapePartGroup
            field="border"
            label={c.capeGroups.border}
            recipe={recipe}
            onPick={(next, preview) => {
              setRefused(null);
              commit(next, { preview, size: 64, frames: 1, frameMs: [] });
            }}
          />
        </>
      )}
    </>
  );

  if (embedded) {
    return (
      <div className={styles.create}>
        <div className={styles.composerRow}>
          <span className={[styles.partsTools, styles.pushEnd].join(' ')}>
            <Button
              variant="ghost"
              size="small"
              disabled={past.length === 0}
              aria-label={c.undo}
              title={c.undo}
              onClick={() => {
                step(true);
              }}
            >
              <Icon name="undo" size={16} className={styles.mirror} />
            </Button>
            <Button
              variant="ghost"
              size="small"
              disabled={ahead.length === 0}
              aria-label={c.redo}
              title={c.redo}
              onClick={() => {
                step(false);
              }}
            >
              <Icon name="redo" size={16} className={styles.mirror} />
            </Button>
          </span>
        </div>
        {body}
      </div>
    );
  }

  return (
    <section className={styles.create} aria-labelledby={titleId}>
      <div className={styles.partsHead}>
        <Button variant="ghost" size="small" onClick={onBack}>
          <Icon name="back" size={16} className={styles.mirror} />
          {c.back}
        </Button>
        <h3 id={titleId}>{c.partsTitle({ n })}</h3>
        <span className={[styles.partsTools, styles.pushEnd].join(' ')}>
          <Button
            variant="ghost"
            size="small"
            disabled={past.length === 0}
            aria-label={c.undo}
            title={c.undo}
            onClick={() => {
              step(true);
            }}
          >
            <Icon name="undo" size={16} className={styles.mirror} />
          </Button>
          <Button
            variant="ghost"
            size="small"
            disabled={ahead.length === 0}
            aria-label={c.redo}
            title={c.redo}
            onClick={() => {
              step(false);
            }}
          >
            <Icon name="redo" size={16} className={styles.mirror} />
          </Button>
        </span>
      </div>
      <p className={styles.hint}>{c.partsHint}</p>
      {body}
    </section>
  );
}

function CapePartGroup({
  field,
  label,
  recipe,
  onPick,
}: {
  field: string;
  label: string;
  recipe: CapeRecipe;
  onPick: (next: CapeRecipe, preview: string) => void;
}) {
  const kit = useCreateKit();
  const capeKit = kit.cape ?? null;
  const [choices, setChoices] = useState<readonly SkinPartChoice[]>([]);
  const key = JSON.stringify(recipe);
  const groupId = useId();

  useEffect(() => {
    if (capeKit === null) return;
    let live = true;
    const asked = JSON.parse(key) as CapeRecipe;
    capeKit
      .choices(asked, field)
      .then((answer) => {
        if (live) setChoices(answer);
      })
      .catch(() => {
        if (live) setChoices([]);
      });
    return () => {
      live = false;
    };
  }, [capeKit, field, key]);

  const current = currentValueOf(recipe, field);
  const valid = choices.filter((item): item is SkinPartChoice & { preview: string } => {
    return item.preview !== null;
  });

  if (valid.length === 0) return null;

  return (
    <div className={styles.partGroup} role="group" aria-labelledby={groupId}>
      <div className={styles.partGroupHead}>
        <h4 id={groupId}>{label}</h4>
      </div>
      <ul className={styles.partChoices}>
        {valid.map((item) => {
          const on = current === item.value;
          const name = labelForValue(item.value);
          return (
            <li key={item.value}>
              <button
                type="button"
                className={styles.partChoice}
                aria-pressed={on}
                title={name}
                aria-label={name}
                onClick={() => {
                  onPick(applyCapePart(recipe, field, item.value), item.preview);
                }}
              >
                <span className={styles.capeTile} aria-hidden="true">
                  <SkinPreview label="" {...staticCapeTexture(item.preview)} small />
                </span>
                <span className={styles.partName}>{name}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
