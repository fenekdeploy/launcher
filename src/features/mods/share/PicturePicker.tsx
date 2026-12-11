// The picture of what a player shares: one Fenek found in the
// file, or the player's own, picked or dropped.
import { useRef, useState } from 'react';
import { HelpTip } from '../../../components/HelpTip';
import { Icon } from '../../../components/Icon';
import { Notice } from '../../../components/Notice';
import { useFileDrop } from '../../../lib/fileDrop';
import { ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { onPhone } from '../../instances/onPhone';
import styles from './ShareFile.module.css';
import { MAX_PICTURE, PICTURE_TYPES } from './pictures';

function Picture({ src, className }: { src: string | null; className: string | undefined }) {
  return src === null ? (
    <span className={className} aria-hidden="true">
      <Icon name="image" size={24} />
    </span>
  ) : (
    <img src={src} alt="" className={className} />
  );
}

/**
 * The picture: one Fenek found in the file, or the player's own, picked or dropped on
 * the block. The block lights up while a picture is dragged over it.
 */
export function PicturePicker({
  found,
  picked,
  mine,
  onPick,
  onMine,
  onRemoveMine,
}: {
  found: string[];
  picked: string | null;
  mine: string | null;
  onPick: (src: string) => void;
  onMine: (src: string) => void;
  onRemoveMine: () => void;
}) {
  const t = strings.mods.ownShare;
  const block = useRef<HTMLDivElement>(null);
  const [bad, setBad] = useState(false);
  const phone = onPhone();
  const over = useFileDrop(block, {
    enabled: !phone,
    accepts: (carried) => carried.items === 1 && carried.folders === 0,
    onDrop: () => {
      void ipc
        .droppedFiles(MAX_PICTURE, 0)
        .then((files) => {
          const file = files[0];
          const extension = /\.([a-z0-9]+)$/i.exec(file?.name ?? '')?.[1]?.toLowerCase() ?? '';
          const type = Object.hasOwn(PICTURE_TYPES, extension)
            ? PICTURE_TYPES[extension]
            : undefined;
          if (file?.data == null || file.tail || type === undefined) {
            setBad(true);
            return;
          }
          setBad(false);
          onMine(`data:${type};base64,${file.data}`);
        })
        .catch(() => {
          setBad(true);
        });
    },
  });
  const dragging = over !== null;
  // Two mods may bring the same picture: each one once.
  const shown = [...new Set(found)].slice(0, mine === null ? 4 : 3);
  return (
    <div className={styles.pickerWrap}>
      <div ref={block} className={styles.picker} data-drag={dragging ? '' : undefined}>
        <span className={styles.current}>
          <Picture src={picked} className={styles.currentPicture} />
        </span>
        <div className={styles.side}>
          <p className={styles.pickHead}>
            <span>{t.picture}</span>
            <HelpTip label={t.picture}>{t.pictureTip}</HelpTip>
          </p>
          <div className={styles.thumbs} role="radiogroup" aria-label={t.picture}>
            {mine !== null && (
              <span className={styles.thumbWrap}>
                <button
                  type="button"
                  role="radio"
                  aria-checked={picked === mine}
                  aria-label={t.pictureOwn}
                  className={styles.thumb}
                  onClick={() => {
                    onPick(mine);
                  }}
                >
                  <img src={mine} alt="" />
                </button>
                <button
                  type="button"
                  className={styles.thumbRemove}
                  aria-label={t.pictureRemove}
                  title={t.pictureRemove}
                  onClick={onRemoveMine}
                >
                  <Icon name="x" size={12} />
                </button>
              </span>
            )}
            {shown.map((src, i) => (
              <button
                key={src}
                type="button"
                role="radio"
                aria-checked={picked === src}
                aria-label={`${t.picture} ${String(i + 1)}`}
                className={styles.thumb}
                onClick={() => {
                  onPick(src);
                }}
              >
                <img src={src} alt="" />
              </button>
            ))}
            <button
              type="button"
              className={styles.addThumb}
              aria-label={t.pictureOwn}
              title={t.pictureOwn}
              onClick={() => {
                void ipc
                  .modsPublishIcon(t.pictureOwn)
                  .then((icon) => {
                    if (icon === null) return;
                    setBad(false);
                    onMine(icon.preview);
                  })
                  .catch(() => {
                    setBad(true);
                  });
              }}
            >
              <Icon name="upload" size={18} />
            </button>
          </div>
          {dragging ? (
            <p className={styles.dropNote}>
              <Icon name="upload" size={16} />
              {t.pictureDrop}
            </p>
          ) : (
            <p className={styles.pickNote}>{phone ? t.pictureFoundPhone : t.pictureFound}</p>
          )}
        </div>
      </div>
      {bad && <Notice tone="warning">{t.pictureBad}</Notice>}
    </div>
  );
}
