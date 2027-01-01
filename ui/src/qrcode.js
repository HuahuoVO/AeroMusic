// 轻量零依赖 ISO/IEC 18004 二维码 SVG 生成器（Byte mode, ECC Level L, Version 1..10）
// 足够容纳酷狗扫码登录链接（约 89 字节，自动选用 Version 5-L）

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
(() => {
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i++) GF_EXP[i] = GF_EXP[i - 255];
})();

const gfMul = (a, b) => (a && b ? GF_EXP[GF_LOG[a] + GF_LOG[b]] : 0);

function rsPoly(ecLen) {
  let p = [1];
  for (let i = 0; i < ecLen; i++) {
    const next = new Array(p.length + 1).fill(0);
    const root = GF_EXP[i];
    for (let j = 0; j < p.length; j++) {
      next[j] ^= p[j];
      next[j + 1] ^= gfMul(p[j], root);
    }
    p = next;
  }
  return p;
}

function rsRemainder(data, ecLen) {
  const gen = rsPoly(ecLen);
  const res = new Uint8Array(data.length + ecLen);
  res.set(data);
  for (let i = 0; i < data.length; i++) {
    const coef = res[i];
    if (coef !== 0) {
      for (let j = 1; j < gen.length; j++) {
        res[i + j] ^= gfMul(gen[j], coef);
      }
    }
  }
  return res.slice(data.length);
}

// [version, dataCodewords, ecPerBlock, numBlocks, alignmentCenters]
const VERSION_SPECS = [
  null,
  [1, 19, 7, 1, []],
  [2, 34, 10, 1, [6, 18]],
  [3, 55, 15, 1, [6, 22]],
  [4, 80, 20, 1, [6, 26]],
  [5, 108, 26, 1, [6, 30]],
  [6, 136, 18, 2, [6, 34]],
  [7, 156, 20, 2, [6, 22, 38]],
  [8, 194, 24, 2, [6, 24, 42]],
  [9, 232, 30, 2, [6, 26, 46]],
  [10, 274, 18, 4, [6, 28, 50]],
];

function bchEncode(val, poly, shift) {
  let d = val << shift;
  const polyLen = poly.toString(2).length;
  while (d.toString(2).length >= polyLen) {
    d ^= poly << (d.toString(2).length - polyLen);
  }
  return (val << shift) | d;
}

function buildMatrix(text) {
  const bytes = new TextEncoder().encode(text);
  let spec = null;
  for (let v = 1; v < VERSION_SPECS.length; v++) {
    const s = VERSION_SPECS[v];
    const ccBits = v >= 10 ? 16 : 8;
    const capBytes = Math.floor((s[1] * 8 - 4 - ccBits) / 8);
    if (bytes.length <= capBytes) {
      spec = s;
      break;
    }
  }
  if (!spec) throw new Error('QR payload too long');

  const [ver, totalData, ecPerBlock, numBlocks, align] = spec;
  const size = 17 + ver * 4;
  const bits = [];
  const pushBits = (val, len) => {
    for (let i = len - 1; i >= 0; i--) bits.push((val >>> i) & 1);
  };

  pushBits(0b0100, 4); // Byte mode
  pushBits(bytes.length, ver >= 10 ? 16 : 8);
  for (const b of bytes) pushBits(b, 8);
  const maxBits = totalData * 8;
  for (let i = 0; i < 4 && bits.length < maxBits; i++) bits.push(0);
  while (bits.length % 8 !== 0) bits.push(0);

  const data = new Uint8Array(totalData);
  for (let i = 0; i < bits.length / 8; i++) {
    let v = 0;
    for (let b = 0; b < 8; b++) v = (v << 1) | bits[i * 8 + b];
    data[i] = v;
  }
  let padIdx = bits.length / 8;
  for (let toggle = 0; padIdx < totalData; toggle ^= 1) {
    data[padIdx++] = toggle ? 0x11 : 0xec;
  }

  // 分块 + RS 纠错 + 交织
  const baseBlock = Math.floor(totalData / numBlocks);
  const extra = totalData % numBlocks;
  const dataBlocks = [];
  const ecBlocks = [];
  let offset = 0;
  for (let b = 0; b < numBlocks; b++) {
    const len = baseBlock + (b >= numBlocks - extra ? 1 : 0);
    const blk = data.slice(offset, offset + len);
    offset += len;
    dataBlocks.push(blk);
    ecBlocks.push(rsRemainder(blk, ecPerBlock));
  }
  const stream = [];
  const maxDataLen = baseBlock + (extra ? 1 : 0);
  for (let i = 0; i < maxDataLen; i++) {
    for (const blk of dataBlocks) if (i < blk.length) stream.push(blk[i]);
  }
  for (let i = 0; i < ecPerBlock; i++) {
    for (const blk of ecBlocks) stream.push(blk[i]);
  }

  const mod = Array.from({ length: size }, () => new Int8Array(size).fill(-1));
  const reserved = Array.from({ length: size }, () => new Uint8Array(size));
  const set = (r, c, v, isRes = true) => {
    if (r < 0 || c < 0 || r >= size || c >= size) return;
    mod[r][c] = v ? 1 : 0;
    if (isRes) reserved[r][c] = 1;
  };

  // Finder patterns + separators
  const drawFinder = (r0, c0) => {
    for (let r = -1; r <= 7; r++) {
      for (let c = -1; c <= 7; c++) {
        const inside = r >= 0 && r <= 6 && c >= 0 && c <= 6;
        const dark =
          inside &&
          (r === 0 || r === 6 || c === 0 || c === 6 || (r >= 2 && r <= 4 && c >= 2 && c <= 4));
        set(r0 + r, c0 + c, dark);
      }
    }
  };
  drawFinder(0, 0);
  drawFinder(0, size - 7);
  drawFinder(size - 7, 0);

  // Alignment patterns
  for (const r of align) {
    for (const c of align) {
      if ((r === 6 && c === 6) || (r === 6 && c === size - 7) || (r === size - 7 && c === 6)) continue;
      for (let dr = -2; dr <= 2; dr++) {
        for (let dc = -2; dc <= 2; dc++) {
          const dark = Math.max(Math.abs(dr), Math.abs(dc)) !== 1;
          set(r + dr, c + dc, dark);
        }
      }
    }
  }

  // Timing patterns
  for (let i = 8; i < size - 8; i++) {
    set(6, i, i % 2 === 0);
    set(i, 6, i % 2 === 0);
  }
  set(size - 8, 8, true);

  // Reserve format info & version info
  for (let i = 0; i < 9; i++) {
    if (reserved[8][i] === 0) reserved[8][i] = 1;
    if (reserved[i][8] === 0) reserved[i][8] = 1;
  }
  for (let i = 0; i < 8; i++) {
    reserved[8][size - 1 - i] = 1;
    reserved[size - 1 - i][8] = 1;
  }
  if (ver >= 7) {
    const vInfo = bchEncode(ver, 0x1f25, 12);
    for (let i = 0; i < 18; i++) {
      const bit = (vInfo >>> i) & 1;
      set(size - 11 + (i % 3), Math.floor(i / 3), bit);
      set(Math.floor(i / 3), size - 11 + (i % 3), bit);
    }
  }

  // Zigzag placement（按竖带序号偶数向上、奇数向下）
  let bitIdx = 0;
  let upward = true;
  const totalBits = stream.length * 8;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let i = 0; i < size; i++) {
      const r = upward ? size - 1 - i : i;
      for (let j = 0; j < 2; j++) {
        const c = right - j;
        if (!reserved[r][c]) {
          let bit = 0;
          if (bitIdx < totalBits) {
            bit = (stream[bitIdx >>> 3] >>> (7 - (bitIdx & 7))) & 1;
            bitIdx++;
          }
          mod[r][c] = bit;
        }
      }
    }
    upward = !upward;
  }

  // 固定使用 Mask 0 还是选惩罚最低？遍历 0..7 选最低惩罚
  const maskFn = [
    (r, c) => (r + c) % 2 === 0,
    (r) => r % 2 === 0,
    (_, c) => c % 3 === 0,
    (r, c) => (r + c) % 3 === 0,
    (r, c) => (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0,
    (r, c) => ((r * c) % 2) + ((r * c) % 3) === 0,
    (r, c) => (((r * c) % 2) + ((r * c) % 3)) % 2 === 0,
    (r, c) => (((r + c) % 2) + ((r * c) % 3)) % 2 === 0,
  ];

  const applyFormat = (grid, m) => {
    const fmt = bchEncode((0b01 << 3) | m, 0x537, 10) ^ 0x5412; // ECC-L = 01
    // 左上副本：bit 14 -> (8,0) .. bit 0 -> (0,8)
    for (let i = 0; i < 15; i++) {
      const bit = (fmt >>> i) & 1;
      if (i < 6) grid[i][8] = bit;
      else if (i < 8) grid[i + 1][8] = bit;
      else grid[size - 15 + i][8] = bit;

      if (i < 8) grid[8][size - i - 1] = bit;
      else if (i < 9) grid[8][15 - i] = bit;
      else grid[8][15 - i - 1] = bit;
    }
  };

  const penalty = (grid) => {
    let score = 0;
    for (let r = 0; r < size; r++) {
      let run = 1;
      for (let c = 1; c < size; c++) {
        if (grid[r][c] === grid[r][c - 1]) run++;
        else { if (run >= 5) score += 3 + (run - 5); run = 1; }
      }
      if (run >= 5) score += 3 + (run - 5);
    }
    for (let c = 0; c < size; c++) {
      let run = 1;
      for (let r = 1; r < size; r++) {
        if (grid[r][c] === grid[r - 1][c]) run++;
        else { if (run >= 5) score += 3 + (run - 5); run = 1; }
      }
      if (run >= 5) score += 3 + (run - 5);
    }
    for (let r = 0; r < size - 1; r++) {
      for (let c = 0; c < size - 1; c++) {
        const s = grid[r][c] + grid[r][c + 1] + grid[r + 1][c] + grid[r + 1][c + 1];
        if (s === 0 || s === 4) score += 3;
      }
    }
    return score;
  };

  let bestGrid = null;
  let bestScore = Infinity;
  for (let m = 0; m < 8; m++) {
    const g = mod.map((row) => new Int8Array(row));
    for (let r = 0; r < size; r++) {
      for (let c = 0; c < size; c++) {
        if (!reserved[r][c] && maskFn[m](r, c)) g[r][c] ^= 1;
      }
    }
    applyFormat(g, m);
    const sc = penalty(g);
    if (sc < bestScore) { bestScore = sc; bestGrid = g; }
  }
  return bestGrid;
}

export function renderQrSvg(text, opts = {}) {
  const grid = buildMatrix(text);
  const size = grid.length;
  const margin = opts.margin ?? 2;
  const total = size + margin * 2;
  const fg = opts.fg || '#111827';
  const bg = opts.bg || '#ffffff';
  let d = '';
  for (let r = 0; r < size; r++) {
    for (let c = 0; c < size; c++) {
      if (grid[r][c] === 1) {
        d += `M${c + margin},${r + margin}h1v1h-1z`;
      }
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${total} ${total}" width="100%" height="100%" shape-rendering="crispEdges"><rect width="${total}" height="${total}" fill="${bg}"/><path d="${d}" fill="${fg}"/></svg>`;
}
