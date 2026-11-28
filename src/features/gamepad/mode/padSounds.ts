// The interface's sounds with a gamepad (stage 9): a quiet tick as the focus
// moves, a click for A, a lower one for B, a soft knock where the focus can go no
// further. Made with Web Audio like the friends' chime (no sound files), only while the
// gamepad mode is on, and turned off in Settings.
import { audio } from '../../friends/sound';
import type { PadAction } from './padInput';

/** The player's choice in Settings: `off` keeps the launcher quiet. */
export const PAD_SOUNDS_KEY = 'gamepad.sounds';

export type PadSound = 'move' | 'edge' | 'press' | 'back' | 'page';

/** Whether the player kept the sounds on (they are, until turned off). */
export function padSoundsAllowed(): boolean {
  try {
    return localStorage.getItem(PAD_SOUNDS_KEY) !== 'off';
  } catch {
    return true;
  }
}

export function allowPadSounds(allowed: boolean) {
  try {
    if (allowed) localStorage.removeItem(PAD_SOUNDS_KEY);
    else localStorage.setItem(PAD_SOUNDS_KEY, 'off');
  } catch {
    // A private window: the choice lasts until the window closes.
  }
}

/** The sound of an action, from whether it moved the focus; none for the rest. */
export function soundOf(action: PadAction, moved: boolean): PadSound | null {
  switch (action) {
    case 'up':
    case 'down':
    case 'left':
    case 'right':
    case 'moveUp':
    case 'moveDown':
      return moved ? 'move' : 'edge';
    case 'accept':
    case 'play':
      return 'press';
    case 'back':
      return 'back';
    case 'prevSection':
    case 'nextSection':
    case 'bigScreen':
      return 'page';
    default:
      return null;
  }
}

// Each sound: its pitch in Hz, how long it rings in seconds, how loud, its wave.
const SOUNDS: Record<
  PadSound,
  { pitch: number; length: number; volume: number; wave: OscillatorType }
> = {
  move: { pitch: 1320, length: 0.035, volume: 0.025, wave: 'sine' },
  edge: { pitch: 180, length: 0.07, volume: 0.04, wave: 'sine' },
  press: { pitch: 880, length: 0.06, volume: 0.04, wave: 'triangle' },
  back: { pitch: 520, length: 0.06, volume: 0.035, wave: 'triangle' },
  page: { pitch: 990, length: 0.05, volume: 0.03, wave: 'sine' },
};

/** The last sound's time, so a held direction's repeats do not pile up. */
let last = 0;

/** Plays a sound of the interface; nothing when turned off or the system gives none. */
export function playPadSound(sound: PadSound) {
  if (!padSoundsAllowed()) return;
  const ctx = audio();
  if (ctx === null) return;
  const play = () => {
    const now = ctx.currentTime;
    if (now - last < 0.03) return;
    last = now;
    const { pitch, length, volume, wave } = SOUNDS[sound];
    const gain = ctx.createGain();
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.exponentialRampToValueAtTime(volume, now + 0.004);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + length);
    gain.connect(ctx.destination);
    const osc = ctx.createOscillator();
    osc.type = wave;
    osc.frequency.setValueAtTime(pitch, now);
    // B and the knock fall a little, the others stay.
    if (sound === 'back' || sound === 'edge')
      osc.frequency.exponentialRampToValueAtTime(pitch * 0.7, now + length);
    osc.connect(gain);
    osc.start(now);
    osc.stop(now + length + 0.02);
  };
  if (ctx.state === 'suspended') {
    void ctx
      .resume()
      .then(play)
      .catch(() => undefined);
  } else {
    play();
  }
}
