import { useMemo, useState } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Icon } from '../../../components/Icon';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import own from './BuildsTab.module.css';
import { serverQrSvg } from './qrPicture';

const t = strings.monitor.mine.builds;

/** The saved picture's side, in pixels: big enough to print on a poster. */
const PICTURE = 1024;

function svgUrl(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** Draws the code into a PNG (base64, without the data: prefix). */
function pngOf(svg: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const picture = new Image();
    picture.onload = () => {
      const canvas = document.createElement('canvas');
      canvas.width = PICTURE;
      canvas.height = PICTURE;
      const g = canvas.getContext('2d');
      if (g === null) {
        reject(new Error('no canvas'));
        return;
      }
      g.drawImage(picture, 0, 0, PICTURE, PICTURE);
      const url = canvas.toDataURL('image/png');
      resolve(url.slice(url.indexOf(',') + 1));
    };
    picture.onerror = () => {
      reject(new Error('no picture'));
    };
    picture.src = svgUrl(svg);
  });
}

/**
 * "QR code" under "How players join": the server's page link as a code with our
 * logo, to show on a stream or print, and a button that saves it as a picture.
 */
export function ServerQr({ link, shown }: { link: string; shown: string }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const svg = useMemo(() => serverQrSvg(link, PICTURE, t.qrTitle), [link]);
  if (svg === null) return null;

  const save = async () => {
    setBusy(true);
    setSaid(null);
    try {
      const name = await ipc.monitorSaveQr(await pngOf(svg), t.qrTitle);
      if (name !== null) setSaid(t.qrSaved({ name }));
    } catch {
      setSaid(t.qrFailed);
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Button
        variant="secondary"
        size="small"
        onClick={() => {
          setSaid(null);
          setOpen(true);
        }}
      >
        <Icon name="grid" size={16} />
        {t.qr}
      </Button>
      {open && (
        <Dialog
          title={t.qrTitle}
          onClose={() => {
            setOpen(false);
          }}
        >
          <div className={own.qr}>
            <img className={own.qrPicture} src={svgUrl(svg)} alt={t.qrTitle} />
            <span className={own.note}>
              <bdi dir="ltr">{shown}</bdi>
            </span>
            <Button variant="primary" disabled={busy} onClick={() => void save()}>
              <Icon name="downloads" size={16} />
              {t.qrSave}
            </Button>
            <span className={own.note} role="status">
              {said ?? ''}
            </span>
          </div>
        </Dialog>
      )}
    </>
  );
}
