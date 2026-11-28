import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { FavoriteButton } from './FavoriteButton';
import { MAX_FAVORITES, addFavorite, favorites, forgetFavorites } from './favorites';

afterEach(() => {
  cleanup();
  forgetFavorites();
});

describe('FavoriteButton', () => {
  it('says the list is full and adds nothing more', () => {
    for (let id = 1; id <= MAX_FAVORITES; id += 1) {
      addFavorite({ kind: 'listing', id: String(id) }, 'S', 'h.example');
    }
    render(<FavoriteButton server={{ kind: 'ad', id: '1' }} name="New" address="new.example" />);
    const button = screen.getByRole('button', { name: 'Add to favourites' });
    expect(button).toHaveAttribute('aria-disabled', 'true');
    expect(button).toHaveAttribute(
      'title',
      'You already have 100 favourite servers. Remove one to add this one.',
    );
    fireEvent.click(button);
    expect(favorites()).toHaveLength(MAX_FAVORITES);
    // One kept can still be taken out.
    render(<FavoriteButton server={{ kind: 'listing', id: '5' }} name="S" address="h.example" />);
    fireEvent.click(screen.getByRole('button', { name: 'Remove from favourites' }));
    expect(favorites()).toHaveLength(MAX_FAVORITES - 1);
    expect(screen.getAllByRole('button', { name: 'Add to favourites' })[0]).not.toHaveAttribute(
      'aria-disabled',
    );
  });
});
