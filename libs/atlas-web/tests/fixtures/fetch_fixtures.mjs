// Fetches REAL pages through the REAL Atlas proxy (/api/v1/atlas/fetch + /asset) and stores the
// proxy output as TEST INPUT fixtures (html + external css). Not a mock: refresh with `node fetch_fixtures.mjs`.
import fs from 'node:fs';
const BASE = process.env.ATLAS_PROXY || 'http://127.0.0.1:18777';
const SITES = {
  google: 'https://www.google.com/',
  '7zip': 'https://www.7-zip.org/',
  github: 'https://github.com/',
  wikipedia: 'https://en.wikipedia.org/wiki/Main_Page',
  hn: 'https://news.ycombinator.com/',
};
const only = process.argv[2];
for (const [name, url] of Object.entries(SITES)) {
  if (only && only !== name) continue;
  const r = await fetch(`${BASE}/api/v1/atlas/fetch?url=${encodeURIComponent(url)}&lang=en-US`);
  const j = await r.json();
  fs.writeFileSync(`${name}.json`, JSON.stringify({ ...j, bodyBase64: undefined }, null, 1));
  console.log(name, j.ok, j.status, j.final_url, j.bytes, (j.html || '').length);
  if (!j.ok) continue;
  fs.writeFileSync(`${name}.html`, j.html || '');
  const css = [];
  const re = /<link[^>]+rel=["']?stylesheet["']?[^>]*>/gi;
  for (const m of (j.html || '').matchAll(re)) {
    const href = /href=["']?([^"' >]+)/i.exec(m[0]);
    if (!href) continue;
    const abs = new URL(href[1].replace(/&amp;/g, '&'), j.final_url).toString();
    const cr = await fetch(`${BASE}/api/v1/atlas/asset?url=${encodeURIComponent(abs)}`);
    const txt = await cr.text();
    console.log('  css', cr.status, abs, txt.length);
    if (cr.ok) css.push({ url: abs, text: txt });
  }
  fs.writeFileSync(`${name}.css.json`, JSON.stringify(css));
}
