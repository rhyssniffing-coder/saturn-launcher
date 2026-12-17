// A tiny PNG writer (RGBA 8-bit, no interlace, filter 0 per scanline) on node:zlib,
// and the canvas the theme bakes into it. Both are deterministic: the same palette
// and the same sprite list always write the same bytes, so a pack can be re-baked
// and diffed.
import { deflateSync, inflateSync } from "node:zlib";

const CRC_TABLE = (() => {
  const t = new Int32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c;
  }
  return t;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (const byte of buf) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const out = Buffer.alloc(8 + data.length + 4);
  out.writeUInt32BE(data.length, 0);
  out.write(type, 4, "ascii");
  data.copy(out, 8);
  out.writeUInt32BE(crc32(out.subarray(4, 8 + data.length)), 8 + data.length);
  return out;
}

/** `width` x `height` RGBA bytes (4 per pixel) as a PNG buffer. */
export function encodePng(width, height, rgba) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (width * 4 + 1)] = 0; // no filter: the sprites are flat plates
    rgba.copy(raw, y * (width * 4 + 1) + 1, y * width * 4, (y + 1) * width * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** Decode an 8-bit RGBA PNG buffer into `{ width, height, bytes }`. */
export function decodePng(buffer) {
  const width = buffer.readUInt32BE(16);
  const height = buffer.readUInt32BE(20);
  const idats = [];
  let pos = 8;
  while (pos < buffer.length) {
    const len = buffer.readUInt32BE(pos);
    const type = buffer.toString("ascii", pos + 4, pos + 8);
    if (type === "IDAT") idats.push(buffer.subarray(pos + 8, pos + 8 + len));
    pos += 8 + len + 4;
  }
  const raw = inflateSync(Buffer.concat(idats));
  const bpp = 4;
  const stride = width * bpp;
  const out = Buffer.alloc(width * height * bpp);
  let srcPos = 0;
  function paeth(a, b, c) {
    const p = a + b - c;
    const pa = Math.abs(p - a);
    const pb = Math.abs(p - b);
    const pc = Math.abs(p - c);
    if (pa <= pb && pa <= pc) return a;
    if (pb <= pc) return b;
    return c;
  }
  for (let y = 0; y < height; y++) {
    const filter = raw[srcPos++];
    const rowStart = y * stride;
    const prevRowStart = (y - 1) * stride;
    for (let x = 0; x < stride; x++) {
      const byte = raw[srcPos++];
      const a = x >= bpp ? out[rowStart + x - bpp] : 0;
      const b = y > 0 ? out[prevRowStart + x] : 0;
      const c = y > 0 && x >= bpp ? out[prevRowStart + x - bpp] : 0;
      let val = 0;
      if (filter === 0) val = byte;
      else if (filter === 1) val = byte + a;
      else if (filter === 2) val = byte + b;
      else if (filter === 3) val = byte + Math.floor((a + b) / 2);
      else if (filter === 4) val = byte + paeth(a, b, c);
      out[rowStart + x] = val & 0xff;
    }
  }
  return { width, height, bytes: out };
}

/** `#RRGGBB` or `#RRGGBBAA` as `[r, g, b, a]`. */
export function parseColor(text) {
  const hex = text.replace("#", "");
  const r = parseInt(hex.slice(0, 2), 16);
  const g = parseInt(hex.slice(2, 4), 16);
  const b = parseInt(hex.slice(4, 6), 16);
  const a = hex.length >= 8 ? parseInt(hex.slice(6, 8), 16) : 255;
  return [r, g, b, a];
}

/** A premultiplied-free composite: `over` with alpha in 0..255. */
export function blend(dst, src, alpha) {
  const a = Math.round((alpha * src[3]) / 255);
  if (a === 0) return dst;
  if (a >= 255) return [src[0], src[1], src[2], 255];
  const out = [0, 0, 0, 0];
  for (let i = 0; i < 3; i++) out[i] = Math.round((src[i] * a + dst[i] * (255 - a)) / 255);
  out[3] = Math.min(255, a + Math.round((dst[3] * (255 - a)) / 255));
  return out;
}

/** An RGBA canvas. */
export class Canvas {
  constructor(width, height, color = [0, 0, 0, 0]) {
    this.width = width;
    this.height = height;
    this.bytes = Buffer.alloc(width * height * 4);
    if (color[3]) this.fill(color);
  }

  at(x, y) {
    const i = (y * this.width + x) * 4;
    return [this.bytes[i], this.bytes[i + 1], this.bytes[i + 2], this.bytes[i + 3]];
  }

  /** One pixel, `over`-composited with `alpha` (0..255). */
  set(x, y, color, alpha = 255) {
    if (x < 0 || y < 0 || x >= this.width || y >= this.height) return;
    const i = (y * this.width + x) * 4;
    const mixed = blend(this.bytes.subarray(i, i + 4), color, alpha);
    this.bytes[i] = mixed[0];
    this.bytes[i + 1] = mixed[1];
    this.bytes[i + 2] = mixed[2];
    this.bytes[i + 3] = mixed[3];
  }

  /** A solid rectangle, clipped to the canvas. */
  rect(x, y, w, h, color, alpha = 255) {
    for (let row = y; row < y + h; row++)
      for (let column = x; column < x + w; column++) this.set(column, row, color, alpha);
  }

  fill(color, alpha = 255) {
    this.rect(0, 0, this.width, this.height, color, alpha);
  }

  /** A horizontal 1px line across the whole width. */
  hline(y, color, alpha = 255) {
    if (y >= 0 && y < this.height) this.rect(0, y, this.width, 1, color, alpha);
  }

  /** A vertical 1px line down the whole height. */
  vline(x, color, alpha = 255) {
    if (x >= 0 && x < this.width) this.rect(x, 0, 1, this.height, color, alpha);
  }

  /** A disc, its edge covered 4x4: a plate's soft glow needs no banding. */
  disc(cx, cy, radius, color, alpha = 255) {
    for (let y = Math.floor(cy - radius - 1); y <= Math.ceil(cy + radius + 1); y++) {
      for (let x = Math.floor(cx - radius - 1); x <= Math.ceil(cx + radius + 1); x++) {
        let hits = 0;
        for (let sy = 0; sy < 4; sy++)
          for (let sx = 0; sx < 4; sx++) {
            const px = x + (sx + 0.5) / 4 - cx;
            const py = y + (sy + 0.5) / 4 - cy;
            if (px * px + py * py <= radius * radius) hits++;
          }
        if (hits) this.set(x, y, color, Math.round((alpha * hits) / 16));
      }
    }
  }

  /** A ring `wide` texels thick. */
  ring(cx, cy, radius, wide, color, alpha = 255) {
    for (let y = Math.floor(cy - radius - 1); y <= Math.ceil(cy + radius + 1); y++) {
      for (let x = Math.floor(cx - radius - 1); x <= Math.ceil(cx + radius + 1); x++) {
        let hits = 0;
        for (let sy = 0; sy < 4; sy++)
          for (let sx = 0; sx < 4; sx++) {
            const px = x + (sx + 0.5) / 4 - cx;
            const py = y + (sy + 0.5) / 4 - cy;
            const d = Math.hypot(px, py);
            if (d <= radius && d >= radius - wide) hits++;
          }
        if (hits) this.set(x, y, color, Math.round((alpha * hits) / 16));
      }
    }
  }

  /** `text` in the 5x7 pixel font at `scale`, one pixel per glyph cell. */
  write(x, y, text, color, scale = 1, gap = 1) {
    let pen = x;
    for (const ch of text.toUpperCase()) {
      const glyph = FONT[ch];
      if (glyph === " ") {
        pen += (5 + gap) * scale;
        continue;
      }
      for (let row = 0; row < 7; row++)
        for (let column = 0; column < 5; column++)
          if (glyph[row] && glyph[row][column] === "#")
            this.rect(pen + column * scale, y + row * scale, scale, scale, color);
      pen += (5 + gap) * scale;
    }
    return pen - x;
  }

  /** How wide `text` is in this font. */
  static width(text, scale = 1, gap = 1) {
    return text.length * (5 + gap) * scale - gap * scale;
  }

  /** Blit a source image ({ width, height, bytes }) onto this canvas at (dx, dy) scaled to (targetW, targetH) with 4x4 supersampling. */
  blitResampled(src, dx, dy, targetW, targetH) {
    function sample(u, v) {
      const x = Math.max(0, Math.min(src.width - 1, u * src.width));
      const y = Math.max(0, Math.min(src.height - 1, v * src.height));
      const x0 = Math.floor(x), x1 = Math.min(src.width - 1, x0 + 1);
      const y0 = Math.floor(y), y1 = Math.min(src.height - 1, y0 + 1);
      const fx = x - x0, fy = y - y0;
      const i00 = (y0 * src.width + x0) * 4;
      const i10 = (y0 * src.width + x1) * 4;
      const i01 = (y1 * src.width + x0) * 4;
      const i11 = (y1 * src.width + x1) * 4;
      const out = [0, 0, 0, 0];
      for (let c = 0; c < 4; c++) {
        const top = src.bytes[i00 + c] * (1 - fx) + src.bytes[i10 + c] * fx;
        const bot = src.bytes[i01 + c] * (1 - fx) + src.bytes[i11 + c] * fx;
        out[c] = top * (1 - fy) + bot * fy;
      }
      return out;
    }
    for (let r = 0; r < targetH; r++) {
      for (let col = 0; col < targetW; col++) {
        let red = 0, green = 0, blue = 0, alpha = 0;
        for (let sy = 0; sy < 4; sy++) {
          for (let sx = 0; sx < 4; sx++) {
            const u = (col + (sx + 0.5) / 4) / targetW;
            const v = (r + (sy + 0.5) / 4) / targetH;
            const s = sample(u, v);
            red += s[0]; green += s[1]; blue += s[2]; alpha += s[3];
          }
        }
        red = Math.round(red / 16);
        green = Math.round(green / 16);
        blue = Math.round(blue / 16);
        alpha = Math.round(alpha / 16);
        if (alpha > 0) {
          this.set(dx + col, dy + r, [red, green, blue, 255], alpha);
        }
      }
    }
  }

  png() {
    return encodePng(this.width, this.height, this.bytes);
  }
}

/** The 5x7 pixel face the banners are drawn with: `#` is ink, `.` is not. */
export const FONT = {
  A: [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
  B: ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
  C: [".###.", "#...#", "#....", "#....", "#....", "#...#", ".###."],
  D: ["###..", "#..#.", "#..#.", "#..#.", "#..#.", "#..#.", "###.."],
  E: ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
  F: ["#####", "#....", "#....", "####.", "#....", "#....", "#...."],
  G: [".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".###."],
  H: ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
  I: ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "#####"],
  J: ["..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##.."],
  K: ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"],
  L: ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
  M: ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
  N: ["#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#"],
  O: [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
  P: ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
  Q: [".###.", "#...#", "#...#", "#...#", "#.#.#", "#..##", ".###."],
  R: ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
  S: [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
  T: ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
  U: ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
  V: ["#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#.."],
  W: ["#...#", "#...#", "#...#", "#.#.#", "#.#.#", "##.##", "#...#"],
  X: ["#...#", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "#...#"],
  Y: ["#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#.."],
  Z: ["#####", "....#", "...#.", "..#..", ".#...", "#....", "#####"],
  0: [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
  1: ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", "#####"],
  2: [".###.", "#...#", "....#", "...#.", ".#...", "#....", "#####"],
  3: ["####.", "....#", "....#", ".###.", "....#", "....#", "####."],
  4: ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
  5: ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
  6: [".###.", "#....", "#....", "####.", "#...#", "#...#", ".###."],
  7: ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
  8: [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
  9: [".###.", "#...#", "#...#", ".####", "....#", "....#", ".###."],
  " ": [".", ".", ".", ".", ".", ".", "."],
  ".": [".", ".", ".", ".", ".", ".#", ".#"],
  ":": [".", ".#", ".", ".", ".#", ".", "."],
  "-": [".", ".", ".", "###", ".", ".", "."],
  "/": ["....#", "...#.", "...#.", "..#..", ".#...", ".#...", "#...."],
};
