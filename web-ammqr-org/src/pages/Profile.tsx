import React, { useEffect, useState } from 'react';
import { Package, ShieldCheck } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

interface SealItem {
  slug: string;
  title: string;
  latin?: string;
  metal?: string;
  tier: string;
  shape?: string;
  desc: string;
  earned: boolean;
  awarded_at: string | null;
}

interface PublicProfile {
  username: string;
  role: string;
  joined_at: string;
  earned_count: number;
  total_count?: number;
  badges: SealItem[];
  packages: { name: string; display_name: string; version: string; arch: string; category: string }[];
}

const metalStroke = (metal?: string, earned?: boolean) => {
  if (!earned) return '#52525b';
  if (metal === 'gold') return '#38BDF8';
  if (metal === 'titanium') return '#9EA5B0';
  return '#D4D7DD';
};

const SignetSvg: React.FC<{ shape?: string; metal?: string; earned: boolean }> = ({ shape, metal, earned }) => {
  const stroke = metalStroke(metal, earned);
  return (
    <svg width="46" height="46" viewBox="0 0 46 46" fill="none" aria-hidden="true">
      <circle cx="23" cy="23" r="21" fill={earned ? '#15151a' : '#121216'} stroke={stroke} strokeWidth={earned ? '1.5' : '1'} strokeOpacity={earned ? 0.9 : 0.35} />
      <circle cx="23" cy="23" r="17" stroke={stroke} strokeWidth="0.75" strokeOpacity={earned ? 0.35 : 0.16} />
      {shape === 'diamond' || shape === 'laurel' ? (
        <>
          <polygon points="23,11 33,23 23,35 13,23" stroke={stroke} strokeWidth="1.4" />
          <polygon points="23,16 28,23 23,30 18,23" stroke={stroke} strokeWidth="1" strokeOpacity="0.75" />
        </>
      ) : shape === 'triangle' ? (
        <>
          <polygon points="23,12 33,31 13,31" stroke={stroke} strokeWidth="1.4" />
          <line x1="16" y1="22" x2="30" y2="22" stroke={stroke} strokeWidth="1.2" />
        </>
      ) : shape === 'arch' ? (
        <>
          <path d="M13 30 H33 M15 30 L18 17 H28 L31 30 M23 17 V30" stroke={stroke} strokeWidth="1.4" strokeLinecap="round" />
        </>
      ) : shape === 'hourglass' ? (
        <>
          <path d="M15 13 H31 M15 33 H31 M16 13 L30 33 M30 13 L16 33" stroke={stroke} strokeWidth="1.4" strokeLinecap="round" />
        </>
      ) : shape === 'compass' ? (
        <>
          <circle cx="23" cy="23" r="9" stroke={stroke} strokeWidth="1.2" />
          <path d="M23 11 V35 M11 23 H35" stroke={stroke} strokeWidth="1.2" />
          <circle cx="28" cy="18" r="2" fill={stroke} />
        </>
      ) : shape === 'shield' ? (
        <path d="M15 14 H31 L30 25 L23 34 L16 25 Z M23 16 V30" stroke={stroke} strokeWidth="1.4" strokeLinejoin="round" />
      ) : shape === 'chevron' ? (
        <path d="M15 24 L23 14 L31 24 M17 31 L23 23 L29 31" stroke={stroke} strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
      ) : shape === 'beacon' ? (
        <>
          <path d="M23 21 V33 M17 33 H29 M14 16 L19 19 M32 16 L27 19 M23 11 V15" stroke={stroke} strokeWidth="1.4" strokeLinecap="round" />
          <circle cx="23" cy="19" r="2.6" fill={stroke} />
        </>
      ) : shape === 'prism' ? (
        <path d="M23 12 L32 17 V28 L23 34 L14 28 V17 Z M23 23 V34" stroke={stroke} strokeWidth="1.35" strokeLinejoin="round" />
      ) : shape === 'circle' ? (
        <>
          <circle cx="23" cy="23" r="8.5" stroke={stroke} strokeWidth="1.4" />
          <line x1="17" y1="29" x2="29" y2="17" stroke={stroke} strokeWidth="1.4" strokeLinecap="round" />
        </>
      ) : (
        <>
          <path d="M23 11 V35 M11 23 H35 M16 16 L30 30 M30 16 L16 30" stroke={stroke} strokeWidth="1.3" strokeLinecap="round" />
          <circle cx="23" cy="23" r="2.8" fill={stroke} />
        </>
      )}
    </svg>
  );
};

export const ProfilePage: React.FC<{ username: string }> = ({ username }) => {
  const { navigate, pathFor } = useI18n();
  const [profile, setProfile] = useState<PublicProfile | null>(null);
  const [notFound, setNotFound] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    setNotFound(false);
    setProfile(null);
    fetch(`/api/v1/u/${encodeURIComponent(username)}`, { signal: controller.signal })
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => {
        if (controller.signal.aborted) return;
        if (d?.profile) setProfile(d.profile);
        else setNotFound(true);
      })
      .catch((err) => {
        if (err?.name === 'AbortError') return;
        setNotFound(true);
      });
    return () => controller.abort();
  }, [username]);

  if (notFound) {
    return (
      <div className="container page-pad">
        <div className="card">Profile &quot;{username}&quot; not found.</div>
      </div>
    );
  }

  if (!profile) {
    return (
      <div className="container page-pad">
        <div className="card">Loading profile…</div>
      </div>
    );
  }

  const totalSeals = profile.total_count ?? profile.badges.length;

  return (
    <div className="container page-pad">
      <div
        className="card"
        style={{
          marginBlockEnd: 28,
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'space-between',
          alignItems: 'center',
          gap: 16,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 18 }}>
          <div
            style={{
              width: 68,
              height: 68,
              borderRadius: '50%',
              background: 'var(--surface-2)',
              border: '2px solid #38BDF8',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              fontWeight: 700,
              fontSize: '1.55rem',
              color: '#F5F5F7',
              boxShadow: '0 0 0 4px rgba(56,189,248,0.16)',
            }}
          >
            {profile.username.slice(0, 2).toUpperCase()}
          </div>
          <div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
              <h2 style={{ margin: 0, fontFamily: 'var(--font-display)', fontSize: '1.8rem' }}>
                @{profile.username}
              </h2>
              <span className="pill-badge amber">
                <ShieldCheck size={13} /> Ammqr Account
              </span>
            </div>
            <div style={{ color: 'var(--muted)', fontSize: '0.86rem', marginBlockStart: 4 }}>
              Member since {profile.joined_at?.slice(0, 4) || '2026'} · {profile.earned_count} of {totalSeals} Ammqr
              Seals Unlocked
            </div>
          </div>
        </div>
      </div>

      <h3 style={{ margin: '0 0 14px', fontFamily: 'var(--font-display)', fontSize: '1.35rem', color: '#F5F5F7' }}>
        Ammqr Engineering Seals
      </h3>
      <div className="grid-4" style={{ marginBlockEnd: 34, gap: 14 }}>
        {profile.badges.map((b) => {
          const stroke = metalStroke(b.metal, b.earned);
          return (
            <div
              key={b.slug}
              className="card"
              style={{
                opacity: b.earned ? 1 : 0.44,
                borderColor: b.earned ? `${stroke}66` : 'var(--border)',
                padding: 16,
                background: b.earned ? 'rgba(22,22,28,0.92)' : 'rgba(16,16,20,0.65)',
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 12, marginBlockEnd: 10 }}>
                <SignetSvg shape={b.shape} metal={b.metal} earned={b.earned} />
                <div>
                  <strong style={{ display: 'block', fontSize: '0.94rem', color: '#F5F5F7' }}>{b.title}</strong>
                  {b.latin && (
                    <span
                      style={{
                        fontFamily: 'var(--font-display)',
                        fontStyle: 'italic',
                        fontSize: '0.82rem',
                        color: b.earned ? stroke : 'var(--muted)',
                      }}
                    >
                      {b.latin}
                    </span>
                  )}
                </div>
              </div>
              <span style={{ fontSize: '0.79rem', color: 'var(--muted)', lineHeight: 1.5, display: 'block' }}>
                {b.desc}
              </span>
              {b.earned && b.awarded_at && (
                <div className="mono" style={{ fontSize: '0.68rem', color: stroke, marginBlockStart: 10 }}>
                  EARNED · {b.awarded_at.slice(0, 10)}
                </div>
              )}
            </div>
          );
        })}
      </div>

      {profile.packages.length > 0 && (
        <>
          <h3 style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Package size={18} color="var(--gold)" /> Published Store Packages
          </h3>
          <div className="grid-3">
            {profile.packages.map((p) => (
              <a
                key={`${p.name}-${p.version}-${p.arch}`}
                href={pathFor(`/store/${p.name}`)}
                className="card card-interactive"
                onClick={(e) => {
                  e.preventDefault();
                  navigate(`/store/${p.name}`);
                }}
              >
                <strong>{p.display_name || p.name}</strong>
                <div className="mono" style={{ fontSize: '0.8rem', color: 'var(--muted)', marginBlockStart: 4 }}>
                  v{p.version} · {p.arch} · {p.category}
                </div>
              </a>
            ))}
          </div>
        </>
      )}
    </div>
  );
};
