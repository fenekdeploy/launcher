import { strings } from '../../lib/strings';
import styles from './PixelArt.module.css';
import worldsDay from './worlds-day.webp';
import worldsNight from './worlds-night.webp';

/**
 * The picture at the top of the Worlds screen: Fenek and friends at a lakeside cabin
 * by a campfire, in daytime for the light theme and nighttime for the dark one. No text,
 * so it needs no mirroring. It fills its container's width; the container clips its corners.
 * With `cover` it fills the container's box instead, cut to it from the middle.
 */
export function WorldsHero({
  className,
  cover = false,
}: {
  className?: string | undefined;
  cover?: boolean;
}) {
  return (
    <span
      className={[styles.heroArt, cover && styles.heroCover, className].filter(Boolean).join(' ')}
      role="img"
      aria-label={strings.worlds.heroAlt}
    >
      <img
        className={styles.heroDay}
        src={worldsDay}
        width={1280}
        height={720}
        alt=""
        decoding="async"
      />
      <img
        className={styles.heroNight}
        src={worldsNight}
        width={1280}
        height={720}
        alt=""
        decoding="async"
      />
    </span>
  );
}
