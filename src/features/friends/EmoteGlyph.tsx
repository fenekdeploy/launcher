import { emoteFallback, emoteUrl, isEmoteId } from './emotes';
import styles from './Friends.module.css';

/**
 * Renders either one of the 300 built-in Fenek/Minecraft WebP emotes (crisp at 18px
 * reactions and 64px chat stickers) or a Unicode emoji with a color-emoji font stack.
 */
export function EmoteGlyph({
  value,
  size,
  decorative = true,
  className,
}: {
  value: string;
  size: number;
  decorative?: boolean;
  className?: string;
}) {
  if (isEmoteId(value)) {
    return (
      <img
        src={emoteUrl(value)}
        alt={decorative ? '' : emoteFallback(value)}
        aria-hidden={decorative || undefined}
        width={size}
        height={size}
        decoding="async"
        draggable={false}
        className={[styles.emoteImg, className].filter(Boolean).join(' ')}
      />
    );
  }
  return (
    <span
      className={[styles.emojiChar, className].filter(Boolean).join(' ')}
      style={{ fontSize: `${String(size)}px` }}
      aria-hidden={decorative || undefined}
    >
      {value}
    </span>
  );
}
