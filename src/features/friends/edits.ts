import type { ChatMessage, EditedMessage } from '../../lib/contracts';

/** The chat after an edit: the message takes its new words and warnings, and
 * replies quoting it take the new words. */
export function applyEdit(messages: readonly ChatMessage[], edited: EditedMessage): ChatMessage[] {
  return messages.map((m) =>
    m.id === edited.message
      ? {
          ...m,
          body: edited.body,
          editedAt: edited.editedAt,
          deviceCode: edited.deviceCode,
          suspect: edited.suspect,
        }
      : m.replyTo === edited.message && m.reply != null
        ? { ...m, reply: { ...m.reply, body: edited.body } }
        : m,
  );
}
