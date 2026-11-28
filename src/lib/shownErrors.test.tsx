import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Notice } from '../components/Notice';
import { ErrorHelp } from '../features/diagnostics/ErrorHelp';
import { onOpenReview, type ReviewPrefill } from '../features/reviews/openReview';
import { categoryOf, forgetShown, noteCommand, rememberShown, shownError } from './shownErrors';
import { localizeError, strings } from './strings';

afterEach(forgetShown);

describe('shown errors', () => {
  it('maps commands to the review categories', () => {
    expect(categoryOf('install_instance')).toBe('install');
    expect(categoryOf('launch_game')).toBe('launch');
    expect(categoryOf('mods_install')).toBe('mods');
    expect(categoryOf('friends_send')).toBe('friends');
    expect(categoryOf('sign_in_microsoft')).toBe('accounts');
    expect(categoryOf('set_app_settings')).toBe('launcher');
    expect(categoryOf(undefined)).toBe('launcher');
  });

  it('remembers a core error by the text shown, for an hour', () => {
    noteCommand('d-1', 'install_instance');
    const text = localizeError({
      code: 'NETWORK_ERROR',
      message: 'No network.',
      diagnosticId: 'd-1',
    });
    expect(shownError(text)).toEqual({ diagnosticId: 'd-1', category: 'install' });
    expect(shownError(text, Date.now() + 2 * 60 * 60 * 1000)).toBeNull();
    // A text the window wrote itself is never offered.
    expect(shownError('Name is too long')).toBeNull();
  });

  it('keeps at most fifty', () => {
    for (let i = 0; i < 60; i++) rememberShown(`error ${String(i)}`, `d-${String(i)}`);
    expect(shownError('error 0')).toBeNull();
    expect(shownError('error 59')?.diagnosticId).toBe('d-59');
  });
});

describe('Report this error', () => {
  function listen(): ReviewPrefill[] {
    const opened: ReviewPrefill[] = [];
    const stop = onOpenReview((p) => opened.push(p));
    afterEach(stop);
    return opened;
  }

  it('shows under a danger notice with a core error and opens the review with its ID', () => {
    const opened = listen();
    noteCommand('d-7', 'mods_install');
    rememberShown('The download failed.', 'd-7');
    render(<Notice tone="danger">The download failed.</Notice>);
    fireEvent.click(screen.getByRole('button', { name: strings.reports.reportShown }));
    expect(opened).toEqual([{ kind: 'bug', category: 'mods', diagnosticId: 'd-7', logs: true }]);
  });

  it('is not offered for a cancel the player made', () => {
    const text = localizeError({
      code: 'AUTH_CANCELLED',
      message: 'Sign-in was cancelled.',
      diagnosticId: 'd-8',
    });
    render(<Notice tone="danger">{text}</Notice>);
    expect(screen.queryByRole('button', { name: strings.reports.reportShown })).toBeNull();
    const failed = localizeError({
      code: 'NETWORK_ERROR',
      message: 'The network failed.',
      diagnosticId: 'd-10',
    });
    expect(shownError(failed)?.diagnosticId).toBe('d-10');
  });

  it('stays away from other notices', () => {
    rememberShown('The download failed.', 'd-7');
    render(
      <>
        <Notice tone="warning">The download failed.</Notice>
        <Notice tone="danger">Something the window says itself.</Notice>
      </>,
    );
    expect(screen.queryByRole('button', { name: strings.reports.reportShown })).toBeNull();
  });

  it('shows under an install failure with its diagnostic ID', () => {
    const opened = listen();
    render(<ErrorHelp code="INTERNAL" diagnosticId="d-9" category="install" />);
    fireEvent.click(screen.getByRole('button', { name: strings.reports.reportShown }));
    expect(opened[0]).toMatchObject({ diagnosticId: 'd-9', category: 'install' });
    vi.restoreAllMocks();
  });
});
