// Generates every icon the shell needs from the Fazo mark (assets/icon-source.svg:
// a #0071e3 rounded square with a white check, drawn on a 64-unit grid).
//
//   node scripts/icons.mjs
//
// Output:
//   src-tauri/icons/icon.icns      macOS: Apple grid (824/1024 body, 100 px margin, continuous corners)
//   src-tauri/icons/icon.ico       Windows: 16, 20, 24, 32, 40, 48, 64, 256 rendered one by one
//   src-tauri/icons/*.png          PNG sizes Tauri expects (Windows/Linux look)
//   src-tauri/badges/*.png         Windows taskbar overlay badges 1–9 and 9+ at 16/24/32 px
//   src/icon.svg                   splash mark
//
// Uses @resvg/resvg-js (dev dependency) and macOS `iconutil`.

import { Resvg } from "@resvg/resvg-js";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const icons = join(root, "src-tauri", "icons");
const badges = join(root, "src-tauri", "badges");
mkdirSync(icons, { recursive: true });
mkdirSync(badges, { recursive: true });

const BLUE = "#0071e3";
// The check on the 64-unit grid of the site icon.
const CHECK = [
  [19.2, 33],
  [27.5, 41.3],
  [44.8, 22.6],
];
const CHECK_STROKE = 6;

/** Rounded rect with smoothed ("continuous") corners, after Figma's corner smoothing. */
function squirclePath(x, y, w, h, r, smoothing) {
  const p = Math.min((1 + smoothing) * r, Math.min(w, h) / 2);
  const arcMeasure = 90 * (1 - smoothing);
  const rad = (deg) => (deg * Math.PI) / 180;
  const arc = Math.sin(rad(arcMeasure / 2)) * r * Math.SQRT2;
  const alpha = (90 - arcMeasure) / 2;
  const p3p4 = r * Math.tan(rad(alpha / 2));
  const beta = 45 * smoothing;
  const c = p3p4 * Math.cos(rad(beta));
  const d = c * Math.tan(rad(beta));
  const b = (p - arc - c - d) / 3;
  const a = 2 * b;
  const n = (v) => +v.toFixed(4);
  return [
    `M ${n(x + w - p)} ${n(y)}`,
    `c ${n(a)} 0 ${n(a + b)} 0 ${n(a + b + c)} ${n(d)}`,
    `a ${n(r)} ${n(r)} 0 0 1 ${n(arc)} ${n(arc)}`,
    `c ${n(d)} ${n(c)} ${n(d)} ${n(b + c)} ${n(d)} ${n(a + b + c)}`,
    `L ${n(x + w)} ${n(y + h - p)}`,
    `c 0 ${n(a)} 0 ${n(a + b)} ${n(-d)} ${n(a + b + c)}`,
    `a ${n(r)} ${n(r)} 0 0 1 ${n(-arc)} ${n(arc)}`,
    `c ${n(-c)} ${n(d)} ${n(-(b + c))} ${n(d)} ${n(-(a + b + c))} ${n(d)}`,
    `L ${n(x + p)} ${n(y + h)}`,
    `c ${n(-a)} 0 ${n(-(a + b))} 0 ${n(-(a + b + c))} ${n(-d)}`,
    `a ${n(r)} ${n(r)} 0 0 1 ${n(-arc)} ${n(-arc)}`,
    `c ${n(-d)} ${n(-c)} ${n(-d)} ${n(-(b + c))} ${n(-d)} ${n(-(a + b + c))}`,
    `L ${n(x)} ${n(y + p)}`,
    `c 0 ${n(-a)} 0 ${n(-(a + b))} ${n(d)} ${n(-(a + b + c))}`,
    `a ${n(r)} ${n(r)} 0 0 1 ${n(arc)} ${n(-arc)}`,
    `c ${n(c)} ${n(-d)} ${n(b + c)} ${n(-d)} ${n(a + b + c)} ${n(-d)}`,
    "Z",
  ].join(" ");
}

function checkPath(x, y, size, minStroke = 0) {
  const s = size / 64;
  const pts = CHECK.map(([px, py]) => `${(x + px * s).toFixed(3)} ${(y + py * s).toFixed(3)}`);
  const stroke = Math.max(CHECK_STROKE * s, minStroke);
  return `<path d="M ${pts[0]} L ${pts[1]} L ${pts[2]}" fill="none" stroke="#fff" stroke-width="${stroke.toFixed(3)}" stroke-linecap="round" stroke-linejoin="round"/>`;
}

/** macOS: 1024 canvas, 824 body at 100 px, corner radius 185.4 with continuous corners. */
function macSvg(px) {
  const k = px / 1024;
  const body = 824 * k;
  const off = 100 * k;
  const minStroke = px <= 16 ? 1.5 : px <= 32 ? 2 : 0;
  // Soft shadow as in Apple's macOS icon template (ambient + key light from above).
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${px}" height="${px}" viewBox="0 0 ${px} ${px}">
<defs><filter id="s" x="-20%" y="-20%" width="140%" height="140%">
<feDropShadow dx="0" dy="0" stdDeviation="${(4 * k).toFixed(3)}" flood-color="#000" flood-opacity="0.12"/>
<feDropShadow dx="0" dy="${(12 * k).toFixed(3)}" stdDeviation="${(10 * k).toFixed(3)}" flood-color="#000" flood-opacity="0.15"/>
</filter></defs>
<path d="${squirclePath(off, off, body, body, 185.4 * k, 0.6)}" fill="${BLUE}" filter="url(#s)"/>
${checkPath(off, off, body, minStroke)}
</svg>`;
}

/** Windows/Linux: the site mark (rx 17/64) nearly full-bleed, stroke snapped to whole pixels when small. */
function flatSvg(px) {
  const pad = px >= 256 ? 8 * (px / 256) : px >= 40 ? Math.round(px / 32) : px >= 24 ? 1 : 0;
  const body = px - pad * 2;
  const s = body / 64;
  let stroke = CHECK_STROKE * s;
  if (body <= 64) stroke = Math.max(2, Math.round(stroke));
  const pts = CHECK.map(([x, y]) => `${(pad + x * s).toFixed(3)} ${(pad + y * s).toFixed(3)}`);
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${px}" height="${px}" viewBox="0 0 ${px} ${px}">
<rect x="${pad}" y="${pad}" width="${body}" height="${body}" rx="${(17 * s).toFixed(3)}" fill="${BLUE}"/>
<path d="M ${pts[0]} L ${pts[1]} L ${pts[2]}" fill="none" stroke="#fff" stroke-width="${stroke.toFixed(3)}" stroke-linecap="round" stroke-linejoin="round"/>
</svg>`;
}

function render(svg, fontFiles) {
  const opts = { font: { loadSystemFonts: false, fontFiles: fontFiles ?? [] } };
  return new Resvg(svg, opts).render().asPng();
}

// ---------- macOS .icns ----------
if (process.platform === "darwin") {
  const tmp = mkdtempSync(join(tmpdir(), "fazo-icons-"));
  const set = join(tmp, "icon.iconset");
  mkdirSync(set);
  for (const base of [16, 32, 128, 256, 512]) {
    writeFileSync(join(set, `icon_${base}x${base}.png`), render(macSvg(base)));
    writeFileSync(join(set, `icon_${base}x${base}@2x.png`), render(macSvg(base * 2)));
  }
  execFileSync("iconutil", ["-c", "icns", set, "-o", join(icons, "icon.icns")]);
  writeFileSync(join(icons, "macos-1024.png"), render(macSvg(1024)));
  rmSync(tmp, { recursive: true, force: true });
} else {
  console.warn("icon.icns is only regenerated on macOS (iconutil)");
}

// ---------- Windows .ico (PNG entries, each size drawn on its own) ----------
const icoSizes = [16, 20, 24, 32, 40, 48, 64, 256];
const pngs = icoSizes.map((s) => render(flatSvg(s)));
const header = Buffer.alloc(6);
header.writeUInt16LE(0, 0);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(icoSizes.length, 4);
const dir = Buffer.alloc(16 * icoSizes.length);
let offset = 6 + dir.length;
icoSizes.forEach((s, i) => {
  const o = i * 16;
  dir.writeUInt8(s >= 256 ? 0 : s, o);
  dir.writeUInt8(s >= 256 ? 0 : s, o + 1);
  dir.writeUInt8(0, o + 2);
  dir.writeUInt8(0, o + 3);
  dir.writeUInt16LE(1, o + 4);
  dir.writeUInt16LE(32, o + 6);
  dir.writeUInt32LE(pngs[i].length, o + 8);
  dir.writeUInt32LE(offset, o + 12);
  offset += pngs[i].length;
});
writeFileSync(join(icons, "icon.ico"), Buffer.concat([header, dir, ...pngs]));

// ---------- PNG sizes referenced by tauri.conf.json ----------
writeFileSync(join(icons, "32x32.png"), render(flatSvg(32)));
writeFileSync(join(icons, "128x128.png"), render(flatSvg(128)));
writeFileSync(join(icons, "128x128@2x.png"), render(flatSvg(256)));
writeFileSync(join(icons, "icon.png"), render(flatSvg(512)));

// ---------- Splash mark ----------
writeFileSync(
  join(root, "src", "icon.svg"),
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="17" fill="${BLUE}"/><path d="m19.2 33 8.3 8.3L44.8 22.6" fill="none" stroke="#fff" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/></svg>\n`,
);

// ---------- Windows taskbar overlay badges ----------
const fontCandidates = [
  "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
  "C:\\Windows\\Fonts\\segoeuib.ttf",
  "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
];
const font = fontCandidates.find((f) => existsSync(f));
if (!font) throw new Error("no bold font found for badges");
const RED = "#ff3b30";
for (const label of ["1", "2", "3", "4", "5", "6", "7", "8", "9", "9+"]) {
  for (const px of [16, 24, 32]) {
    const wide = label.length > 1;
    const fontSize = px * (wide ? 0.56 : 0.7);
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${px}" height="${px}" viewBox="0 0 ${px} ${px}">
<circle cx="${px / 2}" cy="${px / 2}" r="${px / 2}" fill="${RED}"/>
<text x="${px / 2}" y="${px / 2}" dy="0.36em" text-anchor="middle" font-family="Arial" font-weight="700" font-size="${fontSize}" fill="#fff" letter-spacing="${wide ? -px * 0.03 : 0}">${label}</text>
</svg>`;
    const name = label === "9+" ? "9plus" : label;
    writeFileSync(join(badges, `${name}-${px}.png`), render(svg, [font]));
  }
}

console.log("icons written");
