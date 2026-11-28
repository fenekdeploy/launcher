import { act, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { runPadAction, type PadHandlers } from '../mode/useGamepadMode';
import { erased, layoutsFor, shifted, typed } from './layouts';
import { PadKeyboard } from './PadKeyboard';

Element.prototype.scrollIntoView = () => undefined;

function handlers(): PadHandlers {
  return { onSearch: () => undefined, onSection: () => undefined, onBack: () => undefined };
}

/** A field React owns, as the launcher's are, beside the keyboard. */
function Form({ onSubmit, maxLength }: { onSubmit?: () => void; maxLength?: number }) {
  const [value, setValue] = useState('ab');
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit?.();
      }}
    >
      <label>
        Nick
        <input
          value={value}
          maxLength={maxLength}
          onChange={(event) => {
            setValue(event.target.value);
          }}
        />
      </label>
      <output data-testid="held">{value}</output>
      <PadKeyboard />
    </form>
  );
}

function open() {
  const field = screen.getByRole('textbox', { name: 'Nick' });
  act(() => {
    field.dispatchEvent(new CustomEvent('pad-keyboard', { bubbles: true }));
  });
  return field as HTMLInputElement;
}

describe('the keys', () => {
  it('offers the interface’s own letters first, and Latin always', () => {
    expect(layoutsFor('ru').map((l) => l.tag)).toEqual(['ru', 'en']);
    expect(layoutsFor('ar').map((l) => l.tag)).toEqual(['ar', 'en']);
    expect(layoutsFor('pt-BR').map((l) => l.tag)).toEqual(['en']);
    expect(shifted('ё', true)).toBe('Ё');
    expect(shifted('1', true)).toBe('1');
  });

  it('types over the selection, keeps to the field’s limit and never cuts a character', () => {
    expect(typed('abc', 1, 2, 'X', -1)).toEqual({ value: 'aXc', caret: 2 });
    expect(typed('abc', null, null, 'd', -1)).toEqual({ value: 'abcd', caret: 4 });
    expect(typed('abc', 3, 3, 'de', 4)).toEqual({ value: 'abcd', caret: 4 });
    expect(typed('abcd', 4, 4, 'e', 4)).toEqual({ value: 'abcd', caret: 4 });
    expect(typed('ab', 99, -5, 'c', -1)).toEqual({ value: 'abc', caret: 3 });
    expect(erased('abc', 3, 3)).toEqual({ value: 'ab', caret: 2 });
    expect(erased('abc', 0, 0)).toEqual({ value: 'abc', caret: 0 });
    expect(erased('a😀', 3, 3)).toEqual({ value: 'a', caret: 1 });
    expect(erased('abc', 0, 2)).toEqual({ value: 'c', caret: 0 });
  });
});

describe('the keyboard', () => {
  it('opens for a field, types into it as React hears it, and closes with B', () => {
    render(<Form />);
    const field = open();
    const keyboard = screen.getByRole('dialog', { name: 'Keyboard' });
    expect(keyboard).toHaveAttribute('aria-modal', 'true');
    // The first key has the focus.
    expect(document.activeElement).toBe(screen.getByRole('button', { name: '1' }));
    fireEvent.click(screen.getByRole('button', { name: 'q' }));
    expect(screen.getByTestId('held').textContent).toBe('abq');
    // Capitals for one letter.
    fireEvent.click(screen.getByRole('button', { name: 'Caps' }));
    fireEvent.click(screen.getByRole('button', { name: 'Q' }));
    fireEvent.click(screen.getByRole('button', { name: 'w' }));
    expect(screen.getByTestId('held').textContent).toBe('abqQw');
    // The pad's X erases, Y types a space, and the left shoulder moves the caret.
    act(() => {
      runPadAction('more', handlers());
      runPadAction('search', handlers());
      runPadAction('prevSection', handlers());
      runPadAction('prevSection', handlers());
    });
    expect(field.value).toBe('abqQ ');
    fireEvent.click(screen.getByRole('button', { name: 'z' }));
    expect(field.value).toBe('abqzQ ');
    // B: Escape on the keyboard closes it, and the field has the focus again.
    act(() => {
      runPadAction('back', handlers());
    });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(field);
  });

  it('keeps to the field’s limit', () => {
    render(<Form maxLength={3} />);
    open();
    fireEvent.click(screen.getByRole('button', { name: 'x' }));
    fireEvent.click(screen.getByRole('button', { name: 'y' }));
    expect(screen.getByTestId('held').textContent).toBe('abx');
  });

  it('sends the form with Menu, as Enter in the field does', () => {
    const submit = vi.fn();
    render(<Form onSubmit={submit} />);
    const field = open();
    act(() => {
      runPadAction('play', handlers());
    });
    expect(submit).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(field);
  });

  it('does not open for a field that cannot be changed', () => {
    render(<input aria-label="Read" readOnly />);
    render(<PadKeyboard />);
    act(() => {
      screen
        .getByRole('textbox', { name: 'Read' })
        .dispatchEvent(new CustomEvent('pad-keyboard', { bubbles: true }));
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
