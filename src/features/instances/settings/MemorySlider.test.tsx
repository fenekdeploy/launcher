import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { MemoryPolicy } from '../../../lib/contracts';
import { MemorySlider } from './MemorySlider';

/** The numbers under the scale, with where each stands on it (0 to 1). */
function ticksOf(minHeapMib: number, maxHeapMib: number) {
  const policy: MemoryPolicy = {
    physicalMib: 0,
    minHeapMib,
    maxHeapMib,
    recommendedHeapMib: maxHeapMib,
    lowMemory: true,
  };
  const { container } = render(
    <MemorySlider
      id="memory"
      value={String(maxHeapMib)}
      policy={policy}
      recommendedMib={null}
      disabled={false}
      describedBy=""
      onChange={vi.fn()}
    />,
  );
  return Array.from(container.querySelectorAll<HTMLElement>('[aria-hidden="true"] > span')).map(
    (tick) => ({ text: tick.textContent, at: Number(tick.style.getPropertyValue('--at')) }),
  );
}

describe('MemorySlider', () => {
  it('shows both ends of a scale without a whole gibibyte', () => {
    const ticks = ticksOf(512, 769);
    expect(ticks.map((t) => t.at)).toEqual([0, 1]);
    expect(ticks[0]?.text).toContain('512');
  });

  it('reaches a limit that is not on its steps, and never asks for more', () => {
    const change = vi.fn();
    const slider = (value: number) => (
      <MemorySlider
        id="memory"
        value={String(value)}
        policy={{
          physicalMib: 2048,
          minHeapMib: 768,
          maxHeapMib: 826,
          recommendedHeapMib: 826,
          lowMemory: true,
        }}
        recommendedMib={null}
        disabled={false}
        describedBy=""
        onChange={change}
      />
    );
    const { rerender } = render(slider(768));
    const scale = screen.getByRole<HTMLInputElement>('slider');
    expect(scale).toHaveValue('768');
    fireEvent.change(scale, { target: { value: scale.max } });
    expect(change).toHaveBeenLastCalledWith('826');
    rerender(slider(826));
    expect(scale).toHaveValue(scale.max);
    expect(scale).toHaveAttribute('aria-valuetext', '826.0 MiB');
  });

  it('shows no scale of numbers where the device allows one amount', () => {
    expect(ticksOf(512, 512)).toEqual([]);
  });

  it('keeps every number on the scale', () => {
    for (const [min, max] of [
      [512, 1536],
      [768, 1716],
      [1024, 2048],
      [1024, 13_312],
    ] as const) {
      for (const tick of ticksOf(min, max)) {
        expect(tick.at).toBeGreaterThanOrEqual(0);
        expect(tick.at).toBeLessThanOrEqual(1);
      }
    }
  });
});
