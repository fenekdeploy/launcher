import { describe, expect, it } from 'vitest';
import {
  FRAMES_MAX,
  FRAME_MS_DEFAULT,
  framesOf,
  frameMs,
  moved,
  openableWidth,
  removed,
  repeated,
  splitStrip,
  stripPixels,
  timed,
  timesOf,
} from './frames';
import { type Frame, Frames, History, Picture, Step, joined, pack } from './picture';

const RED = pack({ r: 230, g: 40, b: 60, a: 255 });
const BLUE = pack({ r: 40, g: 60, b: 230, a: 255 });

function filled(word: number, size = 64): Picture {
  const p = new Picture(size);
  for (let i = 0; i < size * size; i++) p.setWord(i, word);
  return p;
}

function three(): Frame[] {
  return [filled(1), filled(2), filled(3)].map((picture, i) => ({ picture, ms: 100 * (i + 1) }));
}

describe('frames', () => {
  it('keeps times within the service bounds', () => {
    expect(frameMs(10)).toBe(50);
    expect(frameMs(99_999)).toBe(10_000);
    expect(frameMs(140.4)).toBe(140);
    expect(frameMs(Number.NaN)).toBe(FRAME_MS_DEFAULT);
    expect(frameMs(Number.POSITIVE_INFINITY)).toBe(FRAME_MS_DEFAULT);
    const made = framesOf([filled(1), filled(2), filled(3)], [2600, -5]);
    expect(made.map((f) => f.ms)).toEqual([2600, 50, FRAME_MS_DEFAULT]);
    expect(framesOf([filled(1), filled(2)], [140]).map((f) => f.ms)).toEqual([140, 140]);
    // Frames of another size are left out; more than 32 are not taken.
    expect(framesOf([filled(1), filled(2, 128)], null)).toHaveLength(1);
    expect(
      framesOf(
        Array.from({ length: 40 }, () => filled(1)),
        null,
      ),
    ).toHaveLength(FRAMES_MAX);
  });

  it('repeats, removes, moves and times frames within the bounds', () => {
    const list = three();
    const more = repeated(list, 0);
    expect(more?.map((f) => f.ms)).toEqual([100, 100, 200, 300]);
    expect(more?.[1]?.picture).not.toBe(list[0]?.picture);
    expect(more?.[1]?.picture.data).toEqual(list[0]?.picture.data);
    expect(repeated(list, 7)).toBeNull();
    const full = Array.from({ length: FRAMES_MAX }, () => list[0] as Frame);
    expect(repeated(full, 0)).toBeNull();
    expect(removed(list, 1)?.map((f) => f.ms)).toEqual([100, 300]);
    expect(removed([list[0] as Frame], 0)).toBeNull();
    expect(removed(list, -1)).toBeNull();
    expect(moved(list, 2, 0)?.map((f) => f.ms)).toEqual([300, 100, 200]);
    expect(moved(list, 0, 3)).toBeNull();
    expect(moved(list, 1, 1)).toBeNull();
    expect(timed(list, 1, 5)?.map((f) => f.ms)).toEqual([100, 50, 300]);
    expect(timed(list, null, 140)?.map((f) => f.ms)).toEqual([140, 140, 140]);
    expect(timed(list, 0, 100)).toBeNull();
    expect(timed(list, 9, 100)).toBeNull();
    expect(timesOf(list)).toEqual([100, 200, 300]);
    expect(timesOf([list[0] as Frame])).toBeNull();
  });

  it('makes a strip and splits it back', () => {
    const list = three();
    const strip = stripPixels(list);
    expect([strip.width, strip.height]).toEqual([64, 192]);
    const back = splitStrip(strip.width, strip.height, strip.data);
    expect(back.map((p) => p.word(0))).toEqual([1, 2, 3]);
    expect(splitStrip(64, 100, strip.data)).toEqual([]);
    expect(splitStrip(64, 192, strip.data.subarray(4))).toEqual([]);
  });
});

describe('the history of frames', () => {
  it('undoes a step on all frames and a change of the frames themselves', () => {
    const frames = new Frames(three());
    const history = new History(undefined, frames);
    const shown = frames.picture;
    const step = new Step(
      shown,
      frames.list.map((f) => f.picture),
    );
    step.set(0, RED);
    history.push(step.done());
    expect(frames.list.map((f) => f.picture.word(0))).toEqual([RED, RED, RED]);
    history.reframe(removed(frames.list, 2) ?? [], 1);
    expect(frames.list).toHaveLength(2);
    expect(frames.current).toBe(1);
    expect(history.undo()).toBe(true);
    expect(frames.list).toHaveLength(3);
    expect(history.undo()).toBe(true);
    expect(frames.list.map((f) => f.picture.word(0))).toEqual([1, 2, 3]);
    expect(history.redo()).toBe(true);
    expect(frames.list.map((f) => f.picture.word(0))).toEqual([RED, RED, RED]);
  });

  it('brings the frame a step was made on back to the screen when it is undone', () => {
    const frames = new Frames(three(), 2);
    const history = new History(undefined, frames);
    const step = new Step(frames.picture);
    step.set(5, BLUE);
    history.push(step.done());
    frames.current = 0;
    history.reframe(moved(frames.list, 2, 0) ?? [], 0);
    frames.current = 1;
    expect(history.undo()).toBe(true);
    expect(history.undo()).toBe(true);
    expect(frames.current).toBe(2);
    expect(frames.picture.word(5)).toBe(3);
  });

  it('joins changes made frame by frame into one step', () => {
    const a = filled(1);
    const b = filled(2);
    const sa = new Step(a);
    sa.set(0, RED);
    const sb = new Step(b);
    sb.set(1, RED);
    const nothing = new Step(filled(3)).done();
    const both = joined([sa.done(), nothing, sb.done()]);
    expect(both?.others).toHaveLength(1);
    expect(joined([null, nothing])).toBeNull();
    const history = new History();
    history.push(both);
    history.undo();
    expect([a.word(0), b.word(1)]).toEqual([1, 2]);
  });
});

describe('openableWidth', () => {
  it('takes the sizes the editor draws or makes 256, not any multiple of 64', () => {
    for (const n of [64, 128, 256, 512, 1024]) expect(openableWidth(n)).toBe(true);
    for (const n of [0, 32, 192, 320, 2048]) expect(openableWidth(n)).toBe(false);
  });
});
