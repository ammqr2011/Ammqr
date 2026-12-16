import test from 'node:test';
import assert from 'node:assert/strict';
import { WindowLimiter, ipBucket, clientIp, ConcurrencyCounter } from '../src/ratelimit.mjs';
import { MjpegSplitter, AmFrameSplitter } from '../src/mjpeg.mjs';
import {
  parseClientMessage,
  encodeFrame,
  encodeWindowFrame,
  encodeAudioFrame,
  validateRelativeDriveCPath,
  validateSyncFolder,
} from '../src/protocol.mjs';

test('window limiter blocks then recovers', () => {
  let t = 0;
  const l = new WindowLimiter({ windowMs: 1000, max: 2, now: () => t });
  assert.ok(l.take('a').ok); assert.ok(l.take('a').ok);
  const r = l.take('a'); assert.equal(r.ok, false); assert.ok(r.retryAfterSec >= 1);
  assert.ok(l.take('b').ok, 'other keys unaffected');
  t = 1001; assert.ok(l.take('a').ok);
});
test('window limiter weights (bytes)', () => {
  const l = new WindowLimiter({ windowMs: 1000, max: 100, now: () => 0 });
  assert.ok(l.take('a', 60).ok); assert.equal(l.take('a', 60).ok, false);
});
test('ipBucket: v4, v4-mapped, v6 /64', () => {
  assert.equal(ipBucket('1.2.3.4'), '1.2.3.4');
  assert.equal(ipBucket('::ffff:1.2.3.4'), '1.2.3.4');
  assert.equal(ipBucket('2001:db8:1:2:aaaa:bbbb:cccc:dddd'), ipBucket('2001:db8:1:2::1'));
  assert.notEqual(ipBucket('2001:db8:1:3::1'), ipBucket('2001:db8:1:2::1'));
});
test('clientIp ignores spoofed XFF unless proxy hops configured, and uses the rightmost trusted entry', () => {
  const req = { socket: { remoteAddress: '10.0.0.1' }, headers: { 'x-forwarded-for': '6.6.6.6, 9.9.9.9' } };
  assert.equal(clientIp(req, 0), '10.0.0.1');
  assert.equal(clientIp(req, 1), '9.9.9.9'); // 6.6.6.6 is attacker-controlled and ignored
});
test('concurrency counter', () => {
  const c = new ConcurrencyCounter(); c.inc('x'); c.inc('x'); c.dec('x'); assert.equal(c.get('x'), 1); c.dec('x'); assert.equal(c.get('x'), 0);
});

test('MJPEG splitter: frames across arbitrary chunk boundaries, junk skipped', () => {
  const f1 = Buffer.from([0xff, 0xd8, 1, 2, 3, 0xff, 0x00, 4, 0xff, 0xd9]);
  const f2 = Buffer.from([0xff, 0xd8, 9, 9, 0xff, 0xd9]);
  const stream = Buffer.concat([Buffer.from([0, 0]), f1, f2]);
  const got = [];
  const sp = new MjpegSplitter((f) => got.push(f));
  for (let i = 0; i < stream.length; i += 3) sp.push(stream.subarray(i, i + 3));
  assert.equal(got.length, 2); assert.ok(got[0].equals(f1)); assert.ok(got[1].equals(f2));
});
test('MJPEG splitter drops oversize frames', () => {
  let errs = 0; const got = [];
  const sp = new MjpegSplitter((f) => got.push(f), { maxFrameBytes: 100, onError: () => errs++ });
  sp.push(Buffer.concat([Buffer.from([0xff, 0xd8]), Buffer.alloc(500, 1)]));
  assert.equal(errs, 1); assert.equal(got.length, 0);
});

const screen = { w: 1024, h: 768 };
test('protocol: valid messages normalised/clamped', () => {
  assert.deepEqual(parseClientMessage('{"t":"mm","x":-5,"y":99999}', screen).msg, { t: 'mm', x: 0, y: 767 });
  assert.deepEqual(parseClientMessage('{"t":"md","b":2,"x":10,"y":20}', screen).msg, { t: 'md', b: 3, x: 10, y: 20 });
  assert.deepEqual(parseClientMessage('{"t":"wh","dy":-120}', screen).msg, { t: 'wh', dy: -1 });
  assert.deepEqual(parseClientMessage('{"t":"kd","ks":65}', screen).msg, { t: 'kd', ks: 65 });
});
test('protocol: invalid messages rejected', () => {
  const bad = ['', 'null', '[]', '{"t":"zz"}', '{"t":"mm","x":"1","y":2}', '{"t":"mm","x":1.5,"y":2}', '{"t":"md","b":9,"x":1,"y":1}',
    '{"t":"kd","ks":7}', '{"t":"kd","ks":4294967295}', '{"t":"kd","ks":"A"}', '{"t":"wh","dy":0}', '{"t":"hello","v":2,"token":"x"}',
    '{"t":"mm","x":1,"y":2,"pad":"' + 'a'.repeat(300) + '"}', '{bad json'];
  for (const b of bad) assert.equal(parseClientMessage(b, screen).ok, false, b.slice(0, 40));
});
test('protocol: frame header', () => {
  const f = encodeFrame(0x01020304, Buffer.from([0xff, 0xd8]));
  assert.deepEqual([...f], [1, 1, 2, 3, 4, 0xff, 0xd8]);
  const wf = encodeWindowFrame(7, 444, 210, Buffer.from([0xff, 0xd8]));
  assert.equal(wf[0], 2);
  assert.equal(wf.readUInt32BE(1), 7);
  assert.equal(wf.readUInt16BE(5), 444);
  assert.equal(wf.readUInt16BE(7), 210);
});
test('protocol: rootless resize and close_active messages', () => {
  assert.deepEqual(parseClientMessage('{"t":"resize","w":640,"h":480}', screen).msg, { t: 'resize', w: 640, h: 480 });
  assert.deepEqual(parseClientMessage('{"t":"resize","w":5000,"h":5000}', screen).msg, { t: 'resize', w: 1024, h: 768 });
  assert.deepEqual(parseClientMessage('{"t":"close_active"}', screen).msg, { t: 'close_active' });
  assert.equal(parseClientMessage('{"t":"resize","w":10,"h":10}', screen).ok, false);
});
test('AmFrameSplitter: parses cropped JPEG & window_geom across fragmented chunks', () => {
  const meta = Buffer.from(JSON.stringify({ type: 'window_geom', w: 444, h: 210, title: '7-Zip Setup', count: 1 }));
  const hMeta = Buffer.alloc(11);
  hMeta.write('AM', 0); hMeta[2] = 2; hMeta.writeUInt16BE(444, 3); hMeta.writeUInt16BE(210, 5); hMeta.writeUInt32BE(meta.length, 7);
  const jpg = Buffer.from([0xff, 0xd8, 0x11, 0x22, 0xff, 0xd9]);
  const hJpg = Buffer.alloc(11);
  hJpg.write('AM', 0); hJpg[2] = 1; hJpg.writeUInt16BE(444, 3); hJpg.writeUInt16BE(210, 5); hJpg.writeUInt32BE(jpg.length, 7);
  const stream = Buffer.concat([Buffer.from([0x00]), hMeta, meta, hJpg, jpg]);
  const pkts = [];
  const sp = new AmFrameSplitter((p) => pkts.push(p));
  for (let i = 0; i < stream.length; i += 4) sp.push(stream.subarray(i, i + 4));
  assert.equal(pkts.length, 2);
  assert.equal(pkts[0].kind, 2);
  assert.equal(pkts[0].w, 444);
  assert.equal(pkts[1].kind, 1);
  assert.ok(pkts[1].payload.equals(jpg));
});

test('protocol & AmFrameSplitter: clipboard, audio frame, and drive_c path guards', () => {
  const clipOk = parseClientMessage(JSON.stringify({ t: 'clip', text: 'Hello Ammqr OS!' }), screen);
  assert.equal(clipOk.ok, true);
  assert.equal(clipOk.input, true);
  assert.equal(clipOk.msg.text, 'Hello Ammqr OS!');
  assert.equal(parseClientMessage(JSON.stringify({ t: 'clip', text: 'x'.repeat(40000) }), screen).ok, false);

  const pcm = Buffer.from([1, 2, 3, 4]);
  const af = encodeAudioFrame(42, pcm, 24000, 1);
  assert.equal(af[0], 3);
  assert.equal(af.readUInt32BE(1), 42);
  assert.equal(af.readUInt16BE(5), 24000);
  assert.equal(af[7], 1);
  assert.ok(af.subarray(8).equals(pcm));

  assert.equal(validateSyncFolder('Desktop'), 'Desktop');
  assert.equal(validateSyncFolder(''), 'Downloads');
  assert.equal(validateSyncFolder('../etc'), null);
  assert.equal(validateRelativeDriveCPath('users\\wineuser\\Downloads\\archive.7z'), 'users/wineuser/Downloads/archive.7z');
  assert.equal(validateRelativeDriveCPath('../etc/passwd'), null);
  assert.equal(validateRelativeDriveCPath('users/wineuser/../../windows'), null);

  const mkPkt = (kind, w, h, payload) => {
    const hdr = Buffer.alloc(11);
    hdr.write('AM', 0);
    hdr[2] = kind;
    hdr.writeUInt16BE(w, 3);
    hdr.writeUInt16BE(h, 5);
    hdr.writeUInt32BE(payload.length, 7);
    return Buffer.concat([hdr, payload]);
  };
  const pkts = [];
  const sp = new AmFrameSplitter((p) => pkts.push(p));
  sp.push(Buffer.concat([
    mkPkt(3, 0, 0, Buffer.from('{"t":"clipboard","text":"abc"}')),
    mkPkt(4, 0, 0, Buffer.from('{"t":"file_changed","folder":"Downloads","name":"a.7z"}')),
    mkPkt(5, 24000, 1, pcm),
  ]));
  assert.deepEqual(pkts.map((p) => p.kind), [3, 4, 5]);
  assert.ok(pkts[2].payload.equals(pcm));
});
