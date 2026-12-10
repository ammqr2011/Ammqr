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
