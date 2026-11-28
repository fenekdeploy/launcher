import type { AppSnapshot } from '../../lib/contracts';
import { ServerAdTile } from '../feed/ServerAdTile';
import { useServerAds } from '../feed/useServerAds';
import styles from './Worlds.module.css';

/**
 * A server ad on the side of the Worlds screen (the place `worlds`): one at a
 * time, the service's first, shaped like the feed's. Nothing while it is asked, when
 * none shows, or when the service cannot be reached; it leaves the moment it ends.
 */
export function WorldsAd({ snapshot, refreshes }: { snapshot: AppSnapshot; refreshes: number }) {
  const [ad] = useServerAds('worlds', 1, refreshes);
  if (ad === undefined) return null;
  return (
    <div className={styles.ad}>
      <ServerAdTile key={ad.id} ad={ad} snapshot={snapshot} />
    </div>
  );
}
