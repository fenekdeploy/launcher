import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { onDriverQuestion, type DriverQuestion } from '../../lib/launchCheck';
import { strings } from '../../lib/strings';
import {
  DRIVER_MAKER_NAMES as MAKER_NAMES,
  shownDriverVersion as shownVersion,
} from '../../lib/driverVersion';
import { DriverDialog } from '../instances/DriverButton';
import styles from '../instances/CrashHelp.module.css';

/**
 * "This graphics driver crashes the game": Play on Windows with a driver version
 * the signed list names asks first. "Update the graphics driver" opens the maker's page
 * and does not start; "Play anyway" starts and is not asked about this version again;
 * "Not now" does not start.
 */
export function DriverWarning() {
  const t = strings.mods.launchCheck;
  const [question, setQuestion] = useState<DriverQuestion | null>(null);
  const [update, setUpdate] = useState(false);
  useEffect(
    () =>
      onDriverQuestion((next) => {
        setQuestion(next);
        setUpdate(false);
      }),
    [],
  );
  if (question === null) return null;
  const { maker, version, fix } = question.driver;
  const notNow = () => {
    question.answer(false);
  };
  if (update) {
    return <DriverDialog maker={maker} crash={maker} onClose={notNow} />;
  }
  const words = { maker: MAKER_NAMES[maker], version: shownVersion(maker, version) };
  return (
    <Dialog title={t.driverTitle} onClose={notNow} help={t.driverHelp}>
      <p className={styles.lead}>
        {fix === null
          ? t.driverText(words)
          : t.driverTextFix({ ...words, fix: shownVersion(maker, fix) })}
      </p>
      <div className={dialog.actions}>
        <Button
          variant="primary"
          size="small"
          onClick={() => {
            setUpdate(true);
          }}
        >
          {t.driverUpdate}
        </Button>
        <Button
          size="small"
          onClick={() => {
            question.answer(true);
          }}
        >
          {t.start}
        </Button>
        <Button data-closes variant="ghost" size="small" onClick={notNow}>
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
