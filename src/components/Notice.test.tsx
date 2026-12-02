import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { forgetDismissedNotices } from '../lib/dismissedNotices';
import { Notice } from './Notice';

describe('Notice', () => {
  beforeEach(() => {
    forgetDismissedNotices();
    localStorage.clear();
  });

  it('shows no close button when dismissKey is omitted', () => {
    render(<Notice tone="info">Plain note</Notice>);
    expect(screen.getByText('Plain note')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Don’t show again' })).toBeNull();
  });

  it('dismisses permanently, syncs matching keys, and persists in storage', () => {
    const onDismiss = vi.fn();
    const { unmount } = render(
      <>
        <Notice tone="info" dismissKey="mods.modpacksHint" onDismiss={onDismiss}>
          First copy
        </Notice>
        <Notice tone="info" dismissKey="mods.modpacksHint">
          Second copy
        </Notice>
      </>,
    );
    const buttons = screen.getAllByRole('button', { name: 'Don’t show again' });
    expect(buttons).toHaveLength(2);
    const first = buttons[0];
    expect(first).toBeDefined();
    if (first !== undefined) fireEvent.click(first);
    expect(onDismiss).toHaveBeenCalledTimes(1);
    expect(screen.queryByText('First copy')).toBeNull();
    expect(screen.queryByText('Second copy')).toBeNull();
    unmount();

    render(
      <Notice tone="info" dismissKey="mods.modpacksHint">
        After remount
      </Notice>,
    );
    expect(screen.queryByText('After remount')).toBeNull();
  });

  it('ignores corrupted or invalid storage values', () => {
    localStorage.setItem('ui.dismissedNotices', '{not json');
    render(
      <Notice tone="info" dismissKey="mods.modpacksHint">
        Still visible
      </Notice>,
    );
    expect(screen.getByText('Still visible')).toBeVisible();

    forgetDismissedNotices();
    localStorage.setItem('ui.dismissedNotices', JSON.stringify(['../bad key!', 123, null]));
    render(
      <Notice tone="info" dismissKey="skins.createNotice">
        Also visible
      </Notice>,
    );
    expect(screen.getByText('Also visible')).toBeVisible();
  });
});
