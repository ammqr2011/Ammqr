import React, { useEffect, useMemo, useState } from 'react';
import { ExternalLink, Keyboard, Search, X } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

interface PaletteItem {
  id: string;
  label: string;
  hint: string;
  path?: string;
  href?: string;
}

const ITEMS: PaletteItem[] = [
  { id: 'home', label: 'Home', hint: 'Ammqr OS 1.0 overview & verified captures', path: '/' },
  { id: 'try', label: 'Try Live OS (WebAssembly)', hint: '1280×720 HD desktop directly in browser', path: '/try' },
  { id: 'download', label: 'Download UEFI ISOs & SHA-256 Verifier', hint: 'x86_64 & ARM64 + WebCrypto local verifier', path: '/download' },
  { id: 'releases', label: 'v1.0 Release Notes & Changelog', hint: 'Phases 1–72 verified highlights', path: '/releases' },
  { id: 'store', label: 'Signed App Store (.aqp v2 & Orb Alchemy)', hint: 'Ed25519 packages & 16 dev toolchains', path: '/store' },
  { id: 'docs', label: 'Documentation (Books I–V)', hint: 'UEFI, ABI v1, Syscalls, aqc, Prism3D & SDK', path: '/docs' },
  { id: 'benchmarks', label: 'Benchmarks & 72/72 Hardware Proofs', hint: 'Filter & export JSON / Markdown', path: '/benchmarks' },
  { id: 'gaming', label: 'Gaming & WineBridge v2', hint: 'PE32+, DXVK/VKD3D & Oracle AI profiles', path: '/gaming' },
  { id: 'hcl', label: 'Hardware Compatibility List (HCL)', hint: 'QEMU, Proxmox, UTM, VirtualBox & bare metal', path: '/hcl' },
  { id: 'telemetry', label: 'Open Telemetry Commons', hint: '100% opt-in zero-PII metrics', path: '/telemetry' },
  { id: 'report', label: 'Report Issue & Offline QR Panic Decoder', hint: 'Zero-PII sysdiag & GOP QR decoder', path: '/report' },
  { id: 'legal', label: 'Open-Source Licenses (GPL-3.0)', hint: 'SPDX attributions & trademark compliance', path: '/legal' },
  { id: 'github', label: 'GitHub Repository (ammqr2011/Ammqr)', hint: 'Source code, CI & Git LFS', href: 'https://github.com/ammqr2011/Ammqr' },
];

export const CommandPalette: React.FC = () => {
  const { navigate } = useI18n();
  const [open, setOpen] = useState(false);
  const [helpOpen, setHelpOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [activeIdx, setActiveIdx] = useState(0);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return ITEMS;
    return ITEMS.filter(
      (it) => it.label.toLowerCase().includes(q) || it.hint.toLowerCase().includes(q),
    );
  }, [query]);

  useEffect(() => {
    setActiveIdx(0);
  }, [query, open]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      const target = e.target as HTMLElement | null;
      const isEditable =
        Boolean(target) &&
        (target!.tagName === 'INPUT' ||
          target!.tagName === 'TEXTAREA' ||
          target!.isContentEditable);

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setHelpOpen(false);
        setOpen((v) => !v);
      } else if (!isEditable && e.key === '?' && !e.metaKey && !e.ctrlKey && !e.altKey) {
        e.preventDefault();
        setOpen(false);
        setHelpOpen((v) => !v);
      } else if (e.key === 'Escape') {
        setOpen(false);
        setHelpOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const launch = (item: PaletteItem) => {
    setOpen(false);
    setQuery('');
    if (item.href) {
      window.open(item.href, '_blank', 'noopener,noreferrer');
    } else if (item.path) {
      navigate(item.path);
    }
  };

  if (!open && !helpOpen) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={open ? 'Quick navigation command palette' : 'Keyboard shortcuts'}
      onClick={() => {
        setOpen(false);
        setHelpOpen(false);
      }}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 1200,
        background: 'rgba(2, 6, 23, 0.72)',
        backdropFilter: 'blur(8px)',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
        padding: '10vh 16px 24px',
      }}
    >
      {open ? (
        <div
          className="card"
          onClick={(e) => e.stopPropagation()}
          style={{ width: '100%', maxWidth: 560, padding: 18, boxShadow: '0 24px 60px rgba(0,0,0,0.45)' }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBlockEnd: 12 }}>
            <Search size={16} style={{ color: 'var(--gold)' }} />
            <input
              autoFocus
              type="search"
              className="input"
              placeholder="Jump to page, docs, download, benchmarks…"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'ArrowDown') {
                  e.preventDefault();
                  setActiveIdx((i) => Math.min(i + 1, Math.max(0, filtered.length - 1)));
                } else if (e.key === 'ArrowUp') {
                  e.preventDefault();
                  setActiveIdx((i) => Math.max(i - 1, 0));
                } else if (e.key === 'Enter' && filtered[activeIdx]) {
                  e.preventDefault();
                  launch(filtered[activeIdx]);
                }
              }}
            />
            <button type="button" className="btn btn-ghost" aria-label="Close" onClick={() => setOpen(false)}>
              <X size={14} />
            </button>
          </div>
          <div style={{ maxHeight: 360, overflowY: 'auto', display: 'grid', gap: 6 }}>
            {filtered.length === 0 ? (
              <div style={{ padding: 14, color: 'var(--muted)', fontSize: '0.86rem' }}>
                No matching destinations.
              </div>
            ) : (
              filtered.map((item, idx) => (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => launch(item)}
                  onMouseEnter={() => setActiveIdx(idx)}
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 12,
                    width: '100%',
                    textAlign: 'left',
                    padding: '10px 12px',
                    borderRadius: 10,
                    border: idx === activeIdx ? '1px solid var(--gold-border)' : '1px solid transparent',
                    background: idx === activeIdx ? 'rgba(56, 189, 248, 0.08)' : 'transparent',
                    color: 'var(--ink)',
                    cursor: 'pointer',
                  }}
                >
                  <div>
                    <div style={{ fontWeight: 600, fontSize: '0.9rem' }}>{item.label}</div>
                    <div style={{ fontSize: '0.76rem', color: 'var(--muted)' }}>{item.hint}</div>
                  </div>
                  {item.href ? (
                    <ExternalLink size={13} style={{ color: 'var(--gold)' }} />
                  ) : (
                    <span className="mono" style={{ fontSize: '0.72rem', color: 'var(--dim)' }}>
                      {item.path}
                    </span>
                  )}
                </button>
              ))
            )}
          </div>
        </div>
      ) : (
        <div
          className="card"
          onClick={(e) => e.stopPropagation()}
          style={{ width: '100%', maxWidth: 460, padding: 22 }}
        >
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBlockEnd: 14 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Keyboard size={16} style={{ color: 'var(--gold)' }} />
              <strong className="display">Keyboard Shortcuts</strong>
            </div>
            <button type="button" className="btn btn-ghost" aria-label="Close" onClick={() => setHelpOpen(false)}>
              <X size={14} />
            </button>
          </div>
          <div style={{ display: 'grid', gap: 10, fontSize: '0.86rem' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ color: 'var(--muted)' }}>Open Quick Navigation / Search</span>
              <kbd className="mono">Ctrl / ⌘ + K</kbd>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ color: 'var(--muted)' }}>Toggle Shortcuts Help</span>
              <kbd className="mono">?</kbd>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ color: 'var(--muted)' }}>Close Overlay / Modal</span>
              <kbd className="mono">Esc</kbd>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
