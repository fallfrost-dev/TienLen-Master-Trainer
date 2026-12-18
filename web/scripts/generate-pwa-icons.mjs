import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';

const ICONS_DIR = path.resolve(import.meta.dirname, '..', 'public', 'icons');
fs.mkdirSync(ICONS_DIR, { recursive: true });

// Precompute CRC32 table for pure-Node PNG encoding
const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) {
    c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  CRC_TABLE[n] = c >>> 0;
}

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, 'ascii');
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function encodePng(width, height, rgba) {
  const raw = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    const rowStart = y * (width * 4 + 1);
    raw[rowStart] = 0; // Filter type 0 (None)
    rgba.copy(raw, rowStart + 1, y * width * 4, (y + 1) * width * 4);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', idat),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

function blendPixel(rgba, idx, r, g, b, alpha) {
  const a = Math.max(0, Math.min(1, alpha));
  const inv = 1 - a;
  rgba[idx] = Math.round(rgba[idx] * inv + r * a);
  rgba[idx + 1] = Math.round(rgba[idx + 1] * inv + g * a);
  rgba[idx + 2] = Math.round(rgba[idx + 2] * inv + b * a);
  rgba[idx + 3] = 255;
}

function renderTacticalIcon(size) {
  const rgba = Buffer.alloc(size * size * 4);
  const cx = size / 2;
  const cy = size / 2;
  const frameRadius = size * 0.34;
  const outerDiamond = size * 0.255;
  const innerDiamond = size * 0.145;
  const cardW = size * 0.215;
  const cardH = size * 0.305;

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const idx = (y * size + x) * 4;
      // Opaque Deep Pine Felt canvas (#09100D -> gentle center radial #12231D)
      const dx = (x - cx) / size;
      const dy = (y - cy) / size;
      const radial = Math.max(0, 1 - Math.hypot(dx, dy) * 1.85);
      rgba[idx] = Math.round(9 + radial * 9);
      rgba[idx + 1] = Math.round(16 + radial * 19);
      rgba[idx + 2] = Math.round(13 + radial * 16);
      rgba[idx + 3] = 255;

      // Subtle champagne hairline circle
      const dist = Math.hypot(x - cx, y - cy);
      const ringDist = Math.abs(dist - frameRadius);
      if (ringDist < size * 0.01) {
        const edge = 1 - ringDist / (size * 0.01);
        blendPixel(rgba, idx, 201, 169, 106, edge * 0.28);
      }

      // Tilted back card silhouette (#15231E with warm edge)
      const rx = (x - cx) * Math.cos(-0.18) - (y - cy) * Math.sin(-0.18);
      const ry = (x - cx) * Math.sin(-0.18) + (y - cy) * Math.cos(-0.18);
      if (Math.abs(rx - size * 0.04) <= cardW && Math.abs(ry) <= cardH) {
        blendPixel(rgba, idx, 21, 35, 30, 0.96);
        const rim = Math.min(
          cardW - Math.abs(rx - size * 0.04),
          cardH - Math.abs(ry),
        );
        if (rim < size * 0.012) {
          blendPixel(rgba, idx, 201, 169, 106, 0.35);
        }
      }

      // Warm Linen Ivory foreground card (#F5F1E8)
      const fx = x - cx + size * 0.025;
      const fy = y - cy;
      if (Math.abs(fx) <= cardW && Math.abs(fy) <= cardH) {
        const cornerDist = Math.hypot(
          Math.max(0, Math.abs(fx) - (cardW - size * 0.04)),
          Math.max(0, Math.abs(fy) - (cardH - size * 0.04)),
        );
        if (cornerDist <= size * 0.04) {
          blendPixel(rgba, idx, 245, 241, 232, 1);
          // Champagne brass subtle accent bar
          if (fx < -cardW + size * 0.022) {
            blendPixel(rgba, idx, 201, 169, 106, 1);
          }
          // Rosewood Diamond emblem in center
          const d = Math.abs(fx) / 0.82 + Math.abs(fy) / 1.12;
          if (d <= outerDiamond * 0.58) {
            blendPixel(rgba, idx, 181, 43, 53, 1);
          }
          if (d <= innerDiamond * 0.3) {
            blendPixel(rgba, idx, 201, 169, 106, 0.92);
          }
        }
      }
    }
  }
  return encodePng(size, size, rgba);
}

for (const [name, size] of [
  ['apple-touch-icon-180.png', 180],
  ['icon-192.png', 192],
  ['icon-512.png', 512],
]) {
  const outPath = path.join(ICONS_DIR, name);
  fs.writeFileSync(outPath, renderTacticalIcon(size));
  console.log(`Generated ${name} (${size}x${size})`);
}

const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
  <rect width="512" height="512" fill="#09100D"/>
  <circle cx="256" cy="256" r="176" fill="none" stroke="#C9A96A" stroke-opacity="0.24" stroke-width="4"/>
  <g transform="rotate(10 272 256)">
    <rect x="164" y="100" width="212" height="312" rx="22" fill="#15231E" stroke="#C9A96A" stroke-opacity="0.35" stroke-width="4"/>
  </g>
  <rect x="136" y="100" width="212" height="312" rx="22" fill="#F5F1E8"/>
  <rect x="136" y="122" width="10" height="268" fill="#C9A96A"/>
  <path d="M242 184 L300 256 L242 328 L184 256 Z" fill="#B52B35"/>
  <path d="M242 224 L268 256 L242 288 L216 256 Z" fill="#C9A96A"/>
</svg>
`;
fs.writeFileSync(path.join(ICONS_DIR, 'icon.svg'), svg, 'utf8');
console.log('Generated icon.svg');
