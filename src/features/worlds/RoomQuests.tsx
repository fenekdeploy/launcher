import { useEffect, useState } from 'react';
import { Panel } from '../../components/Panel';
import type { SharedQuests, WorldsMember, WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { language, strings } from '../../lib/strings';
import { agoText } from '../../lib/time';
import { QuestsSummary, WhoseProgress } from '../instances/WorldQuests';

const t = strings.quests;

/** Where the quests shown were read. */
type Found = { data: SharedQuests; local: boolean };

/**
 * A room's FTB Quests: the book of the room's pack with the progress of one member,
 * chosen by whose it is; each member's count shows in the choice. The computer that keeps the
 * world reads them from it; any other member's shows what the host last sent, and when. Nothing
 * shows when the room has no quest book.
 */
/** Each member's quest count by nick, and the book's quests, for the members' list. */
export interface QuestCounts {
  room: string;
  total: number;
  done: Map<string, number>;
}

export function RoomQuests({
  room,
  members,
  me,
  onCounts,
}: {
  room: WorldsRoom;
  members: WorldsMember[];
  /** This player's account. */
  me: string | null;
  /** Each member's count, once read; null when the room shows none. */
  onCounts?: (counts: QuestCounts | null) => void;
}) {
  const lang = language();
  const nicks = members.filter((m) => m.state === 'active').map((m) => m.nick);
  const own = members.find((m) => m.account === me)?.nick ?? room.ownerNick;
  const [picked, setPicked] = useState<string | null>(null);
  const chosen = picked !== null && nicks.includes(picked) ? picked : own;
  const world = room.world;
  const single = room.kind === 'single';
  const nickList = nicks.join(' ');
  const [result, setResult] = useState<{ room: string; found: Found | null } | null>(null);

  useEffect(() => {
    let live = true;
    const list = nickList === '' ? [] : nickList.split(' ').slice(0, 64);
    const kept = () =>
      ipc
        .worldsRoomQuestsKept(room.id, list, chosen, room.minecraft, lang)
        .then((data): Found | null => (data ? { data, local: false } : null));
    // The world on this computer first: the owner's, unless it is kept elsewhere.
    const read =
      world === null
        ? kept()
        : ipc
            .worldsRoomQuests({ room: room.id, world, single }, list, chosen, lang)
            .then((data) => (data ? { data, local: true } : kept()));
    read.then(
      (found) => {
        if (live) setResult({ room: room.id, found });
      },
      () => {
        if (live) setResult({ room: room.id, found: null });
      },
    );
    return () => {
      live = false;
    };
  }, [room.id, room.minecraft, world, single, nickList, chosen, lang]);

  // While another member's progress is read, the last one stays; another room's does not.
  const found = result?.room === room.id ? result.found : null;
  const counts = found === null || found.data.quests.total === 0 ? null : found.data;
  useEffect(() => {
    if (onCounts === undefined) return;
    if (counts === null) {
      onCounts(null);
      return;
    }
    const done = new Map<string, number>();
    for (const player of counts.players) {
      if (player.done !== null) done.set(player.nick, player.done);
    }
    onCounts({ room: room.id, total: counts.quests.total, done });
  }, [counts, onCounts, room.id]);
  if (found === null || found.data.quests.total === 0) return null;
  const { data } = found;
  const source = found.local
    ? t.roomSource
    : data.updated === undefined
      ? t.hostSource
      : `${t.hostSource}, ${t.updated({ when: agoText(data.updated) })}`;
  return (
    <Panel>
      <QuestsSummary
        data={data.quests}
        worldName={room.name}
        source={source}
        doneBy={others(data.doneBy, data.players.find((p) => p.shown)?.nick ?? chosen)}
        extra={
          data.players.length > 1 ? (
            <WhoseProgress
              players={data.players}
              total={data.quests.total}
              mine={own}
              onChange={setPicked}
            />
          ) : undefined
        }
      />
    </Panel>
  );
}

/** Who did each quest besides the member whose progress shows: theirs is the book itself. */
function others(
  doneBy: Record<string, string[]> | undefined,
  shown: string,
): Record<string, string[]> | undefined {
  if (doneBy === undefined) return undefined;
  const lower = shown.toLowerCase();
  const kept: Record<string, string[]> = {};
  for (const [quest, nicks] of Object.entries(doneBy)) {
    const rest = nicks.filter((nick) => nick.toLowerCase() !== lower);
    if (rest.length > 0) kept[quest] = rest;
  }
  return kept;
}
