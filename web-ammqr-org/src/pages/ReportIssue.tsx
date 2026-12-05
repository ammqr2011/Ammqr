import React, { useEffect, useState } from 'react';
import { CheckCircle2, QrCode, Shield, Terminal } from 'lucide-react';

export const ReportIssuePage: React.FC = () => {
  const [category, setCategory] = useState('Hardware / NVMe');
  const [smbios, setSmbios] = useState('');
  const [pci, setPci] = useState('');
  const [note, setNote] = useState('');
  const [result, setResult] = useState<any>(null);
  const [submitErr, setSubmitErr] = useState('');
  const [qrDecoded, setQrDecoded] = useState<any>(null);

  useEffect(() => {
    const hash = typeof window !== 'undefined' ? window.location.hash : '';
    if (hash && hash.length > 6) {
      fetch('/api/v1/reports/qr-decode', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ fragment: hash }),
      })
        .then((r) => r.json())
        .then((d) => {
          if (d.ok) setQrDecoded(d);
        })
        .catch(() => {});
    }
  }, []);

  const submitManual = async (e: React.FormEvent) => {
    e.preventDefault();
    setSubmitErr('');
    setResult(null);
    try {
      const res = await fetch('/api/v1/reports/submit', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          source: 'web-feedback',
          category,
          os_version: '1.0.0',
          arch: 'x86_64',
          smbios_model: smbios.trim() || 'Unspecified Hardware',
          pci_devices: pci.split(',').map((s) => s.trim()).filter(Boolean),
          backtrace: [],
          note,
          deduplicate: false,
        }),
      });
      const d = await res.json().catch(() => ({}));
      if (res.ok && d.ok) {
        setResult(d);
        setNote('');
      } else {
        setSubmitErr(d.error || `Failed to submit report (HTTP ${res.status}).`);
      }
    } catch {
      setSubmitErr('Network error submitting diagnostic report.');
    }
  };

  return (
    <div style={{ minHeight: '80vh', background: 'var(--bg)', color: 'var(--ink)', padding: '48px 20px' }}>
      <div style={{ maxWidth: '680px', margin: '0 auto', background: 'var(--surface)', border: '1px solid rgba(56,189,248,0.25)', borderRadius: '12px', padding: '24px' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', color: '#38BDF8', fontFamily: "'IBM Plex Mono', monospace", fontSize: '11px', letterSpacing: '0.12em' }}>
          <QrCode size={15} /> AMMQR OS · ZERO-PII DIAGNOSTIC & OFFLINE QR PANIC RECEIVER
        </div>
        <h1 style={{ fontSize: '24px', margin: '8px 0 8px' }}>Report Hardware Issue or Crash</h1>
        <p style={{ color: 'var(--muted)', fontSize: '13px', lineHeight: 1.6 }}>
          All filenames, usernames, IP addresses, emails, and tokens are automatically stripped before storage. Stack addresses are symbolized via DWARF into Praetorium triage.
        </p>

        {qrDecoded && (
          <div style={{ background: 'rgba(52,199,89,0.1)', border: '1px solid #34C759', borderRadius: '8px', padding: '14px', marginBottom: '18px' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', color: '#34C759', fontWeight: 700, fontSize: '13px' }}>
              <CheckCircle2 size={16} /> Offline QR Panic Decoded & Filed — {qrDecoded.tracking_id}
            </div>
            <div style={{ fontFamily: "'IBM Plex Mono', monospace", fontSize: '11px', color: 'var(--ink)', marginTop: '8px' }}>
              {(qrDecoded.resolved_frames || []).map((f: any, i: number) => (
                <div key={i}>#{i} {f.addr} {'->'} {f.resolved}</div>
              ))}
            </div>
          </div>
        )}

        {submitErr && (
          <div style={{ background: 'rgba(239,68,68,0.12)', border: '1px solid #EF4444', borderRadius: '8px', padding: '12px 14px', marginBottom: '18px', color: 'var(--crimson)', fontSize: '13px' }}>
            {submitErr}
          </div>
        )}

        {result && (
          <div style={{ background: 'rgba(56,189,248,0.12)', border: '1px solid #38BDF8', borderRadius: '8px', padding: '14px', marginBottom: '18px' }}>
            <div style={{ fontWeight: 700, color: '#38BDF8', fontSize: '13px' }}>
              Report Filed Successfully · Tracking ID: {result.tracking_id}
            </div>
            <div style={{ fontFamily: "'IBM Plex Mono', monospace", fontSize: '11px', color: 'var(--muted)', marginTop: '6px' }}>
              PII Scrubbed: YES · Crash Signature: {result.crash_signature}
            </div>
          </div>
        )}

        <form onSubmit={submitManual} style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
          <select value={category} onChange={(e) => setCategory(e.target.value)} style={{ padding: '9px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px' }}>
            {['Hardware / NVMe', 'Display / GPU', 'Wi-Fi / Network', 'App Compatibility (.exe / Linux)', 'Security'].map((c) => (
              <option key={c} value={c}>{c}</option>
            ))}
          </select>
          <input value={smbios} onChange={(e) => setSmbios(e.target.value)} placeholder="Laptop / Motherboard SMBIOS model" style={{ padding: '9px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px' }} />
          <input value={pci} onChange={(e) => setPci(e.target.value)} placeholder="PCI Vendor:Device IDs (e.g. 144d:a808)" style={{ padding: '9px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px', fontFamily: "'IBM Plex Mono', monospace" }} />
          <textarea value={note} onChange={(e) => setNote(e.target.value)} rows={4} placeholder="Describe the issue (you can also run `sysdiag --submit` in Ammqr Terminal)..." style={{ padding: '9px', background: 'var(--bg)', border: '1px solid var(--border-strong)', color: 'var(--ink)', borderRadius: '6px' }} />
          <button type="submit" style={{ padding: '10px 16px', background: '#38BDF8', color: '#040814', fontWeight: 700, border: 'none', borderRadius: '8px', cursor: 'pointer', display: 'flex', alignItems: 'center', justifyContent: 'center', gap: '8px' }}>
            <Shield size={15} /> Scrub PII & Submit to Praetorium
          </button>
        </form>

        <div style={{ marginTop: '16px', fontSize: '12px', color: 'var(--dim)', display: 'flex', flexDirection: 'column', gap: '8px' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
            <Terminal size={13} /> Tip: Inside Ammqr OS Terminal, run <code>sysdiag --submit</code> to attach hardware diagnostics automatically.
          </div>
          <div>
            Prefer public issue tracking?{' '}
            <a
              href="https://github.com/ammqr2011/Ammqr/issues"
              target="_blank"
              rel="noopener noreferrer"
              style={{ color: '#38BDF8', textDecoration: 'underline' }}
            >
              Open an issue on GitHub (ammqr2011/Ammqr) ↗
            </a>
          </div>
        </div>
      </div>
    </div>
  );
};
