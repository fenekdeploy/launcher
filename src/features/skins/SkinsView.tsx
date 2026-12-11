import { useEffect, useState } from 'react';
import type { AppSnapshot, CatalogEntry, PickedTexture } from '../../lib/contracts';
import { ScreenHint } from '../welcome/ScreenHint';
import type { CreateSessionStore } from './createKit';
import { mcAccountsOf } from './minecraft';
import { onOpenedSkin, takeOpenedSkin } from './openedSkin';
import { forgetLastCloset } from './closet';
import { Wardrobe } from './Wardrobe';

interface Props {
  snapshot: AppSnapshot;
  createSession?: CreateSessionStore | undefined;
}

/**
 * The Skins tab: the launcher account's wardrobe. Before the account is signed
 * in, the same screen holds our own skins and capes to try on, and signing in
 * opens the wardrobe on what was tried.
 */
export function SkinsView({ snapshot, createSession }: Props) {
  const account = snapshot.account.launcherAccount;
  const [handed, setHanded] = useState<PickedTexture | null>(null);
  const [handedEntry, setHandedEntry] = useState<CatalogEntry | null>(null);
  const [handedCreate, setHandedCreate] = useState<string | null>(null);
  // A skin another app opened on a phone opens the wardrobe on it anew.
  const [opened, setOpened] = useState(0);
  useEffect(() => {
    const take = () => {
      const skin = takeOpenedSkin();
      if (skin === null) return;
      setHandedEntry(null);
      setHandedCreate(null);
      setHanded(skin);
      setOpened((n) => n + 1);
    };
    take();
    return onOpenedSkin(take);
  }, []);
  const nick = account.id !== null && !account.needsSignIn ? account.nick : null;
  const mcAccounts = mcAccountsOf(snapshot.account.accounts);
  const played = snapshot.account.defaultProfile;
  const hint = <ScreenHint screen="skins" onboarding={snapshot.settings.onboarding} />;
  // Signed out on purpose: the wardrobe kept for a lapsed sign-in is let go.
  const signedOut = account.id === null;
  useEffect(() => {
    if (signedOut) forgetLastCloset();
  }, [signedOut]);
  return (
    <Wardrobe
      key={`${account.id ?? ''}-${nick === null ? 'guest' : 'in'}-${String(opened)}`}
      nick={nick ?? account.nick ?? ''}
      accountId={account.id}
      guest={nick === null ? account : null}
      createSession={createSession}
      hint={hint}
      mcAccounts={mcAccounts}
      played={played}
      picked={handed}
      entry={handedEntry}
      createFrom={handedCreate}
      onPickedOpened={() => {
        setHanded(null);
        setHandedEntry(null);
        setHandedCreate(null);
      }}
      onHandOver={(picked) => {
        setHandedEntry(null);
        setHandedCreate(null);
        setHanded(picked);
      }}
      onHandOverEntry={(entry) => {
        setHanded(null);
        setHandedCreate(null);
        setHandedEntry(entry);
      }}
      onHandOverCreate={(id) => {
        setHanded(null);
        setHandedEntry(null);
        setHandedCreate(id);
      }}
    />
  );
}
