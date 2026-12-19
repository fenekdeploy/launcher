import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { Segmented } from '../../components/Segmented';
import type { ModsYours, ModsYoursChoice } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { Letter } from './share/ShareSide';
import styles from './PackYours.module.css';

/**
 * "Your mods": the mods the player added to a shared pack's installation
 * themselves. The update leaves them as they are unless the player picks otherwise;
 * one the new version brings too starts on "Remove", one with no version for the new
 * Minecraft on "Turn off".
 */
export function PackYours({
  yours,
  game,
  picked,
  onPick,
}: {
  yours: readonly ModsYours[];
  /** The Minecraft version after the update, when it changes. */
  game: string | null;
  picked: Record<string, ModsYoursChoice>;
  onPick: (path: string, pick: ModsYoursChoice) => void;
}) {
  const t = strings.mods.packYours;
  if (yours.length === 0) return null;
  const options = [
    { value: 'keep' as const, label: t.keep },
    { value: 'off' as const, label: t.off },
    { value: 'remove' as const, label: t.remove },
  ];
  const note = (y: ModsYours): { text: string; warn: boolean } | null => {
    if (y.note === 'in_pack') return { text: t.inPack, warn: true };
    if (y.note === 'no_version' && game !== null) {
      return { text: t.noVersion({ game }), warn: true };
    }
    if (y.note === 'newer' && y.toNumber !== null && game !== null) {
      return { text: t.newer({ version: y.toNumber, game }), warn: false };
    }
    return null;
  };
  return (
    <section className={styles.yours} aria-label={t.yourMods}>
      <h3 className={styles.title}>
        {t.yourMods}
        <HelpTip label={t.yourMods}>{t.yourModsHelp}</HelpTip>
      </h3>
      <ul className={styles.list}>
        {yours.map((y) => {
          const line = note(y);
          return (
            <li key={y.path} className={styles.row}>
              <span className={styles.name}>
                {y.icon !== null ? (
                  <img className={styles.icon} src={y.icon} alt="" />
                ) : (
                  <Letter className={styles.icon} name={y.title} />
                )}
                <span className={styles.text}>
                  <bdi className={styles.mod}>{y.title}</bdi>
                  {line !== null && (
                    <span className={line.warn ? styles.warn : styles.muted}>
                      {line.warn && <Icon name="warn" size={14} />}
                      {line.text}
                    </span>
                  )}
                </span>
              </span>
              <Segmented
                label={y.title}
                compact
                value={picked[y.path] ?? y.pick}
                options={options}
                onChange={(pick) => {
                  onPick(y.path, pick);
                }}
              />
            </li>
          );
        })}
      </ul>
    </section>
  );
}
