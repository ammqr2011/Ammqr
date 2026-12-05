import React, { useCallback, useEffect, useState } from 'react';
import {
  ArrowLeft,
  Check,
  Code2,
  Copy,
  Download,
  ExternalLink,
  Package,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Terminal,
  Upload,
} from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

interface Pkg {
  id: number;
  name: string;
  display_name: string;
  version: string;
  arch: string;
  category: string;
  description: string;
  long_description: string;
  author: string;
  size: number;
  sha256: string;
  filename: string;
  downloads: number;
  verified: number;
  ed25519_verified: number;
  download_url: string;
  origin_manager?: string;
  origin_format?: string;
  origin_url?: string;
  runtime_bridge?: string;
  auto_converted?: number;
}

interface Toolchain {
  slug: string;
  display_name: string;
  version: string;
  binaries: string;
  manager: string;
  category: string;
  upstream_url: string;
  description: string;
  pkg_name: string;
  install_cmd: string;
  download_url: string;
}

interface ConvertResult {
  ok?: boolean;
  error?: string;
  aegis_blocked?: boolean;
  already_in_store?: boolean;
  added_to_store?: boolean;
  message?: string;
  install_cmd?: string;
  package?: Pkg;
}

interface AlchemyEntry {
  id: number;
  slug: string;
  manager: string;
  arch: string;
  version: string;
  spdx_license: string;
  upstream_url: string;
  upstream_sha256: string;
  aqp_filename: string;
  aqp_size: number;
  aqp_sha256: string;
  ed25519_sig: string;
  shared_layers: string;
  desktop_name: string;
  download_url: string;
  install_cmd: string;
  seal: string;
}

interface AlchemyNotaryResp {
  ok?: boolean;
  cached?: boolean;
  cacheable?: boolean;
  mode?: string;
  spdx_license?: string;
  reason?: string;
  error?: string;
  entry?: AlchemyEntry;
}

function iconForPackage(name: string, category = ''): string {
  const s = `${name} ${category}`.toLowerCase();
  if (s.includes('btop') || s.includes('htop') || s.includes('top') || s.includes('monitor') || s.includes('bench')) return '/icons/monitor.png';
  if (s.includes('curl') || s.includes('wget') || s.includes('http') || s.includes('api')) return '/icons/apibench.png';
  if (s.includes('git') || s.includes('gh ') || s.includes('lazygit')) return '/icons/git.png';
  if (s.includes('nvim') || s.includes('neovim') || s.includes('vim') || s.includes('helix') || s.includes('code') || s.includes('rust') || s.includes('gcc') || s.includes('clang') || s.includes('python') || s.includes('node') || s.includes('zig') || s.includes('go') || s.includes('java') || s.includes('dev')) return '/icons/forge.png';
  if (s.includes('rg') || s.includes('ripgrep') || s.includes('fd') || s.includes('jq') || s.includes('fzf') || s.includes('bat') || s.includes('tree') || s.includes('hex') || s.includes('elf')) return '/icons/hexlab.png';
  if (s.includes('sql') || s.includes('postgres') || s.includes('redis') || s.includes('db')) return '/icons/sqlvault.png';
  if (s.includes('ssh') || s.includes('gpg') || s.includes('pass') || s.includes('ssl') || s.includes('tls') || s.includes('key') || s.includes('crypt')) return '/icons/keyring.png';
  if (s.includes('nmap') || s.includes('tcp') || s.includes('net') || s.includes('wire') || s.includes('dns')) return '/icons/packets.png';
  if (s.includes('aegis') || s.includes('sec') || s.includes('fire') || s.includes('audit')) return '/icons/aegis.png';
  if (s.includes('browser') || s.includes('firefox') || s.includes('chrom') || s.includes('web')) return '/icons/browser.png';
  if (s.includes('ffmpeg') || s.includes('mpv') || s.includes('audio') || s.includes('music') || s.includes('vlc')) return '/icons/audio.png';
  if (s.includes('image') || s.includes('gimp') || s.includes('blender') || s.includes('wayland') || s.includes('media') || s.includes('prism')) return '/icons/gallery.png';
  if (s.includes('paint') || s.includes('draw') || s.includes('canvas') || s.includes('inkscape')) return '/icons/canvas.png';
  if (s.includes('disk') || s.includes('aqfs') || s.includes('snap') || s.includes('time') || s.includes('part')) return '/icons/disks.png';
  if (s.includes('tar') || s.includes('zst') || s.includes('zip') || s.includes('7z') || s.includes('amwin') || s.includes('wine') || s.includes('game')) return '/icons/archives.png';
  if (s.includes('note') || s.includes('mark') || s.includes('doc')) return '/icons/notes.png';
  if (s.includes('calc') || s.includes('math')) return '/icons/calc.png';
  if (s.includes('shell') || s.includes('bash') || s.includes('zsh') || s.includes('tmux') || s.includes('term')) return '/icons/shellx.png';
  if (s.includes('vault') || s.includes('file') || s.includes('fm')) return '/icons/vault.png';
  return '/icons/orb.png';
}

export const StorePage: React.FC<{ detailSlug?: string }> = ({ detailSlug }) => {
  const { navigate, pathFor, t } = useI18n();
  const [packages, setPackages] = useState<Pkg[]>([]);
  const [toolchains, setToolchains] = useState<Toolchain[]>([]);
  const [detail, setDetail] = useState<Pkg | null>(null);
  const [q, setQ] = useState('');
  const [cat, setCat] = useState('All');
  const [arch, setArch] = useState('All');
  const [copied, setCopied] = useState<string | null>(null);

  const [convCmd, setConvCmd] = useState('dnf install ripgrep');
  const [convFile, setConvFile] = useState<File | null>(null);
  const [convBusy, setConvBusy] = useState(false);
  const [convRes, setConvRes] = useState<ConvertResult | null>(null);

  const [alchemyPkgs, setAlchemyPkgs] = useState<AlchemyEntry[]>([]);
  const [alchMgr, setAlchMgr] = useState<'apt' | 'dnf'>('apt');
  const [alchArch, setAlchArch] = useState<'x86_64' | 'arm64'>('x86_64');
  const [alchQuery, setAlchQuery] = useState('btop');
  const [alchBusy, setAlchBusy] = useState(false);
  const [alchRes, setAlchRes] = useState<AlchemyNotaryResp | null>(null);

  const loadAlchemy = useCallback(() => {
    fetch('/api/v1/alchemy/catalog')
      .then((r) => r.json())
      .then((d) => setAlchemyPkgs(d.packages || []))
      .catch(() => {});
  }, []);

  const loadPackages = useCallback((signal?: AbortSignal) => {
    const params = new URLSearchParams();
    if (q) params.set('q', q);
    if (cat !== 'All') params.set('category', cat);
    if (arch !== 'All') params.set('arch', arch);
    fetch(`/api/v1/packages?${params.toString()}`, { signal })
      .then((r) => (r.ok ? r.json() : { packages: [] }))
      .then((d) => {
        if (!signal?.aborted) setPackages(d.packages || []);
      })
      .catch(() => {});
  }, [q, cat, arch]);

  useEffect(() => {
    const controller = new AbortController();
    if (detailSlug) {
      setDetail(null);
      fetch(`/api/v1/packages/${encodeURIComponent(detailSlug)}`, { signal: controller.signal })
        .then((r) => (r.ok ? r.json() : null))
        .then((d) => {
          if (!controller.signal.aborted) setDetail(d?.package || null);
        })
        .catch((err) => {
          if (err?.name !== 'AbortError') setDetail(null);
        });
      return () => controller.abort();
    }
    loadPackages(controller.signal);
    return () => controller.abort();
  }, [detailSlug, loadPackages]);

  useEffect(() => {
    if (!detailSlug) {
      fetch('/api/v1/toolchains')
        .then((r) => r.json())
        .then((d) => setToolchains(d.toolchains || []))
        .catch(() => {});
      loadAlchemy();
    }
  }, [detailSlug, loadAlchemy]);

  const runAlchemyNotary = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!alchQuery.trim()) return;
    setAlchBusy(true);
    setAlchRes(null);
    try {
      const resp = await fetch('/api/v1/alchemy/request', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ manager: alchMgr, package: alchQuery.trim(), arch: alchArch }),
      });
      const data: AlchemyNotaryResp = await resp.json();
      setAlchRes(data);
      if (data.ok && data.cached) {
        loadAlchemy();
        loadPackages();
      }
    } catch {
      setAlchRes({ error: 'Network error contacting Alchemy Notary Worker.' });
    } finally {
      setAlchBusy(false);
    }
  };

  const copyText = (key: string, text: string) => {
    navigator.clipboard?.writeText(text);
    setCopied(key);
    setTimeout(() => setCopied(null), 1600);
  };

  const runConvert = async (e: React.FormEvent) => {
    e.preventDefault();
    setConvBusy(true);
    setConvRes(null);
    try {
      let resp: Response;
      if (convFile) {
        const fd = new FormData();
        fd.append('file', convFile);
        if (convCmd.trim()) fd.append('command', convCmd.trim());
        resp = await fetch('/api/v1/converter/convert', { method: 'POST', body: fd });
      } else {
        resp = await fetch('/api/v1/converter/convert', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ command: convCmd.trim() }),
        });
      }
      const data: ConvertResult = await resp.json();
      setConvRes(data);
      if (data.ok) {
        setConvFile(null);
        loadPackages();
      }
    } catch {
      setConvRes({ error: 'Network error contacting Universal Converter.' });
    } finally {
      setConvBusy(false);
    }
  };

  if (detailSlug) {
    return (
      <div className="container page-pad">
        <button
          type="button"
          className="btn btn-ghost"
          style={{ marginBlockEnd: 22 }}
          onClick={() => navigate('/store')}
        >
          <ArrowLeft size={14} /> Back to Store
        </button>

        {detail ? (
          <div className="card">
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, justifyContent: 'space-between', marginBlockEnd: 16 }}>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
                <span className="pill-badge amber">{detail.category}</span>
                {detail.auto_converted ? (
                  <span className="pill-badge">
                    <RefreshCw size={11} /> {(detail.origin_manager || 'upstream').toUpperCase()} → .AQP2
                  </span>
                ) : null}
                {detail.runtime_bridge && detail.runtime_bridge !== 'native' ? (
                  <span className="pill-badge">runtime: {detail.runtime_bridge}</span>
                ) : null}
              </div>
              <div style={{ display: 'flex', gap: 8 }}>
                <span className="pill-badge">{detail.arch}</span>
                {detail.ed25519_verified ? (
                  <span className="pill-badge emerald">
                    <ShieldCheck size={12} /> Ed25519 Sealed
                  </span>
                ) : null}
              </div>
            </div>

            <div style={{ display: 'flex', alignItems: 'center', gap: 16, marginBlockEnd: 12 }}>
              <img
                src={iconForPackage(detail.name, detail.category)}
                alt={detail.display_name || detail.name}
                width={56}
                height={56}
                style={{ borderRadius: 14, display: 'block', border: '1px solid rgba(56,189,248,0.32)', flexShrink: 0 }}
              />
              <h1 className="editorial-h2" style={{ margin: 0 }}>
                {detail.display_name || detail.name}
              </h1>
            </div>
            <p className="editorial-p" style={{ marginBlockEnd: 18 }}>
              {detail.long_description || detail.description}
            </p>

            {detail.origin_url ? (
              <div
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  alignItems: 'center',
                  gap: 8,
                  padding: '12px 14px',
                  background: 'var(--pedestal)',
                  border: '1px solid var(--gold-border)',
                  marginBlockEnd: 16,
                  fontSize: '0.84rem',
                }}
              >
                <span className="mono" style={{ color: 'var(--gold-dim)' }}>PROVENANCE:</span>
                <a
                  href={detail.origin_url}
                  target="_blank"
                  rel="noreferrer"
                  style={{ color: 'var(--gold)', display: 'inline-flex', alignItems: 'center', gap: 5 }}
                >
                  {detail.origin_url} <ExternalLink size={12} />
                </a>
              </div>
            ) : null}

            <pre className="code-box" style={{ marginBlockEnd: 20 }}>
              {`orb install ${detail.name}
# Version : ${detail.version} · Author: ${detail.author}
# Bridge  : .${detail.origin_format || 'aqp'} → .aqp v2 (${detail.runtime_bridge || 'native'})
# SHA-256 : ${detail.sha256}`}
            </pre>

            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 12 }}>
              <a href={detail.download_url} className="btn btn-primary">
                <Download size={14} /> Download ({detail.filename})
              </a>
              <button
                type="button"
                className="btn"
                onClick={() => copyText(detail.name, `orb install ${detail.name}`)}
              >
                {copied === detail.name ? <Check size={14} /> : <Copy size={14} />}
                {copied === detail.name ? 'Copied' : 'Copy Install Command'}
              </button>
            </div>
          </div>
        ) : (
          <div className="card">Package entry not found in registry.</div>
        )}
      </div>
    );
  }

  const categories = ['All', 'Developer', 'Gaming', 'System', 'Compatibility', 'Media'];
  const quickExamples = [
    'dnf install ripgrep',
    'apt install neovim',
    'pacman -S btop',
    'winget install notepad++',
    'brew install jq',
    'devup install python',
  ];

  return (
    <div className="container page-pad">
      <div
        style={{
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'space-between',
          alignItems: 'flex-end',
          gap: 18,
          marginBlockEnd: 32,
          paddingBlockEnd: 26,
          borderBlockEnd: '1px solid var(--border)',
        }}
      >
        <div>
          <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
            AMMQR STORE · ED25519 SIGNED PACKAGES
          </div>
          <h1 className="editorial-h2" style={{ margin: 0 }}>
            Signed software. <em>Transparent provenance.</em>
          </h1>
        </div>
        <a
          href={pathFor('/dashboard')}
          className="btn btn-primary"
          onClick={(e) => {
            e.preventDefault();
            navigate('/dashboard');
          }}
        >
          <Package size={14} /> Publish .aqp v2
        </a>
      </div>

      {/* Zero-Trust Orb Alchemy Cloud Cache (APT / DNF -> Signed .aqp v2) */}
      <div className="card" style={{ marginBlockEnd: 28, borderColor: 'var(--gold-border-strong)' }}>
        <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', gap: 10, marginBlockEnd: 12 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <ShieldCheck size={16} color="var(--gold)" />
            <h2 className="serif" style={{ margin: 0, fontSize: '1.52rem', fontWeight: 400 }}>
              Orb Alchemy · Zero-Trust APT &amp; DNF Cloud Accelerator
            </h2>
          </div>
          <span className="pill-badge amber">
            ALCHEMY VERIFIED · OPEN SOURCE · /sys/layers/gnu-cxx-base CoW
          </span>
        </div>
        <p style={{ margin: '0 0 16px', color: 'var(--muted)', fontSize: '0.92rem', maxWidth: '72ch' }}>
          Zero-Trust anti-poisoning notary: client binaries are never uploaded to the cloud cache.
          Request any open-source Debian (<code className="mono">APT</code>) or Fedora (<code className="mono">DNF</code>)
          package — our Notary fetches directly from official upstream mirrors, verifies{' '}
          <code className="mono">SHA-256</code> &amp; OSI <code className="mono">SPDX</code> license, deduplicates{' '}
          <code className="mono">glibc</code>/<code className="mono">libstdc++6</code> into read-only AQFS CoW layers
          (<code className="mono">0 B</code> boot RAM), and signs the resulting <code className="mono">.aqp v2</code>{' '}
          with Ed25519.
        </p>

        <form onSubmit={runAlchemyNotary} style={{ display: 'flex', flexWrap: 'wrap', gap: 10, alignItems: 'center', marginBlockEnd: 16 }}>
          <select
            className="input mono"
            style={{ width: 130 }}
            value={alchMgr}
            onChange={(e) => setAlchMgr(e.target.value as 'apt' | 'dnf')}
          >
            <option value="apt">APT (Debian)</option>
            <option value="dnf">DNF (Fedora)</option>
          </select>
          <select
            className="input mono"
            style={{ width: 112 }}
            value={alchArch}
            onChange={(e) => setAlchArch(e.target.value as 'x86_64' | 'arm64')}
          >
            <option value="x86_64">x86_64</option>
            <option value="arm64">arm64</option>
          </select>
          <input
            className="input mono"
            style={{ flex: '1 1 220px' }}
            value={alchQuery}
            onChange={(e) => setAlchQuery(e.target.value)}
            placeholder="btop, ripgrep, fd-find, jq, curl, git, htop, neovim, tmux..."
          />
          <button type="submit" className="btn btn-primary" disabled={alchBusy}>
            <RefreshCw size={13} /> {alchBusy ? 'Notarizing Upstream…' : '1-Click Convert & Cache'}
          </button>
        </form>

        {alchRes ? (
          <div
            style={{
              marginBlockEnd: 16,
              padding: 14,
              background: alchRes.error ? 'var(--crimson-soft)' : alchRes.cacheable === false ? 'rgba(56,189,248,0.08)' : 'var(--verdigris-soft)',
              border: `1px solid ${alchRes.error ? 'var(--crimson)' : alchRes.cacheable === false ? 'var(--gold-border-strong)' : 'var(--verdigris)'}`,
            }}
          >
            {alchRes.error ? (
              <span style={{ color: 'var(--crimson)' }}>{alchRes.error}</span>
            ) : alchRes.cacheable === false ? (
              <span className="mono" style={{ fontSize: '0.78rem', color: 'var(--gold)' }}>
                LOCAL-ONLY ({alchRes.spdx_license}): {alchRes.reason}
              </span>
            ) : alchRes.entry ? (
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 12, alignItems: 'center', justifyContent: 'space-between' }}>
                <div>
                  <div className="mono" style={{ fontSize: '0.74rem', color: 'var(--gold)' }}>
                    {alchRes.entry.seal} · SPDX {alchRes.entry.spdx_license} · {alchRes.entry.manager.toUpperCase()} ({alchRes.entry.arch})
                  </div>
                  <div style={{ marginBlockStart: 4 }}>
                    <strong>{alchRes.entry.slug}</strong> {alchRes.entry.version} · SHA-256{' '}
                    <code className="mono">{alchRes.entry.aqp_sha256.slice(0, 16)}…</code>
                  </div>
                </div>
                <a href={alchRes.entry.download_url} className="btn btn-primary" style={{ minHeight: 34, padding: '6px 14px' }}>
                  <Download size={13} /> {alchRes.entry.aqp_filename}
                </a>
              </div>
            ) : null}
          </div>
        ) : null}

        {alchemyPkgs.length > 0 && (
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))', gap: 10 }}>
            {alchemyPkgs.map((ap) => (
              <div
                key={`${ap.slug}-${ap.manager}-${ap.arch}`}
                style={{
                  padding: 13,
                  background: 'var(--surface)',
                  border: ap.slug === 'btop' ? '1px solid var(--gold-border-strong)' : '1px solid var(--border)',
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 9, minWidth: 0 }}>
                    <img
                      src={iconForPackage(ap.slug, ap.desktop_name)}
                      alt={ap.slug}
                      width={30}
                      height={30}
                      style={{ borderRadius: 8, display: 'block', flexShrink: 0, border: '1px solid rgba(56,189,248,0.28)' }}
                    />
                    <strong className="serif" style={{ fontSize: '1.12rem', fontWeight: 400, color: 'var(--ink)' }}>
                      {ap.desktop_name || ap.slug}
                    </strong>
                  </div>
                  <span className="pill-badge amber" style={{ fontSize: '0.62rem' }}>
                    {ap.spdx_license} · {ap.manager.toUpperCase()}
                  </span>
                </div>
                <div className="mono" style={{ fontSize: '0.68rem', color: 'var(--gold)', marginBlockStart: 4 }}>
                  {ap.version} · {ap.arch} · {(ap.aqp_size / 1024).toFixed(0)} KiB
                </div>
                <div className="mono" style={{ fontSize: '0.66rem', color: 'var(--muted)', marginBlockStart: 4 }}>
                  SHA {ap.aqp_sha256.slice(0, 14)}… · {ap.shared_layers}
                </div>
                <div style={{ display: 'flex', gap: 6, marginBlockStart: 10 }}>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    style={{ minHeight: 28, padding: '4px 9px', fontSize: '0.66rem', flex: 1 }}
                    onClick={() => copyText(`alch-${ap.id}`, `orb install ${ap.slug}`)}
                  >
                    {copied === `alch-${ap.id}` ? <Check size={11} /> : <Copy size={11} />} orb install {ap.slug}
                  </button>
                  <a
                    href={ap.download_url}
                    className="btn btn-primary"
                    style={{ minHeight: 28, padding: '4px 10px', fontSize: '0.66rem' }}
                  >
                    <Download size={11} /> .aqp
                  </a>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Universal Auto-Converter Forge */}
      <div className="card" style={{ marginBlockEnd: 28, borderColor: 'var(--gold-border-strong)' }}>
        <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', gap: 10, marginBlockEnd: 12 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <Terminal size={16} color="var(--gold)" />
            <h2 className="serif" style={{ margin: 0, fontSize: '1.48rem', fontWeight: 400 }}>
              Universal Package Converter → .aqp v2
            </h2>
          </div>
          <span className="pill-badge amber">
            dnf · apt · pacman · brew · winget · .exe · .deb · .rpm
          </span>
        </div>
        <p style={{ margin: '0 0 16px', color: 'var(--muted)', fontSize: '0.92rem', maxWidth: '68ch' }}>
          Enter any upstream package command or drop a binary archive. Missing packages are wrapped
          into Aegis-verified <code className="mono">.aqp v2</code> bundles with recorded source
          provenance while Ring-0 <code className="mono">.sys</code> drivers remain strictly blocked.
        </p>

        <form onSubmit={runConvert} style={{ display: 'flex', flexWrap: 'wrap', gap: 10, alignItems: 'center' }}>
          <input
            className="input mono"
            style={{ flex: '1 1 280px' }}
            value={convCmd}
            onChange={(e) => setConvCmd(e.target.value)}
            placeholder="dnf install ripgrep | apt install htop | winget install vscode"
          />
          <label className="btn btn-ghost" style={{ cursor: 'pointer', margin: 0 }}>
            <Upload size={13} /> {convFile ? convFile.name : 'Upload Binary'}
            <input
              type="file"
              accept=".exe,.msi,.deb,.rpm,.AppImage,.zst,.gz,.aqp"
              style={{ display: 'none' }}
              onChange={(e) => setConvFile(e.target.files?.[0] || null)}
            />
          </label>
          <button type="submit" className="btn btn-primary" disabled={convBusy}>
            <RefreshCw size={13} /> {convBusy ? 'Converting…' : 'Convert to .aqp2'}
          </button>
        </form>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginBlockStart: 12 }}>
          {quickExamples.map((ex) => (
            <button
              key={ex}
              type="button"
              className="btn btn-ghost"
              style={{ minHeight: 30, padding: '4px 10px', textTransform: 'none', letterSpacing: '0.04em' }}
              onClick={() => setConvCmd(ex)}
            >
              {ex}
            </button>
          ))}
        </div>

        {convRes ? (
          <div
            style={{
              marginBlockStart: 16,
              padding: 14,
              background: convRes.error ? 'var(--crimson-soft)' : 'var(--verdigris-soft)',
              border: `1px solid ${convRes.error ? 'var(--crimson)' : 'var(--verdigris)'}`,
            }}
          >
            {convRes.error ? (
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--crimson)' }}>
                <ShieldAlert size={16} /> <span>{convRes.error}</span>
              </div>
            ) : (
              <div>
                <div style={{ marginBlockEnd: 8 }}>{convRes.message}</div>
                {convRes.package ? (
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10, alignItems: 'center' }}>
                    <span className="pill-badge">{convRes.install_cmd}</span>
                    {convRes.package.origin_url ? (
                      <a
                        href={convRes.package.origin_url}
                        target="_blank"
                        rel="noreferrer"
                        className="mono"
                        style={{ color: 'var(--gold)', fontSize: '0.74rem', display: 'inline-flex', alignItems: 'center', gap: 4 }}
                      >
                        Source <ExternalLink size={11} />
                      </a>
                    ) : null}
                    <a href={convRes.package.download_url} className="btn btn-primary" style={{ minHeight: 34, padding: '6px 14px' }}>
                      <Download size={13} /> {convRes.package.filename}
                    </a>
                  </div>
                ) : null}
              </div>
            )}
          </div>
        ) : null}
      </div>

      {/* 16 Coding Toolchains */}
      {toolchains.length > 0 && (
        <div className="card" style={{ marginBlockEnd: 28 }}>
          <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 10, marginBlockEnd: 16 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              <Code2 size={16} color="var(--gold)" />
              <h2 className="serif" style={{ margin: 0, fontSize: '1.42rem', fontWeight: 400 }}>
                {toolchains.length} Language Toolchains (1-Command DevUp)
              </h2>
            </div>
            <span className="pill-badge">Isolated AQFS · 0 B Boot Cost</span>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(225px, 1fr))', gap: 10 }}>
            {toolchains.map((tc) => (
              <div
                key={tc.slug}
                style={{
                  padding: 13,
                  border: '1px solid var(--border)',
                  background: 'var(--pedestal)',
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, marginBlockEnd: 6 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <img
                      src={iconForPackage(tc.slug, tc.category)}
                      alt={tc.display_name}
                      width={26}
                      height={26}
                      style={{ borderRadius: 6, display: 'block', flexShrink: 0, border: '1px solid rgba(56,189,248,0.24)' }}
                    />
                    <strong className="serif" style={{ fontSize: '1.08rem', fontWeight: 500 }}>
                      {tc.display_name}
                    </strong>
                  </div>
                  <span className="mono" style={{ fontSize: '0.68rem', color: 'var(--gold-dim)' }}>
                    v{tc.version}
                  </span>
                </div>
                <div className="mono" style={{ fontSize: '0.7rem', color: 'var(--dim)', marginBlockEnd: 10 }}>
                  {tc.binaries}
                </div>
                <div style={{ display: 'flex', gap: 6 }}>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    style={{ minHeight: 30, padding: '3px 8px', fontSize: '0.64rem', textTransform: 'none', letterSpacing: '0.03em' }}
                    onClick={() => copyText(`tc-${tc.slug}`, tc.install_cmd)}
                  >
                    {copied === `tc-${tc.slug}` ? <Check size={11} /> : <Copy size={11} />}
                    {copied === `tc-${tc.slug}` ? 'Copied' : tc.install_cmd}
                  </button>
                  <a
                    href={tc.download_url}
                    className="btn btn-ghost"
                    style={{ minHeight: 30, padding: '3px 8px', fontSize: '0.64rem' }}
                  >
                    <Download size={11} />
                  </a>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Search & Filter */}
      <div className="card" style={{ marginBlockEnd: 20, padding: 16 }}>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 12, alignItems: 'center' }}>
          <input
            className="input"
            style={{ flex: '1 1 240px' }}
            type="search"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Search signed .aqp v2 packages…"
          />
          <select
            className="select"
            style={{ width: 'auto', minWidth: 160 }}
            value={cat}
            onChange={(e) => setCat(e.target.value)}
          >
            {categories.map((c) => (
              <option key={c} value={c}>
                {c === 'All' ? 'All Categories' : c}
              </option>
            ))}
          </select>
          <select
            className="select"
            style={{ width: 'auto', minWidth: 150 }}
            value={arch}
            onChange={(e) => setArch(e.target.value)}
          >
            <option value="All">All Architectures</option>
            <option value="x86_64">x86_64</option>
            <option value="arm64">ARM64</option>
            <option value="universal">Universal</option>
          </select>
        </div>
      </div>

      {/* Registry Inventory Ledger */}
      {packages.length === 0 ? (
        <div className="card">No matching packages found.</div>
      ) : (
        <div className="grid-2">
          {packages.map((p) => (
            <div key={`${p.name}-${p.version}-${p.id}`} className="card card-interactive">
              <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 8, marginBlockEnd: 10 }}>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  <span className="pill-badge amber">{p.category}</span>
                  {p.auto_converted ? (
                    <span className="pill-badge">
                      <RefreshCw size={10} /> {(p.origin_manager || 'converted').toUpperCase()} → .AQP2
                    </span>
                  ) : null}
                </div>
                <span className="pill-badge emerald">
                  <ShieldCheck size={11} /> {p.arch}
                </span>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: 12, marginBlockEnd: 8 }}>
                <img
                  src={iconForPackage(p.name, p.category)}
                  alt={p.display_name || p.name}
                  width={40}
                  height={40}
                  style={{ borderRadius: 10, display: 'block', flexShrink: 0, border: '1px solid rgba(56,189,248,0.28)' }}
                />
                <h3 className="serif" style={{ margin: 0, fontSize: '1.38rem', fontWeight: 400 }}>
                  <a
                    href={pathFor(`/store/${p.name}`)}
                    onClick={(e) => {
                      e.preventDefault();
                      navigate(`/store/${p.name}`);
                    }}
                  >
                    {p.display_name || p.name}
                  </a>
                </h3>
              </div>
              <p style={{ margin: '0 0 12px', color: 'var(--muted)', fontSize: '0.88rem', lineHeight: 1.58 }}>
                {p.description}
              </p>
              <div className="mono" style={{ fontSize: '0.68rem', color: 'var(--dim)', marginBlockEnd: 14 }}>
                SHA-256 · {p.sha256.slice(0, 28)}…
              </div>

              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center' }}>
                <button
                  type="button"
                  className="btn btn-ghost"
                  style={{ textTransform: 'none', letterSpacing: '0.04em' }}
                  onClick={() => copyText(p.name, `orb install ${p.name}`)}
                >
                  {copied === p.name ? <Check size={13} /> : <Copy size={13} />}
                  <span>{copied === p.name ? 'Copied' : `orb install ${p.name}`}</span>
                </button>
                <a href={p.download_url} className="btn btn-ghost">
                  <Download size={13} /> .aqp
                </a>
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="card" style={{ marginBlockStart: 28 }}>
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            justifyContent: 'space-between',
            alignItems: 'center',
            gap: 12,
            marginBlockEnd: 16,
          }}
        >
          <div>
            <div className="field-label" style={{ marginBlockEnd: 4 }}>
              BUILT-IN APPLICATIONS · AMMQR OS 1.0
            </div>
            <h2 className="serif" style={{ margin: 0, fontSize: '1.6rem', fontWeight: 400 }}>
              15 Focused, Purpose-Built Applications
            </h2>
          </div>
          <button type="button" className="btn btn-primary" onClick={() => navigate('/try')}>
            Try Live in Browser
          </button>
        </div>
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(146px, 1fr))',
            gap: 10,
          }}
        >
          {[
            ['Files', 'vault'], ['Atlas', 'browser'], ['Notes', 'notes'], ['Code', 'forge'],
            ['Terminal', 'shellx'], ['Store', 'orb'], ['Settings', 'settings'], ['Activity', 'monitor'],
            ['Preview', 'reader'], ['Calculator', 'calc'], ['Clock', 'clock'], ['Reminders', 'tasks'],
            ['Tables', 'sqlvault'], ['Canvas', 'canvas'], ['Music', 'audio'],
          ].map(([label, slug]) => (
            <button
              key={slug}
              type="button"
              onClick={() => navigate('/try')}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 10,
                padding: '8px 10px',
                background: 'rgba(16,16,20,0.85)',
                border: '1px solid rgba(56,189,248,0.18)',
                borderRadius: 10,
                cursor: 'pointer',
                color: 'var(--ink)',
              }}
            >
              <img
                src={`/icons/${slug}.png`}
                alt={label}
                width={30}
                height={30}
                style={{ borderRadius: 7, display: 'block', flexShrink: 0 }}
              />
              <span style={{ fontSize: '0.78rem', fontWeight: 500 }}>{label}</span>
            </button>
          ))}
        </div>
      </div>
    </div>
  );
};
