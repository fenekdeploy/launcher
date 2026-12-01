import type { SyncCloudProvider } from '../../lib/contracts';
import styles from './CloudMark.module.css';

/** The cloud's own mark: OneDrive's cloud or Google Drive's triangle. Decorative: its
 * name goes with it in words. */
export function CloudMark({ provider, size = 28 }: { provider: SyncCloudProvider; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" focusable="false">
      {provider === 'onedrive' ? (
        <path
          className={styles.onedrive}
          d="M10.2 6a5.2 5.2 0 0 1 4.7 3 4.2 4.2 0 0 1 6 3.6A3.4 3.4 0 0 1 20.3 19H5.8a4 4 0 0 1-.7-7.9A5.2 5.2 0 0 1 10.2 6z"
        />
      ) : (
        <>
          <path className={styles.driveYellow} d="M8.6 3h6.8l6.6 11.4h-6.8z" />
          <path className={styles.driveGreen} d="M8.6 3 2 14.4l3.4 5.9L12 8.9z" />
          <path className={styles.driveBlue} d="M5.4 20.3h13.2l3.4-5.9H8.8z" />
        </>
      )}
    </svg>
  );
}
