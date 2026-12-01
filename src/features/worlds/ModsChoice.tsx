import { useId } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { Segmented } from '../../components/Segmented';
import type { WorldsModSources, WorldsUnfitSource } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { gameLabel } from '../instances/loaderLabel';
import styles from './ModsChoice.module.css';
import { gameVersionName } from '../../lib/format';

interface Props {
  /** Null while they are read. */
  sources: WorldsModSources | null;
  withMods: boolean;
  /** The installation the world takes its mods from. */
  chosen: string | null;
  onWithMods: (on: boolean) => void;
  onChoose: (instanceId: string) => void;
  onNeedMods?: ((way: 'create' | 'pack') => void) | undefined;
}

/** What an installation that cannot make a world with mods plays: `1.21.4 · OptiFine`. */
function unfitGame(source: WorldsUnfitSource): string {
  if (source.loader === null)
    return strings.loaders.game({ version: gameVersionName(source.minecraft) });
  return strings.worlds.form.unfitGame({
    version: gameVersionName(source.minecraft),
    loader: strings.loaders.names[source.loader],
  });
}

function UnfitList({ list }: { list: readonly WorldsUnfitSource[] }) {
  const t = strings.worlds.form;
  return (
    <ul className={styles.unfit}>
      {list.map((u) => (
        <li key={u.instanceId}>
          <span className={styles.unfitName}>
            <b>
              <bdi>{u.name}</bdi>
            </b>{' '}
            <span className={styles.muted}>
              · <bdi>{unfitGame(u)}</bdi>
            </span>
          </span>
          <span className={styles.muted}>{t.unfit[u.reason]}</span>
        </li>
      ))}
    </ul>
  );
}

/**
 * Without mods or with them (W12): a world with mods takes them from one of the
 * player's installations. With none that fits, it says why each one does not and
 * offers to make one; the world's dialog comes back once it is ready.
 */
export function ModsChoice({ sources, withMods, chosen, onWithMods, onChoose, onNeedMods }: Props) {
  const t = strings.worlds.form;
  const pickName = useId();
  const fit = sources?.fit ?? [];
  const unfit = sources?.unfit ?? [];

  return (
    <fieldset className={styles.choice}>
      <legend className={styles.legend}>
        <span className={styles.legendRow}>
          {t.mods}
          <HelpTip label={t.mods}>
            <b className={styles.tipLine}>{t.noMods}</b>
            <span className={[styles.tipLine, styles.tipGap].join(' ')}>{t.noModsHint}</span>
            <b className={styles.tipLine}>{t.withMods}</b>
            <span className={styles.tipLine}>{t.withModsHint}</span>
            <span className={[styles.tipLine, styles.tipGap].join(' ')}>{t.modsNote}</span>
          </HelpTip>
        </span>
      </legend>
      <Segmented
        label={t.mods}
        fill
        value={withMods}
        options={[
          { value: false, label: t.noMods },
          { value: true, label: t.withMods },
        ]}
        onChange={onWithMods}
      />

      {withMods && sources !== null && fit.length === 0 && (
        <div className={styles.none}>
          <span className={styles.noneIcon} aria-hidden="true">
            <Icon name="mods" size={20} />
          </span>
          <div className={styles.noneBody}>
            <p className={styles.noneTitle}>{t.modsNone}</p>
            <p className={styles.muted}>{t.modsNoneHow}</p>
            {onNeedMods !== undefined && (
              <div className={styles.noneActions}>
                <Button
                  onClick={() => {
                    onNeedMods('create');
                  }}
                >
                  <Icon name="plus" size={18} />
                  {t.newModded}
                </Button>
                <Button
                  onClick={() => {
                    onNeedMods('pack');
                  }}
                >
                  <Icon name="layers" size={18} />
                  {t.takePack}
                </Button>
              </div>
            )}
            {unfit.length > 0 && (
              <div className={styles.why}>
                <p className={styles.whyTitle}>{t.unfitTitle}</p>
                <UnfitList list={unfit} />
              </div>
            )}
          </div>
        </div>
      )}

      {withMods && fit.length > 0 && (
        <>
          <div className={styles.sources} role="radiogroup" aria-label={t.modsPick}>
            {fit.map((s) => (
              <label
                key={s.instanceId}
                className={[styles.source, s.instanceId === chosen && styles.on]
                  .filter(Boolean)
                  .join(' ')}
              >
                <input
                  type="radio"
                  name={pickName}
                  checked={s.instanceId === chosen}
                  onChange={() => {
                    onChoose(s.instanceId);
                  }}
                />
                <InstanceTile id={s.instanceId} size={40} />
                <span className={styles.cardText}>
                  <span className={styles.cardTitle}>
                    <bdi>{s.name}</bdi>
                  </span>
                  <span className={styles.muted}>
                    <bdi>{gameLabel({ versionId: s.minecraft, loader: s.loader })}</bdi>
                  </span>
                </span>
                <span className={styles.count}>{t.modCount({ count: s.mods })}</span>
              </label>
            ))}
          </div>
          {unfit.length > 0 && (
            <details className={styles.more}>
              <summary>{t.unfitMore({ count: unfit.length })}</summary>
              <UnfitList list={unfit} />
            </details>
          )}
        </>
      )}
    </fieldset>
  );
}
