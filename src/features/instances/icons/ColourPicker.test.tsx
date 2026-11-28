import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ColourPicker } from './ColourPicker';
import { hexHsl, hslHex } from './colours';

function setup(value: string | null = '#1e7a4c') {
  const onTry = vi.fn<(colour: string | null) => void>();
  const onChoose = vi.fn<(colour: string) => void>();
  const onSubmit = vi.fn((event: { preventDefault: () => void }) => {
    event.preventDefault();
  });
  render(
    // The theme editor holds the picker inside its own form.
    <form onSubmit={onSubmit}>
      <ColourPicker value={value} pressed={false} onTry={onTry} onChoose={onChoose} />
    </form>,
  );
  fireEvent.click(screen.getByRole('button', { name: 'Any colour' }));
  return { onTry, onChoose, onSubmit };
}

describe('ColourPicker', () => {
  it('reaches any colour with its sliders, tried on until Done', () => {
    const { onTry, onChoose } = setup();
    const hue = screen.getByRole('slider', { name: 'Hue' });
    expect(hue).toHaveValue('150');
    fireEvent.change(hue, { target: { value: '0' } });
    const red = hslHex(0, 0.61, 0.3);
    expect(onTry).toHaveBeenLastCalledWith(red);
    expect(screen.getByRole('textbox', { name: 'Colour code' })).toHaveValue(red);
    fireEvent.change(screen.getByRole('slider', { name: 'Lightness' }), {
      target: { value: '100' },
    });
    expect(onTry).toHaveBeenLastCalledWith('#ffffff');
    expect(onChoose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(onChoose).toHaveBeenCalledWith('#ffffff');
  });

  it('moves the sliders to a typed code', () => {
    setup(null);
    fireEvent.change(screen.getByRole('textbox', { name: 'Colour code' }), {
      target: { value: '#3366cc' },
    });
    expect(screen.getByRole('slider', { name: 'Hue' })).toHaveValue('220');
    expect(screen.getByRole('slider', { name: 'Saturation' })).toHaveValue('60');
    expect(screen.getByRole('slider', { name: 'Lightness' })).toHaveValue('50');
  });

  it('saves the colour on Enter, never the form around it', () => {
    const { onChoose, onSubmit } = setup();
    const code = screen.getByRole('textbox', { name: 'Colour code' });
    fireEvent.change(code, { target: { value: 'abc' } });
    fireEvent.keyDown(code, { key: 'Enter' });
    expect(onChoose).toHaveBeenCalledWith('#aabbcc');
    fireEvent.click(screen.getByRole('button', { name: 'Any colour' }));
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it('reads codes back as the colours they are', () => {
    for (const colour of ['#000000', '#ffffff', '#1e7a4c', '#c0392b', '#6c3483', '#808080']) {
      const [h, s, l] = hexHsl(colour);
      expect(hslHex(h, s, l)).toBe(colour);
    }
  });
});
