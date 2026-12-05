import React, { useEffect, useState } from 'react';
import { CheckCircle2, Laptop, ShieldCheck } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

interface LinkDeviceProps {
  user: { username: string; email: string } | null;
}

export const LinkDevicePage: React.FC<LinkDeviceProps> = ({ user }) => {
  const { navigate, pathFor } = useI18n();
  const [code, setCode] = useState('');
  const [result, setResult] = useState<string>('');
  const [err, setErr] = useState<string>('');
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (typeof window === 'undefined') return;
    const params = new URLSearchParams(window.location.search);
    const q = params.get('code');
    if (q) setCode(q.trim().toUpperCase());
  }, []);

  const approve = async (e: React.FormEvent) => {
    e.preventDefault();
    setErr('');
    setResult('');
    setBusy(true);
    try {
      const resp = await fetch('/api/v1/auth/device/approve', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ user_code: code.trim().toUpperCase() }),
      });
      const data = await resp.json();
      if (!resp.ok) {
        setErr(data.error || 'Could not approve pairing code');
      } else {
        setResult(
          `Paired ${data.device_name} (${data.arch}) cleanly. First Light & Founding Citizen seals synced.`
        );
        setCode('');
      }
    } catch {
      setErr('Network error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="container page-pad" style={{ maxWidth: 520 }}>
      <div className="card">
        <span className="pill-badge amber" style={{ marginBlockEnd: 12 }}>
          <Laptop size={14} /> Optional Ammqr Account Pairing
        </span>
        <h2 style={{ margin: '0 0 8px' }}>Activate Your Ammqr OS Device</h2>
        <p style={{ color: 'var(--muted)', fontSize: '0.9rem', lineHeight: 1.6 }}>
          Enter the <span className="mono">AQR-XXXX</span> code shown in{' '}
          <strong>Settings → Sign in to Ammqr → Pair with Code</strong>. Your local Keychain and encrypted sync
          keys stay exclusively on your devices.
        </p>

        {!user ? (
          <div style={{ marginBlockStart: 18 }}>
            <a
              href={pathFor('/auth')}
              className="btn btn-primary"
              onClick={(e) => {
                e.preventDefault();
                navigate('/auth');
              }}
            >
              Sign In to Activate Device
            </a>
          </div>
        ) : (
          <form onSubmit={approve} style={{ display: 'flex', flexDirection: 'column', gap: 14, marginBlockStart: 16 }}>
            <div>
              <label className="field-label">Device Pairing Code</label>
              <input
                className="input mono"
                placeholder="AQR-4829"
                value={code}
                onChange={(e) => setCode(e.target.value.toUpperCase())}
                style={{ fontSize: '1.2rem', letterSpacing: '0.12em' }}
                required
              />
            </div>
            {err && <div style={{ color: 'var(--rose)', fontSize: '0.88rem' }}>{err}</div>}
            {result && (
              <div style={{ color: 'var(--emerald)', fontSize: '0.9rem', display: 'flex', gap: 8, alignItems: 'center' }}>
                <CheckCircle2 size={18} /> {result}
              </div>
            )}
            <button type="submit" className="btn btn-primary" disabled={busy}>
              <ShieldCheck size={16} /> Approve Device Pairing
            </button>
          </form>
        )}
      </div>
    </div>
  );
};
