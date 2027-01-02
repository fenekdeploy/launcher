import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ErrorLine } from '../components/ErrorLine';
import { FailedCard } from '../components/LoadFailed';
import { Notice } from '../components/Notice';
import { ErrorHelp } from '../features/diagnostics/ErrorHelp';
import { onOpenReview, type ReviewPrefill } from '../features/reviews/openReview';
import {
  categoryOf,
  forgetShown,
  noteCommand,
  noteOffline,
  rememberShown,
  shownError,
  subcategoryOf,
} from './shownErrors';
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

  it('picks the subcategory a world or chat failure belongs to', () => {
    expect(categoryOf('worlds_import')).toBe('friends');
    expect(subcategoryOf('worlds_import')).toBe('worlds_play');
    expect(subcategoryOf('room_join')).toBe('worlds_connect');
    expect(subcategoryOf('friends_send')).toBe('chat');
    expect(subcategoryOf('mods_install')).toBe('');
    expect(subcategoryOf(undefined)).toBe('');
  });

  it('remembers a core error by the text shown, for an hour', () => {
    noteCommand('d-1', 'install_instance');
    const text = localizeError({
      code: 'NETWORK_ERROR',
      message: 'No network.',
      diagnosticId: 'd-1',
    });
    expect(shownError(text)).toEqual({
      diagnosticId: 'd-1',
      category: 'install',
      subcategory: '',
      code: 'NETWORK_ERROR',
    });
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

  it('files a failed world copy under worlds, not chat', () => {
    const opened = listen();
    noteCommand('d-9', 'worlds_import');
    const text = localizeError({
      code: 'INVALID_INPUT',
      message: 'The world changed while it was being copied. Close the game and try again.',
      diagnosticId: 'd-9',
    });
    render(<Notice tone="danger">{text}</Notice>);
    fireEvent.click(screen.getByRole('button', { name: strings.reports.reportShown }));
    expect(opened).toEqual([
      {
        kind: 'bug',
        category: 'friends',
        subcategory: 'worlds_play',
        diagnosticId: 'd-9',
        logs: true,
      },
    ]);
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

  it('is not offered for a failed request while there is no internet', () => {
    // The same text a while ago, with internet, had something to report.
    localizeError({ code: 'NETWORK_ERROR', message: 'The network failed.', diagnosticId: 'd-10' });
    noteOffline(true);
    const failed = localizeError({
      code: 'NETWORK_ERROR',
      message: 'The network failed.',
      diagnosticId: 'd-11',
    });
    expect(shownError(failed)).toBeNull();
    const full = localizeError({
      code: 'DISK_FULL',
      message: 'The disk is full.',
      diagnosticId: 'd-12',
    });
    expect(shownError(full)?.diagnosticId).toBe('d-12');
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

  it('shows under a warning only when our own service failed', () => {
    const opened = listen();
    render(<Notice tone="warning">{strings.accounts.skins.problems.server}</Notice>);
    fireEvent.click(screen.getByRole('button', { name: strings.reports.reportShown }));
    expect(opened[0]).toMatchObject({ category: 'skins', logs: true });
  });

  it('follows an error line of ours, and no refusal of what was typed', () => {
    const opened = listen();
    rememberShown('The friend was not added.', 'd-8', 'INTERNAL');
    rememberShown('Choose another name.', 'd-9', 'INVALID_INPUT');
    render(
      <>
        <ErrorLine>The friend was not added.</ErrorLine>
        <ErrorLine>Choose another name.</ErrorLine>
      </>,
    );
    fireEvent.click(screen.getByRole('button', { name: strings.reports.reportShown }));
    expect(opened[0]).toMatchObject({ diagnosticId: 'd-8' });
  });

  it('stands on a failed screen, but not without internet', () => {
    const card = (
      <FailedCard title="No" text="Own words." report={{ category: 'feed' }} actions={null} />
    );
    const { unmount } = render(card);
    expect(screen.getByRole('button', { name: strings.reports.reportShown })).toBeVisible();
    unmount();
    noteOffline(true);
    render(card);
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
