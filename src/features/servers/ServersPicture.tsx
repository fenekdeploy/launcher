import { strings } from '../../lib/strings';
import styles from '../worlds/PixelArt.module.css';
import serversDay from './servers-day.webp';
import serversNight from './servers-night.webp';

/**
 * The picture of a Servers screen with no server to show: Fenek and players by a stone
 * castle with banners and a glowing portal, in daytime for the light theme and nighttime
 * for the dark one. No text, so it needs no mirroring. It fills its container's width.
 */
export function ServersPicture({ className }: { className?: string | undefined }) {
  return (
    <span
      className={[styles.heroArt, className].filter(Boolean).join(' ')}
      role="img"
      aria-label={strings.servers.picture}
    >
      <img
        className={styles.heroDay}
        src={serversDay}
        width={1280}
        height={720}
        alt=""
        decoding="async"
      />
      <img
        className={styles.heroNight}
        src={serversNight}
        width={1280}
        height={720}
        alt=""
        decoding="async"
      />
    </span>
  );
}
