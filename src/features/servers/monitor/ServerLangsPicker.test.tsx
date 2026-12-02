import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ServerLangsPicker } from './ServerLangsPicker';

afterEach(cleanup);

describe('ServerLangsPicker', () => {
  it('opens the searchable dialog, toggles languages, removes via chips, and enforces the 8-language cap', () => {
    const onChange = vi.fn();
    const { rerender } = render(
      <ServerLangsPicker selected={['en']} disabled={false} onChange={onChange} />,
    );

    // Chip for selected language is shown along with the Add language button.
    expect(screen.getByText('English')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /add language/i }));

    // Search filters catalog languages.
    const search = screen.getByRole('searchbox');
    fireEvent.change(search, { target: { value: 'pt-br' } });
    const ptButton = screen.getByRole('checkbox', { name: /português/i });
    fireEvent.click(ptButton);
    expect(onChange).toHaveBeenLastCalledWith(['en', 'pt-BR']);

    // Removing a chip drops the language.
    rerender(<ServerLangsPicker selected={['en', 'pt-BR']} disabled={false} onChange={onChange} />);
    fireEvent.click(screen.getByRole('button', { name: /done/i }));
    fireEvent.click(screen.getByRole('button', { name: /português/i }));
    expect(onChange).toHaveBeenLastCalledWith(['en']);

    // At 8 selected languages, unselected options are disabled.
    rerender(
      <ServerLangsPicker
        selected={['en', 'ru', 'ar', 'de', 'fr', 'es', 'pt-BR', 'ja']}
        disabled={false}
        onChange={onChange}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: /add language/i }));
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'ko' } });
    expect(screen.getByRole('checkbox', { name: /한국어/i })).toBeDisabled();
  });
});
