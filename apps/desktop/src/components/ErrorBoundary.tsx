import { Component, type ErrorInfo, type ReactNode } from "react";

export interface ErrorBoundaryProps {
  children: ReactNode;
  /** Human-readable area label displayed in the recovery banner. */
  scopeLabel?: string;
  /** Reset the boundary automatically when any watched key changes (e.g., active tab). */
  resetKeys?: readonly unknown[];
  /** Optional custom fallback element overriding the default recovery card. */
  fallback?: ReactNode;
  /** Callback invoked when the user chooses to retry rendering this workspace. */
  onRetry?: () => void;
  /** Optional safe fallback navigation handler (e.g., returning to Dashboard or Shop view). */
  onReturnToSafeWorkspace?: () => void;
  /** Button label for returning to the safe fallback workspace. */
  safeWorkspaceLabel?: string;
}

interface ErrorBoundaryState {
  hasError: boolean;
  errorName: string | null;
}

function haveResetKeysChanged(
  prevKeys: readonly unknown[] | undefined,
  nextKeys: readonly unknown[] | undefined
): boolean {
  if (!prevKeys && !nextKeys) return false;
  if (!prevKeys || !nextKeys) return true;
  if (prevKeys.length !== nextKeys.length) return true;
  for (let i = 0; i < prevKeys.length; i += 1) {
    if (!Object.is(prevKeys[i], nextKeys[i])) {
      return true;
    }
  }
  return false;
}

/**
 * Reusable React error boundary isolating render-time crashes within workspaces
 * without bringing down global navigation or exposing raw stack traces.
 */
export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  public state: ErrorBoundaryState = {
    hasError: false,
    errorName: null,
  };

  public static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    const safeName =
      error && typeof error.name === "string" && error.name.trim().length > 0
        ? error.name.trim()
        : "RenderError";
    return {
      hasError: true,
      errorName: safeName,
    };
  }

  public componentDidCatch(error: Error, errorInfo: ErrorInfo): void {
    const scope = this.props.scopeLabel || "Workspace";
    if (typeof console !== "undefined" && typeof console.error === "function") {
      console.error(`[MerchantOS:ErrorBoundary:${scope}] Unhandled render error`, {
        name: error?.name || "Error",
        message: error?.message || "Unknown render failure",
        componentStack: errorInfo?.componentStack,
      });
    }
  }

  public componentDidUpdate(prevProps: ErrorBoundaryProps): void {
    if (this.state.hasError && haveResetKeysChanged(prevProps.resetKeys, this.props.resetKeys)) {
      this.setState({ hasError: false, errorName: null });
    }
  }

  private handleRetry = (): void => {
    this.setState({ hasError: false, errorName: null });
    if (this.props.onRetry) {
      this.props.onRetry();
    }
  };

  private handleReturnSafe = (): void => {
    this.setState({ hasError: false, errorName: null });
    if (this.props.onReturnToSafeWorkspace) {
      this.props.onReturnToSafeWorkspace();
    }
  };

  private handleReloadShell = (): void => {
    this.setState({ hasError: false, errorName: null });
    if (typeof window !== "undefined" && window.location) {
      window.location.reload();
    }
  };

  public render(): ReactNode {
    if (!this.state.hasError) {
      return this.props.children;
    }

    if (this.props.fallback) {
      return this.props.fallback;
    }

    const scope = this.props.scopeLabel || "Workspace";

    return (
      <div className="workspace-error-boundary" role="alert" aria-live="assertive">
        <div className="workspace-error-card">
          <div className="workspace-error-badge">DISPLAY RECOVERY</div>
          <h2 className="workspace-error-title">
            {scope} Encountered a Display Problem
          </h2>
          <p className="workspace-error-message">
            This screen could not be rendered cleanly. Your local SQLite database and committed
            store records remain safe and untouched.
          </p>
          {this.state.errorName && (
            <div className="workspace-error-meta">
              Reference: <span className="font-mono">{this.state.errorName}</span>
            </div>
          )}
          <div className="workspace-error-actions">
            <button
              type="button"
              className="btn btn-primary"
              onClick={this.handleRetry}
            >
              ↻ Retry {scope}
            </button>
            {this.props.onReturnToSafeWorkspace ? (
              <button
                type="button"
                className="btn btn-secondary"
                onClick={this.handleReturnSafe}
              >
                {this.props.safeWorkspaceLabel || "Return to Dashboard"}
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-secondary"
                onClick={this.handleReloadShell}
              >
                Reload Application
              </button>
            )}
          </div>
        </div>
      </div>
    );
  }
}

export default ErrorBoundary;
