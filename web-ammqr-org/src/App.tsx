import React, { Suspense, lazy, useEffect, useState } from 'react';
import { CommandPalette } from './components/CommandPalette';
import { ErrorBoundary } from './components/ErrorBoundary';
import { Footer } from './components/Footer';
import { Navbar } from './components/Navbar';
import { I18nProvider, useI18n } from './i18n/I18nContext';
import { Home } from './pages/Home';

const AuthPage = lazy(() => import('./pages/Auth').then((m) => ({ default: m.AuthPage })));
const BenchmarksPage = lazy(() => import('./pages/Benchmarks').then((m) => ({ default: m.BenchmarksPage })));
const DashboardPage = lazy(() => import('./pages/Dashboard').then((m) => ({ default: m.DashboardPage })));
const DocsPage = lazy(() => import('./pages/Docs').then((m) => ({ default: m.DocsPage })));
const DownloadPage = lazy(() => import('./pages/Download').then((m) => ({ default: m.DownloadPage })));
const GamingPage = lazy(() => import('./pages/Gaming').then((m) => ({ default: m.GamingPage })));
const HclPage = lazy(() => import('./pages/Hcl').then((m) => ({ default: m.HclPage })));
const LegalPage = lazy(() => import('./pages/Legal').then((m) => ({ default: m.LegalPage })));
const LinkDevicePage = lazy(() => import('./pages/LinkDevice').then((m) => ({ default: m.LinkDevicePage })));
const LocalizationPage = lazy(() => import('./pages/Localization').then((m) => ({ default: m.LocalizationPage })));
const NotFoundPage = lazy(() => import('./pages/NotFound').then((m) => ({ default: m.NotFoundPage })));
const PraetoriumAdminPage = lazy(() => import('./pages/PraetoriumAdmin').then((m) => ({ default: m.PraetoriumAdminPage })));
const ProfilePage = lazy(() => import('./pages/Profile').then((m) => ({ default: m.ProfilePage })));
const ReleaseNotesPage = lazy(() => import('./pages/ReleaseNotes').then((m) => ({ default: m.ReleaseNotesPage })));
const ReportIssuePage = lazy(() => import('./pages/ReportIssue').then((m) => ({ default: m.ReportIssuePage })));
const StorePage = lazy(() => import('./pages/Store').then((m) => ({ default: m.StorePage })));
const TelemetryCommonsPage = lazy(() => import('./pages/TelemetryCommons').then((m) => ({ default: m.TelemetryCommonsPage })));
const TryLivePage = lazy(() => import('./pages/TryLive').then((m) => ({ default: m.TryLivePage })));

const RouteFallback: React.FC = () => (
  <div className="container page-pad" role="status" aria-live="polite">
    <div className="card" style={{ padding: 24, maxWidth: 420, margin: '48px auto', textAlign: 'center' }}>
      <div className="mono" style={{ fontSize: '0.8rem', color: 'var(--muted)' }}>
        Loading Ammqr OS view…
      </div>
    </div>
  </div>
);

const RouterShell: React.FC = () => {
  const { subPath, navigate } = useI18n();
  const [user, setUser] = useState<{ username: string; email: string } | null>(null);
  const [authReady, setAuthReady] = useState(false);

  useEffect(() => {
    fetch('/api/v1/auth/me')
      .then((r) => (r.ok ? r.json() : { user: null }))
      .then((d) => setUser(d.user || null))
      .catch(() => {})
      .finally(() => setAuthReady(true));
  }, []);

  useEffect(() => {
    window.scrollTo({ top: 0, left: 0 });
  }, [subPath]);

  const logout = async () => {
    try {
      await fetch('/api/v1/auth/logout', { method: 'POST' });
    } catch {
      // Clear local session state even if network fails
    }
    setUser(null);
    navigate('/');
  };

  const renderPage = () => {
    const clean = subPath.replace(/\/+$/, '') || '/';
    if (clean === '/') return <Home />;
    if (clean === '/releases' || clean === '/changelog') return <ReleaseNotesPage />;
    if (clean === '/download') return <DownloadPage />;
    if (clean === '/store') return <StorePage />;
    if (clean.startsWith('/store/')) return <StorePage detailSlug={clean.slice('/store/'.length)} />;
    if (clean === '/gaming') return <GamingPage />;
    if (clean === '/hcl') return <HclPage />;
    if (clean === '/legal') return <LegalPage />;
    if (clean === '/try') return <TryLivePage />;
    if (clean === '/benchmarks') return <BenchmarksPage />;
    if (clean === '/docs') return <DocsPage />;
    if (clean === '/docs/localization') return <LocalizationPage />;
    if (clean === '/link' || clean === '/activate') return <LinkDevicePage user={user} />;
    if (clean === '/telemetry') return <TelemetryCommonsPage />;
    if (clean === '/admin' || clean.startsWith('/admin/')) return <PraetoriumAdminPage />;
    if (clean === '/report' || clean === '/r') return <ReportIssuePage />;
    if (clean.startsWith('/u/')) return <ProfilePage username={clean.slice('/u/'.length)} />;
    if (clean === '/auth') return <AuthPage onAuthed={setUser} />;
    if (clean === '/dashboard') return <DashboardPage user={user} authReady={authReady} onLogout={logout} />;
    return <NotFoundPage />;
  };

  return (
    <div className="app-shell">
      <a
        href="#main-content"
        style={{
          position: 'absolute',
          left: -9999,
          top: 8,
          zIndex: 999,
          padding: '8px 14px',
          background: 'var(--surface)',
          color: 'var(--ink)',
          borderRadius: 8,
          border: '1px solid var(--border)',
        }}
        onFocus={(e) => {
          e.currentTarget.style.left = '12px';
        }}
        onBlur={(e) => {
          e.currentTarget.style.left = '-9999px';
        }}
      >
        Skip to content
      </a>
      <Navbar user={user} />
      <CommandPalette />
      <main id="main-content">
        <ErrorBoundary>
          <Suspense fallback={<RouteFallback />}>{renderPage()}</Suspense>
        </ErrorBoundary>
      </main>
      <Footer />
    </div>
  );
};

export const App: React.FC = () => (
  <I18nProvider>
    <RouterShell />
  </I18nProvider>
);
