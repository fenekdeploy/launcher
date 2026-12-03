import { useState } from 'react';
import { Confirm } from '../../components/Confirm';
import fieldStyles from '../../components/Field.module.css';
import { HelpTip } from '../../components/HelpTip';
import { Notice } from '../../components/Notice';
import { ResetButton } from '../../components/ResetButton';
import resetStyles from '../../components/ResetButton.module.css';
import { Segmented } from '../../components/Segmented';
import type { InstanceSummary, PhoneRendererChoice } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { phoneRendererMismatch, zinkOfferedFor } from './phoneRenderer';

const t = strings.details;

interface PhoneRendererFieldProps {
  label: string;
  instance: InstanceSummary;
  value: PhoneRendererChoice;
  disabled: boolean;
  pending: boolean;
  fitClassName?: string | undefined;
  onChange: (choice: PhoneRendererChoice) => void;
}

/**
 * Safe built-in OpenGL renderer selector for pre-26.2 Android installations
 * (`Auto / MobileGlues / GL4ES`, plus `Zink` where signed Mesa is offered).
 */
export function PhoneRendererField({
  label,
  instance,
  value,
  disabled,
  pending,
  fitClassName,
  onChange,
}: PhoneRendererFieldProps) {
  const zinkOffered = zinkOfferedFor(instance);
  // Picking zink first asks: the game runs several times slower with it.
  const [askZink, setAskZink] = useState(false);
  const mismatch = phoneRendererMismatch(value, instance);
  const options: { value: PhoneRendererChoice; label: string }[] = [
    { value: 'auto', label: t.phoneRendererAuto },
    { value: 'mobileglues', label: t.phoneRendererMobileglues },
    { value: 'gl4es', label: t.phoneRendererGl4es },
    ...(zinkOffered ? [{ value: 'zink' as const, label: t.zinkName }] : []),
  ];

  return (
    <div className={fieldStyles.field}>
      <span className={resetStyles.labelled}>
        <span className={fieldStyles.label} aria-hidden="true">
          {label}
        </span>
        <HelpTip label={label}>
          {zinkOffered ? `${t.phoneRendererHint} ${t.zinkHint}` : t.phoneRendererHint}
        </HelpTip>
        {value !== 'auto' && (
          <ResetButton
            value={t.phoneRendererAuto}
            disabled={disabled}
            pending={pending}
            onReset={() => {
              onChange('auto');
            }}
          />
        )}
      </span>
      <div className={fitClassName}>
        <Segmented
          label={label}
          options={options}
          value={value}
          disabled={disabled}
          pending={pending}
          compact
          onChange={(choice) => {
            if (choice === 'zink' && value !== 'zink') setAskZink(true);
            else onChange(choice);
          }}
        />
      </div>
      {askZink && (
        <Confirm
          label={t.zinkName}
          text={t.zinkAsk}
          action={t.zinkTurnOn}
          actionVariant="primary"
          cancel={t.cancel}
          pending={false}
          onYes={() => {
            setAskZink(false);
            onChange('zink');
          }}
          onNo={() => {
            setAskZink(false);
          }}
        />
      )}
      {mismatch === 'gl4esModern' && (
        <Notice tone="warning" live={false}>
          {t.phoneRendererWarnGl4es}
        </Notice>
      )}
      {mismatch === 'mobilegluesLegacy' && (
        <Notice tone="warning" live={false}>
          {t.phoneRendererWarnMobileglues}
        </Notice>
      )}
    </div>
  );
}
