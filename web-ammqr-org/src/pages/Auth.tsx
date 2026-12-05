import React, { useState } from 'react';
import { KeyRound } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

interface AuthProps {
  onAuthed: (u: { username: string; email: string }) => void;
}

export const AuthPage: React.FC<AuthProps> = ({ onAuthed }) => {
  const { t, navigate } = useI18n();
  const [mode, setMode] = useState<'login' | 'register'>('login');
  const [email, setEmail] = useState('');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [err, setErr] = useState('');
  const [busy, setBusy] = useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setErr('');
    setBusy(true);
    try {
      const endpoint = mode === 'login' ? '/api/v1/auth/login' : '/api/v1/auth/register';
      const payload = mode === 'login' ? { email, password } : { email, username, password };
      const resp = await fetch(endpoint, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload),
      });
      const data = await resp.json();
      if (!resp.ok) {
        setErr(data.error || 'Authentication failed');
        return;
      }
      onAuthed(data.user);
      navigate('/dashboard');
    } catch {
      setErr('Network error');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="container page-pad" style={{ maxWidth: 480 }}>
      <div className="card">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBlockEnd: 10 }}>
          <KeyRound size={18} color="var(--gold)" />
          <h2 className="serif" style={{ margin: 0, fontSize: '1.7rem', fontWeight: 400 }}>{t('auth.title')}</h2>
        </div>
        <p style={{ margin: '0 0 20px', color: 'var(--muted)', fontSize: '0.9rem' }}>
          {t('auth.subtitle')}
        </p>

        <div style={{ display: 'flex', gap: 8, marginBlockEnd: 18 }}>
          <button
            type="button"
            className={`btn ${mode === 'login' ? 'btn-primary' : ''}`}
            style={{ flex: 1 }}
            onClick={() => setMode('login')}
          >
            {t('auth.loginTab')}
          </button>
          <button
            type="button"
            className={`btn ${mode === 'register' ? 'btn-primary' : ''}`}
            style={{ flex: 1 }}
            onClick={() => setMode('register')}
          >
            {t('auth.registerTab')}
          </button>
        </div>

        <form onSubmit={submit} style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <div>
            <label className="field-label">{t('auth.email')}</label>
            <input
              type="email"
              className="input"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              required
            />
          </div>

          {mode === 'register' && (
            <div>
              <label className="field-label">{t('auth.username')}</label>
              <input
                type="text"
                className="input"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                required
              />
            </div>
          )}

          <div>
            <label className="field-label">{t('auth.password')}</label>
            <input
              type="password"
              className="input"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              required
            />
          </div>

          {err && <div style={{ color: 'var(--rose)', fontSize: '0.86rem' }}>{err}</div>}

          <button type="submit" className="btn btn-primary" disabled={busy}>
            {mode === 'login' ? t('auth.submitLogin') : t('auth.submitRegister')}
          </button>
        </form>
      </div>
    </div>
  );
};
