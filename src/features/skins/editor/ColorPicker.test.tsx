import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ColorPicker } from './ColorPicker';

const texts = { shade: 'Shade', hue: 'Hue', hex: 'HEX' };

// jsdom draws nothing.
vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);

describe('the colour picker with the keys', () => {
  it('moves the square and the strip, and lets an arrow pass at their edges', () => {
    const onChange = vi.fn();
    // Pure red: full saturation and value, hue 0.
    render(
      <ColorPicker texts={texts} color={{ r: 255, g: 0, b: 0, a: 255 }} onChange={onChange} />,
    );
    const square = screen.getByRole('slider', { name: 'Shade' });
    const strip = screen.getByRole('slider', { name: 'Hue' });

    // At the square's top and right edge: up and right pass on (a gamepad's focus leaves).
    expect(fireEvent.keyDown(square, { key: 'ArrowUp' })).toBe(true);
    expect(fireEvent.keyDown(square, { key: 'ArrowRight' })).toBe(true);
    expect(onChange).not.toHaveBeenCalled();
    // Down moves inside it.
    expect(fireEvent.keyDown(square, { key: 'ArrowDown' })).toBe(false);
    expect(onChange).toHaveBeenCalledTimes(1);

    // The strip's start: left passes on, right moves.
    expect(fireEvent.keyDown(strip, { key: 'ArrowLeft' })).toBe(true);
    expect(fireEvent.keyDown(strip, { key: 'ArrowRight' })).toBe(false);
    expect(onChange).toHaveBeenCalledTimes(2);
  });
});
