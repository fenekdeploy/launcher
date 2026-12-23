import { useEffect, useId, useRef, useState } from 'react';
import { Icon, type IconName } from '../../components/Icon';
import { Loading } from '../../components/Loading';
import { Screen } from '../../components/Screen';
import type { AppSnapshot } from '../../lib/contracts';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { LauncherSignIn } from '../accounts/LauncherSignIn';
import { ASPECT } from '../feed/mosaic';
import { ServerAdTile } from '../feed/ServerAdTile';
import { useServerAdsState } from '../feed/useServerAds';
import styles from './Worlds.module.css';
import { WorldsHero } from './WorldsHero';

/** Server ads shown beside the own world, in two columns. */
const ADS_SHOWN = 2;

/**
 * Worlds before the launcher account is signed in (variants 1 and 3 of the
 * first-run board): the two ways to play together, an own world, which needs the
 * account and signs in right here, and a server from the server ads (place
 * `worlds`), which does not; then what else the account opens.
 */
export function WorldsSignedOut({ snapshot }: { snapshot: AppSnapshot }) {
  const t = strings.worlds.signedOut;
  const account = snapshot.account.launcherAccount;
  // Back online: the servers are asked for again.
  const network = snapshot.network;
  const [returns, setReturns] = useState(0);
  const wasOffline = useRef(network === 'offline');
  useEffect(() => {
    if (network === 'offline') wasOffline.current = true;
    else if (network === 'online' && wasOffline.current) {
      wasOffline.current = false;
      setReturns((count) => count + 1);
    }
  }, [network]);
  const { ads, state } = useServerAdsState('worlds', ADS_SHOWN, returns);
  const offline = ads.length === 0 && (network === 'offline' || state === 'failed');
  // A phone has no room to spare: the servers' column shows only with servers in it
  // the computer keeps its place for them.
  const servers = !onPhone() || ads.length > 0;
  const ownId = useId();
  const serversId = useId();
  const moreId = useId();
  const more: { icon: IconName; title: string; text: string }[] = [
    { icon: 'skins', title: t.skinsTitle, text: t.skinsText },
    { icon: 'chat', title: t.friendsTitle, text: t.friendsText },
    { icon: 'star', title: t.reviewsTitle, text: t.reviewsText },
  ];
  return (
    <Screen title={strings.worlds.title}>
      <div className={styles.firstRun}>
        {/* The servers' column is there from the start, so the own world's never
            narrows when they come. */}
        <div className={[styles.paths, servers && styles.pathsTwo].filter(Boolean).join(' ')}>
          <section className={styles.ownPath} aria-labelledby={ownId}>
            <div className={styles.ownPicture}>
              <WorldsHero cover className={styles.ownArt} />
            </div>
            <div className={styles.pathBody}>
              <h3 id={ownId} className={styles.pathTitle}>
                {t.ownTitle}
              </h3>
              <p className={styles.pathText}>{onPhone() ? t.phoneOwnText : t.ownText}</p>
              {account.needsSignIn && <p className={styles.pathNote}>{t.signInAgain}</p>}
              <LauncherSignIn account={account} />
            </div>
          </section>
          {servers && (
            <section className={styles.serverPath} aria-labelledby={serversId}>
              <h3 id={serversId} className={styles.pathTitle}>
                {t.serversTitle}
              </h3>
              <p className={styles.pathText}>{t.serversText}</p>
              {/* The servers' place keeps one height while they come, fail or are not
                there: shapes of the tiles hold it, and the words sit over them.
*/}
              {ads.length > 0 ? (
                <div className={styles.pathAds}>
                  {ads.map((ad) => (
                    <ServerAdTile key={ad.id} ad={ad} snapshot={snapshot} />
                  ))}
                </div>
              ) : (
                <div className={styles.pathWaiting}>
                  <div className={styles.pathAds} aria-hidden="true">
                    {Array.from({ length: ADS_SHOWN }, (_, index) => (
                      <div key={index} className={styles.ghostTile}>
                        <div className={styles.ghostMedia} style={{ aspectRatio: ASPECT.wide }} />
                        <div className={styles.ghostWords} />
                      </div>
                    ))}
                  </div>
                  {offline ? (
                    <div className={[styles.pathOver, styles.pathOffline].join(' ')}>
                      <span className={styles.pathOfflineIcon} aria-hidden="true">
                        <Icon name="offline" size={24} />
                      </span>
                      <span className={styles.pathOfflineTitle}>{t.serversOfflineTitle}</span>
                      <span className={styles.pathOfflineText}>{t.serversOfflineText}</span>
                    </div>
                  ) : state === 'loading' ? (
                    <Loading label={t.serversLoading} className={styles.pathOver} />
                  ) : (
                    <div className={[styles.pathOver, styles.pathOffline].join(' ')}>
                      <p className={styles.pathOfflineText}>{t.serversNone}</p>
                    </div>
                  )}
                </div>
              )}
              {/* Unseen without the servers, so its line stays taken. */}
            </section>
          )}
        </div>
        <section className={styles.opens} aria-labelledby={moreId}>
          <h3 id={moreId} className={styles.opensTitle}>
            {t.moreTitle}
          </h3>
          <ul className={styles.opensList}>
            {more.map((item) => (
              <li key={item.icon} className={styles.opensItem}>
                <span className={styles.stepIcon} aria-hidden="true">
                  <Icon name={item.icon} size={20} />
                </span>
                <span className={styles.opensText}>
                  <span className={styles.stepTitle}>{item.title}</span>
                  <span className={styles.stepDetail}>{item.text}</span>
                </span>
              </li>
            ))}
          </ul>
        </section>
      </div>
    </Screen>
  );
}
