import type { ReactNode } from 'react';
import { LauncherAccountId } from '../features/accounts/accountId';
import { SnowProvider, type Snow } from '../features/themes/winter';

/** What every part of the window may ask for: the winter look and whose account it is. */
export function AppProviders({
  snow,
  account,
  children,
}: {
  snow: Snow;
  account: string | null;
  children: ReactNode;
}) {
  return (
    <LauncherAccountId value={account}>
      <SnowProvider value={snow}>{children}</SnowProvider>
    </LauncherAccountId>
  );
}
