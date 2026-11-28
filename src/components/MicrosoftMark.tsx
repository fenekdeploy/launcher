import styles from './MicrosoftMark.module.css';

/** Microsoft's four squares beside a Microsoft account's player. Decorative: the words
 * "Microsoft" go with it for assistive technology. */
export function MicrosoftMark({ size = 14 }: { size?: number }) {
  return (
    <svg
      className={styles.mark}
      viewBox="0 0 22 22"
      width={size}
      height={size}
      aria-hidden="true"
      focusable="false"
    >
      <rect className={styles.red} x="0" y="0" width="10" height="10" />
      <rect className={styles.green} x="12" y="0" width="10" height="10" />
      <rect className={styles.blue} x="0" y="12" width="10" height="10" />
      <rect className={styles.yellow} x="12" y="12" width="10" height="10" />
    </svg>
  );
}
