// The report of bringing in, shared by the bring-in window and the Installed tab's
// band (ImportReport): the launchers' names, and the installation's report read by the core.
import { useCallback, useEffect, useRef, useState } from 'react';
import type { ModsImportCheck } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/** The launchers as the report names them. */
export const LAUNCHER_NAMES: Record<Exclude<ModsImportCheck['from'], null>, string | null> = {
  prism: 'Prism Launcher',
  minecraft: 'Minecraft Launcher',
  tlauncher: 'TLauncher',
  atlauncher: 'ATLauncher',
  gdlauncher: 'GDLauncher',
  curseforge: 'CurseForge',
  modrinth: 'Modrinth App',
  mrpack: 'Modrinth',
  hmcl: 'HMCL',
  pcl: 'PCL',
  lunar: 'Lunar Client',
  feather: 'Feather Client',
  labymod: 'LabyMod',
  badlion: 'Badlion Client',
  zalith: 'Zalith Launcher',
  fcl: 'Fold Craft Launcher',
  folder: null,
};

/** How often a report with files being looked for is asked again, and how many times. */
const AGAIN_MS = 3 * 60_000;
const AGAIN_TIMES = 5;

/**
 * The report of an installation brought in, read by the core; asked again a few times while
 * the catalog still looks for some of its files.
 */
export function useImportReport(instanceId: string, revision: number) {
  const [report, setReport] = useState<{ id: string; check: ModsImportCheck | null } | null>(null);
  const [again, setAgain] = useState(0);
  const asked = useRef(0);
  const reload = useCallback(() => {
    setAgain((n) => n + 1);
  }, []);
  useEffect(() => {
    const mine = ++asked.current;
    void ipc
      .modsImportReportOf(instanceId)
      .then((check) => {
        if (mine === asked.current) setReport({ id: instanceId, check });
      })
      // Offline or unanswered: no report until it is asked again.
      .catch(() => {
        if (mine === asked.current) setReport({ id: instanceId, check: null });
      });
  }, [instanceId, revision, again]);
  const check = report?.id === instanceId ? report.check : null;
  const looking =
    check?.missing.some((m) => m.state === 'searching' || m.state === 'found') ?? false;
  const times = useRef(0);
  useEffect(() => {
    if (!looking || times.current >= AGAIN_TIMES) return;
    const timer = window.setTimeout(() => {
      times.current += 1;
      setAgain((n) => n + 1);
    }, AGAIN_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [looking, check]);
  return { check, loaded: report?.id === instanceId, reload };
}
