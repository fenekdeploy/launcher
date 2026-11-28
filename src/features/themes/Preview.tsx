import type { Corners } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { type Look, lookStyle } from './palette';
import styles from './Themes.module.css';

const t = strings.themes;

/** The small picture of a theme on its card: the rail, a card and Play. */
export function MiniTheme({
  look,
  dark,
  corners,
  className,
}: {
  look: Look;
  dark: boolean;
  corners?: Corners | undefined;
  /** A size or a place in place of the card's. */
  className?: string | undefined;
}) {
  return (
    <span
      className={[styles.mini, className].filter(Boolean).join(' ')}
      style={lookStyle(look, dark, corners)}
      aria-hidden="true"
    >
      <span className={styles.miniRail}>
        <span className={styles.miniMark} />
        <span className={styles.miniDash} />
        <span className={[styles.miniDash, styles.miniDashOn].join(' ')} />
        <span className={styles.miniDash} />
      </span>
      <span className={styles.miniMain}>
        <span className={styles.miniTitle} />
        <span className={styles.miniCard}>
          <span className={styles.miniSoft} />
          <span className={styles.miniLine} />
        </span>
        <span className={styles.miniPlay}>{t.play}</span>
      </span>
    </span>
  );
}

/** The launcher in small, for the editor: the rail, two feed cards and the launch bar. */
export function LauncherPreview({
  look,
  dark,
  corners,
  large = false,
}: {
  look: Look;
  dark: boolean;
  corners: Corners;
  /** The editor's one big preview, with room for the parts' numbers over it. */
  large?: boolean;
}) {
  const nav = strings.nav;
  return (
    <div
      className={[styles.preview, large && styles.previewLarge].filter(Boolean).join(' ')}
      style={lookStyle(look, dark, corners)}
      aria-hidden="true"
    >
      <div className={styles.previewRail}>
        <span className={styles.previewMark} />
        {[nav.feed, nav.home, nav.mods, nav.worlds].map((item, index) => (
          <span
            key={item}
            className={[styles.previewNav, index === 0 && styles.previewNavOn]
              .filter(Boolean)
              .join(' ')}
          >
            {item}
          </span>
        ))}
      </div>
      <div className={styles.previewMain}>
        <div className={styles.previewPage}>
          <span className={styles.previewTitle}>{nav.feed}</span>
          <div className={styles.previewCards}>
            <span className={styles.previewCard}>
              <span className={[styles.previewPicture, styles.previewDay].join(' ')} />
              <span className={styles.previewTag}>{t.previewUpdate}</span>
              <span className={styles.previewName}>{t.previewSnapshot}</span>
            </span>
            <span className={styles.previewCard}>
              <span className={[styles.previewPicture, styles.previewNight].join(' ')} />
              <span className={styles.previewTag}>{t.previewNews}</span>
              <span className={styles.previewName}>{t.previewBuild}</span>
            </span>
          </div>
        </div>
        <div className={styles.previewBar}>
          <span className={styles.previewBlock} />
          <span className={styles.previewInstall}>{t.previewInstallation}</span>
          <span className={styles.previewPlay}>{t.play}</span>
        </div>
      </div>
    </div>
  );
}
