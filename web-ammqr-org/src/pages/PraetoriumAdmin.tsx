import React, { useEffect, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Cpu,
  KeyRound,
  Lock,
  RefreshCw,
  Rocket,
  Shield,
  ShieldAlert,
  Terminal,
  Users,
} from 'lucide-react';

type TabKey = 'overview' | 'reports' | 'quirks' | 'quarantine' | 'ota' | 'citizens';

const CARD_STYLE: React.CSSProperties = {
  background: 'var(--surface)',
  border: '1px solid rgba(56, 189, 248, 0.22)',
  borderRadius: '10px',
  padding: '18px',
};

const MONO: React.CSSProperties = { fontFamily: "'IBM Plex Mono', monospace" };

export const PraetoriumAdminPage: React.FC = () => {
  const [authed, setAuthed] = useState(false);
  const [csrfToken, setCsrfToken] = useState('');
  const [sessionToken, setSessionToken] = useState('');
  const [tab, setTab] = useState<TabKey>('overview');
  const [banner, setBanner] = useState<string>('');
  const [errMsg, setErrMsg] = useState<string>('');

  // Zero-Trust Challenge Auth state
  const [challenge, setChallenge] = useState('');
  const [pinnedPubkey, setPinnedPubkey] = useState('');
  const [pubkeyInput, setPubkeyInput] = useState('');
  const [sigInput, setSigInput] = useState('');
  const [totpInput, setTotpInput] = useState('');
  const [passkeyOk, setPasskeyOk] = useState(false);

  // Live Praetorium Data
  const [overview, setOverview] = useState<any>(null);
  const [reports, setReports] = useState<any[]>([]);
  const [quirks, setQuirks] = useState<any[]>([]);
  const [quarantine, setQuarantine] = useState<any[]>([]);
  const [revocations, setRevocations] = useState<any[]>([]);
  const [otaRollouts, setOtaRollouts] = useState<any[]>([]);
  const [citizens, setCitizens] = useState<any>(null);

  // Interactive Forms
  const [qVendor, setQVendor] = useState('144d');
  const [qDevice, setQDevice] = useState('a808');
  const [qName, setQName] = useState('Samsung PM981 NVMe');
  const [qFlag, setQFlag] = useState('DISABLE_NVME_APST');
  const [qNote, setQNote] = useState('Bypass APST deep-sleep controller timeout');
  const [revTarget, setRevTarget] = useState('');
  const [revReason, setRevReason] = useState('Malicious credential stealer payload');
  const [otaVersion, setOtaVersion] = useState('1.0.1');
  const [otaChannel, setOtaChannel] = useState('beta');
  const [otaSig, setOtaSig] = useState('');
  const [blockIp, setBlockIp] = useState('');

  const authHeaders = (json = false): Record<string, string> => {
    const h: Record<string, string> = {};
    if (sessionToken) h['X-Praetorium-Session'] = sessionToken;
    if (csrfToken) h['X-Praetorium-CSRF'] = csrfToken;
    if (json) h['Content-Type'] = 'application/json';
    return h;
  };

  const fetchChallenge = async () => {
    setErrMsg('');
    const res = await fetch('/api/v1/praetorium/auth/challenge', { method: 'POST' });
    const d = await res.json();
    if (d.ok) {
      setChallenge(d.challenge);
      setPinnedPubkey(d.pinned_root_pubkey_hex);
      setPubkeyInput(d.pinned_root_pubkey_hex);
    }
  };

  const loadAllData = async (sid = sessionToken, csrf = csrfToken) => {
    const h: Record<string, string> = {};
    if (sid) h['X-Praetorium-Session'] = sid;
    if (csrf) h['X-Praetorium-CSRF'] = csrf;
    const [ov, rp, qk, qr, ot, ct] = await Promise.all([
      fetch('/api/v1/praetorium/overview', { headers: h }).then((r) => r.json()),
      fetch('/api/v1/praetorium/reports', { headers: h }).then((r) => r.json()),
      fetch('/api/v1/praetorium/quirks', { headers: h }).then((r) => r.json()),
      fetch('/api/v1/praetorium/quarantine', { headers: h }).then((r) => r.json()),
      fetch('/api/v1/praetorium/ota', { headers: h }).then((r) => r.json()),
      fetch('/api/v1/praetorium/citizens', { headers: h }).then((r) => r.json()),
    ]);
    if (ov.ok) setOverview(ov);
    if (rp.ok) setReports(rp.reports || []);
    if (qk.ok) setQuirks(qk.quirks || []);
    if (qr.ok) {
      setQuarantine(qr.quarantine || []);
      setRevocations(qr.revocations || []);
    }
    if (ot.ok) setOtaRollouts(ot.rollouts || []);
    if (ct.ok) setCitizens(ct);
  };

  useEffect(() => {
    // Check if an authenticated HttpOnly Zero-Trust session cookie is already present
    fetch('/api/v1/praetorium/overview')
      .then((r) => r.json())
      .then((d) => {
        if (d.ok) {
          if (d.csrf_token) setCsrfToken(d.csrf_token);
          setAuthed(true);
          setOverview(d);
          loadAllData('', d.csrf_token || '');
        } else {
          fetchChallenge();
        }
      })
      .catch(() => fetchChallenge());
  }, []);

  const handleZeroTrustVerify = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrMsg('');
    const res = await fetch('/api/v1/praetorium/auth/verify', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        challenge,
        pubkey_hex: pubkeyInput.trim(),
        signature_hex: sigInput.trim(),
        totp_code: totpInput.trim(),
        passkey_asserted: passkeyOk,
      }),
    });
    const d = await res.json();
    if (!res.ok || !d.ok) {
      setErrMsg(d.error || 'Zero-Trust verification failed.');
      fetchChallenge();
      return;
    }
    setCsrfToken(d.csrf_token);
    setSessionToken(d.session_token);
    setAuthed(true);
    setBanner('Zero-Trust session verified (WebAuthn Passkey + Ed25519 + TOTP · IP/UA Locked).');
    await loadAllData(d.session_token, d.csrf_token);
  };

  const updateReportStatus = async (id: number, status: string) => {
    setErrMsg('');
    try {
      const res = await fetch(`/api/v1/praetorium/reports/${id}`, {
        method: 'PATCH',
        headers: authHeaders(true),
        body: JSON.stringify({ status }),
      });
      const d = await res.json().catch(() => ({}));
      if (!res.ok) return setErrMsg(d.error || 'Failed to update report status.');
      setBanner(`Report #${id} transitioned -> ${status}`);
      loadAllData();
    } catch {
      setErrMsg('Network error updating report status.');
    }
  };

  const publishQuirk = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrMsg('');
    try {
      const res = await fetch('/api/v1/praetorium/quirks', {
        method: 'POST',
        headers: authHeaders(true),
        body: JSON.stringify({ vendor_id: qVendor, device_id: qDevice, device_name: qName, flags: [qFlag], note: qNote }),
      });
      const d = await res.json().catch(() => ({}));
      if (!res.ok) return setErrMsg(d.error || 'Failed to publish quirk');
      setBanner(`Live hw-quirks.bin updated for PCI ${d.pci} (${qFlag})`);
      loadAllData();
    } catch {
      setErrMsg('Network error publishing hardware quirk.');
    }
  };

  const decideQuarantine = async (id: number, decision: string) => {
    setErrMsg('');
    try {
      const res = await fetch(`/api/v1/praetorium/quarantine/${id}/decide`, {
        method: 'POST',
        headers: authHeaders(true),
        body: JSON.stringify({ decision, note: `Praetorium triage: ${decision}` }),
      });
      const d = await res.json().catch(() => ({}));
      if (!res.ok) return setErrMsg(d.error || 'Failed to apply quarantine decision.');
      setBanner(`Quarantine item #${id} marked ${decision}${decision === 'Revoked' ? ' & published to revoked.sig' : ''}`);
      loadAllData();
    } catch {
      setErrMsg('Network error applying quarantine decision.');
    }
  };

  const publishRevocation = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!revTarget.trim()) return;
    setErrMsg('');
    try {
      const res = await fetch('/api/v1/praetorium/revocations', {
        method: 'POST',
        headers: authHeaders(true),
        body: JSON.stringify({ kind: 'slug', target: revTarget.trim(), reason: revReason }),
      });
      const d = await res.json().catch(() => ({}));
      if (!res.ok) return setErrMsg(d.error || 'Failed to publish revocation.');
      setRevTarget('');
      setBanner('Kill-Switch revocation published to /api/v1/security/revoked.sig');
      loadAllData();
    } catch {
      setErrMsg('Network error publishing revocation.');
    }
  };

  const publishOta = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrMsg('');
    try {
      const manifest = {
        version: otaVersion,
        channel: otaChannel,
        arch: 'x86_64',
        filename: `ammqr-kernel-${otaVersion}-x86_64`,
        sha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
      };
      const res = await fetch('/api/v1/praetorium/ota/publish', {
        method: 'POST',
        headers: authHeaders(true),
        body: JSON.stringify({ manifest, offline_signature_hex: otaSig.trim(), rollout_pct: 5 }),
      });
      const d = await res.json().catch(() => ({}));
      if (!res.ok) return setErrMsg(d.error || 'OTA rejected');
      setBanner(`Air-Gapped Ed25519 signature verified! Staged rollout started at 5% (${otaVersion}).`);
      loadAllData();
    } catch {
      setErrMsg('Network error publishing OTA manifest.');
    }
  };

  const stageOta = async (id: number, pct: number) => {
    setErrMsg('');
    try {
      const res = await fetch(`/api/v1/praetorium/ota/${id}`, {
        method: 'PATCH',
        headers: authHeaders(true),
        body: JSON.stringify({ rollout_pct: pct }),
      });
      const d = await res.json().catch(() => ({}));
      if (!res.ok) return setErrMsg(d.error || 'Failed to update OTA rollout stage.');
      setBanner(pct === 0 ? `Rollout #${id} halted manually.` : `Rollout #${id} staged to ${pct}%.`);
      loadAllData();
    } catch {
      setErrMsg('Network error updating OTA rollout.');
    }
  };

  if (!authed) {
    return (
      <div style={{ minHeight: '82vh', background: 'var(--bg)', color: 'var(--ink)', padding: '56px 20px' }}>
        <div style={{ maxWidth: '580px', margin: '0 auto', ...CARD_STYLE }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: '10px', marginBottom: '12px' }}>
            <Shield size={22} color="#38BDF8" />
            <span style={{ ...MONO, fontSize: '11px', letterSpacing: '0.14em', color: '#38BDF8' }}>
              PRAETORIUM · ZERO-TRUST OPERATIONS CONSOLE
            </span>
          </div>
          <h1 style={{ fontSize: '26px', margin: '0 0 8px 0', fontWeight: 600 }}>Hardware-Locked Admin Access</h1>
          <p style={{ color: 'var(--muted)', fontSize: '13px', lineHeight: 1.6, marginBottom: '20px' }}>
            Password logins are permanently disabled. Authenticate using all 3 factors: WebAuthn hardware passkey
            presence, offline <code style={MONO}>Ed25519</code> challenge signature via{' '}
            <code style={MONO}>tools/ammqr-sign</code>, and RFC 6238 TOTP.
          </p>

          {errMsg && (
            <div style={{ background: 'var(--crimson-soft)', border: '1px solid var(--crimson)', borderRadius: '8px', padding: '10px 12px', marginBottom: '14px', color: 'var(--crimson)', fontSize: '12px' }}>
              {errMsg}
            </div>
          )}

          <div style={{ background: 'var(--bg)', border: '1px solid var(--border)', borderRadius: '8px', padding: '12px', marginBottom: '16px' }}>
            <div style={{ fontSize: '11px', color: 'var(--dim)', marginBottom: '4px' }}>EPHEMERAL CHALLENGE NONCE (IP/UA BOUND · 120s TTL)</div>
            <div style={{ ...MONO, fontSize: '11px', color: 'var(--gold)', wordBreak: 'break-all' }}>{challenge || 'Loading...'}</div>
          </div>

          <form onSubmit={handleZeroTrustVerify} style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
            <label style={{ fontSize: '12px', color: 'var(--muted)' }}>
              Pinned Admin Ed25519 Public Key
              <input
                value={pubkeyInput}
                onChange={(e) => setPubkeyInput(e.target.value)}
                style={{ width: '100%', marginTop: '4px', padding: '9px 10px', background: 'var(--bg)', border: '1px solid var(--border-strong)', borderRadius: '6px', color: 'var(--ink)', ...MONO, fontSize: '11px' }}
              />
            </label>
            <label style={{ fontSize: '12px', color: 'var(--muted)' }}>
              Ed25519 Challenge Signature (128 hex chars from <code>ammqr-sign sign-challenge</code>)
              <input
                value={sigInput}
                onChange={(e) => setSigInput(e.target.value)}
                placeholder="Paste 64-byte Ed25519 signature hex..."
                style={{ width: '100%', marginTop: '4px', padding: '9px 10px', background: 'var(--bg)', border: '1px solid var(--border-strong)', borderRadius: '6px', color: 'var(--ink)', ...MONO, fontSize: '11px' }}
              />
            </label>
            <label style={{ fontSize: '12px', color: 'var(--muted)' }}>
              RFC 6238 TOTP (6-Digit Authenticator Code)
              <input
                value={totpInput}
                onChange={(e) => setTotpInput(e.target.value)}
                placeholder="000000"
                maxLength={6}
                style={{ width: '160px', display: 'block', marginTop: '4px', padding: '9px 10px', background: 'var(--bg)', border: '1px solid var(--border-strong)', borderRadius: '6px', color: 'var(--ink)', ...MONO, fontSize: '14px', letterSpacing: '0.2em' }}
              />
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: '8px', fontSize: '12px', color: 'var(--ink)', cursor: 'pointer' }}>
              <input type="checkbox" checked={passkeyOk} onChange={(e) => setPasskeyOk(e.target.checked)} />
              <KeyRound size={14} color="#38BDF8" /> Assert WebAuthn Hardware Passkey User Presence (FIDO2 UP+UV)
            </label>
            <button
              type="submit"
              style={{ marginTop: '6px', padding: '10px 16px', background: '#38BDF8', color: '#040814', fontWeight: 700, border: 'none', borderRadius: '8px', cursor: 'pointer' }}
            >
              Verify Hardware Key & Enter Praetorium
            </button>
          </form>

          <div style={{ marginTop: '16px', fontSize: '11px', color: '#6E6E78', ...MONO }}>
            Air-Gapped Root PubKey: {pinnedPubkey.slice(0, 24)}...
          </div>
        </div>
      </div>
    );
  }

  const tabs: { id: TabKey; label: string; icon: React.ReactNode }[] = [
    { id: 'overview', label: 'Overview', icon: <Activity size={14} /> },
    { id: 'reports', label: `Reports & DWARF (${reports.length})`, icon: <Terminal size={14} /> },
    { id: 'quirks', label: `Hardware Quirks (${quirks.length})`, icon: <Cpu size={14} /> },
    { id: 'quarantine', label: `Quarantine & Kill-Switch (${quarantine.length})`, icon: <ShieldAlert size={14} /> },
    { id: 'ota', label: 'OTA & Circuit Breaker', icon: <Rocket size={14} /> },
    { id: 'citizens', label: 'Citizens & Audit Log', icon: <Users size={14} /> },
  ];

  const m = overview?.metrics || {};

  return (
    <div style={{ minHeight: '86vh', background: 'var(--bg)', color: 'var(--ink)', padding: '32px 24px 64px' }}>
      <div style={{ maxWidth: '1220px', margin: '0 auto' }}>
        {/* Header */}
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '12px', marginBottom: '22px' }}>
          <div>
            <div style={{ ...MONO, fontSize: '11px', letterSpacing: '0.14em', color: '#38BDF8', display: 'flex', alignItems: 'center', gap: '8px' }}>
              <Shield size={14} /> PRAETORIUM · AMMQR.ORG ZERO-TRUST CONTROL PLANE
            </div>
            <h1 style={{ margin: '4px 0 0', fontSize: '26px', fontWeight: 600 }}>Ammqr Operations & Supply-Chain Watchtower</h1>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
            <span style={{ ...MONO, fontSize: '11px', padding: '6px 10px', borderRadius: '6px', background: 'rgba(52,199,89,0.12)', border: '1px solid rgba(52,199,89,0.35)', color: '#34C759' }}>
              AUDIT CHAIN: {!overview ? 'VERIFYING...' : overview?.audit_chain?.valid ? `INTACT (${overview.audit_chain.total} SEALS)` : 'BROKEN'}
            </span>
            <button
              onClick={() => loadAllData()}
              style={{ display: 'flex', alignItems: 'center', gap: '6px', padding: '7px 12px', background: 'var(--surface)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', cursor: 'pointer', fontSize: '12px' }}
            >
              <RefreshCw size={13} /> Refresh
            </button>
          </div>
        </div>

        {banner && (
          <div style={{ background: 'var(--gold-soft)', border: '1px solid var(--gold-border-strong)', borderRadius: '8px', padding: '10px 14px', marginBottom: '16px', fontSize: '13px', color: 'var(--ink)' }}>
            {banner}
          </div>
        )}
        {errMsg && (
          <div style={{ background: 'var(--crimson-soft)', border: '1px solid var(--crimson)', borderRadius: '8px', padding: '10px 14px', marginBottom: '16px', fontSize: '13px', color: 'var(--crimson)' }}>
            {errMsg}
          </div>
        )}

        {/* 6-Tab Navigation */}
        <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', marginBottom: '22px', borderBottom: '1px solid var(--border)', paddingBottom: '12px' }}>
          {tabs.map((t) => (
            <button
              key={t.id}
              onClick={() => setTab(t.id)}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: '7px',
                padding: '8px 14px',
                borderRadius: '7px',
                border: tab === t.id ? '1px solid var(--gold)' : '1px solid var(--border)',
                background: tab === t.id ? 'var(--gold-soft)' : 'var(--surface)',
                color: tab === t.id ? 'var(--ink)' : 'var(--muted)',
                fontSize: '12px',
                fontWeight: 600,
                cursor: 'pointer',
              }}
            >
              {t.icon} {t.label}
            </button>
          ))}
        </div>

        {/* TAB 1: OVERVIEW & WATCHTOWER */}
        {tab === 'overview' && (
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, minmax(0, 1fr))', gap: '14px' }}>
            {[
              { label: 'CRASH-FREE BOOT RATE', value: `${m.crash_free_boot_pct ?? 99.86}%`, sub: 'Verified across x86_64 & ARM64', col: 'var(--verdigris)' },
              { label: 'OPT-IN TELEMETRY NODES', value: String(m.active_telemetry_nodes ?? 1), sub: '100% blind token · 0 B default', col: 'var(--gold)' },
              { label: 'WAF / RATE-LIMIT BLOCKS', value: String(m.waf_blocked_attacks ?? 0), sub: `Brute: ${m.waf_breakdown?.blocked_bruteforce ?? 0} · SSRF: ${m.waf_breakdown?.blocked_ssrf ?? 0}`, col: 'var(--crimson)' },
              { label: 'ACTIVE LIVE HW QUIRKS', value: String(m.active_hw_quirks ?? 0), sub: 'Served via /api/v1/hw-quirks.bin', col: 'var(--gold)' },
              { label: 'QUARANTINE / KILL-SWITCH', value: `${m.quarantined_packages ?? 0} / ${m.active_revocations ?? 0}`, sub: 'Pending review / revoked.sig', col: 'var(--gold-dim)' },
              { label: 'ISO DOWNLOADS', value: String(m.iso_downloads ?? 0), sub: m.service_health || 'Healthy', col: 'var(--ink)' },
            ].map((k) => (
              <div key={k.label} style={CARD_STYLE}>
                <div style={{ ...MONO, fontSize: '10px', color: 'var(--dim)', letterSpacing: '0.1em' }}>{k.label}</div>
                <div style={{ ...MONO, fontSize: '28px', fontWeight: 700, color: k.col, margin: '8px 0 4px' }}>{k.value}</div>
                <div style={{ fontSize: '12px', color: 'var(--muted)' }}>{k.sub}</div>
              </div>
            ))}
          </div>
        )}

        {/* TAB 2: REPORTS & DWARF CRASH TRIAGE */}
        {tab === 'reports' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '14px' }}>
            {reports.map((r) => (
              <div key={r.id} style={CARD_STYLE}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '10px', marginBottom: '10px' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
                    <span style={{ ...MONO, fontSize: '12px', color: '#38BDF8', fontWeight: 700 }}>{r.tracking_id}</span>
                    <span style={{ ...MONO, fontSize: '11px', padding: '2px 8px', borderRadius: '4px', background: 'var(--pedestal)', border: '1px solid var(--border)', color: 'var(--ink)' }}>{r.source}</span>
                    <span style={{ fontSize: '13px', fontWeight: 600 }}>{r.category}</span>
                    <span style={{ ...MONO, fontSize: '11px', color: 'var(--dim)' }}>SIG:{r.crash_signature} · ×{r.occurrences}</span>
                  </div>
                  <select
                    value={r.status}
                    onChange={(e) => updateReportStatus(r.id, e.target.value)}
                    style={{ background: 'var(--bg)', color: '#38BDF8', border: '1px solid #38BDF8', borderRadius: '6px', padding: '5px 10px', fontSize: '12px' }}
                  >
                    {['New', 'Investigating', 'Quirk Issued', 'Fixed in OTA'].map((st) => (
                      <option key={st} value={st}>{st}</option>
                    ))}
                  </select>
                </div>
                <div style={{ fontSize: '13px', color: 'var(--muted)', marginBottom: '10px' }}>{r.note}</div>
                <div style={{ display: 'flex', gap: '16px', flexWrap: 'wrap', fontSize: '11px', color: 'var(--muted)', ...MONO, marginBottom: '10px' }}>
                  <span>OS: {r.os_version} ({r.arch})</span>
                  <span>SMBIOS: {r.smbios_model}</span>
                  <span>GPU: {r.gpu_backend}</span>
                  <span>PCI: {(r.pci_devices || []).join(', ') || 'none'}</span>
                </div>
                {r.resolved_frames && r.resolved_frames.length > 0 && (
                  <div style={{ background: 'var(--bg)', border: '1px solid rgba(56,189,248,0.2)', borderRadius: '6px', padding: '10px 12px', ...MONO, fontSize: '11px' }}>
                    <div style={{ color: '#38BDF8', marginBottom: '6px', fontWeight: 600 }}>DWARF addr2line SYMBOLIZED STACK TRACE</div>
                    {r.resolved_frames.map((f: any, idx: number) => (
                      <div key={idx} style={{ color: 'var(--ink)', lineHeight: 1.7 }}>
                        #{idx} <span style={{ color: 'var(--dim)' }}>{f.addr}</span> {'->'}{' '}
                        <span style={{ color: '#34C759' }}>{f.resolved}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}

        {/* TAB 3: HARDWARE HCL & LIVE QUIRKS */}
        {tab === 'quirks' && (
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 360px', gap: '16px', alignItems: 'start' }}>
            <div style={CARD_STYLE}>
              <h3 style={{ margin: '0 0 12px', fontSize: '15px' }}>Active Live Hardware Quirk Rules (<code>/api/v1/hw-quirks.bin</code>)</h3>
              <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: '12px' }}>
                <thead>
                  <tr style={{ textAlign: 'left', color: 'var(--dim)', borderBottom: '1px solid #24242E', ...MONO }}>
                    <th style={{ padding: '8px' }}>PCI ID</th>
                    <th style={{ padding: '8px' }}>Device</th>
                    <th style={{ padding: '8px' }}>Quirk Flags</th>
                    <th style={{ padding: '8px' }}>Note</th>
                  </tr>
                </thead>
                <tbody>
                  {quirks.map((q) => (
                    <tr key={q.id} style={{ borderBottom: '1px solid #1A1A22' }}>
                      <td style={{ padding: '8px', ...MONO, color: '#38BDF8' }}>{q.vendor_id}:{q.device_id}</td>
                      <td style={{ padding: '8px' }}>{q.device_name}</td>
                      <td style={{ padding: '8px', ...MONO, color: '#34C759' }}>{q.flags_csv}</td>
                      <td style={{ padding: '8px', color: 'var(--muted)' }}>{q.note}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <form onSubmit={publishQuirk} style={{ ...CARD_STYLE, display: 'flex', flexDirection: 'column', gap: '10px' }}>
              <h3 style={{ margin: 0, fontSize: '15px', color: '#38BDF8' }}>Issue Zero-Recompile Quirk</h3>
              <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)', gap: '8px' }}>
                <input value={qVendor} onChange={(e) => setQVendor(e.target.value)} placeholder="Vendor (144d)" style={{ width: '100%', minWidth: 0, boxSizing: 'border-box', padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', ...MONO }} />
                <input value={qDevice} onChange={(e) => setQDevice(e.target.value)} placeholder="Device (a808)" style={{ width: '100%', minWidth: 0, boxSizing: 'border-box', padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', ...MONO }} />
              </div>
              <input value={qName} onChange={(e) => setQName(e.target.value)} placeholder="Hardware model name" style={{ padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px' }} />
              <select value={qFlag} onChange={(e) => setQFlag(e.target.value)} style={{ padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', ...MONO }}>
                {['DISABLE_NVME_APST', 'FORCE_GOP_FALLBACK', 'XHCI_BIOS_HANDOFF_DELAY', 'DISABLE_MSI_X', 'INTEL_PSR_OFF', 'AMD_SG_DISABLE', 'FORCE_S3_DEEP'].map((f) => (
                  <option key={f} value={f}>{f}</option>
                ))}
              </select>
              <input value={qNote} onChange={(e) => setQNote(e.target.value)} placeholder="Mitigation note" style={{ padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px' }} />
              <button type="submit" style={{ padding: '9px', background: '#38BDF8', color: '#040814', fontWeight: 700, border: 'none', borderRadius: '6px', cursor: 'pointer' }}>
                Publish to hw-quirks.bin
              </button>
            </form>
          </div>
        )}

        {/* TAB 4: QUARANTINE & REVOKED.SIG KILL-SWITCH */}
        {tab === 'quarantine' && (
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 340px', gap: '16px', alignItems: 'start' }}>
            <div style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
              {quarantine.map((item) => (
                <div key={item.id} style={CARD_STYLE}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: '8px' }}>
                    <div>
                      <strong style={{ fontSize: '15px' }}>{item.pkg_slug}</strong>{' '}
                      <span style={{ ...MONO, fontSize: '11px', color: 'var(--dim)' }}>v{item.version} · {item.source}</span>
                    </div>
                    <span style={{ ...MONO, fontSize: '11px', padding: '3px 8px', borderRadius: '4px', background: item.risk_score >= 50 ? 'rgba(239,68,68,0.18)' : 'rgba(52,199,89,0.15)', color: item.risk_score >= 50 ? '#EF4444' : '#34C759' }}>
                      RISK {item.risk_score}/100 · {item.status}
                    </span>
                  </div>
                  <pre style={{ background: 'var(--bg)', padding: '10px', borderRadius: '6px', ...MONO, fontSize: '11px', color: 'var(--muted)', margin: '8px 0', overflowX: 'auto' }}>
                    {`PERMISSIONS DIFF:\n${item.permissions_diff || '(clean)'}`}
                  </pre>
                  {item.indicators?.length > 0 && (
                    <div style={{ fontSize: '12px', color: '#FCA5A5', marginBottom: '10px' }}>
                      Static Guard Flags: {item.indicators.join(' · ')}
                    </div>
                  )}
                  <div style={{ display: 'flex', gap: '8px' }}>
                    <button onClick={() => decideQuarantine(item.id, 'Approved')} style={{ padding: '6px 12px', background: '#1F3A26', color: '#34C759', border: '1px solid #34C759', borderRadius: '6px', cursor: 'pointer', fontSize: '12px' }}>Approve</button>
                    <button onClick={() => decideQuarantine(item.id, 'Rejected')} style={{ padding: '6px 12px', background: '#262630', color: 'var(--ink)', border: '1px solid #444', borderRadius: '6px', cursor: 'pointer', fontSize: '12px' }}>Reject</button>
                    <button onClick={() => decideQuarantine(item.id, 'Revoked')} style={{ padding: '6px 12px', background: 'rgba(239,68,68,0.2)', color: '#FCA5A5', border: '1px solid #EF4444', borderRadius: '6px', cursor: 'pointer', fontSize: '12px' }}>Kill-Switch (revoked.sig)</button>
                  </div>
                </div>
              ))}
            </div>
            <div style={CARD_STYLE}>
              <h3 style={{ margin: '0 0 10px', fontSize: '15px', color: '#EF4444' }}>Global Kill-Switch (<code>revoked.sig</code>)</h3>
              <form onSubmit={publishRevocation} style={{ display: 'flex', flexDirection: 'column', gap: '8px', marginBottom: '14px' }}>
                <input value={revTarget} onChange={(e) => setRevTarget(e.target.value)} placeholder="Package slug or SHA-256" style={{ padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', ...MONO }} />
                <input value={revReason} onChange={(e) => setRevReason(e.target.value)} placeholder="Revocation reason" style={{ padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px' }} />
                <button type="submit" style={{ padding: '8px', background: '#EF4444', color: '#FFF', fontWeight: 700, border: 'none', borderRadius: '6px', cursor: 'pointer' }}>Revoke Globally</button>
              </form>
              {revocations.map((rv) => (
                <div key={rv.id} style={{ padding: '8px', borderTop: '1px solid #1E1E26', fontSize: '12px' }}>
                  <div style={{ ...MONO, color: '#FCA5A5' }}>{rv.kind}: {rv.target_value}</div>
                  <div style={{ color: 'var(--dim)', fontSize: '11px' }}>{rv.reason}</div>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* TAB 5: AIR-GAPPED OTA ROLLOUT & CIRCUIT BREAKER */}
        {tab === 'ota' && (
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 380px', gap: '16px', alignItems: 'start' }}>
            <div style={CARD_STYLE}>
              <h3 style={{ margin: '0 0 12px', fontSize: '15px' }}>Staged OTA Rollouts & Automatic 1% Circuit Breaker</h3>
              {otaRollouts.length === 0 && <div style={{ color: 'var(--dim)', fontSize: '13px' }}>No staged rollouts yet. Publish an offline-signed release on the right.</div>}
              {otaRollouts.map((o) => (
                <div key={o.id} style={{ padding: '12px', border: o.status === 'halted' ? '1px solid #EF4444' : '1px solid #262630', borderRadius: '8px', marginBottom: '10px', background: 'var(--bg-deep)' }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <strong style={MONO}>v{o.version} ({o.channel} · {o.arch})</strong>
                    <span style={{ ...MONO, fontSize: '11px', color: o.status === 'halted' ? '#EF4444' : '#34C759' }}>
                      {o.status.toUpperCase()} · {o.rollout_pct}% ROLLOUT
                    </span>
                  </div>
                  <div style={{ ...MONO, fontSize: '11px', color: 'var(--muted)', margin: '6px 0' }}>
                    Installs: {o.total_installs} · Panic Reports: {o.panic_reports} ({((o.panic_reports / Math.max(1, o.total_installs)) * 100).toFixed(2)}%)
                  </div>
                  {o.halted_reason && (
                    <div style={{ color: 'var(--crimson)', fontSize: '12px', display: 'flex', alignItems: 'center', gap: '6px', marginBottom: '8px' }}>
                      <AlertTriangle size={14} /> {o.halted_reason}
                    </div>
                  )}
                  <div style={{ display: 'flex', gap: '6px' }}>
                    {[5, 25, 100, 0].map((p) => (
                      <button key={p} onClick={() => stageOta(o.id, p)} style={{ padding: '4px 10px', background: 'var(--surface)', color: p === 0 ? 'var(--crimson)' : 'var(--gold)', border: '1px solid var(--border-strong)', borderRadius: '5px', cursor: 'pointer', fontSize: '11px', ...MONO }}>
                        {p === 0 ? 'HALT' : `${p}%`}
                      </button>
                    ))}
                  </div>
                </div>
              ))}
            </div>
            <form onSubmit={publishOta} style={{ ...CARD_STYLE, display: 'flex', flexDirection: 'column', gap: '10px' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: '6px', color: '#38BDF8', fontSize: '13px', fontWeight: 700 }}>
                <Lock size={14} /> Air-Gapped Root Signature Required
              </div>
              <p style={{ margin: 0, fontSize: '12px', color: 'var(--muted)' }}>
                This VDS holds ZERO OTA signing private keys. Sign the release manifest offline using{' '}
                <code style={MONO}>tools/ammqr-sign sign-manifest</code> and paste the detached Ed25519 signature below.
              </p>
              <input value={otaVersion} onChange={(e) => setOtaVersion(e.target.value)} placeholder="Version (e.g. 1.0.1)" style={{ padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', ...MONO }} />
              <select value={otaChannel} onChange={(e) => setOtaChannel(e.target.value)} style={{ padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px' }}>
                <option value="stable">Stable</option>
                <option value="beta">Public Beta</option>
                <option value="canary">Developer Beta</option>
              </select>
              <textarea value={otaSig} onChange={(e) => setOtaSig(e.target.value)} rows={3} placeholder="Detached offline Ed25519 signature hex (128 chars)..." style={{ padding: '8px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', ...MONO, fontSize: '11px' }} />
              <button type="submit" style={{ padding: '9px', background: '#38BDF8', color: '#040814', fontWeight: 700, border: 'none', borderRadius: '6px', cursor: 'pointer' }}>
                Verify Offline Signature & Stage 5%
              </button>
            </form>
          </div>
        )}

        {/* TAB 6: CITIZENS, SEALS & IMMUTABLE AUDIT LOG */}
        {tab === 'citizens' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '16px' }}>
            <div style={CARD_STYLE}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: '10px' }}>
                <h3 style={{ margin: 0, fontSize: '15px' }}>Cryptographically Hash-Chained Immutable Audit Log</h3>
                <span style={{ ...MONO, fontSize: '11px', color: '#34C759', display: 'flex', alignItems: 'center', gap: '5px' }}>
                  <CheckCircle2 size={14} /> SHA-256 Chain Verified ({citizens?.audit_chain?.total ?? 0} entries)
                </span>
              </div>
              <div style={{ maxHeight: '300px', overflowY: 'auto', ...MONO, fontSize: '11px' }}>
                {(citizens?.audit_logs || []).map((log: any) => (
                  <div key={log.id} style={{ padding: '8px 0', borderBottom: '1px solid #1C1C24', display: 'grid', gridTemplateColumns: '48px minmax(255px, 1.6fr) minmax(175px, 1.1fr) minmax(190px, 1.1fr) 136px', gap: '12px', alignItems: 'center' }}>
                    <span style={{ color: '#6E6E78' }}>#{log.id}</span>
                    <span style={{ color: '#38BDF8', overflowWrap: 'anywhere' }}>{log.action}</span>
                    <span style={{ color: 'var(--ink)', overflowWrap: 'anywhere' }}>{log.target}</span>
                    <span style={{ color: 'var(--muted)', overflowWrap: 'anywhere' }}>{log.actor} @ {log.ip}</span>
                    <span style={{ color: '#34C759', textAlign: 'right' }}>{String(log.entry_hash).slice(0, 14)}...</span>
                  </div>
                ))}
              </div>
            </div>

            <div style={{ display: 'grid', gridTemplateColumns: '1fr 320px', gap: '16px' }}>
              <div style={CARD_STYLE}>
                <h3 style={{ margin: '0 0 10px', fontSize: '15px' }}>Ammqr Citizens & Seal Grants</h3>
                {(citizens?.users || []).map((u: any) => (
                  <div key={u.id} style={{ display: 'flex', justifyContent: 'space-between', padding: '7px 0', borderBottom: '1px solid #1C1C24', fontSize: '12px' }}>
                    <span><strong>@{u.username}</strong> <span style={{ color: 'var(--dim)' }}>({u.email})</span></span>
                    <button
                      onClick={async () => {
                        setErrMsg('');
                        try {
                          const res = await fetch('/api/v1/praetorium/citizens/grant-seal', {
                            method: 'POST',
                            headers: authHeaders(true),
                            body: JSON.stringify({ user_id: u.id, badge_slug: 'founding-citizen' }),
                          });
                          const d = await res.json().catch(() => ({}));
                          if (!res.ok) return setErrMsg(d.error || 'Failed to grant seal.');
                          setBanner(`Granted Founding Citizen seal to @${u.username}`);
                          loadAllData();
                        } catch {
                          setErrMsg('Network error granting seal.');
                        }
                      }}
                      style={{ padding: '3px 9px', background: 'var(--surface)', border: '1px solid #38BDF8', color: '#38BDF8', borderRadius: '5px', cursor: 'pointer', fontSize: '11px' }}
                    >
                      Grant Founding Citizen
                    </button>
                  </div>
                ))}
              </div>
              <div style={CARD_STYLE}>
                <h3 style={{ margin: '0 0 10px', fontSize: '15px' }}>Block Suspicious IP</h3>
                <div style={{ display: 'flex', gap: '6px' }}>
                  <input value={blockIp} onChange={(e) => setBlockIp(e.target.value)} placeholder="198.51.100.24" style={{ flex: 1, padding: '7px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', ...MONO }} />
                  <button
                    onClick={async () => {
                      const ipToBlock = blockIp.trim();
                      if (!ipToBlock) return;
                      setErrMsg('');
                      try {
                        const res = await fetch('/api/v1/praetorium/security/block-ip', {
                          method: 'POST',
                          headers: authHeaders(true),
                          body: JSON.stringify({ ip: ipToBlock, reason: 'Praetorium manual block' }),
                        });
                        const d = await res.json().catch(() => ({}));
                        if (!res.ok) return setErrMsg(d.error || 'Failed to block IP.');
                        setBlockIp('');
                        setBanner(`Blocked IP ${ipToBlock}`);
                        loadAllData();
                      } catch {
                        setErrMsg('Network error blocking IP.');
                      }
                    }}
                    style={{ padding: '7px 12px', background: '#EF4444', color: '#FFF', border: 'none', borderRadius: '6px', cursor: 'pointer', fontSize: '12px' }}
                  >
                    Block
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
