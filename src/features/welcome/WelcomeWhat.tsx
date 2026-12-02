import { useEffect, useRef, useState } from 'react';
import { usePhoneBack } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import type { AppSnapshot } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { isolate, strings } from '../../lib/strings';
import { playerName, defaultPlayer } from '../accounts/players';
import { useLatestRelease } from '../../app/useQuickPlay';
import { ProjectIcon } from '../mods/CatalogTile';
import { usePopularPacks } from '../instances/usePopularPacks';
import { useCreateInstallation } from '../instances/useCreateInstallation';
import { usePlanEstimate } from '../instances/usePlanEstimate';
import type { WelcomeNext } from './Welcome';
import { StepCard } from './Welcome';
import { onPhone } from '../instances/onPhone';
import styles from './Welcome.module.css';

const t = strings.welcome;

type Pick = { kind: 'latest' } | { kind: 'pack'; projectId: string | null } | { kind: 'bring' };

/**
 * Step 2, what to play: the latest release, downloaded while the launcher is
 * looked around; a modpack from the catalog, opened on its page; or what another
 * launcher has, brought in. Skipping is always there.
 */
export function WelcomeWhat({
  snapshot,
  finishing,
  finishError,
  onBack,
  onDone,
}: {
  snapshot: AppSnapshot;
  finishing: boolean;
  finishError: string | null;
  onBack: () => void;
  onDone: (next: WelcomeNext) => void;
}) {
  const latest = useLatestRelease(true);
  const { packs, failed: packsFailed } = usePopularPacks();
  const create = useCreateInstallation();
  const { plan } = usePlanEstimate(latest ?? '', null, latest !== null);
  const [pick, setPick] = useState<Pick>({ kind: 'latest' });
  const name = playerName(defaultPlayer(snapshot.account));
  const titleRef = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    titleRef.current?.focus();
  }, []);
  const busy = finishing || create.pending;
  usePhoneBack(
    true,
    () => {
      if (busy) return false;
      onBack();
    },
    'subscreen',
  );
  const phone = onPhone();

  const go = () => {
    if (busy) return;
    if (pick.kind === 'latest') {
      if (latest === null) return;
      void create
        .run({
          name: t.latestTitle({ version: latest }),
          versionId: latest,
          loader: null,
          picture: 'grass_block',
          launcherSkins: true,
        })
        .then((made) => {
          if (made !== undefined) onDone({ kind: 'feed' });
        });
      return;
    }
    if (pick.kind === 'pack') {
      onDone(
        pick.projectId === null ? { kind: 'pack' } : { kind: 'pack', projectId: pick.projectId },
      );
      return;
    }
    onDone({ kind: 'bringIn' });
  };
  const goLabel =
    pick.kind === 'latest' ? t.start : pick.kind === 'pack' ? t.openPack : t.bringButton;
  const facts = [
    plan === null
      ? null
      : strings.instances.start.about({
          size: formatBytes(plan.missingGameBytes + (plan.runtimeBytes ?? 0)),
        }),
    plan === null ? null : strings.createForm.javaTitle({ major: plan.javaMajor }),
  ];

  return (
    <StepCard
      at={2}
      foot={
        <>
          {/* A phone: Back as its arrow, so it and Skip share a row over the main button. */}
          <Button
            onClick={onBack}
            aria-disabled={busy || undefined}
            aria-label={phone ? t.back : undefined}
            title={phone ? t.back : undefined}
          >
            <Icon name="back" size={18} className={styles.mirror} />
            {!phone && t.back}
          </Button>
          <Button
            variant="ghost"
            className={styles.push}
            aria-disabled={busy || undefined}
            onClick={() => {
              if (!busy) onDone({ kind: 'feed' });
            }}
          >
            {t.skip}
          </Button>
          <Button
            variant="primary"
            className={styles.go}
            aria-disabled={busy || (pick.kind === 'latest' && latest === null) || undefined}
            onClick={go}
          >
            {pick.kind === 'latest' && <Icon name="downloads" size={18} />}
            {goLabel}
          </Button>
        </>
      }
    >
      <h2 ref={titleRef} className={styles.title} tabIndex={-1}>
        {t.whatTitle({ name: isolate(name) })}
      </h2>
      <div className={styles.picks} role="radiogroup" aria-label={t.stepWhat}>
        <label className={styles.pick}>
          <span className={styles.pickHead}>
            <input
              type="radio"
              name="welcome-what"
              checked={pick.kind === 'latest'}
              onChange={() => {
                setPick({ kind: 'latest' });
              }}
            />
            <span className={styles.chip}>{strings.accounts.hero.recommended}</span>
          </span>
          <InstanceTile
            id="latest"
            size={56}
            look={{ kind: 'art', key: 'grass_block', ground: null }}
          />
          <strong>{t.latestTitle({ version: latest ?? '…' })}</strong>
          <p>{t.latestText}</p>
          <ul className={styles.facts}>
            <li>
              <Icon name="downloads" size={16} />
              {facts[0] ?? '…'}
            </li>
            <li>
              <Icon name="java" size={16} />
              {facts[1] ?? '…'}
            </li>
          </ul>
        </label>
        <div className={styles.pick}>
          <label className={styles.pickHead}>
            <input
              type="radio"
              name="welcome-what"
              checked={pick.kind === 'pack'}
              onChange={() => {
                setPick({ kind: 'pack', projectId: packs[0]?.id ?? null });
              }}
            />
            {t.packsTitle}
          </label>
          <p>{t.packsText}</p>
          {packs.length === 0 ? (
            <p role="status">{packsFailed ? t.packsNone : t.packsLoading}</p>
          ) : (
            <ul className={styles.packs}>
              {packs.map((hit) => (
                <li key={hit.id}>
                  <label className={styles.pack}>
                    <input
                      type="radio"
                      name="welcome-pack"
                      aria-label={hit.title}
                      checked={pick.kind === 'pack' && pick.projectId === hit.id}
                      onChange={() => {
                        setPick({ kind: 'pack', projectId: hit.id });
                      }}
                    />
                    <ProjectIcon hit={hit} className={styles.packIcon} />
                    <span className={styles.packText}>
                      <strong dir="auto">{hit.title}</strong>
                      <span dir="auto">{hit.summary}</span>
                    </span>
                  </label>
                </li>
              ))}
            </ul>
          )}
          <button
            type="button"
            className={[styles.link, styles.pickEnd].join(' ')}
            onClick={() => {
              if (!busy) onDone({ kind: 'pack' });
            }}
          >
            {t.packsAll}
          </button>
        </div>
        <label className={styles.pick}>
          <span className={styles.pickHead}>
            <input
              type="radio"
              name="welcome-what"
              checked={pick.kind === 'bring'}
              onChange={() => {
                setPick({ kind: 'bring' });
              }}
            />
            {t.bringTitle}
          </span>
          <p>{t.bringText}</p>
          <span className={[styles.pickEnd, styles.bringIcon].join(' ')} aria-hidden="true">
            <Icon name="import" size={28} className={styles.mirror} />
          </span>
        </label>
      </div>
      <button
        type="button"
        className={styles.link}
        onClick={() => {
          if (!busy) onDone({ kind: 'create' });
        }}
      >
        <Icon name="sliders" size={16} />
        {t.own}
      </button>
      {create.error !== null && <Notice tone="danger">{create.error}</Notice>}
      {finishError !== null && <Notice tone="danger">{finishError}</Notice>}
    </StepCard>
  );
}
