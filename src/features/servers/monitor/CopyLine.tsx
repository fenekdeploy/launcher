import { useState } from 'react';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import { strings } from '../../../lib/strings';
import own from './BuildsTab.module.css';

const t = strings.monitor.mine.builds;

/** One way in to copy: its name, the text, and Copy. */
export function CopyLine({ label, value }: { label: string; value: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <li className={own.copyLine}>
      <span className={own.copyText}>
        <span className={own.copyLabel}>{label}</span>
        <code className={own.copyValue} dir="ltr">
          {value}
        </code>
      </span>
      <Button
        variant="ghost"
        size="small"
        aria-label={t.copy({ what: label })}
        title={t.copy({ what: label })}
        onClick={() => {
          void navigator.clipboard
            .writeText(value)
            .then(() => {
              setCopied(true);
              window.setTimeout(() => {
                setCopied(false);
              }, 1500);
            })
            .catch(() => undefined);
        }}
      >
        <Icon name={copied ? 'check' : 'copy'} size={16} />
      </Button>
      <span className={own.copied} role="status">
        {copied ? t.copied : ''}
      </span>
    </li>
  );
}
