/**
 * Reproducible pixel-art spritesheet generator for bundled Tap Pet starter packs:
 *  - `default` (atlas v2, 8x11, 192x208 cells -> 1536x2288 PNG): Shiba/Fox companion
 *  - `slime`   (atlas v1, 8x9,  192x208 cells -> 1536x1872 PNG): Emerald Slime enemy
 *
 * Uses only Node.js built-ins (fs, path, zlib) so it requires zero external packages.
 */
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const RESOURCES_DIR = path.resolve(__dirname, "..", "src-tauri", "resources");

const CELL_W = 192;
const CELL_H = 208;
const COLS = 8;

// --- Minimal PNG encoder (RGBA8) ---
const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) {
    c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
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

function makeChunk(type, data) {
  const typeBytes = Buffer.from(type, "ascii");
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.concat([typeBytes, data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(crcBuf), 0);
  return Buffer.concat([len, typeBytes, data, crc]);
}

function encodePng(width, height, rgba) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (stride + 1)] = 0; // filter None
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  }
  const idat = zlib.deflateSync(raw, { level: 6 });

  return Buffer.concat([
    sig,
    makeChunk("IHDR", ihdr),
    makeChunk("IDAT", idat),
    makeChunk("IEND", Buffer.alloc(0)),
  ]);
}

// --- Pixel-art cell painter (draws on a 32x32 logical grid scaled 6x into 192x208) ---
class PixelCell {
  constructor() {
    this.w = 32;
    this.h = 34;
    this.pixels = new Uint8Array(this.w * this.h * 4);
  }

  set(x, y, rgba) {
    const ix = Math.round(x);
    const iy = Math.round(y);
    if (ix < 0 || ix >= this.w || iy < 0 || iy >= this.h) return;
    const idx = (iy * this.w + ix) * 4;
    const a = rgba[3] / 255;
    if (a <= 0) return;
    if (a >= 1 || this.pixels[idx + 3] === 0) {
      this.pixels[idx] = rgba[0];
      this.pixels[idx + 1] = rgba[1];
      this.pixels[idx + 2] = rgba[2];
      this.pixels[idx + 3] = rgba[3];
    } else {
      const inv = 1 - a;
      this.pixels[idx] = Math.round(rgba[0] * a + this.pixels[idx] * inv);
      this.pixels[idx + 1] = Math.round(rgba[1] * a + this.pixels[idx + 1] * inv);
      this.pixels[idx + 2] = Math.round(rgba[2] * a + this.pixels[idx + 2] * inv);
      this.pixels[idx + 3] = Math.min(255, Math.round(rgba[3] + this.pixels[idx + 3] * inv));
    }
  }

  rect(x, y, w, h, rgba) {
    for (let dy = 0; dy < h; dy++) {
      for (let dx = 0; dx < w; dx++) {
        this.set(x + dx, y + dy, rgba);
      }
    }
  }

  ellipse(cx, cy, rx, ry, rgba) {
    for (let y = Math.floor(cy - ry); y <= Math.ceil(cy + ry); y++) {
      for (let x = Math.floor(cx - rx); x <= Math.ceil(cx + rx); x++) {
        const nx = (x - cx) / rx;
        const ny = (y - cy) / ry;
        if (nx * nx + ny * ny <= 1.0) {
          this.set(x, y, rgba);
        }
      }
    }
  }

  blitInto(sheetRgba, sheetW, col, row, flipX = false) {
    const scale = 6;
    const ox = col * CELL_W;
    const oy = row * CELL_H + 4; // 34*6 = 204, centered in 208
    for (let py = 0; py < this.h; py++) {
      for (let px = 0; px < this.w; px++) {
        const sx = flipX ? this.w - 1 - px : px;
        const sIdx = (py * this.w + sx) * 4;
        const a = this.pixels[sIdx + 3];
        if (a === 0) continue;
        const r = this.pixels[sIdx];
        const g = this.pixels[sIdx + 1];
        const b = this.pixels[sIdx + 2];
        for (let sy = 0; sy < scale; sy++) {
          const dy = oy + py * scale + sy;
          for (let kx = 0; kx < scale; kx++) {
            const dx = ox + px * scale + kx;
            const dIdx = (dy * sheetW + dx) * 4;
            sheetRgba[dIdx] = r;
            sheetRgba[dIdx + 1] = g;
            sheetRgba[dIdx + 2] = b;
            sheetRgba[dIdx + 3] = a;
          }
        }
      }
    }
  }
}

// --- Companion ("default"): Shiba/Fox Pet (atlas v2, 8x11) ---
function drawShibaFrame(row, col) {
  const c = new PixelCell();
  const phase = (col / COLS) * Math.PI * 2;

  const SHADOW = [20, 24, 38, 90];
  const OUTLINE = [58, 36, 26, 255];
  const FUR = [238, 156, 72, 255];
  const FUR_DARK = [204, 118, 46, 255];
  const CREAM = [252, 236, 210, 255];
  const EAR_INNER = [245, 178, 165, 255];
  const COLLAR = [224, 68, 88, 255];
  const BELL = [255, 218, 86, 255];
  const EYE = [32, 28, 36, 255];
  const CHEEK = [246, 138, 138, 180];
  const SLASH = [255, 238, 140, 235];
  const SPARKLE = [255, 244, 150, 255];
  const CHARGE_GLOW = [100, 210, 255, 130];
  const TELEGRAPH_TINT = [255, 96, 96, 130];

  let bobY = 0;
  let shiftX = 0;
  let legPhase = 0;
  let wavePaw = false;
  let slash = false;
  let charging = false;
  let telegraph = false;
  let defeated = false;
  let victory = false;
  let waiting = false;
  let eyeDx = 0;
  let eyeDy = 0;
  let blink = row === 0 && col === 6;

  // Codex/Petdex row contract (matches spriteMapper.ts & sim/rpg.rs):
  // 0: idle/resting, 1: running-right, 2: running-left, 3: waving/victory,
  // 4: jumping/attacking, 5: failed/defeated, 6: waiting/loot_waiting,
  // 7: charging/charging_skill, 8: boss-telegraph, 9: look-up, 10: look-side
  if (row === 0) {
    bobY = Math.round(Math.sin(phase) * 0.8);
  } else if (row === 1 || row === 2) {
    bobY = -Math.abs(Math.round(Math.sin(phase * 2) * 1.6));
    legPhase = Math.round(Math.sin(phase * 2) * 2);
  } else if (row === 3) {
    bobY = -Math.round(Math.abs(Math.sin(phase)) * 2);
    wavePaw = true;
    victory = true;
  } else if (row === 4) {
    bobY = -Math.round(Math.sin((col / (COLS - 1)) * Math.PI) * 5);
    shiftX = col >= 2 && col <= 5 ? 3 : 0;
    slash = col >= 3 && col <= 6;
  } else if (row === 5) {
    defeated = true;
    bobY = 3;
  } else if (row === 6) {
    waiting = true;
    bobY = Math.round(Math.sin(phase) * 1.0);
  } else if (row === 7) {
    charging = true;
    shiftX = col % 2 === 0 ? -1 : 1;
  } else if (row === 8) {
    telegraph = col % 2 === 0;
    shiftX = col % 2 === 0 ? -2 : 1;
  } else if (row === 9) {
    // v2: look up
    eyeDy = -1;
    bobY = Math.round(Math.sin(phase) * 0.5);
  } else if (row === 10) {
    // v2: look side
    eyeDx = 1;
    bobY = Math.round(Math.sin(phase) * 0.5);
  }

  // Ground shadow
  c.ellipse(16, 31, defeated ? 8 : 7, 1.8, SHADOW);

  const bx = 16 + shiftX;
  const by = 22 + bobY;

  // Tail (wagging)
  const tailWag = Math.round(Math.sin(phase * 2) * 1.5);
  c.ellipse(bx - 7, by + 1 + tailWag, 3.2, 2.2, OUTLINE);
  c.ellipse(bx - 7, by + 1 + tailWag, 2.3, 1.4, FUR);
  c.set(bx - 9, by + tailWag, CREAM);

  // Body
  c.ellipse(bx, by + 2, 6.2, defeated ? 4.2 : 5.2, OUTLINE);
  c.ellipse(bx, by + 2, 5.2, defeated ? 3.2 : 4.2, FUR);
  c.ellipse(bx + 1, by + 3, 3.4, 2.6, CREAM);

  // Legs
  if (!defeated) {
    c.rect(bx - 4 + legPhase, by + 5, 2, 3, OUTLINE);
    c.rect(bx - 4 + legPhase, by + 5, 2, 2, FUR_DARK);
    c.rect(bx + 2 - legPhase, by + 5, 2, 3, OUTLINE);
    c.rect(bx + 2 - legPhase, by + 5, 2, 2, CREAM);
  }

  // Collar + golden bell
  c.rect(bx - 4, by - 1, 8, 2, COLLAR);
  c.rect(bx, by, 2, 2, BELL);

  // Head
  const hy = by - 6;
  // Ears
  c.rect(bx - 6, hy - 7, 3, 4, OUTLINE);
  c.rect(bx - 5, hy - 6, 2, 3, FUR);
  c.set(bx - 5, hy - 5, EAR_INNER);

  c.rect(bx + 3, hy - 7, 3, 4, OUTLINE);
  c.rect(bx + 3, hy - 6, 2, 3, FUR);
  c.set(bx + 4, hy - 5, EAR_INNER);

  // Head silhouette & fur
  c.ellipse(bx, hy, 7.2, 6.0, OUTLINE);
  c.ellipse(bx, hy, 6.2, 5.0, FUR);
  // Cream muzzle/cheeks
  c.ellipse(bx, hy + 2, 4.8, 2.8, CREAM);
  c.set(bx - 4, hy + 1, CHEEK);
  c.set(bx + 4, hy + 1, CHEEK);

  // Eyes
  if (defeated || blink) {
    c.rect(bx - 4, hy - 1, 2, 1, EYE);
    c.rect(bx + 2, hy - 1, 2, 1, EYE);
  } else if (telegraph) {
    c.set(bx - 4, hy - 2, EYE);
    c.set(bx - 3, hy - 1, EYE);
    c.set(bx - 4, hy, EYE);
    c.set(bx + 3, hy - 2, EYE);
    c.set(bx + 2, hy - 1, EYE);
    c.set(bx + 3, hy, EYE);
  } else if (victory || wavePaw) {
    // Happy ^ ^ eyes
    c.set(bx - 4, hy - 1, EYE);
    c.set(bx - 3, hy - 2, EYE);
    c.set(bx - 2, hy - 1, EYE);
    c.set(bx + 2, hy - 1, EYE);
    c.set(bx + 3, hy - 2, EYE);
    c.set(bx + 4, hy - 1, EYE);
  } else {
    c.rect(bx - 4 + eyeDx, hy - 2 + eyeDy, 2, 2, EYE);
    c.rect(bx + 2 + eyeDx, hy - 2 + eyeDy, 2, 2, EYE);
    c.set(bx - 4 + eyeDx, hy - 2 + eyeDy, [255, 255, 255, 255]);
    c.set(bx + 2 + eyeDx, hy - 2 + eyeDy, [255, 255, 255, 255]);
  }

  // Nose
  c.rect(bx - 1, hy + 1, 2, 1, OUTLINE);

  // Waving paw
  if (wavePaw) {
    const pawY = hy + 2 - Math.round(Math.sin(phase * 2) * 1.5);
    c.rect(bx + 6, pawY, 3, 3, OUTLINE);
    c.rect(bx + 6, pawY, 2, 2, CREAM);
  }

  // Attack slash arc
  if (slash) {
    for (let i = -4; i <= 4; i++) {
      c.set(bx + 9 - Math.abs(i) * 0.5, by - 2 + i, SLASH);
      c.set(bx + 10 - Math.abs(i) * 0.5, by - 2 + i, [255, 255, 255, 220]);
    }
  }

  // Victory / waiting sparkles
  if (victory || waiting) {
    const sy = hy - 9 + (col % 2);
    c.set(bx - 7, sy, SPARKLE);
    c.set(bx + 7, sy + 1, SPARKLE);
    c.set(bx, sy - 2, SPARKLE);
  }

  // Charging aura
  if (charging) {
    c.ellipse(bx, by - 2, 8.0, 9.0, CHARGE_GLOW);
  }

  // Boss telegraph flash overlay
  if (telegraph) {
    c.ellipse(bx, by - 2, 7.5, 8.5, TELEGRAPH_TINT);
  }

  // Unflipped art faces right; flip row 2 (running-left) to face left.
  return { cell: c, flipX: row === 2 };
}

// --- Starter Enemy ("slime"): Emerald Slime (atlas v1, 8x9) ---
function drawSlimeFrame(row, col) {
  const c = new PixelCell();
  const phase = (col / COLS) * Math.PI * 2;

  const SHADOW = [20, 32, 26, 95];
  const OUTLINE = [22, 76, 52, 255];
  const BODY = [66, 206, 134, 240];
  const BODY_DARK = [42, 160, 102, 245];
  const HIGHLIGHT = [184, 252, 214, 230];
  const EYE = [24, 34, 30, 255];
  const TELEGRAPH_TINT = [255, 110, 110, 130];
  const CHARGE_GLOW = [100, 210, 255, 120];
  const SPLASH = [148, 246, 192, 230];

  let squishX = 0;
  let squishY = 0;
  let bobY = 0;
  let shiftX = 0;
  let charging = false;
  let telegraph = false;
  let defeated = false;

  // Codex/Petdex row contract (matches spriteMapper.ts & sim/rpg.rs):
  // 0: idle/resting, 1: running-right, 2: running-left, 3: waving/victory,
  // 4: jumping/attacking, 5: failed/defeated, 6: waiting/loot_waiting,
  // 7: charging/charging_skill, 8: boss-telegraph
  if (row === 0 || row === 6) {
    squishX = Math.sin(phase) * 0.9;
    squishY = -Math.sin(phase) * 0.8;
  } else if (row === 1 || row === 2) {
    bobY = -Math.abs(Math.round(Math.sin(phase * 2) * 3));
    squishX = bobY < -1 ? -1.0 : 1.0;
    squishY = bobY < -1 ? 1.0 : -0.8;
  } else if (row === 3) {
    bobY = -Math.abs(Math.round(Math.sin(phase * 2) * 2.5));
  } else if (row === 4) {
    bobY = -Math.round(Math.sin((col / (COLS - 1)) * Math.PI) * 5);
    shiftX = col >= 2 && col <= 5 ? 3 : 0;
    squishX = 1.5;
  } else if (row === 5) {
    defeated = true;
    squishX = 3.0;
    squishY = -3.0;
    bobY = 4;
  } else if (row === 7) {
    charging = true;
    squishX = Math.sin(phase * 2) * 1.4;
    squishY = -Math.sin(phase * 2) * 1.2;
  } else if (row === 8) {
    shiftX = col % 2 === 0 ? -2 : 1;
    telegraph = col % 2 === 0;
  }

  const cx = 16 + shiftX;
  const cy = 23 + bobY;
  const rx = 8.2 + squishX;
  const ry = Math.max(3.0, 6.8 + squishY);

  c.ellipse(16, 31, rx * 0.9, 1.8, SHADOW);

  // Slime dome
  c.ellipse(cx, cy, rx, ry, OUTLINE);
  c.ellipse(cx, cy, rx - 1.1, ry - 1.1, BODY);
  c.ellipse(cx, cy + 2, rx - 2.0, Math.max(1.5, ry - 3.2), BODY_DARK);

  // Glossy specular highlight
  if (!defeated) {
    c.ellipse(cx - 3, cy - 2.5, 2.0, 1.2, HIGHLIGHT);
    c.set(cx - 1, cy - 3.5, HIGHLIGHT);
  }

  // Eyes
  if (defeated) {
    c.rect(cx - 4, cy, 2, 1, EYE);
    c.rect(cx + 2, cy, 2, 1, EYE);
  } else if (telegraph) {
    c.set(cx - 3, cy - 1, EYE);
    c.set(cx - 2, cy, EYE);
    c.set(cx + 3, cy - 1, EYE);
    c.set(cx + 2, cy, EYE);
  } else {
    c.rect(cx - 4, cy - 1, 2, 2, EYE);
    c.rect(cx + 2, cy - 1, 2, 2, EYE);
    c.set(cx - 4, cy - 1, [255, 255, 255, 255]);
    c.set(cx + 2, cy - 1, [255, 255, 255, 255]);
  }

  // Attack droplets (row 4 = attacking)
  if (row === 4 && col >= 3 && col <= 6) {
    c.ellipse(cx + 9, cy - 1, 1.5, 1.5, SPLASH);
    c.set(cx + 11, cy + 1, SPLASH);
  }

  if (charging) {
    c.ellipse(cx, cy, rx + 0.8, ry + 0.8, CHARGE_GLOW);
  }

  if (telegraph) {
    c.ellipse(cx, cy, rx, ry, TELEGRAPH_TINT);
  }

  // Unflipped art faces right; flip row 2 (running-left) to face left.
  return { cell: c, flipX: row === 2 };
}

function generatePack({ dirName, manifest, rows, drawFrame }) {
  const outDir = path.join(RESOURCES_DIR, dirName);
  fs.mkdirSync(outDir, { recursive: true });

  const sheetW = COLS * CELL_W;
  const sheetH = rows * CELL_H;
  const rgba = Buffer.alloc(sheetW * sheetH * 4);

  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < COLS; col++) {
      const { cell, flipX } = drawFrame(row, col);
      cell.blitInto(rgba, sheetW, col, row, flipX);
    }
  }

  const png = encodePng(sheetW, sheetH, rgba);
  fs.writeFileSync(path.join(outDir, manifest.sprite_file), png);
  fs.writeFileSync(
    path.join(outDir, "pet.json"),
    JSON.stringify(manifest, null, 2) + "\n",
    "utf8",
  );
  console.log(
    `Generated ${dirName}: ${sheetW}x${sheetH} (${(png.length / 1024).toFixed(1)} KB)`,
  );
}

generatePack({
  dirName: "default-pet",
  rows: 11,
  drawFrame: drawShibaFrame,
  manifest: {
    slug: "default",
    display_name: "Tap Pet",
    atlas_version: 2,
    sprite_file: "spritesheet.png",
    kind: "companion",
    cell_width: CELL_W,
    cell_height: CELL_H,
    columns: COLS,
    rows: 11,
  },
});

generatePack({
  dirName: "slime-enemy",
  rows: 9,
  drawFrame: drawSlimeFrame,
  manifest: {
    slug: "slime",
    display_name: "Emerald Slime",
    atlas_version: 1,
    sprite_file: "spritesheet.png",
    kind: "enemy",
    cell_width: CELL_W,
    cell_height: CELL_H,
    columns: COLS,
    rows: 9,
  },
});

function generateSquareLogo(size, outPath) {
  const { cell } = drawShibaFrame(0, 0);
  const rgba = Buffer.alloc(size * size * 4);
  const scale = Math.max(1, Math.floor(size / Math.max(cell.w, cell.h)));
  const ox = Math.floor((size - cell.w * scale) / 2);
  const oy = Math.floor((size - cell.h * scale) / 2);

  for (let py = 0; py < cell.h; py++) {
    for (let px = 0; px < cell.w; px++) {
      const sIdx = (py * cell.w + px) * 4;
      const a = cell.pixels[sIdx + 3];
      if (a === 0) continue;
      for (let sy = 0; sy < scale; sy++) {
        const dy = oy + py * scale + sy;
        if (dy < 0 || dy >= size) continue;
        for (let sx = 0; sx < scale; sx++) {
          const dx = ox + px * scale + sx;
          if (dx < 0 || dx >= size) continue;
          const dIdx = (dy * size + dx) * 4;
          rgba[dIdx] = cell.pixels[sIdx];
          rgba[dIdx + 1] = cell.pixels[sIdx + 1];
          rgba[dIdx + 2] = cell.pixels[sIdx + 2];
          rgba[dIdx + 3] = a;
        }
      }
    }
  }

  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  const png = encodePng(size, size, rgba);
  fs.writeFileSync(outPath, png);
  console.log(`Generated ${path.relative(__dirname, outPath)}: ${size}x${size} (${png.length} B)`);
}

generateSquareLogo(150, path.join(__dirname, "icons", "Square150x150Logo.png"));
generateSquareLogo(44, path.join(__dirname, "icons", "Square44x44Logo.png"));
