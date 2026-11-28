import { useId } from 'react';
import { Choice } from '../../components/Choice';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { ResetButton } from '../../components/ResetButton';
import { useSettingsDefaults } from '../../lib/useSettingsDefaults';
import type { RouteEdge, RouteView, SettingsPatch, SettingsView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './Network.module.css';

const t = strings.serverRoute;

/** The edges' labels the catalog names; a list may bring others. */
const labels = ['europe', 'asia'] as const;
type Label = (typeof labels)[number];

function known(label: string): label is Label {
  return (labels as readonly string[]).includes(label);
}

/** An edge's name from the catalog by the key the signed list gives it. */
function edgeName(edge: RouteEdge): string {
  return known(edge.label) ? t.edges[edge.label] : t.unknownEdge({ id: edge.id });
}

function edgeHint(edge: RouteEdge): string {
  return known(edge.label) ? t.edgeHints[edge.label] : t.edgeHints.other;
}

/** The way's name: Cloudflare, or the edge's. */
function wayName(route: RouteView): string {
  if (route.current === null) return t.choices.cloudflare;
  const edge = route.edges.find((e) => e.id === route.current);
  return edge === undefined ? t.unknownEdge({ id: route.current }) : edgeName(edge);
}

/**
 * The way to our servers: the launcher's own choice, Cloudflare, or one of
 * the edges of the signed list, and a line on the way in use and why.
 */
export function ServerRouteSettings({
  settings,
  route,
}: {
  settings: SettingsView;
  route: RouteView;
}) {
  const update = useCommand((requestId: string, patch: SettingsPatch) =>
    ipc.setAppSettings(patch, requestId),
  );
  const headingId = useId();
  // "Put back" applies at once, as the choice does.
  const factory = useSettingsDefaults();
  const choices = [
    { value: 'automatic', title: t.choices.automatic, hint: t.hints.automatic },
    { value: 'cloudflare', title: t.choices.cloudflare, hint: t.hints.cloudflare },
    ...route.edges.map((edge) => ({
      value: edge.id,
      title: edgeName(edge),
      hint: edgeHint(edge),
    })),
  ];
  const way = wayName(route);

  return (
    <Panel
      title={t.title}
      level={3}
      headingId={headingId}
      help={t.intro}
      asideAtTitle
      aside={
        factory !== null &&
        settings.serverRoute !== factory.serverRoute && (
          <ResetButton
            value={t.choices.automatic}
            disabled={!settings.writable}
            pending={update.pending}
            onReset={() => {
              void update.run({ serverRoute: factory.serverRoute });
            }}
          />
        )
      }
    >
      <fieldset
        className={styles.choices}
        aria-labelledby={headingId}
        disabled={!settings.writable}
        aria-busy={update.pending || undefined}
      >
        {choices.map((choice) => (
          <Choice
            key={choice.value}
            type="radio"
            name="serverRoute"
            value={choice.value}
            checked={settings.serverRoute === choice.value}
            title={choice.title}
            tip={choice.hint}
            onChange={() => {
              // A change being saved: the choices wait for it but keep the focus.
              if (!update.pending) void update.run({ serverRoute: choice.value });
            }}
          />
        ))}
      </fieldset>
      {route.why === 'picked_unlisted' ? (
        <Notice tone="warning">{t.now.picked_unlisted({ way })}</Notice>
      ) : (
        <p className={styles.now} role="status">
          {t.now[route.why]({ way })}
        </p>
      )}
      {update.error !== null && <Notice tone="danger">{update.error}</Notice>}
    </Panel>
  );
}
