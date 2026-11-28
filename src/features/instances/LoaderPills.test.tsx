import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { LoaderPills } from './LoaderPills';

describe('LoaderPills', () => {
  it('describes the chosen loader under the pills', () => {
    render(<LoaderPills value="none" onChange={vi.fn()} />);
    expect(screen.getByRole('group', { name: 'Mod loader' })).toHaveAccessibleDescription(
      'The unmodified game.',
    );
  });

  it('says why the loader cannot be had in the same place', () => {
    render(
      <LoaderPills
        value="quilt"
        onChange={vi.fn()}
        note="Quilt has no version for Minecraft 26.3."
      />,
    );
    expect(screen.getByRole('group', { name: 'Mod loader' })).toHaveAccessibleDescription(
      'Quilt has no version for Minecraft 26.3.',
    );
  });
});
