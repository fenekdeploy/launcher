import { useCallback, useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import type { InstanceSummary, PhoneJava } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { useShownError } from '../../lib/useShownError';
import styles from './PhoneJavas.module.css';

const t = strings.settings.phoneJava;

function stateText(java: PhoneJava): string {
  const size = java.bytes === null ? null : formatBytes(java.bytes);
  switch (java.state) {
    case 'builtin':
      return t.builtin;
    case 'downloaded':
      return size === null ? t.offeredNoSize : t.downloaded({ size });
    case 'offered':
      return size === null ? t.offeredNoSize : t.offered({ size });
    case 'unavailable':
      return t.unavailable;
  }
}

/**
 * "Java on the phone": the phone's four Javas in place of the source a computer
 * chooses, how many installations run on each, and Remove for a downloaded one, with what
 * removing means for its installations beside it. Why each version has its own Java opens
 * from "?". The list is read again whenever the installations change.
 */
export function PhoneJavas({ instances }: { instances: InstanceSummary[] }) {
  const [javas, setJavas] = useState<PhoneJava[] | null>(null);
  const reading = useShownError();
  const read = useCallback(() => {
    void ipc.phoneJavas().then(setJavas).catch(reading.catcher);
  }, [reading.catcher]);
  useEffect(() => {
    read();
  }, [read, instances]);
  const remove = useCommand((_requestId: string, major: number) =>
    ipc.removePhoneJava(major).then((list) => {
      setJavas(list);
      return list;
    }),
  );

  return (
    <Panel title={t.title} level={3} help={t.hint}>
      {javas !== null && (
        <ul className={styles.list}>
          {javas.map((java) => (
            <li key={java.major} className={styles.row}>
              <span className={styles.icon} aria-hidden="true">
                <Icon name="java" size={18} />
              </span>
              <span className={styles.text}>
                <span className={styles.name}>
                  {t.name({ major: java.major })}
                  {java.javaVersion !== null && (
                    <bdi className={styles.version} dir="ltr">
                      {java.javaVersion}
                    </bdi>
                  )}
                </span>
                <span className={styles.state}>
                  {stateText(java)} · {t.uses({ count: java.installations })}
                </span>
                {java.state === 'downloaded' && java.installations > 0 && (
                  <span id={`phone-java-${String(java.major)}-again`} className={styles.again}>
                    {t.removeAgain}
                  </span>
                )}
              </span>
              {java.state === 'downloaded' && (
                <Button
                  className={styles.remove}
                  variant="secondary"
                  size="small"
                  aria-disabled={remove.pending || undefined}
                  aria-describedby={
                    java.installations > 0 ? `phone-java-${String(java.major)}-again` : undefined
                  }
                  onClick={() => {
                    if (!remove.pending) void remove.run(java.major);
                  }}
                >
                  {t.remove}
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
      {reading.error !== null && <Notice tone="danger">{reading.error}</Notice>}
      {remove.error !== null && <Notice tone="danger">{remove.error}</Notice>}
    </Panel>
  );
}
