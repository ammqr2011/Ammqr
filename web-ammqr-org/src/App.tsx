import React, { useEffect, useState } from 'react';
import { Footer } from './components/Footer';
import { Navbar } from './components/Navbar';
import { I18nProvider, useI18n } from './i18n/I18nContext';
import { AuthPage } from './pages/Auth';
import { BenchmarksPage } from './pages/Benchmarks';
import { DashboardPage } from './pages/Dashboard';
import { DocsPage } from './pages/Docs';
import { DownloadPage } from './pages/Download';
import { GamingPage } from './pages/Gaming';
import { HclPage } from './pages/Hcl';
import { Home } from './pages/Home';
import { LegalPage } from './pages/Legal';
import { LinkDevicePage } from './pages/LinkDevice';
import { LocalizationPage } from './pages/Localization';
import { PraetoriumAdminPage } from './pages/PraetoriumAdmin';
import { ProfilePage } from './pages/Profile';
import { ReleaseNotesPage } from './pages/ReleaseNotes';
import { ReportIssuePage } from './pages/ReportIssue';
import { StorePage } from './pages/Store';
import { TelemetryCommonsPage } from './pages/TelemetryCommons';
import { TryLivePage } from './pages/TryLive';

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
    return <Home />;
  };

  return (
    <div className="app-shell">
      <Navbar user={user} />
      <main>{renderPage()}</main>
      <Footer />
    </div>
  );
};

export const App: React.FC = () => (
  <I18nProvider>
    <RouterShell />
  </I18nProvider>
);
