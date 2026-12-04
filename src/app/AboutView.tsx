import publicSansLicense from '@fontsource-variable/public-sans/LICENSE?raw';
import golosLicense from '@fontsource-variable/golos-text/LICENSE?raw';
import { useId, useState } from 'react';
import { notoLicenses } from './notoLicense';
import { Button } from '../components/Button';
import { HelpTip } from '../components/HelpTip';
import { Icon, type IconName } from '../components/Icon';
import { Logo } from '../components/Logo';
import { Notice } from '../components/Notice';
import { Panel } from '../components/Panel';
import panel from '../components/Panel.module.css';
import { Screen } from '../components/Screen';
import { SystemInfoPanel } from '../features/diagnostics/SystemInfoPanel';
import { openReview } from '../features/reviews/openReview';
import { UpdatePanel } from '../features/updates/UpdatePanel';
import type { AppSnapshot, ExternalLink, GameLicenses } from '../lib/contracts';
import { ipc } from '../lib/ipc';
import { onPhone } from '../lib/phone';
import { strings } from '../lib/strings';
import { useShownError } from '../lib/useShownError';
import styles from './About.module.css';
import { useAppInfo, type AppInfoState } from './useAppInfo';

const t = strings.about;

/** A page the core opens in the browser, from its fixed list. */
function LinkButton({
  link,
  label,
  icon = 'link',
}: {
  link: ExternalLink;
  label: string;
  icon?: IconName;
}) {
  const opening = useShownError();
  return (
    <div className={styles.link}>
      <IconButton
        icon={icon}
        label={label}
        onClick={() => {
          opening.clear();
          void ipc.openExternal(link).catch(opening.catcher);
        }}
      />
      {opening.error !== null && <Notice tone="danger">{opening.error}</Notice>}
    </div>
  );
}

function IconButton({
  icon,
  label,
  onClick,
}: {
  icon: IconName;
  label: string;
  onClick: () => void;
}) {
  return (
    <Button size="small" onClick={onClick}>
      <Icon name={icon} size={18} />
      {label}
    </Button>
  );
}

/**
 * A phone build's game libraries and their licences: asked for when opened, as
 * the texts are long; a computer has none, and the line goes.
 */
function GameLicensesDetails() {
  const [licenses, setLicenses] = useState<GameLicenses | null | undefined>(undefined);
  const [asked, setAsked] = useState(false);
  if (asked && licenses === null) return null;
  return (
    <details
      className={styles.fonts}
      onToggle={(event) => {
        if (!event.currentTarget.open || asked) return;
        setAsked(true);
        ipc.gameLicenses().then(setLicenses, () => {
          setLicenses(null);
        });
      }}
    >
      <summary>{t.gameLicenses}</summary>
      {licenses?.parts.map((part) => (
        <details key={part.name} className={styles.fonts} dir="ltr" lang="en">
          <summary>{part.name}</summary>
          {part.files.map((file) => (
            <figure key={file.name} className={styles.licenseFile}>
              <figcaption className={styles.hint}>{file.name}</figcaption>
              <pre className={styles.licenseText}>{file.text}</pre>
            </figure>
          ))}
        </details>
      ))}
      {licenses !== undefined && licenses !== null && licenses.versions !== '' && (
        <details className={styles.fonts}>
          <summary>{t.gameVersions}</summary>
          <pre className={styles.licenseText} dir="ltr" lang="en">
            {licenses.versions}
          </pre>
        </details>
      )}
    </details>
  );
}

/** The launcher's name, its version once the core answers, and what it is. */
function Brand({
  info,
  reviews,
  discord,
  reddit,
}: {
  info: AppInfoState;
  reviews: boolean;
  /** Our community Discord server is open and parental control is off. */
  discord: boolean;
  /** Our official subreddit is shown only when parental control is off. */
  reddit: boolean;
}) {
  const headingId = useId();
  return (
    <section className={[panel.panel, styles.about].join(' ')} aria-labelledby={headingId}>
      <div className={styles.brand}>
        <Logo className={styles.logo} />
        <div className={styles.name}>
          <span className={styles.titleRow}>
            <h3 id={headingId} className={styles.title}>
              {strings.brand.name} {strings.brand.suffix}
            </h3>
            <HelpTip label={`${strings.brand.name} ${strings.brand.suffix}`}>
              {strings.foundation.body}
            </HelpTip>
          </span>
          {info.status === 'ready' && (
            <p className={styles.hint}>
              {t.versionLine({
                version: info.info.appVersion,
                profile: info.info.buildProfile,
              })}
            </p>
          )}
        </div>
      </div>
      <p className={styles.hint}>{t.license}</p>
      {/* The bundled fonts travel with their copyright notice and license (OFL 1.1). */}
      <details className={styles.fonts}>
        <summary>{t.fonts}</summary>
        <pre className={styles.licenseText} dir="ltr" lang="en">
          {publicSansLicense}
        </pre>
        <pre className={styles.licenseText} dir="ltr" lang="en">
          {golosLicense}
        </pre>
        <pre className={styles.licenseText} dir="ltr" lang="en">
          {notoLicenses}
        </pre>
      </details>
      {/* Only a phone build carries the game's libraries. */}
      {onPhone() && <GameLicensesDetails />}
      <div className={styles.actions}>
        {discord && <LinkButton link="discord" icon="discord" label={t.discord} />}
        {reddit && <LinkButton link="reddit" icon="reddit" label={t.reddit} />}
        <LinkButton link="source_code" label={t.sourceCode} />
        {reviews && (
          <IconButton
            icon="star"
            label={strings.nav.reviews}
            onClick={() => {
              openReview();
            }}
          />
        )}
      </div>
    </section>
  );
}

/**
 * About (concept A): the launcher and its links, Minecraft's official pages, then
 * the version waiting to be installed and the core's facts. It opens while the core is
 * still loading or failed too; the update and Leave a review wait for its snapshot.
 */
export function AboutView({ snapshot }: { snapshot: AppSnapshot | null }) {
  const { state, reload } = useAppInfo();
  return (
    <Screen title={t.title}>
      <div className={styles.columns}>
        <div className={styles.column}>
          <Brand
            info={state}
            reviews={snapshot !== null}
            discord={snapshot !== null && snapshot.discordCommunity && !snapshot.parental.on}
            reddit={snapshot !== null && !snapshot.parental.on}
          />
          {/* The one place that says the launcher is independent of Mojang. */}
          <p className={styles.independent}>{strings.independentNotice}</p>
          <Panel title={t.officialTitle} level={3}>
            <div className={styles.actions}>
              <LinkButton link="minecraft_eula" label={t.eula} />
              <LinkButton link="minecraft_help" label={t.help} />
            </div>
          </Panel>
        </div>
        <div className={styles.column}>
          {snapshot !== null && <UpdatePanel update={snapshot.update} />}
          <SystemInfoPanel state={state} onRetry={reload} level={3} />
        </div>
      </div>
    </Screen>
  );
}
