import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { FailureSummary, ReportPreview } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { ErrorBoundary } from './ErrorBoundary';
import { ExplanationFeedback } from './ExplanationFeedback';
import { FailureOffer } from './FailureOffer';
import { onOpenReview } from '../reviews/openReview';
import { ReportDialog } from './ReportDialog';

const preview: ReportPreview = {
  id: 'p-1',
  source: 'game',
  kind: 'out_of_memory',
  signature: 'out_of_memory:memory=2048',
  game: { version: '1.21.1', loader: 'fabric', loaderVersion: '0.18.2', java: '21', mods: 40 },
  files: [
    { name: 'output.log', text: 'Setting user: <player>\njava.lang.OutOfMemoryError' },
    { name: 'diagnosis.json', text: '{"kind":"out_of_memory"}' },
  ],
  removed: { chatLines: 2, names: 1, addresses: 0, worlds: 1, ids: 0 },
};

type Call = { cmd: string; args: Record<string, unknown> };

function mock(answers: Record<string, unknown>) {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: args as Record<string, unknown> });
    return cmd in answers ? answers[cmd] : null;
  });
  return calls;
}

describe('ReportDialog', () => {
  it('shows the scrubbed files first and sends only the chosen ones with the note', async () => {
    const calls = mock({ preview_crash_report: preview, send_crash_report: 'sent' });
    render(
      <ReportDialog
        subject={{ type: 'game', runId: 'r-1', instanceId: 'i-1' }}
        onClose={() => undefined}
      />,
    );
    // What goes is behind one press, before Send.
    fireEvent.click(await screen.findByText('Files to send'));
    expect(
      screen.getByText('Removed: 2 chat lines, 1 name, 0 addresses, 1 world name, 0 IDs.'),
    ).toBeVisible();
    expect(calls[0]).toMatchObject({
      cmd: 'preview_crash_report',
      args: { subject: { type: 'game', runId: 'r-1', instanceId: 'i-1' } },
    });
    expect(screen.getByText(/OutOfMemoryError/)).toBeInTheDocument();
    expect(calls.some((c) => c.cmd === 'send_crash_report')).toBe(false);

    fireEvent.click(screen.getByRole('checkbox', { name: 'diagnosis.json' }));
    const note = screen.getByLabelText('What were you doing? (optional)');
    note.focus();
    fireEvent.change(note, { target: { value: '  Opened a world  ' } });
    // Each letter draws the dialog again: the focus stays in the note.
    expect(note).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(await screen.findByText('Thanks! Your report was sent.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'send_crash_report')?.args).toEqual({
      previewId: 'p-1',
      files: ['output.log'],
      note: 'Opened a world',
    });
    // A report gets no answer: who wants one writes to us from here.
    const opened: unknown[] = [];
    const stop = onOpenReview((prefill) => opened.push(prefill));
    fireEvent.click(screen.getByRole('button', { name: 'Write to us' }));
    stop();
    expect(opened).toEqual([
      expect.objectContaining({ kind: 'bug', instanceId: 'i-1', runId: 'r-1' }),
    ]);
  });

  it('cannot send without files and says when the report waits for the service', async () => {
    mock({ preview_crash_report: preview, send_crash_report: 'queued' });
    render(
      <ReportDialog subject={{ type: 'launcher', failureId: 'f-1' }} onClose={() => undefined} />,
    );
    await screen.findByRole('checkbox', { name: 'output.log' });
    fireEvent.click(screen.getByRole('checkbox', { name: 'output.log' }));
    fireEvent.click(screen.getByRole('checkbox', { name: 'diagnosis.json' }));
    expect(screen.getByRole('button', { name: 'Send' })).toBeDisabled();
    fireEvent.click(screen.getByRole('checkbox', { name: 'output.log' }));
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(await screen.findByText(/The service isn’t available right now\. Your/)).toBeVisible();
  });
  it('says when the service refused the report', async () => {
    mock({ preview_crash_report: preview, send_crash_report: 'refused' });
    render(
      <ReportDialog subject={{ type: 'launcher', failureId: 'f-1' }} onClose={() => undefined} />,
    );
    await screen.findByRole('checkbox', { name: 'output.log' });
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(await screen.findByText(/never reached us/)).toBeVisible();
  });
  it('starts on no button, and cannot be left while it sends', async () => {
    let finish: (value: string) => void = () => undefined;
    const calls: Call[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: args as Record<string, unknown> });
      if (cmd === 'preview_crash_report') return preview;
      if (cmd === 'send_crash_report')
        return new Promise((resolve) => {
          finish = resolve;
        });
      return null;
    });
    let closed = 0;
    render(
      <ReportDialog
        subject={{ type: 'game', runId: 'r-1', instanceId: 'i-1' }}
        onClose={() => {
          closed += 1;
        }}
      />,
    );
    const dialog = screen.getByRole('dialog', { name: 'Report to the developers' });
    // Nothing is sent but by a press of Send: a stray Enter lands on the window itself.
    expect(dialog).toHaveFocus();
    await screen.findByRole('checkbox', { name: 'output.log' });
    expect(dialog).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect(await screen.findByRole('button', { name: 'Sending…' })).toBeDisabled();
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(closed).toBe(0);
    finish('sent');
    expect(await screen.findByText('Thanks! Your report was sent.')).toBeVisible();
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(closed).toBe(1);
    expect(calls.filter((c) => c.cmd === 'send_crash_report')).toHaveLength(1);
  });
});

describe('FailureOffer', () => {
  const failure = (overrides: Partial<FailureSummary>): FailureSummary => ({
    id: 'f-1',
    kind: 'panic',
    at: new Date().toISOString(),
    version: '0.1.0',
    message: 'boom',
    reported: false,
    ...overrides,
  });

  it('offers the newest unreported recent failure and forgets it when declined', async () => {
    let failures = [
      failure({ id: 'old', at: '2020-01-01T00:00:00Z', kind: 'frontend' }),
      failure({ id: 'f-1', kind: 'unclean_exit' }),
    ].reverse();
    const calls: Call[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args: args as Record<string, unknown> });
      if (cmd === 'list_launcher_failures') return failures;
      if (cmd === 'dismiss_launcher_failure') {
        failures = failures.map((f) => ({ ...f, reported: true }));
      }
      return null;
    });
    render(<FailureOffer />);
    expect(await screen.findByText('The launcher didn’t close properly last time.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: "Don't send" }));
    await waitFor(() => {
      expect(screen.queryByText('Something went wrong in the launcher')).toBeNull();
    });
    expect(calls.find((c) => c.cmd === 'dismiss_launcher_failure')?.args).toEqual({ id: 'f-1' });
  });

  it('is gone once a report was sent, with nothing older in its place', async () => {
    let failures = [failure({ id: 'f-2' }), failure({ id: 'f-1', kind: 'unclean_exit' })];
    mockIPC((cmd) => {
      if (cmd === 'list_launcher_failures') return failures;
      if (cmd === 'preview_crash_report') return preview;
      if (cmd === 'send_crash_report') {
        // The core settles the older failures with the one answered (journal.rs).
        failures = failures.map((f) => ({ ...f, reported: true }));
        return 'queued';
      }
      return null;
    });
    render(<FailureOffer />);
    fireEvent.click(await screen.findByRole('button', { name: 'Review and send' }));
    const send = await screen.findByRole('button', { name: 'Send' });
    await waitFor(() => {
      expect(send).toBeEnabled();
    });
    fireEvent.click(send);
    fireEvent.click(await screen.findByRole('button', { name: 'Done' }));
    await waitFor(() => {
      expect(screen.queryByText('Something went wrong in the launcher')).toBeNull();
    });
  });

  it('shows nothing when every failure is old or handled', async () => {
    const calls = mock({
      list_launcher_failures: [
        failure({ reported: true }),
        failure({ id: 'old', at: '2020-01-01T00:00:00Z' }),
      ],
    });
    const { container } = render(<FailureOffer />);
    await waitFor(() => {
      expect(calls.length).toBe(1);
    });
    expect(container).toBeEmptyDOMElement();
  });
});

describe('ExplanationFeedback', () => {
  it('sends the kind, signature and answer once', async () => {
    const calls = mock({});
    render(
      <ExplanationFeedback
        diagnosis={{
          kind: 'out_of_memory',
          details: {},
          evidence: [],
          suspects: [],
          report: null,
          actions: [],
          notes: [],
          signature: 'out_of_memory:memory=2048',
        }}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'No' }));
    expect(await screen.findByText('Thanks for letting us know.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'send_explanation_feedback')?.args).toEqual({
      kind: 'out_of_memory',
      signature: 'out_of_memory:memory=2048',
      helpful: false,
      helper: false,
    });
    expect(screen.queryByRole('button', { name: 'Yes' })).toBeNull();
  });
});

describe('ReportDialog with an optional file', () => {
  it('leaves Forge’s debug.log unticked until the player ticks it', async () => {
    const calls = mock({
      preview_crash_report: {
        ...preview,
        files: [...preview.files, { name: 'debug.log', text: 'long', optional: true }],
      },
      send_crash_report: 'sent',
    });
    render(
      <ReportDialog
        subject={{ type: 'game', runId: 'r-1', instanceId: 'i-1' }}
        onClose={() => undefined}
      />,
    );
    const debug = await screen.findByRole('checkbox', { name: /debug\.log/ });
    expect(debug).not.toBeChecked();
    expect(screen.getByRole('checkbox', { name: /output\.log/ })).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: strings.reports.send }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'send_crash_report')).toBe(true);
    });
    const sent = calls.find((c) => c.cmd === 'send_crash_report');
    expect(sent?.args.files).toEqual(['output.log', 'diagnosis.json']);
  });
});

describe('ErrorBoundary', () => {
  function Broken(): never {
    throw new Error('render failed');
  }

  it('replaces a screen that cannot draw with a notice that records and offers a report', async () => {
    const calls = mock({ report_frontend_error: 'failure-1', preview_crash_report: preview });
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const { rerender } = render(
      <ErrorBoundary resetKey="mods">
        <Broken />
      </ErrorBoundary>,
    );
    expect(screen.getByText(strings.reports.brokenTitle)).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.getByRole('button', { name: strings.reports.reportShown })).toBeInTheDocument();
    });
    const recorded = calls.find((c) => c.cmd === 'report_frontend_error');
    expect(recorded?.args.message).toBe('render failed');
    expect(String(recorded?.args.stack)).toContain('Component stack');
    fireEvent.click(screen.getByRole('button', { name: strings.reports.reportShown }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'preview_crash_report')?.args.subject).toEqual({
        type: 'launcher',
        failureId: 'failure-1',
      });
    });
    // Another screen draws again.
    rerender(
      <ErrorBoundary resetKey="skins">
        <p>skins</p>
      </ErrorBoundary>,
    );
    expect(screen.getByText('skins')).toBeInTheDocument();
    quiet.mockRestore();
  });
});
