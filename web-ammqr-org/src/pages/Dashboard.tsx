import React, { useEffect, useState } from 'react';
import { Award, ExternalLink, Key, Laptop, LogOut, Trash2, Upload } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

interface DashboardProps {
  user: { username: string; email: string } | null;
  authReady?: boolean;
  onLogout: () => void;
}

interface TokenRow {
  id: number;
  name: string;
  prefix: string;
  created_at: string;
}

interface BadgeItem {
  slug: string;
  title: string;
  tier: string;
  desc: string;
  earned: boolean;
}

interface LinkedDevice {
  id: number;
  user_code: string;
  device_name: string;
  arch: string;
  status: string;
  created_at: string;
}

export const DashboardPage: React.FC<DashboardProps> = ({ user, authReady = true, onLogout }) => {
  const { t, navigate, pathFor } = useI18n();
  const [tokens, setTokens] = useState<TokenRow[]>([]);
  const [badges, setBadges] = useState<BadgeItem[]>([]);
  const [devices, setDevices] = useState<LinkedDevice[]>([]);
  const [pairCode, setPairCode] = useState('');
  const [pairMsg, setPairMsg] = useState('');
  const [tokenName, setTokenName] = useState('CI Publisher');
  const [freshToken, setFreshToken] = useState('');
  const [pkgName, setPkgName] = useState('');
  const [pkgVer, setPkgVer] = useState('1.0.0');
  const [pkgArch, setPkgArch] = useState('universal');
  const [pkgDesc, setPkgDesc] = useState('');
  const [file, setFile] = useState<File | null>(null);
  const [msg, setMsg] = useState('');

  const refreshAll = () => {
    fetch('/api/v1/tokens')
      .then((r) => (r.ok ? r.json() : { tokens: [] }))
      .then((d) => setTokens(d.tokens || []))
      .catch(() => {});
    fetch('/api/v1/account/badges')
      .then((r) => (r.ok ? r.json() : { badges: [] }))
      .then((d) => setBadges(d.badges || []))
      .catch(() => {});
    fetch('/api/v1/account/devices')
      .then((r) => (r.ok ? r.json() : { devices: [] }))
      .then((d) => setDevices(d.devices || []))
      .catch(() => {});
  };

  useEffect(() => {
    if (!authReady) return;
    if (!user) {
      navigate('/auth');
      return;
    }
    refreshAll();
  }, [user, authReady, navigate]);

  const approveDevice = async (e: React.FormEvent) => {
    e.preventDefault();
    setPairMsg('');
    try {
      const resp = await fetch('/api/v1/device-auth/approve', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ user_code: pairCode.trim().toUpperCase() }),
      });
      const d = await resp.json().catch(() => ({}));
      if (resp.ok) {
        setPairMsg(`Linked ${d.device_name} (${d.arch})!`);
        setPairCode('');
        refreshAll();
      } else {
        setPairMsg(d.error || 'Failed to link device');
      }
    } catch {
      setPairMsg('Network error linking device.');
    }
  };

  const unlinkDevice = async (id: number) => {
    try {
      const resp = await fetch(`/api/v1/account/devices/${id}`, { method: 'DELETE' });
      if (!resp.ok) {
        const d = await resp.json().catch(() => ({}));
        setPairMsg(d.error || 'Failed to unlink device.');
        return;
      }
      refreshAll();
    } catch {
      setPairMsg('Network error unlinking device.');
    }
  };

  const createToken = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const resp = await fetch('/api/v1/tokens', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: tokenName }),
      });
      const d = await resp.json().catch(() => ({}));
      if (resp.ok && d.token) {
        setFreshToken(d.token);
        refreshAll();
      } else {
        setMsg(d.error || 'Failed to create token.');
      }
    } catch {
      setMsg('Network error creating token.');
    }
  };

  const revokeToken = async (id: number) => {
    try {
      const resp = await fetch(`/api/v1/tokens/${id}`, { method: 'DELETE' });
      if (!resp.ok) {
        const d = await resp.json().catch(() => ({}));
        setMsg(d.error || 'Failed to revoke token.');
        return;
      }
      refreshAll();
    } catch {
      setMsg('Network error revoking token.');
    }
  };

  const publishPkg = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!file) return;
    setMsg('');
    try {
      const fd = new FormData();
      fd.append('package', file);
      fd.append('name', pkgName);
      fd.append('version', pkgVer);
      fd.append('arch', pkgArch);
      fd.append('description', pkgDesc);
      const resp = await fetch('/api/v1/packages/publish', { method: 'POST', body: fd });
      const d = await resp.json().catch(() => ({}));
      if (resp.ok) {
        setMsg(`Published ${d.name}@${d.version} (SHA-256: ${String(d.sha256 || '').slice(0, 16)}...)`);
        refreshAll();
      } else {
        setMsg(d.error || 'Upload failed');
      }
    } catch {
      setMsg('Network error uploading package.');
    }
  };

  if (!authReady) {
    return (
      <div className="container page-pad">
        <div className="card">Checking Ammqr Account session…</div>
      </div>
    );
  }
  if (!user) return null;

  const earnedCount = badges.filter((b) => b.earned).length;
  const totalBadges = badges.length || 12;

  return (
    <div className="container page-pad">
      <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 12, marginBlockEnd: 24 }}>
        <div>
          <h2 className="serif" style={{ margin: '0 0 4px', fontSize: '2rem', fontWeight: 400 }}>{t('dash.title')}</h2>
          <span style={{ color: 'var(--muted)', fontSize: '0.9rem' }}>
            {user.username} ({user.email}) • {earnedCount}/{totalBadges} Metallic Badges
          </span>
        </div>
        <div style={{ display: 'flex', gap: 10 }}>
          <a
            href={pathFor(`/u/${user.username}`)}
            className="btn btn-cyan"
            onClick={(e) => {
              e.preventDefault();
              navigate(`/u/${user.username}`);
            }}
          >
            <ExternalLink size={15} /> Public Profile
          </a>
          <button type="button" className="btn" onClick={onLogout}>
            <LogOut size={15} /> {t('dash.logout')}
          </button>
        </div>
      </div>

      {/* Metallic Badges Showcase */}
      <div className="card" style={{ marginBlockEnd: 20 }}>
        <h3 style={{ marginTop: 0, display: 'flex', alignItems: 'center', gap: 8 }}>
          <Award size={18} color="var(--amber)" /> Ammqr Account &amp; Metallic Badges ({earnedCount}/{totalBadges})
        </h3>
        <div className="grid-4">
          {badges.map((b) => (
            <div
              key={b.slug}
              style={{
                padding: 12,
                borderRadius: 12,
                background: 'var(--bg)',
                border: `1px solid ${b.earned ? 'var(--amber)' : 'var(--border)'}`,
                opacity: b.earned ? 1 : 0.45,
              }}
            >
              <strong style={{ fontSize: '0.86rem', display: 'block', color: b.earned ? 'var(--amber)' : 'var(--ink)' }}>
                {b.title}
              </strong>
              <span style={{ fontSize: '0.75rem', color: 'var(--muted)' }}>{b.desc}</span>
            </div>
          ))}
        </div>
      </div>

      {/* Linked Ammqr OS PCs */}
      <div className="card" style={{ marginBlockEnd: 20 }}>
        <h3 style={{ marginTop: 0, display: 'flex', alignItems: 'center', gap: 8 }}>
          <Laptop size={18} color="var(--cyan)" /> Linked Ammqr OS PCs (Optional Cloud Sync)
        </h3>
        <form onSubmit={approveDevice} style={{ display: 'flex', flexWrap: 'wrap', gap: 8, marginBlockEnd: 12 }}>
          <input
            className="input mono"
            style={{ maxWidth: 220 }}
            placeholder="AQR-XXXX"
            value={pairCode}
            onChange={(e) => setPairCode(e.target.value.toUpperCase())}
            required
          />
          <button type="submit" className="btn btn-primary">
            Link PC Code
          </button>
        </form>
        {pairMsg && <div className="code-box mono" style={{ marginBlockEnd: 12 }}>{pairMsg}</div>}
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {devices.map((dev) => (
            <div
              key={dev.id}
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                padding: '9px 12px',
                borderRadius: 10,
                background: 'var(--bg)',
                border: '1px solid var(--border)',
              }}
            >
              <div>
                <strong>{dev.device_name}</strong>{' '}
                <span className="mono" style={{ color: 'var(--cyan)', fontSize: '0.8rem' }}>
                  {dev.arch} • {dev.user_code}
                </span>
              </div>
              <button type="button" className="btn btn-ghost" onClick={() => unlinkDevice(dev.id)}>
                <Trash2 size={14} />
              </button>
            </div>
          ))}
        </div>
      </div>

      <div className="grid-2">
        <div className="card">
          <h3 style={{ marginTop: 0, display: 'flex', alignItems: 'center', gap: 8 }}>
            <Key size={18} color="var(--amber)" /> {t('dash.tokensTitle')}
          </h3>
          <form onSubmit={createToken} style={{ display: 'flex', gap: 8, marginBlockEnd: 14 }}>
            <input
              className="input"
              value={tokenName}
              onChange={(e) => setTokenName(e.target.value)}
              placeholder="Token label"
            />
            <button type="submit" className="btn btn-primary" style={{ whiteSpace: 'nowrap' }}>
              {t('dash.createToken')}
            </button>
          </form>

          {freshToken && (
            <div className="code-box mono" style={{ marginBlockEnd: 14, color: 'var(--emerald)' }}>
              {freshToken}
            </div>
          )}

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {tokens.map((tk) => (
              <div
                key={tk.id}
                style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  padding: '9px 12px',
                  borderRadius: 10,
                  background: 'var(--bg)',
                  border: '1px solid var(--border)',
                }}
              >
                <div>
                  <strong>{tk.name}</strong>{' '}
                  <span className="mono" style={{ color: 'var(--muted)', fontSize: '0.8rem' }}>
                    {tk.prefix}...
                  </span>
                </div>
                <button type="button" className="btn btn-ghost" onClick={() => revokeToken(tk.id)}>
                  <Trash2 size={14} />
                </button>
              </div>
            ))}
          </div>
        </div>

        <div className="card">
          <h3 style={{ marginTop: 0, display: 'flex', alignItems: 'center', gap: 8 }}>
            <Upload size={18} color="var(--cyan)" /> {t('dash.publishTitle')}
          </h3>
          <form onSubmit={publishPkg} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <input
              className="input"
              placeholder="Package slug (e.g. my-tool)"
              value={pkgName}
              onChange={(e) => setPkgName(e.target.value)}
              required
            />
            <div style={{ display: 'flex', gap: 8 }}>
              <input
                className="input"
                placeholder="Version"
                value={pkgVer}
                onChange={(e) => setPkgVer(e.target.value)}
                required
              />
              <select className="select" value={pkgArch} onChange={(e) => setPkgArch(e.target.value)}>
                <option value="universal">universal</option>
                <option value="x86_64">x86_64</option>
                <option value="arm64">arm64</option>
              </select>
            </div>
            <input
              className="input"
              placeholder="Short description"
              value={pkgDesc}
              onChange={(e) => setPkgDesc(e.target.value)}
              required
            />
            <input
              type="file"
              accept=".aqp"
              onChange={(e) => setFile(e.target.files?.[0] || null)}
              required
            />
            {msg && <div className="code-box mono">{msg}</div>}
            <button type="submit" className="btn btn-primary">
              {t('dash.publishBtn')}
            </button>
          </form>
        </div>
      </div>
    </div>
  );
};
