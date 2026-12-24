// scripts/gen-icon.mjs — generate the Vaulto app icon source PNG (1024x1024).
// Pure Node (zlib only): renders a padlock on a rounded gradient square.
// Output: icon-source.png in the repo root; feed to `pnpm tauri icon`.
import { deflateSync } from 'node:zlib';
import { writeFileSync } from 'node:fs';
import { Buffer } from 'node:buffer';

const S = 1024;

// ---- tiny PNG encoder -----------------------------------------------------
function crc32(buf) {
  let c, table = crc32.table;
  if (!table) {
    table = crc32.table = new Int32Array(256);
    for (let n = 0; n < 256; n++) {
      c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      table[n] = c;
    }
  }
  c = 0 ^ 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = (c >>> 8) ^ table[(c ^ buf[i]) & 0xff];
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}

function encodePng(rgba, w, h) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;  // bit depth
  ihdr[9] = 6;  // colour type RGBA
  // scanlines: filter byte 0 + w*4 bytes per row
  const raw = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) {
    raw[y * (w * 4 + 1)] = 0;
    rgba.copy(raw, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

// ---- drawing helpers -------------------------------------------------------
const px = Buffer.alloc(S * S * 4);

function setPx(x, y, [r, g, b, a]) {
  if (x < 0 || y < 0 || x >= S || y >= S) return;
  const i = (y * S + x) * 4;
  // alpha composite over existing
  const sa = a / 255, da = px[i + 3] / 255, oa = sa + da * (1 - sa);
  if (oa === 0) return;
  px[i]     = Math.round((r * sa + px[i]     * da * (1 - sa)) / oa);
  px[i + 1] = Math.round((g * sa + px[i + 1] * da * (1 - sa)) / oa);
  px[i + 2] = Math.round((b * sa + px[i + 2] * da * (1 - sa)) / oa);
  px[i + 3] = Math.round(oa * 255);
}

function mix(c1, c2, t) {
  return [
    c1[0] + (c2[0] - c1[0]) * t,
    c1[1] + (c2[1] - c1[1]) * t,
    c1[2] + (c2[2] - c1[2]) * t,
    c1[3] + (c2[3] - c1[3]) * t,
  ];
}

// signed distance to a rounded rectangle centred nowhere special: x0,y0,x1,y1,r
function sdRoundRect(x, y, x0, y0, x1, y1, r) {
  const cx = Math.min(Math.max(x, x0 + r), x1 - r);
  const cy = Math.min(Math.max(y, y0 + r), y1 - r);
  const dx = Math.max(Math.abs(x - (x0 + x1) / 2) - ((x1 - x0) / 2 - r), 0);
  const dy = Math.max(Math.abs(y - (y0 + y1) / 2) - ((y1 - y0) / 2 - r), 0);
  // exact SDF for the rounded rect
  const qx = Math.abs(x - (x0 + x1) / 2) - (x1 - x0) / 2 + r;
  const qy = Math.abs(y - (y0 + y1) / 2) - (y1 - y0) / 2 + r;
  const ax = Math.max(qx, 0), ay = Math.max(qy, 0);
  return Math.min(Math.max(qx, qy), 0) + Math.hypot(ax, ay) - r;
}

// SDF to a stroked circle arc: circle centre (cx,cy) radius R stroke width W,
// restricted to y <= cutoff (top half of the circle).
function sdArcTop(x, y, cx, cy, R, W, cutoff) {
  const d = Math.abs(Math.hypot(x - cx, y - cy) - R) - W / 2;
  // penalize below cutoff so those pixels fall outside
  const below = y > cutoff ? Math.max(y - cutoff, d) : d;
  return below;
}

// ---- palette ---------------------------------------------------------------
const BG   = [30, 41, 59, 255];    // #1e293b dark slate plate
const LOCK = [248, 250, 252, 255]; // #f8fafc near-white padlock

// ---- render ----------------------------------------------------------------
// 3x supersampling for smooth edges.
const SS = 3;
for (let y = 0; y < S * SS; y++) {
  const py = (y + 0.5) / SS;
  for (let x = 0; x < S * SS; x++) {
    const pxx = (x + 0.5) / SS;
    const cx = S / 2, cy = S / 2;

    // Dark circular plate filling the canvas (icons mask to circles/squares).
    const dPlate = Math.hypot(pxx - cx, py - cy) - S / 2;
    if (dPlate < 0) setPx(x / SS | 0, y / SS | 0, BG);

    // Padlock, centred and large: total lock spans roughly 300..724 x.
    // Shackle: stroked circle, centre (512, 420) R=120 W=72, top half only.
    const dShackle = sdArcTop(pxx, py, 512, 420, 120, 72, 420);
    // Body: rounded rect 322..702 x, 470..780 y, radius 64.
    const dBody = sdRoundRect(pxx, py, 322, 470, 702, 780, 64);

    // Union of shackle and body — solid white padlock silhouette.
    const dLock = Math.min(dShackle, dBody);
    if (dLock < 0) setPx(x / SS | 0, y / SS | 0, LOCK);
  }
}

writeFileSync('icon-source.png', encodePng(px, S, S));
console.log('wrote icon-source.png');
