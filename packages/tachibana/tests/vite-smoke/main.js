import { Tachibana } from "@ilyankin/tachibana";

const CRC_TABLE = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  CRC_TABLE[i] = c >>> 0;
}
function crc32(bytes) {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
/** `filler` rows in a second bank make the archive large enough for import workers. */
function makeZip(title, filler) {
  const rows = Array.from({ length: filler }, (_, i) => [`語${i}`, "", null, "", 0, ["x".repeat(600)], i, ""]);
  const entries = {
    "index.json": JSON.stringify({ title, revision: "1", format: 3 }),
    "term_bank_1.json": JSON.stringify([["食べる", "たべる", null, "v1", 0, ["to eat"], 1, ""]]),
    "term_bank_2.json": JSON.stringify(rows),
  };
  const enc = new TextEncoder();
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const [name, content] of Object.entries(entries)) {
    const nb = enc.encode(name);
    const db = enc.encode(content);
    const crc = crc32(db);
    const local = new Uint8Array(30 + nb.length + db.length);
    const lv = new DataView(local.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(4, 20, true);
    lv.setUint32(14, crc, true);
    lv.setUint32(18, db.length, true);
    lv.setUint32(22, db.length, true);
    lv.setUint16(26, nb.length, true);
    local.set(nb, 30);
    local.set(db, 30 + nb.length);
    locals.push(local);
    const central = new Uint8Array(46 + nb.length);
    const cv = new DataView(central.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(4, 20, true);
    cv.setUint16(6, 20, true);
    cv.setUint32(16, crc, true);
    cv.setUint32(20, db.length, true);
    cv.setUint32(24, db.length, true);
    cv.setUint16(28, nb.length, true);
    cv.setUint32(42, offset, true);
    central.set(nb, 46);
    centrals.push(central);
    offset += local.length;
  }
  const centralSize = centrals.reduce((s, c) => s + c.length, 0);
  const eocd = new Uint8Array(22);
  const ev = new DataView(eocd.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(8, centrals.length, true);
  ev.setUint16(10, centrals.length, true);
  ev.setUint32(12, centralSize, true);
  ev.setUint32(16, offset, true);
  const out = new Uint8Array(offset + centralSize + eocd.length);
  let pos = 0;
  for (const c of [...locals, ...centrals, eocd]) {
    out.set(c, pos);
    pos += c.length;
  }
  return out;
}

const out = document.getElementById("out");
try {
  const db = await Tachibana.open({ directory: `vite-smoke-${Date.now()}` });
  await db.install(makeZip("ViteDict", 2000));
  const result = await db.lookupWords({ text: "食べました", position: 0 });
  const term = result.words[0]?.term ?? "NONE";
  await db.close();
  out.textContent = `OK:${term}`;
} catch (err) {
  out.textContent = `ERR:${err?.message ?? String(err)}`;
}
