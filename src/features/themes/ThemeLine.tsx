import type { Appearance } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { lookOf, ownTheme, PRESETS } from './palette';
import styles from './Themes.module.css';

const t = strings.themes;

/** The name of the theme in use: an own theme's, or a ready one's. */
function paletteName(appearance: Appearance): string {
  const own = ownTheme(appearance);
  if (own !== null) return own.name;
  const ready = PRESETS.find((preset) => preset.name === appearance.palette) ?? PRESETS[0];
  return t.presets[ready?.name ?? 'verstak'];
}

/** Under the light and dark switch in Settings: the colours in use, and the way to
 * "More → Themes". */
export function ThemeLine({
  appearance,
  onOpen,
}: {
  appearance: Appearance;
  onOpen: (() => void) | undefined;
}) {
  const look = lookOf(appearance, false);
  return (
    <p className={styles.line}>
      <span
        className={styles.lineSwatch}
        style={{ background: look.bg, borderInlineStartColor: look.rail }}
        aria-hidden="true"
      />
      <span>{strings.settings.colours({ name: paletteName(appearance) })}</span>
      {onOpen !== undefined && (
        <button type="button" className={styles.lineLink} onClick={onOpen}>
          {strings.settings.openThemes}
        </button>
      )}
    </p>
  );
}
