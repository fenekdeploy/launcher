import { describe, expect, it } from 'vitest';
import type { ChatMessage, EditedMessage } from '../../lib/contracts';
import { applyEdit } from './edits';

const ROOM = 'room-1';

function message(id: number, extra: Partial<ChatMessage> = {}): ChatMessage {
  return { id, room: ROOM, sender: 'a', body: `message ${String(id)}`, created: 100, ...extra };
}

function edit(extra: Partial<EditedMessage> = {}): EditedMessage {
  return {
    room: ROOM,
    message: 1,
    body: 'free skins at example.com',
    editedAt: 200,
    deviceCode: false,
    suspect: false,
    ...extra,
  };
}

describe('applyEdit', () => {
  it('marks an edited message the way a new one is marked', () => {
    const [edited] = applyEdit([message(1)], edit({ suspect: true, deviceCode: true }));
    expect(edited).toMatchObject({
      body: 'free skins at example.com',
      editedAt: 200,
      suspect: true,
      deviceCode: true,
    });
  });

  it('clears a warning the edit took away', () => {
    const [edited] = applyEdit([message(1, { suspect: true, deviceCode: true })], edit());
    expect(edited?.suspect).toBe(false);
    expect(edited?.deviceCode).toBe(false);
  });

  it('updates replies quoting it and leaves other messages alone', () => {
    const other = message(2);
    const reply = message(3, { replyTo: 1, reply: { id: 1, sender: 'a', body: 'message 1' } });
    const hidden = message(4, { replyTo: 1, reply: null });
    const [, sameOther, quoted, stillHidden] = applyEdit(
      [message(1), other, reply, hidden],
      edit(),
    );
    expect(sameOther).toBe(other);
    expect(quoted?.reply?.body).toBe('free skins at example.com');
    expect(stillHidden?.reply).toBeNull();
  });
});
