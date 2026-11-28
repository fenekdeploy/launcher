import { serverPageUrl, serverShareBody, type SharedServer } from '../../lib/serverShare';
import { language, strings } from '../../lib/strings';
import { ShareWithFriends } from '../friends/ShareWithFriends';
import { ServerIcon } from './ServerIcon';

/** What the window says of the server it shares. */
export interface ShareTarget {
  server: SharedServer;
  name: string;
  address: string;
  icon: string | null;
}

/**
 * «Invite friends» beside «Copy address»: sends the server into a
 * friend's or a group's chat, where it shows as a card with Play, and gives a link to
 * its page on the site for friends without the launcher.
 */
export function ShareButton({
  target,
  className,
}: {
  target: ShareTarget;
  className?: string | undefined;
}) {
  return (
    <ShareWithFriends
      className={className}
      share={{
        body: serverShareBody(target.server),
        url: serverPageUrl(target.server, language()),
        name: target.name,
        detail: target.address,
        detailLtr: true,
        icon: <ServerIcon name={target.name} icon={target.icon} size="small" />,
        words: strings.servers.share,
      }}
    />
  );
}
