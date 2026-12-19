import { useEffect, useState } from 'react';
import { ipc } from '../../lib/ipc';
import { onOwnSkinChanged } from './ownSkin';
import { isPngDataUrl, isWardrobe } from './textures';

/** The last worn skin found this run: a screen shown again draws it at once while it
 * asks anew. */
let last: { owner: string; texture: string | null } | null = null;

/** Forgets the skin found this run (tests start afresh). */
export function forgetOwnSkin() {
  last = null;
}

/**
 * The launcher account's worn skin as a data: URL while `owner` (that account's nick)
 * is shown; fetched again when the account changes or the skin is changed.
 */
export function useOwnSkin(owner: string | null): string | null {
  const [shown, setShown] = useState<{ owner: string; texture: string | null } | null>(() =>
    last !== null && last.owner === owner ? last : null,
  );
  const [changes, setChanges] = useState(0);
  useEffect(
    () =>
      onOwnSkinChanged(() => {
        setChanges((n) => n + 1);
      }),
    [],
  );
  useEffect(() => {
    if (owner === null) return;
    let live = true;
    ipc
      .skinsMine()
      .then((mine: unknown) =>
        isWardrobe(mine) && mine.skin !== null ? ipc.skinsTexture(mine.skin.hash) : null,
      )
      .then((url) => {
        // An answer to an older ask (another account, a skin since changed) is dropped.
        if (!live) return;
        last = { owner, texture: isPngDataUrl(url) ? url : null };
        setShown(last);
      })
      // Only a picture: the head this account had stays, or the default one.
      .catch(() => {
        if (live) setShown((prev) => (prev?.owner === owner ? prev : { owner, texture: null }));
      });
    return () => {
      live = false;
    };
  }, [owner, changes]);
  return owner !== null && shown?.owner === owner ? shown.texture : null;
}
