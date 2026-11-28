import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PadModeSettings } from './PadModeSettings';
import { padSoundsAllowed, playPadSound, soundOf } from './padSounds';
import { runPadAction } from './useGamepadMode';

const started: number[] = [];

// An audio context that only counts its sounds, as jsdom has none.
vi.mock('../../friends/sound', () => {
  const param = () => ({
    setValueAtTime: () => undefined,
    exponentialRampToValueAtTime: () => undefined,
  });
  const context = {
    state: 'running',
    currentTime: 0,
    destination: {},
    createGain: () => ({ gain: param(), connect: () => undefined }),
    createOscillator: () => ({
      type: 'sine',
      frequency: param(),
      connect: () => undefined,
      start: (at: number) => started.push(at),
      stop: () => undefined,
    }),
  };
  return {
    audio: () => {
      // Each sound a moment after the last, past the repeats' guard.
      context.currentTime += 1;
      return context;
    },
  };
});

Element.prototype.scrollIntoView = () => undefined;

function place(element: Element, left: number, top: number) {
  element.getBoundingClientRect = () => ({
    left,
    top,
    right: left + 100,
    bottom: top + 30,
    width: 100,
    height: 30,
    x: left,
    y: top,
    toJSON: () => ({}),
  });
}

const handlers = { onSearch: () => undefined, onSection: () => undefined, onBack: () => undefined };

afterEach(() => {
  document.body.innerHTML = '';
  localStorage.clear();
  started.length = 0;
});

describe('the gamepad’s sounds', () => {
  it('tick on a move, knock where the focus can go no further, and click on a press', () => {
    document.body.innerHTML = '<button id="a">A</button><button id="b">B</button>';
    const [a, b] = [...document.querySelectorAll('button')];
    if (a === undefined || b === undefined) throw new Error('no buttons');
    place(a, 0, 0);
    place(b, 200, 0);
    a.focus();
    const moved = runPadAction('right', handlers);
    expect(document.activeElement).toBe(b);
    expect(soundOf('right', moved)).toBe('move');
    // Nothing further right, and nothing to scroll.
    expect(runPadAction('right', handlers)).toBe(false);
    expect(soundOf('right', false)).toBe('edge');
    expect(runPadAction('down', handlers)).toBe(false);
    expect(soundOf('accept', true)).toBe('press');
    expect(soundOf('back', true)).toBe('back');
    expect(soundOf('nextSection', true)).toBe('page');
    expect(soundOf('view', true)).toBeNull();
    expect(soundOf('more', true)).toBeNull();
  });

  it('play until turned off in Settings', () => {
    playPadSound('press');
    expect(started).toHaveLength(1);
    render(<PadModeSettings />);
    const toggle = screen.getByRole('switch', { name: 'Gamepad sounds' });
    expect(toggle).toBeChecked();
    fireEvent.click(toggle);
    expect(padSoundsAllowed()).toBe(false);
    playPadSound('press');
    playPadSound('move');
    expect(started).toHaveLength(1);
    // Junk in the stored choice is not "off".
    localStorage.setItem('gamepad.sounds', 'junk');
    expect(padSoundsAllowed()).toBe(true);
  });
});
