import { fireEvent, render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { beforeEach, describe, expect, it } from 'vitest';
import helpErrors from '../../../shared/help-errors.json';
import { ErrorHelp } from './ErrorHelp';
import { resetErrorHelpForTests } from './errorHelpCodes';

describe('ErrorHelp', () => {
  beforeEach(() => {
    resetErrorHelpForTests();
  });

  it('opens the site’s page of the message’s code, in the launcher’s language', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'open_error_help' && calls.filter((c) => c.cmd === cmd).length > 1)
        throw new Error('refused');
      return null;
    });
    render(<ErrorHelp code="DISK_FULL" />);
    fireEvent.click(screen.getByRole('button', { name: 'More on the site' }));
    expect(calls.find((c) => c.cmd === 'open_error_help')?.args).toEqual({
      code: 'DISK_FULL',
      language: 'en',
    });
    // A refusal shows, not a silent button.
    fireEvent.click(screen.getByRole('button', { name: 'More on the site' }));
    expect(await screen.findByRole('alert')).toBeVisible();
  });

  it('offers the link only for a code the site has a page for', () => {
    expect(helpErrors.codes).toContain('NETWORK_ERROR');
    expect(helpErrors.codes).not.toContain('OPERATION_CANCELLED');
    const { container, rerender } = render(<ErrorHelp code="OPERATION_CANCELLED" />);
    expect(container).toBeEmptyDOMElement();
    rerender(<ErrorHelp code={undefined} />);
    expect(container).toBeEmptyDOMElement();
    rerender(<ErrorHelp code="NETWORK_ERROR" />);
    expect(screen.getByRole('button', { name: 'More on the site' })).toBeVisible();
  });

  it('offers the link for a code the update server added a page for', async () => {
    mockIPC((cmd) => (cmd === 'help_error_codes' ? ['OPERATION_CANCELLED'] : null));
    render(<ErrorHelp code="OPERATION_CANCELLED" />);
    expect(await screen.findByRole('button', { name: 'More on the site' })).toBeVisible();
  });

  it('offers to free up space for a full disk instead of a report', () => {
    mockIPC(() => null);
    render(<ErrorHelp code="DISK_FULL" diagnosticId="d-1" />);
    expect(screen.getByRole('button', { name: 'Free up space' })).toBeVisible();
    expect(screen.queryByRole('button', { name: /report/i })).toBeNull();
  });
});
