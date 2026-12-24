import { Component, useState, type ErrorInfo, type ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import { reportFrontendError } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { ReportDialog } from './ReportDialog';
import styles from './Reports.module.css';

const t = strings.reports;

interface BoundaryProps {
  children: ReactNode;
  /** A new key (another screen) clears the error and shows the children again. */
  resetKey?: string;
}

interface BoundaryState {
  error: Error | null;
  resetKey: string | undefined;
  /** The failure record the core kept, once it answers. */
  failureId: string | null;
}

/**
 * Keeps an error in a screen's drawing from leaving an empty window: the
 * error is recorded like any other error in the window, and the screen is replaced
 * by a notice to try again, reload the window or send a report.
 */
export class ErrorBoundary extends Component<BoundaryProps, BoundaryState> {
  override state: BoundaryState = { error: null, resetKey: this.props.resetKey, failureId: null };

  static getDerivedStateFromError(error: unknown): Partial<BoundaryState> {
    return { error: error instanceof Error ? error : new Error(String(error)), failureId: null };
  }

  static getDerivedStateFromProps(
    props: BoundaryProps,
    state: BoundaryState,
  ): Partial<BoundaryState> | null {
    if (props.resetKey === state.resetKey) return null;
    return { resetKey: props.resetKey, error: null, failureId: null };
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    const stack = [error.stack ?? '', 'Component stack:', info.componentStack ?? '']
      .join('\n')
      .trim();
    void reportFrontendError(error.message || String(error), stack).then((failureId) => {
      if (this.state.error === error) this.setState({ failureId });
    });
  }

  override render(): ReactNode {
    if (this.state.error === null) return this.props.children;
    return (
      <Broken
        failureId={this.state.failureId}
        onRetry={() => {
          this.setState({ error: null, failureId: null });
        }}
      />
    );
  }
}

function Broken({ failureId, onRetry }: { failureId: string | null; onRetry: () => void }) {
  const [reporting, setReporting] = useState(false);
  return (
    <Notice tone="danger">
      <div className={styles.offer}>
        <p>
          <strong>{t.brokenTitle}</strong>
        </p>
        <p>{t.brokenBody}</p>
        <div className={styles.actions}>
          <Button variant="primary" onClick={onRetry}>
            {t.tryAgain}
          </Button>
          <Button
            onClick={() => {
              window.location.reload();
            }}
          >
            {t.reload}
          </Button>
        </div>
        {failureId !== null && (
          <div className={styles.links}>
            <Button
              variant="ghost"
              size="small"
              onClick={() => {
                setReporting(true);
              }}
            >
              {t.offer}
            </Button>
          </div>
        )}
      </div>
      {reporting && failureId !== null && (
        <ReportDialog
          subject={{ type: 'launcher', failureId }}
          onClose={() => {
            setReporting(false);
          }}
        />
      )}
    </Notice>
  );
}
