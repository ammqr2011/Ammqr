import React from 'react';

interface State {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends React.Component<{ children: React.ReactNode }, State> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { hasError: false, message: '' };
  }

  static getDerivedStateFromError(error: Error): State {
    return { hasError: true, message: error?.message || 'Unexpected UI error' };
  }

  componentDidCatch(error: Error) {
    console.error('[Ammqr UI ErrorBoundary]', error);
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="container page-pad" role="alert">
          <div className="card" style={{ maxWidth: 620, margin: '40px auto', padding: 28 }}>
            <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
              UI RECOVERY · ISOLATED FAULT
            </div>
            <h1 className="editorial-h2" style={{ fontSize: '1.6rem', marginBlockEnd: 10 }}>
              Something went wrong rendering this view.
            </h1>
            <p style={{ color: 'var(--muted)', fontSize: '0.9rem', marginBlockEnd: 16 }}>
              The fault was isolated cleanly. You can retry or return to the homepage.
            </p>
            {this.state.message && (
              <pre className="code-box" style={{ marginBlockEnd: 18, fontSize: '0.78rem' }}>
                {this.state.message}
              </pre>
            )}
            <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap' }}>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => this.setState({ hasError: false, message: '' })}
              >
                Retry View
              </button>
              <a href="/" className="btn btn-ghost">
                Back to Home
              </a>
            </div>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
