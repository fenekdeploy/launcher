import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { LoadFailed } from './LoadFailed';

describe('a screen that could not load', () => {
  it('says there is no internet, and asks again once it returns', () => {
    const retry = vi.fn();
    const at = (network: 'offline' | 'online', asksItself = false) => (
      <LoadFailed
        network={network}
        text="The service did not answer."
        asksItself={asksItself}
        report={null}
        onRetry={retry}
      />
    );
    const { rerender } = render(at('offline'));
    expect(screen.getByRole('alert', { name: 'No internet' })).toBeVisible();
    expect(screen.queryByText('The service did not answer.')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(retry).toHaveBeenCalledTimes(1);
    rerender(at('online'));
    expect(retry).toHaveBeenCalledTimes(2);
    // A screen that asks by itself is not asked twice.
    rerender(at('offline', true));
    rerender(at('online', true));
    expect(retry).toHaveBeenCalledTimes(2);
  });

  it('names what failed while there is internet', () => {
    render(
      <LoadFailed
        network="online"
        text="The service did not answer."
        busy
        report={null}
        onRetry={vi.fn()}
      />,
    );
    expect(screen.getByRole('alert', { name: 'Couldn’t load this page' })).toBeVisible();
    expect(screen.getByText('The service did not answer.')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Try again' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
  });
});
