// Revokes the throwaway development certificates that automatic signing creates on each CI runner.
// Their private keys leave with the runner, so they can't be reused, and Apple caps how many an
// account may hold: without this, builds stop signing once the cap is reached.
import { createPrivateKey, sign } from "node:crypto";
import { readFileSync } from "node:fs";

const { ASC_KEY_PATH, ASC_KEY_ID, ASC_ISSUER_ID } = process.env;
if (!ASC_KEY_PATH || !ASC_KEY_ID || !ASC_ISSUER_ID) throw new Error("Missing App Store Connect key settings");

const b64 = (v) => Buffer.from(typeof v === "string" ? v : JSON.stringify(v)).toString("base64url");
const now = Math.floor(Date.now() / 1000);
const head = b64({ alg: "ES256", kid: ASC_KEY_ID, typ: "JWT" });
const body = b64({ iss: ASC_ISSUER_ID, iat: now, exp: now + 600, aud: "appstoreconnect-v1" });
const key = createPrivateKey(readFileSync(ASC_KEY_PATH));
const sig = sign("sha256", Buffer.from(`${head}.${body}`), { key, dsaEncoding: "ieee-p1363" }).toString(
  "base64url",
);
const auth = { authorization: `Bearer ${head}.${body}.${sig}` };

const api = "https://api.appstoreconnect.apple.com/v1/certificates";
const res = await fetch(`${api}?filter[certificateType]=DEVELOPMENT&limit=200`, { headers: auth });
if (!res.ok) throw new Error(`Listing certificates failed: ${res.status}`);
const { data } = await res.json();
// Only the ones signing created through the API key; certificates made in Xcode or the portal stay.
const ours = data.filter((c) => c.attributes.name === "Apple Development: Created via API");
for (const c of ours) {
  const del = await fetch(`${api}/${c.id}`, { method: "DELETE", headers: auth });
  console.log(`Revoked ${c.id}: ${del.status}`);
}
console.log(`${ours.length} CI development certificate(s) revoked`);
