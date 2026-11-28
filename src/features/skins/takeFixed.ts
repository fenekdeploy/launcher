// The launcher's way in for a file the player picked or dropped: fixed on the page
// (fixFile.ts), then checked and kept by the core (`skins_take`), with what the
// page changed said among the core's own notes.
import type { PickedTexture, SkinKind } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { base64Of, bytesOf, fixPicked } from './fixFile';

/** A file's name and base64 bytes, fixed and handed to the core; rejects with a
 * SkinsProblem word as the core does. */
export async function takeFixed(
  kind: SkinKind,
  name: string,
  data: string,
  basedOn: string | null = null,
): Promise<PickedTexture> {
  const bytes = bytesOf(data);
  // The core rejects with a SkinsProblem word, and so does this (skinsProblem reads it).
  // eslint-disable-next-line @typescript-eslint/only-throw-error
  if (bytes === null) throw 'bad_png';
  const fixed = await fixPicked(kind, name, bytes);
  // eslint-disable-next-line @typescript-eslint/only-throw-error
  if (!fixed.ok) throw fixed.refusal;
  const sent = fixed.bytes === bytes ? data : base64Of(fixed.bytes);
  const answer = await ipc.skinsTake(kind, fixed.name, sent, basedOn);
  return { ...answer, notes: [...fixed.notes, ...answer.notes] };
}

/** The native dialog, then the picked file as `takeFixed` takes it; null when the
 * dialog was closed. */
export async function pickFixed(kind: SkinKind, title?: string): Promise<PickedTexture | null> {
  const file = await ipc.skinsPick(kind, title);
  if (file === null) return null;
  return takeFixed(kind, file.name, file.data);
}
