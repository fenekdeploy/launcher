import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import type { DriverMaker, DriverOffer } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { DRIVER_MAKER_NAMES as MAKER_NAMES } from '../../lib/driverVersion';
import { strings } from '../../lib/strings';
import styles from '../sandbox/SandboxIntro.module.css';
import type { InstallIconKey } from './icons/art';

/** "Install the driver" and its window: the maker's page, or Windows Update. */
export function DriverButton({ offer }: { offer: DriverOffer }) {
  const t = strings.smooth.driver;
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        size="small"
        onClick={() => {
          setOpen(true);
        }}
      >
        <Icon name="downloads" size={16} />
        {t.button}
      </Button>
      {open && (
        <DriverDialog
          maker={offer.maker}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </>
  );
}

/** The window itself; `crash`, the vendor of the driver a game crashed in, words it for
 * that crash and opens that maker's page. */
export function DriverDialog({
  maker,
  crash,
  onClose,
}: {
  maker: DriverMaker | null;
  crash?: string;
  onClose: () => void;
}) {
  const t = strings.smooth.driver;
  const leadId = useId();
  const [error, setError] = useState<string | null>(null);
  const name = maker === null ? null : MAKER_NAMES[maker];
  const points: { art: InstallIconKey; title: string; text: string }[] = [
    name !== null
      ? {
          art: 'redstone',
          title: t.makerTitle({ maker: name }),
          text: t.makerText({ maker: name }),
        }
      : { art: 'compass', title: t.windowsTitle, text: t.windowsText },
    { art: 'clock', title: t.adultTitle, text: t.adultText },
    crash !== undefined
      ? { art: 'bed', title: t.crashAfterTitle, text: t.crashAfterText }
      : { art: 'bed', title: t.afterTitle, text: t.afterText },
  ];
  const openPage = () => {
    setError(null);
    ipc.openDriverPage(crash).then(onClose, (reason: unknown) => {
      setError(describeIpcError(reason));
    });
  };
  return (
    <Dialog
      title={crash !== undefined ? t.crashTitle : t.title}
      describedBy={leadId}
      onClose={onClose}
    >
      <p id={leadId} className={styles.lead}>
        {crash !== undefined ? t.crashLead : t.lead}
      </p>
      <ul className={styles.points}>
        {points.map((point) => (
          <li key={point.art} className={styles.point}>
            <InstanceTile
              id={`driver-${point.art}`}
              size={56}
              look={{ kind: 'art', key: point.art, ground: null }}
            />
            <span className={styles.text}>
              <strong>{point.title}</strong>
              <span>{point.text}</span>
            </span>
          </li>
        ))}
      </ul>
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={dialog.actions}>
        <Button variant="primary" size="small" onClick={openPage}>
          {name !== null ? t.openMaker({ maker: name }) : t.openWindows}
        </Button>
        <Button size="small" onClick={onClose}>
          {t.notNow}
        </Button>
      </div>
    </Dialog>
  );
}
