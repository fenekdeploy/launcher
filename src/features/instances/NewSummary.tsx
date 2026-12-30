import type { ReactNode } from 'react';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon, type IconName } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import { Switch } from '../../components/Switch';
import type { LoaderChoice, PlanSummary } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { strings } from '../../lib/strings';
import type { IconLook } from './icons/installIcon';
import { useRecommendation, workloadLabel } from '../settings/memoryLabel';
import styles from './CreateInstance.module.css';
import { usePlanEstimate } from './usePlanEstimate';
import { onPhone } from './onPhone';

const t = strings.createForm;
const MIB = 1024 * 1024;
/** The Java inside the phone app (`runtime::app::MAJOR`). */
const PHONE_BUILTIN_JAVA = 25;

interface NewSummaryProps {
  name: string;
  /** "Minecraft 1.21.1 · Fabric 0.16.9", empty before a version is chosen. */
  line: string;
  look: IconLook;
  versionId: string;
  loader: LoaderChoice | null;
  /** The choice is complete: its download can be counted. */
  planReady: boolean;
  /** The choice cannot be downloaded as it is (no such version, the loader lacks it). */
  planBlocked: boolean;
  /** The fixed memory for new installations; null uses the recommendation. */
  fixedHeapMib: number | null;
  launcherSkins: boolean;
  onLauncherSkins: (on: boolean) => void;
  /** Create and download can be pressed. */
  ready: boolean;
  pending: boolean;
  error: string | null;
}

/**
 * What the new installation will be (variant 1): as the list will show it,
 * what it downloads (counted by itself), its Java and memory, Fenek Skins, and
 * Create and download at the column's foot.
 */
export function NewSummary({
  name,
  line,
  look,
  versionId,
  loader,
  planReady,
  planBlocked,
  fixedHeapMib,
  launcherSkins,
  onLauncherSkins,
  ready,
  pending,
  error,
}: NewSummaryProps) {
  const { plan, failed } = usePlanEstimate(versionId, loader, planReady);
  const recommendation = useRecommendation(
    fixedHeapMib === null && versionId !== '' ? { versionId, modded: loader !== null } : null,
  );
  const memoryMib = fixedHeapMib ?? recommendation?.mib ?? null;

  let download: { title: string; hint: string | null };
  if (plan !== null) {
    const bytes = plan.missingGameBytes + (plan.runtimeBytes ?? 0);
    download = {
      title: bytes === 0 ? t.downloadNone : t.downloadAbout({ size: formatBytes(bytes) }),
      hint: plan.runtimeBytes === null ? t.downloadJavaLater : null,
    };
  } else if (failed || planBlocked) {
    download = { title: t.downloadUnknown, hint: t.downloadUnknownHint };
  } else {
    download = { title: t.downloadCounting, hint: null };
  }

  return (
    <>
      <aside className={styles.summary} aria-label={t.summaryLabel}>
        <div className={styles.preview}>
          <InstanceTile id="new" size={56} look={look} />
          <span className={styles.previewText}>
            <strong className={styles.previewName} dir="auto">
              {name === '' ? t.title : name}
            </strong>
            {line !== '' && (
              <bdi className={styles.muted} dir="ltr">
                {line}
              </bdi>
            )}
          </span>
        </div>
        <ul className={styles.facts}>
          <SummaryFact icon="downloads" title={download.title} hint={download.hint} live />
          <SummaryFact icon="java" {...javaFact(plan)} />
          {/* Always there, so its answer coming in moves nothing below. */}
          <SummaryFact
            icon="memory"
            title={
              memoryMib === null
                ? t.memoryUnknown
                : t.memoryTitle({ size: formatBytes(memoryMib * MIB) })
            }
            hint={
              memoryMib === null
                ? t.memoryPending
                : fixedHeapMib !== null || recommendation === null
                  ? t.memoryFixedHint
                  : t.memoryHintFor({ reason: workloadLabel(recommendation.workload) })
            }
          />
          <li className={styles.fact}>
            <span className={styles.factIcon} aria-hidden="true">
              <Icon name="skins" size={18} />
            </span>
            <Switch
              className={styles.factSwitch}
              label={
                <span className={styles.factTitle}>
                  <strong>{strings.details.launcherSkins}</strong>
                  <HelpTip label={strings.details.launcherSkins}>{t.skinsHint}</HelpTip>
                </span>
              }
              checked={launcherSkins}
              onChange={onLauncherSkins}
            />
          </li>
        </ul>
        {error !== null && <Notice tone="danger">{error}</Notice>}
      </aside>
      <div className={styles.summaryFoot}>
        <Button
          variant="primary"
          size="large"
          type="submit"
          className={styles.create}
          aria-disabled={pending || !ready || undefined}
        >
          <Icon name="plus" size={18} />
          {pending ? t.creating : t.create}
        </Button>
        <p className={styles.note}>{t.isolationShort}</p>
      </div>
    </>
  );
}

/** The Java line: on a phone, which of its four Javas and whether it is downloaded. */
function javaFact(plan: PlanSummary | null): { title: string; hint: string } {
  if (plan === null) return { title: t.javaUnknown, hint: t.javaPending };
  if (!onPhone() || plan.runtimeBytes === null) {
    return { title: t.javaTitle({ major: plan.javaMajor }), hint: t.javaHint };
  }
  const hint =
    plan.runtimeBytes > 0
      ? t.phone.javaDownload({ size: formatBytes(plan.runtimeBytes) })
      : plan.javaMajor === PHONE_BUILTIN_JAVA
        ? t.phone.javaBuiltin
        : t.phone.javaKept;
  return { title: t.phone.javaTitle({ major: plan.javaMajor }), hint };
}

function SummaryFact({
  icon,
  title,
  hint,
  live = false,
}: {
  icon: IconName;
  title: ReactNode;
  hint: ReactNode;
  /** Changes by itself as the choice changes: told to screen readers politely. */
  live?: boolean;
}) {
  return (
    <li className={styles.fact}>
      <span className={styles.factIcon} aria-hidden="true">
        <Icon name={icon} size={18} />
      </span>
      <span className={styles.factText} aria-live={live ? 'polite' : undefined}>
        <strong>{title}</strong>
        {hint !== null && <span className={styles.factHint}>{hint}</span>}
      </span>
    </li>
  );
}
