import { act, fireEvent, render as draw, screen, waitFor } from '@testing-library/react';
import { openRows } from '../../test/rows';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { FrameSample, SmoothPreview, SmoothRecord } from '../../lib/contracts';
import { loadLanguage, setLanguage } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { SmoothCard } from './SmoothCard';
import { askSmooth } from './smoothAsk';
import { smootherLine } from './smoothText';

/** Renders and opens the option rows, as a player presses them to read. */
function render(...args: Parameters<typeof draw>): ReturnType<typeof draw> {
  const view = draw(...args);
  openRows();
  return view;
}

const sample = (over: Partial<FrameSample>): FrameSample => ({
  at: '2026-11-07T05:00:00Z',
  seconds: 600,
  fps: 60,
  low: 40,
  stutters: 30,
  smooth: true,
  ...over,
});

const record: SmoothRecord = {
  since: '2026-11-07T04:00:00Z',
  tier: 'light',
  need: 'cpu',
  parts: [
    {
      name: 'c2me',
      step: 0,
      mods: [{ path: 'mods/c2me.jar', title: 'C2ME', number: '0.4.0' }],
    },
    {
      name: 'video',
      step: 0,
      options: [
        { key: 'renderDistance', was: '16', set: '8' },
        { key: 'graphicsMode', was: '1', set: '0' },
        { key: 'renderClouds', was: '"true"', set: '"false"' },
        { key: 'particles', was: null, set: '1' },
      ],
    },
    { name: 'near', step: 0, options: [{ key: 'simulationDistance', was: '12', set: '5' }] },
  ],
  next: 1,
  upcoming: ['ferritecore'],
  trial: { step: 0, seconds: 240, need: 600 },
  skipped: [
    { part: 'lithium', reason: 'there' },
    { part: 'entityculling', reason: 'not_on_phone' },
  ],
};

const fabric = { kind: 'fabric' as const, version: '0.16.9' };

/** The record once the check of its last step is done. */
function settled(over: Partial<SmoothRecord>): SmoothRecord {
  const done: SmoothRecord = { ...record, ...over };
  delete done.trial;
  return done;
}
const preview: SmoothPreview = { need: 'cpu', slow: false, first: ['c2me', 'video', 'near'] };

describe('SmoothCard', () => {
  afterEach(async () => {
    await loadLanguage('en');
    setLanguage('en');
  });

  it('turns on when the uninstaller’s button asked for it, then lets the game start', async () => {
    const calls: string[] = [];
    let fails = true;
    const instance = instanceFixture({ id: 'i-1', loader: fabric });
    mockIPC((cmd) => {
      calls.push(cmd);
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the core answers
      if (cmd === 'smooth_on' && fails) throw { code: 'NETWORK_ERROR', message: 'Offline.' };
      return cmd === 'smooth_on' ? instance : null;
    });
    const then = vi.fn();
    askSmooth('i-2', then);
    draw(<SmoothCard instance={instance} />);
    expect(calls).not.toContain('smooth_on');
    // An error stays on the card, and no game starts.
    act(() => {
      askSmooth('i-1', then);
    });
    expect(await screen.findByRole('alert')).toBeVisible();
    expect(then).not.toHaveBeenCalled();
    fails = false;
    act(() => {
      askSmooth('i-1', then);
    });
    await waitFor(() => {
      expect(then).toHaveBeenCalledOnce();
    });
  });

  it('says what slows the computer and what it will do, and turns on with the switch', async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === 'smooth_need') return preview;
      return instanceFixture({ id: 'i-1', loader: fabric, smooth: record });
    });
    render(
      <SmoothCard
        instance={instanceFixture({
          id: 'i-1',
          loader: fabric,
          frames: sample({ fps: 8, smooth: false }),
        })}
      />,
    );
    expect(screen.getByText('Now 8 frames per second')).toBeInTheDocument();
    expect(await screen.findByText('The computer struggles to run the world')).toBeInTheDocument();
    expect(screen.getByText('The world generates faster')).toBeInTheDocument();
    expect(screen.getByText(/mod C2ME/)).toBeInTheDocument();
    expect(screen.getByText('You play for 10 minutes')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('switch', { name: 'Smooth play' }));
    await waitFor(() => {
      expect(calls.some(([cmd]) => cmd === 'smooth_on')).toBe(true);
    });
    const [, args] = calls.find(([cmd]) => cmd === 'smooth_on') ?? [];
    expect(args).toMatchObject({ request: { payload: { instanceId: 'i-1' } } });
  });

  it('offers the graphics driver where the processor draws, and opens its page', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === 'smooth_need')
        return { need: 'nodriver', slow: false, first: ['renderer', 'video'] };
      if (cmd === 'driver_offer') return { install: true, maker: 'intel' };
      return null;
    });
    render(<SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric })} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Install the driver' }));
    expect(
      screen.getByRole('dialog', { name: 'Install the graphics driver?' }),
    ).toBeInTheDocument();
    expect(screen.getByText('Intel graphics')).toBeInTheDocument();
    expect(screen.getByText('Ask an adult')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: "Open Intel's site" }));
    await waitFor(() => {
      expect(calls).toContain('open_driver_page');
    });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
  });

  it('opens Windows Update for an unknown maker, and says when no newer driver exists', async () => {
    let offer: unknown = { install: true, maker: null };
    mockIPC((cmd) => {
      if (cmd === 'smooth_need') return { need: 'nodriver', slow: false, first: ['renderer'] };
      if (cmd === 'driver_offer') return offer;
      return null;
    });
    const view = render(<SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric })} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Install the driver' }));
    expect(screen.getByRole('button', { name: 'Open Windows Update' })).toBeInTheDocument();
    view.unmount();
    offer = { install: false, maker: null };
    render(<SmoothCard instance={instanceFixture({ id: 'i-2', loader: fabric })} />);
    expect(await screen.findByText(/no newer drivers for this card/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Install the driver' })).not.toBeInTheDocument();
  });

  it('offers no driver where the card draws', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === 'smooth_need') return preview;
      return null;
    });
    render(<SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric })} />);
    await screen.findByText('The computer struggles to run the world');
    expect(calls).not.toContain('driver_offer');
    expect(screen.queryByRole('button', { name: 'Install the driver' })).not.toBeInTheDocument();
  });

  it('lists every part it put in, the check running and what comes next, and turns off', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      return instanceFixture({ id: 'i-1', loader: fabric, smooth: null });
    });
    render(
      <SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric, smooth: record })} />,
    );
    expect(screen.getByText('On · checking: 4 of 10 minutes')).toBeInTheDocument();
    expect(screen.getByText('Playing: 4 of 10 minutes')).toBeInTheDocument();
    expect(screen.getByText(/mod C2ME 0\.4\.0/)).toBeInTheDocument();
    expect(
      screen.getByText(/render distance: 16 → 8, Graphics: Fancy → Fast, Clouds: On → Off/),
    ).toBeInTheDocument();
    expect(screen.getByText(/Particles: Decreased/)).toBeInTheDocument();
    expect(screen.getByText(/simulation distance: 12 → 5/)).toBeInTheDocument();
    expect(screen.getByText('The launcher stays out of the game’s way')).toBeInTheDocument();
    expect(screen.getByText("Next we'll try")).toBeInTheDocument();
    expect(screen.getByText(/The game needs less memory, mod FerriteCore/)).toBeInTheDocument();
    expect(screen.getByText('Already in the installation: Lithium')).toBeInTheDocument();
    expect(screen.getByText('Not tested on phones yet: EntityCulling')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('switch', { name: 'Smooth play' }));
    await waitFor(() => {
      expect(calls).toContain('smooth_off');
    });
  });

  it('names drawing the bottleneck only after a slow game, else the power to spare', () => {
    const strong = settled({ need: 'gpu', upcoming: [], skipped: [] });
    const { unmount } = render(
      <SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric, smooth: strong })} />,
    );
    expect(screen.getByText('Your computer has power to spare')).toBeInTheDocument();
    expect(screen.queryByText('The computer struggles to draw the picture')).toBeNull();
    unmount();
    const slow = settled({ need: 'gpu', slow: true, upcoming: [], skipped: [] });
    render(<SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric, smooth: slow })} />);
    expect(screen.getByText('The computer struggles to draw the picture')).toBeInTheDocument();
  });

  it('says a Mac draws fewer pixels, with the window at Retina and without', () => {
    const mac = settled({
      need: 'gpu',
      parts: [{ name: 'retina', step: 0, retina: true }],
      upcoming: [],
      skipped: [],
    });
    render(<SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric, smooth: mac })} />);
    expect(screen.getByText('Fewer pixels on the screen')).toBeInTheDocument();
    expect(screen.getByText(/without Retina: 1280×720 instead of 2560×1440/)).toBeInTheDocument();
  });

  it("says a scaled Windows screen draws fewer pixels, at the screen's scale", () => {
    const windows = settled({
      need: 'gpu',
      parts: [{ name: 'retina', step: 0, retina: true }],
      upcoming: [],
      skipped: [],
    });
    render(
      <SmoothCard
        instance={instanceFixture({
          id: 'i-1',
          loader: fabric,
          smooth: windows,
          resolution: { width: 1920, height: 1080 },
          retina: false,
          retinaScale: 150,
        })}
      />,
    );
    expect(screen.getByText('Fewer pixels on the screen')).toBeInTheDocument();
    expect(
      screen.getByText(/without Windows scaling: 1920×1080 instead of 2880×1620/),
    ).toBeInTheDocument();
  });

  it('shows before and now, what it took out again and how much smoother it got', () => {
    const checked = settled({
      next: 2,
      upcoming: [],
      before: sample({ fps: 8, low: 3, stutters: 120, smooth: false }),
      after: sample({ fps: 31, low: 19, stutters: 20 }),
      removed: [
        { part: 'ferritecore', mods: ['FerriteCore'], percent: 9 },
        { part: 'c2me', mods: ['C2ME'], percent: 0, crashed: true },
      ],
    });
    render(
      <SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric, smooth: checked })} />,
    );
    expect(screen.getByText('On · almost 4 times smoother')).toBeInTheDocument();
    expect(screen.getByText('Before')).toBeInTheDocument();
    expect(screen.getByText('31')).toBeInTheDocument();
    expect(screen.getByText(/Stutters per minute 12 → 2/)).toBeInTheDocument();
    expect(screen.getByText('Removed: FerriteCore')).toBeInTheDocument();
    expect(screen.getByText(/it was 9% slower with it/)).toBeInTheDocument();
    expect(screen.getByText('Removed: C2ME')).toBeInTheDocument();
    expect(screen.getByText(/the game crashed with it/)).toBeInTheDocument();
    expect(screen.queryByText('Playing: 4 of 10 minutes')).toBeNull();
  });

  it('words how much smoother the game got', () => {
    expect(smootherLine(sample({ fps: 8 }), sample({ fps: 31 }))).toBe(
      'On · almost 4 times smoother',
    );
    expect(smootherLine(sample({ fps: 10 }), sample({ fps: 30 }))).toBe('On · 3 times smoother');
    expect(smootherLine(sample({ fps: 40 }), sample({ fps: 62 }))).toBe('On · 1.6 times smoother');
    expect(smootherLine(sample({ fps: 60 }), sample({ fps: 62 }))).toBeNull();
    expect(smootherLine(sample({ fps: 0 }), sample({ fps: 62 }))).toBeNull();
  });

  it('names the backend and offers the faster one on 26.2+', async () => {
    const calls: [string, unknown][] = [];
    mockIPC((cmd, args) => {
      calls.push([cmd, args]);
      return instanceFixture({ id: 'i-1' });
    });
    const gl = sample({ fps: 90, low: 40, stutters: 10 });
    const vk = sample({ fps: 120, low: 60, stutters: 5 });
    const instance = instanceFixture({
      id: 'i-1',
      loader: fabric,
      smooth: settled({
        before: sample({ fps: 70, low: 30, stutters: 20, smooth: false }),
        after: gl,
      }),
      frames: gl,
      graphics: { offered: true, last: 'opengl', opengl: gl, vulkan: vk },
    });
    render(<SmoothCard instance={instance} />);
    expect(screen.getByText('Frames per second · OpenGL')).toBeInTheDocument();
    expect(screen.getByText('Vulkan is faster on this computer')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Turn on' }));
    await waitFor(() => {
      expect(calls.some(([cmd]) => cmd === 'update_instance_settings')).toBe(true);
    });
    const saved = calls.find(([cmd]) => cmd === 'update_instance_settings')?.[1] as {
      request: { payload: unknown };
    };
    expect(saved.request.payload).toEqual({
      instanceId: 'i-1',
      maxHeapMib: instance.maxHeapMib,
      resolution: instance.resolution,
      graphics: 'vulkan',
    });
  });

  it('says the resolution a phone drew the last game at', () => {
    mockIPC(() => preview);
    render(
      <SmoothCard
        instance={instanceFixture({
          id: 'i-1',
          loader: fabric,
          frames: sample({ fps: 46, stutters: 60, smooth: false }),
          framesResolution: 60,
        })}
      />,
    );
    expect(screen.getByText('Now 46 frames per second · 60% resolution')).toBeInTheDocument();
  });

  it('reads in a second language with its plurals', async () => {
    await loadLanguage('ru');
    setLanguage('ru');
    render(
      <SmoothCard instance={instanceFixture({ id: 'i-1', loader: fabric, smooth: record })} />,
    );
    expect(screen.getByText('Включено · проверяем: 4 из 10 минут')).toBeInTheDocument();
    expect(screen.getByText('Мир строится быстрее')).toBeInTheDocument();
    expect(screen.getByText(/Графика: Детальная → Быстрая/)).toBeInTheDocument();
  });
});
