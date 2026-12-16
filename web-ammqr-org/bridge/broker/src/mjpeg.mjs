// Splits an MJPEG byte stream (ffmpeg -f image2pipe -c:v mjpeg) into individual JPEG frames.
// ffmpeg's MJPEG output has no embedded thumbnails, so the first FF D9 after SOI is the EOI marker
// (entropy-coded data byte-stuffs 0xFF as FF 00).
export class MjpegSplitter {
  constructor(onFrame, { maxFrameBytes = 4 * 1024 * 1024, onError = () => {} } = {}) {
    this.onFrame = onFrame;
    this.max = maxFrameBytes;
    this.onError = onError;
    this.buf = Buffer.alloc(0);
  }
  push(chunk) {
    this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
    for (;;) {
      const soi = this.buf.indexOf(Buffer.from([0xff, 0xd8]));
      if (soi < 0) { this.buf = this.buf.subarray(Math.max(0, this.buf.length - 1)); return; }
      if (soi > 0) this.buf = this.buf.subarray(soi);
      const eoi = this.buf.indexOf(Buffer.from([0xff, 0xd9]), 2);
      if (eoi < 0) {
        if (this.buf.length > this.max) { this.onError(new Error('frame too large')); this.buf = Buffer.alloc(0); }
        return;
      }
      const frame = this.buf.subarray(0, eoi + 2);
      this.buf = this.buf.subarray(eoi + 2);
      this.onFrame(Buffer.from(frame)); // copy: detach from the growing buffer
    }
  }
}

// Splits length-prefixed rootless capture packets emitted by /opt/bridge/capture-agent.py:
//   [0..2]  "AM" magic
//   [2]     kind (1 = cropped JPEG frame, 2 = UTF-8 JSON window_geom)
//   [3..5]  uint16 BE width
//   [5..7]  uint16 BE height
//   [7..11] uint32 BE payload byte length
//   [11..]  payload
export class AmFrameSplitter {
  constructor(onPacket, { maxFrameBytes = 4 * 1024 * 1024, onError = () => {} } = {}) {
    this.onPacket = onPacket;
    this.max = maxFrameBytes;
    this.onError = onError;
    this.buf = Buffer.alloc(0);
  }
  push(chunk) {
    this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
    for (;;) {
      if (this.buf.length < 11) return;
      if (this.buf[0] !== 0x41 || this.buf[1] !== 0x4d) {
        const idx = this.buf.indexOf(Buffer.from([0x41, 0x4d]), 1);
        if (idx < 0) {
          this.buf = this.buf.subarray(Math.max(0, this.buf.length - 1));
          return;
        }
        this.buf = this.buf.subarray(idx);
        if (this.buf.length < 11) return;
      }
      const kind = this.buf[2];
      const w = this.buf.readUInt16BE(3);
      const h = this.buf.readUInt16BE(5);
      const len = this.buf.readUInt32BE(7);
      if ((kind !== 1 && kind !== 2) || len > this.max) {
        this.onError(new Error(`invalid AM capture packet (kind=${kind}, len=${len})`));
        this.buf = this.buf.subarray(2);
        continue;
      }
      if (this.buf.length < 11 + len) return;
      const payload = Buffer.from(this.buf.subarray(11, 11 + len));
      this.buf = this.buf.subarray(11 + len);
      this.onPacket({ kind, w, h, payload });
    }
  }
}
