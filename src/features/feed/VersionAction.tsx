import { onPhone } from '../instances/onPhone';
import { Icon } from '../../components/Icon';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import type { AppSnapshot } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import { installationOf } from './installations';
import { gameVersionName } from '../../lib/format';

const t = strings.feed;

interface VersionActionProps {
  snapshot: AppSnapshot;
  version: string;
  variant?: 'primary' | 'secondary';
  /** On a card's picture: one word, the version in its name only. */
  short?: boolean;
  /** Opens Installations with this installation selected. */
  onOpenInstallations: (instanceId: string | null) => void;
  /** Opens the new-installation form with this game version chosen. */
  onInstallVersion: (versionId: string) => void;
}

/**
 * Play when an installation of the version is ready, otherwise Install: it
 * opens the installation that is not ready yet, or the new-installation form.
 */
export function VersionAction({
  snapshot,
  version,
  variant = 'secondary',
  short = false,
  onOpenInstallations,
  onInstallVersion,
}: VersionActionProps) {
  const play = useCommand((requestId: string, id: string) => ipc.launchGame(id, requestId));
  const instance = installationOf(snapshot.instances, version);
  const name = gameVersionName(version);
  if (instance?.health === 'ready') {
    const running = snapshot.currentRun !== null;
    const busy = snapshot.activeOperation !== null;
    return (
      <>
        <Button
          variant={variant}
          disabled={running || busy || play.pending}
          aria-label={short && !play.pending ? t.playVersion({ version: name }) : undefined}
          title={short && running ? t.gameRunning : undefined}
          onClick={() => void play.run(instance.id)}
        >
          {short && onPhone() && !play.pending ? (
            <Icon name="play" size={18} />
          ) : play.pending ? (
            t.starting
          ) : short ? (
            t.playShort
          ) : (
            t.playVersion({ version: name })
          )}
        </Button>
        {running && !short && <p role="status">{t.gameRunning}</p>}
        {play.error !== null && <Notice tone="danger">{play.error}</Notice>}
      </>
    );
  }
  return (
    <Button
      variant={variant}
      aria-label={short ? t.install({ version: name }) : undefined}
      title={short && onPhone() ? t.install({ version: name }) : undefined}
      onClick={() => {
        if (instance !== null) onOpenInstallations(instance.id);
        else onInstallVersion(version);
      }}
    >
      {short && onPhone() ? (
        <Icon name="downloads" size={18} />
      ) : short ? (
        t.installShort
      ) : (
        t.install({ version: name })
      )}
    </Button>
  );
}
