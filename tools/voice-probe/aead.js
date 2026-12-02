// Opens the Rust vectors with Node crypto (AES-256-GCM, as Eris) and @stablelib (XChaCha20, as Eris), then writes its own.
const crypto = require("crypto");
const fs = require("fs");
const { XChaCha20Poly1305 } = require(require("path").join(process.env.ERIS_NODE_MODULES, "@stablelib/xchacha20poly1305"));
const [rustFile, nodeFile] = process.argv.slice(2);
const nonceOf = (mode, suffix) => { const n = Buffer.alloc(mode === "aes" ? 12 : 24); suffix.copy(n, 0); return n; };
let opened = 0;
const vectors = JSON.parse(fs.readFileSync(rustFile, "utf8"));
for (const v of vectors) {
  const key = Buffer.from(v.key, "hex"), packet = Buffer.from(v.packet, "hex");
  const header = packet.subarray(0, v.headerLen), suffix = packet.subarray(packet.length - 4);
  const sealed = packet.subarray(v.headerLen, packet.length - 4);
  let plain;
  if (v.mode === "aes") {
    const d = crypto.createDecipheriv("aes-256-gcm", key, nonceOf("aes", suffix));
    d.setAAD(header); d.setAuthTag(sealed.subarray(sealed.length - 16));
    plain = Buffer.concat([d.update(sealed.subarray(0, sealed.length - 16)), d.final()]);
  } else {
    plain = Buffer.from(new XChaCha20Poly1305(key).open(nonceOf("x", suffix), sealed, header));
  }
  if (plain.toString("hex") === v.plain) opened++;
}
console.log("opened " + opened + "/" + vectors.length);
const out = [];
for (const mode of ["aes", "xchacha"]) {
  for (let i = 0; i < 3; i++) {
    const key = crypto.randomBytes(32), plain = crypto.randomBytes(30 + i * 50);
    const header = Buffer.concat([Buffer.from([i ? 0x90 : 0x80, 0x78]), crypto.randomBytes(10), i ? Buffer.from([0xbe, 0xde, 0, 1]) : Buffer.alloc(0)]);
    const suffix = Buffer.alloc(4); suffix.writeUInt32BE(i === 2 ? 0xffffffff : i * 77 + 1);
    let sealed;
    if (mode === "aes") {
      const c = crypto.createCipheriv("aes-256-gcm", key, nonceOf("aes", suffix)); c.setAAD(header);
      sealed = Buffer.concat([c.update(plain), c.final(), c.getAuthTag()]);
    } else {
      sealed = Buffer.from(new XChaCha20Poly1305(key).seal(nonceOf("x", suffix), plain, header));
    }
    out.push({ mode, key: key.toString("hex"), headerLen: header.length, plain: plain.toString("hex"), packet: Buffer.concat([header, sealed, suffix]).toString("hex") });
  }
}
fs.writeFileSync(nodeFile, JSON.stringify(out));
