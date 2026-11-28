import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { PickList } from './PickList';

const OPTIONS = [
  { value: 'a', label: <b>Alex</b>, text: 'Default: Alex' },
  { value: 'b', label: <i>{'<img src=x onerror=alert(1)>'}</i>, text: 'Junk' },
];

function show(onChange = vi.fn()) {
  render(
    <>
      <span id="label">Play as</span>
      <PickList labelledBy="label" value="a" options={OPTIONS} onChange={onChange} />
      <button type="button">Elsewhere</button>
    </>,
  );
  return { onChange, list: screen.getByRole('combobox', { name: 'Play as' }) };
}

describe('PickList', () => {
  it('closes on Escape and on a press elsewhere without choosing', () => {
    const { onChange, list } = show();
    fireEvent.keyDown(list, { key: ' ' });
    expect(screen.getByRole('listbox', { name: 'Play as' })).toBeVisible();
    fireEvent.keyDown(list, { key: 'Escape' });
    expect(screen.queryByRole('listbox')).toBeNull();
    fireEvent.click(list);
    fireEvent.pointerDown(screen.getByRole('button', { name: 'Elsewhere' }));
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });

  it('shows names as text and takes the chosen one by keys', () => {
    const { onChange, list } = show();
    fireEvent.keyDown(list, { key: 'ArrowDown' });
    fireEvent.keyDown(list, { key: 'ArrowDown' });
    expect(document.querySelector('img[src="x"]')).toBeNull();
    fireEvent.keyDown(list, { key: 'Enter' });
    expect(onChange).toHaveBeenCalledWith('b');
    expect(list).toHaveAttribute('aria-expanded', 'false');
  });
});
