import type { ReactNode } from 'react';
import { Button } from '../../../components/Button';
import { Icon, type IconName } from '../../../components/Icon';
import { InstanceTile } from '../../../components/InstanceTile';
import { Notice } from '../../../components/Notice';
import type { InstanceSummary, JavaCheck, PhoneResolution, UserData } from '../../../lib/contracts';
import { formatBytes } from '../../../lib/format';
import { numberLocale, strings } from '../../../lib/strings';
import type { IconLook } from '../icons/installIcon';
import { gameLabel } from '../loaderLabel';
import { onPhone } from '../onPhone';
import { effectivePhoneRenderer, phoneRendererLabel, phoneRendererOffered } from '../phoneRenderer';
import { heapLabel } from './heapLabel';
import styles from './InstanceSettings.module.css';
import type { SettingsDraft, changedValues } from './useSettingsDraft';

const t = strings.instanceSettings;
const td = strings.details;
const tj = strings.settings.instanceJava;

/** The game's resolution on a phone, as the summary says it. */
function resolutionText(setting: PhoneResolution, auto: number): string {
  return setting === 'auto'
    ? t.phoneResolutionAutoValue({ percent: auto })
    : t.phoneResolutionPercent({ percent: setting });
}

function issueText(issue: JavaCheck['issues'][number], check: JavaCheck): string {
  return issue === 'older'
    ? tj.issues.older({ required: check.requiredMajor })
    : issue === 'newer'
      ? tj.issues.newer({ required: check.requiredMajor })
      : tj.issues.architecture({ arch: check.arch });
}

interface SettingsSummaryProps {
  instance: InstanceSummary;
  draft: SettingsDraft;
  changed: ReturnType<typeof changedValues>;
  count: number;
  /** The draft's picture; undefined keeps the one it has. */
  look: IconLook | undefined;
  data: UserData | null;
  invalid: boolean;
  pending: boolean;
  error: string | null;
  saved: boolean;
  warnings: JavaCheck | null;
  /** The percent "auto" picks on this phone. */
  autoPercent: number;
  onAccept: () => void;
  onDismiss: () => void;
  onUndo: () => void;
}

/**
 * The settings' result column (variant 1): the installation as the list will
 * show it, what it takes and when it ran, what the draft changes, and Save.
 */
export function SettingsSummary({
  instance,
  draft,
  changed,
  count,
  look,
  data,
  invalid,
  pending,
  error,
  saved,
  warnings,
  autoPercent,
  onAccept,
  onDismiss,
  onUndo,
}: SettingsSummaryProps) {
  const loader =
    instance.loader === null || draft.loaderVersion === null
      ? null
      : { kind: draft.loaderKind ?? instance.loader.kind, version: draft.loaderVersion };
  const line = [
    gameLabel({ versionId: instance.versionId, loader }),
    ...(loader !== null && data !== null ? [t.mods({ count: data.mods })] : []),
  ].join(' · ');
  const heap = Number(draft.heap);
  const width = Number(draft.width);
  const height = Number(draft.height);
  const phone = onPhone();
  const name = draft.name.trim() === '' ? instance.displayName : draft.name.trim();

  return (
    <aside className={styles.summary} aria-label={t.summaryLabel}>
      <div className={styles.preview}>
        <InstanceTile id={instance.id} size={56} look={look} />
        <span className={styles.previewText}>
          <strong className={styles.previewName} dir="auto">
            {name}
          </strong>
          <bdi className={styles.muted} dir="ltr">
            {line}
          </bdi>
        </span>
      </div>
      <ul className={styles.facts}>
        <Fact
          icon="downloads"
          title={data === null ? td.counting : td.taken({ size: formatBytes(data.bytes) })}
          hint={t.usedHint}
        />
        <Fact
          icon="clock"
          title={
            instance.lastPlayedAt === null
              ? t.neverPlayed
              : t.played({
                  when: new Date(instance.lastPlayedAt).toLocaleDateString(numberLocale(), {
                    day: 'numeric',
                    month: 'long',
                  }),
                })
          }
          hint={t.playedHint}
        />
        <Fact
          icon="memory"
          title={
            draft.memoryAuto
              ? t.memoryAuto
              : Number.isInteger(heap) && heap > 0
                ? heapLabel(heap)
                : draft.heap
          }
          hint={
            changed.heap
              ? t.was({
                  value: instance.memoryAuto ? t.memoryAuto : heapLabel(instance.maxHeapMib),
                })
              : td.memoryShort
          }
          changed={changed.heap}
        />
        {phone ? (
          <Fact
            icon="grid"
            title={resolutionText(draft.phoneResolution, autoPercent)}
            hint={
              changed.phoneResolution
                ? t.was({ value: resolutionText(instance.phoneResolution, autoPercent) })
                : t.phoneResolutionShort
            }
            changed={changed.phoneResolution}
          />
        ) : (
          <Fact
            icon="grid"
            title={(draft.fullscreen ? td.windowFullscreen : td.windowSize)({ width, height })}
            hint={
              changed.window
                ? t.was({
                    value: (instance.fullscreen ? td.windowFullscreen : td.windowSize)({
                      width: instance.resolution.width,
                      height: instance.resolution.height,
                    }),
                  })
                : td.windowShort
            }
            changed={changed.window}
          />
        )}
        <Fact
          icon="java"
          title={
            draft.javaMode === 'custom'
              ? !changed.java && instance.customJava !== null
                ? tj.customValue({ version: instance.customJava.javaVersion })
                : t.javaOwn
              : instance.java === null
                ? t.javaManagedAny
                : t.javaManaged({ major: instance.java.major })
          }
          hint={draft.javaMode === 'custom' ? t.javaOwn : t.javaFrom}
          changed={changed.java || changed.jvmArguments}
        />
        {phoneRendererOffered(instance) &&
          (changed.phoneRenderer || draft.phoneRenderer !== 'auto') && (
            <Fact
              icon="grid"
              title={phoneRendererLabel(draft.phoneRenderer)}
              hint={
                changed.phoneRenderer
                  ? t.was({ value: phoneRendererLabel(effectivePhoneRenderer(instance)) })
                  : td.phoneRenderer
              }
              changed={changed.phoneRenderer}
            />
          )}
      </ul>
      {warnings !== null && (
        <Notice tone="warning">
          {warnings.issues.map((issue) => (
            <p key={issue}>{issueText(issue, warnings)}</p>
          ))}
          <p>{tj.confirm}</p>
          <div className={styles.noticeActions}>
            <Button
              variant="primary"
              size="small"
              aria-disabled={pending || undefined}
              onClick={onAccept}
            >
              {tj.useAnyway}
            </Button>
            <Button size="small" onClick={onDismiss}>
              {td.cancel}
            </Button>
          </div>
        </Notice>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={styles.summaryFoot}>
        <Button
          variant="primary"
          size="large"
          type="submit"
          className={styles.save}
          aria-disabled={pending || invalid || count === 0 || undefined}
          aria-busy={pending || undefined}
        >
          <Icon name="check" size={18} />
          {pending ? t.saving : t.save}
        </Button>
        <p className={styles.note}>
          {/* Read out as it changes; Undo stays outside the live text. */}
          <span role="status">
            {invalid ? t.fix : count > 0 ? t.changes({ count }) : saved ? td.saved : t.noChanges}
          </span>
          {count > 0 && !pending && (
            <>
              <span aria-hidden="true"> · </span>
              <button type="button" className={styles.link} onClick={onUndo}>
                {t.undo}
              </button>
            </>
          )}
        </p>
      </div>
    </aside>
  );
}

function Fact({
  icon,
  title,
  hint,
  changed = false,
}: {
  icon: IconName;
  title: ReactNode;
  hint: ReactNode;
  changed?: boolean;
}) {
  return (
    <li className={styles.fact}>
      <span className={styles.factIcon} aria-hidden="true">
        <Icon name={icon} size={18} />
      </span>
      <span className={styles.factText}>
        <strong>{title}</strong>
        <span className={styles.muted}>{hint}</span>
      </span>
      {changed && <span className={styles.changed}>{t.changed}</span>}
    </li>
  );
}
