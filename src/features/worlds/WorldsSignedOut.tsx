import { useId } from 'react';
import { Icon, type IconName } from '../../components/Icon';
import { Screen } from '../../components/Screen';
import type { AppSnapshot } from '../../lib/contracts';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import { useReturns } from '../../lib/useReturns';
import { LauncherSignIn } from '../accounts/LauncherSignIn';
import { ServerAdTile } from '../feed/ServerAdTile';
import { useServerAds } from '../feed/useServerAds';
import styles from './Worlds.module.css';
import { WorldsHero } from './WorldsHero';

/** Server ads shown under the own world, in two columns. */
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
  const returns = useReturns(snapshot.network);
  const ads = useServerAds('worlds', ADS_SHOWN, returns);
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
        {/* The own world takes the whole width, so nothing of it narrows or moves when
            servers come; they stand under it, only while there are some. */}
        <div className={styles.paths}>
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
          {ads.length > 0 && (
            <section className={styles.serverPath} aria-labelledby={serversId}>
              <h3 id={serversId} className={styles.pathTitle}>
                {t.serversTitle}
              </h3>
              <p className={styles.pathText}>{t.serversText}</p>
              <div className={styles.pathAds}>
                {ads.map((ad) => (
                  <ServerAdTile key={ad.id} ad={ad} snapshot={snapshot} />
                ))}
              </div>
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
