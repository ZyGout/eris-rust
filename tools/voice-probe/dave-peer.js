// A second call member driven over stdin/stdout, using the same @snazzah/davey binding as Eris.
const Davey = require(require("path").join(process.env.ERIS_NODE_MODULES, "@snazzah/davey"));
const readline = require("readline");
let session;
const rl = readline.createInterface({ input: process.stdin });
const reply = (o) => process.stdout.write(JSON.stringify(o) + "\n");
rl.on("line", async (line) => {
  const m = JSON.parse(line);
  try {
    switch (m.cmd) {
      case "init":
        session = new Davey.DAVESession(Davey.DAVE_PROTOCOL_VERSION, m.user, m.group);
        session.setExternalSender(Buffer.from(m.es, "hex"));
        return reply({ kp: session.getSerializedKeyPackage().toString("hex"), version: Davey.VERSION });
      case "welcome":
        session.processWelcome(Buffer.from(m.welcome, "hex"), m.recognized);
        session.prepareTransition(0, 1);
        return reply({ ready: session.ready, status: session.status });
      case "decrypt":
        return reply({ plain: session.decrypt(m.user, Davey.MediaType.AUDIO, Buffer.from(m.data, "hex")).toString("hex") });
      case "encrypt":
        return reply({ enc: session.encryptOpus(Buffer.from(m.data, "hex")).toString("hex") });
      case "codes":
        return reply({ verification: await session.getVerificationCode(m.user), privacy: session.voicePrivacyCode });
      case "exit":
        reply({}); process.exit(0);
    }
  } catch (e) {
    reply({ error: String(e && e.stack || e) });
  }
});
