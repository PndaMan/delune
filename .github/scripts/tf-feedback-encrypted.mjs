// TestFlight feedback for delune, fetched in CI and read only on the owner's machine.
//
//   node tf-feedback-encrypted.mjs fetch   (CI) downloads the app's tester screenshot and crash submissions into OUT
//   node tf-feedback-encrypted.mjs list D  (orca) prints one line per submission from D/index.json
//
// fetch writes OUT/<createdDate>_<kind>_<id>/{meta.json,comment.txt,screenshot-N.png|jpg,crash.txt} and
// OUT/index.json. The workflow then encrypts OUT with age before anything leaves the runner, because the repo is
// public: the log gets totals only, never feedback text, and the JWT is masked.
// Read-only (App Store Connect GET requests). Tester names and emails are never requested.
// The App Store Connect code is adapted from #82's .github/scripts/tf-feedback.mjs.
//
// Env for fetch: P8, KEY_ID, ISSUER (the key), OUT, BUNDLE (default com.pndaman.delune), SINCE_DAYS (default 30).
import { createPrivateKey, sign } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export const API = "https://api.appstoreconnect.apple.com";

// Attributes asked for. No email, no tester relationship: nothing that names a tester leaves Apple.
export const FIELDS = "createdDate,comment,deviceModel,osVersion,locale,timeZone,architecture,connectionType," +
  "appUptimeInMilliseconds,batteryPercentage,screenWidthInPoints,screenHeightInPoints,deviceFamily,buildBundleId,build";
export const KINDS = [
  { kind: "screenshot", path: "betaFeedbackScreenshotSubmissions", extra: "screenshots" },
  { kind: "crash", path: "betaFeedbackCrashSubmissions", extra: "crashLog" },
];

export class FetchError extends Error {}

export function checkEnv(env) {
  const P8 = (env.P8 ?? "").replace(/\\n/g, "\n");
  if (!P8.includes("BEGIN PRIVATE KEY")) throw new FetchError("The App Store Connect private key secret is empty or not a .p8 key");
  if (!/^[A-Z0-9]{10}$/.test(env.KEY_ID ?? "")) throw new FetchError("The App Store Connect key id secret should be 10 uppercase letters/digits");
  if (!/^[0-9a-f-]{36}$/.test(env.ISSUER ?? "")) throw new FetchError("The App Store Connect issuer id secret should be a UUID");
  if (!env.OUT) throw new FetchError("OUT is not set");
  const bundle = env.BUNDLE || "com.pndaman.delune";
  if (!/^[A-Za-z0-9.-]+$/.test(bundle)) throw new FetchError("BUNDLE is not a bundle id");
  const days = Number(env.SINCE_DAYS || 30);
  if (!Number.isFinite(days) || days <= 0 || days > 90) throw new FetchError("SINCE_DAYS should be 1 to 90");
  return { P8, keyId: env.KEY_ID, issuer: env.ISSUER, out: env.OUT, bundle, days };
}

export function makeJwt({ P8, keyId, issuer }, nowSec = Math.floor(Date.now() / 1000)) {
  let key;
  try { key = createPrivateKey(P8); } catch { throw new FetchError("The App Store Connect private key could not be parsed"); }
  const b64 = (v) => Buffer.from(JSON.stringify(v)).toString("base64url");
  const head = b64({ alg: "ES256", kid: keyId, typ: "JWT" });
  const body = b64({ iss: issuer, iat: nowSec, exp: nowSec + 1200, aud: "appstoreconnect-v1" });
  const sig = sign("sha256", Buffer.from(`${head}.${body}`), { key, dsaEncoding: "ieee-p1363" }).toString("base64url");
  return `${head}.${body}.${sig}`;
}

export const safe = (s) => String(s ?? "").replace(/[^A-Za-z0-9._-]/g, "-");

// The fields kept from one submission. Anything Apple adds later is dropped, not passed through.
export function shape(kind, d, build) {
  const a = d.attributes ?? {};
  return {
    id: String(d.id), kind, createdDate: a.createdDate ?? null, build: build ?? null,
    buildBundleId: a.buildBundleId ?? null, deviceModel: a.deviceModel ?? null, deviceFamily: a.deviceFamily ?? null,
    osVersion: a.osVersion ?? null, locale: a.locale ?? null, timeZone: a.timeZone ?? null,
    connectionType: a.connectionType ?? null, batteryPercentage: a.batteryPercentage ?? null,
    appUptimeInMilliseconds: a.appUptimeInMilliseconds ?? null,
    screen: a.screenWidthInPoints ? `${a.screenWidthInPoints}x${a.screenHeightInPoints}` : null,
    comment: typeof a.comment === "string" ? a.comment : "",
    folder: `${safe(a.createdDate).slice(0, 19)}_${kind}_${safe(d.id).slice(0, 40)}`,
    screenshotFiles: [],
  };
}

const logText = (json) => {
  const data = Array.isArray(json?.data) ? json.data[0] : json?.data;
  const text = data?.attributes?.logText;
  return typeof text === "string" && text.length > 0 ? text : null;
};

// fetchFn is injected so the tests can run without the network.
export async function collect(cfg, { fetchFn = fetch, jwt, write = true } = {}) {
  const auth = { authorization: `Bearer ${jwt}` };
  const since = Date.now() - cfg.days * 86400e3;
  async function get(pathOrUrl) {
    const url = pathOrUrl.startsWith("https://") ? pathOrUrl : API + pathOrUrl;
    if (!url.startsWith(API + "/")) throw new FetchError("refusing to send the token outside App Store Connect");
    const res = await fetchFn(url, { headers: auth });
    if (res.status === 401) throw new FetchError("Apple rejected the key (key id, issuer id and .p8 don't match)");
    if (!res.ok) throw new FetchError(`App Store Connect returned ${res.status} for ${new URL(url).pathname}`);
    return res.json();
  }
  async function tryGet(path) {
    try {
      const res = await fetchFn(API + path, { headers: auth });
      return res.ok ? await res.json() : null;
    } catch { return null; }
  }
  async function crashLog(id) {
    const sid = encodeURIComponent(id);
    const related = await tryGet(`/v1/betaFeedbackCrashSubmissions/${sid}/crashLog?fields[betaCrashLogs]=logText`);
    if (logText(related)) return logText(related);
    const rel = await tryGet(`/v1/betaFeedbackCrashSubmissions/${sid}/relationships/crashLog`);
    const logId = rel?.data?.id;
    if (typeof logId !== "string" || !/^[A-Za-z0-9_-]{1,200}$/.test(logId)) return null;
    return logText(await tryGet(`/v1/betaCrashLogs/${encodeURIComponent(logId)}?fields[betaCrashLogs]=logText`));
  }

  const apps = await get(`/v1/apps?filter[bundleId]=${encodeURIComponent(cfg.bundle)}&fields[apps]=bundleId`);
  const app = (apps.data ?? []).find((a) => a.attributes?.bundleId === cfg.bundle);
  if (!app) throw new FetchError("The key can't see the app");

  const index = [];
  for (const { kind, path, extra } of KINDS) {
    const builds = new Map();
    let next = `/v1/apps/${encodeURIComponent(app.id)}/${path}?limit=200&sort=-createdDate&include=build` +
      `&fields[${path}]=${FIELDS},${extra}&fields[builds]=version`;
    for (let page = 0; next && page < 10; page++) {
      const res = await get(next);
      for (const inc of res.included ?? []) if (inc.type === "builds") builds.set(inc.id, inc.attributes?.version);
      let older = false;
      for (const d of res.data ?? []) {
        if (!(Date.parse(d.attributes?.createdDate ?? "") >= since)) { older = true; continue; }
        const meta = shape(kind, d, builds.get(d.relationships?.build?.data?.id));
        const dir = join(cfg.out, meta.folder);
        if (write) mkdirSync(dir, { recursive: true });
        if (write) writeFileSync(join(dir, "comment.txt"), meta.comment + "\n");
        for (const [i, s] of (d.attributes?.screenshots ?? []).entries()) {
          const url = s?.url;
          if (typeof url !== "string" || !url.startsWith("https://")) continue;
          const img = await fetchFn(url); // pre-signed CDN link: fetched without the token
          if (!img.ok) continue;
          const file = `screenshot-${i + 1}.${(img.headers.get("content-type") ?? "").includes("png") ? "png" : "jpg"}`;
          if (write) writeFileSync(join(dir, file), Buffer.from(await img.arrayBuffer()));
          meta.screenshotFiles.push(file);
        }
        if (kind === "crash") {
          const text = await crashLog(d.id); // a tester device's report: untrusted text, kept as a file only
          meta.crashLog = Boolean(text);
          if (text && write) writeFileSync(join(dir, "crash.txt"), text);
        }
        if (write) writeFileSync(join(dir, "meta.json"), JSON.stringify(meta, null, 2) + "\n");
        index.push(meta);
      }
      const nextUrl = res.links?.next;
      next = older || typeof nextUrl !== "string" ? null : nextUrl;
    }
  }
  index.sort((x, y) => String(y.createdDate).localeCompare(String(x.createdDate)));
  if (write) writeFileSync(join(cfg.out, "index.json"), JSON.stringify(index, null, 2) + "\n");
  return { index, since };
}

// The only line fetch prints: counts, nothing a tester wrote.
export function totalsLine(index, since) {
  const n = (k) => index.filter((m) => m.kind === k).length;
  return `${n("screenshot")} screenshot and ${n("crash")} crash submission(s) since ${new Date(since).toISOString().slice(0, 10)}`;
}

// Tester text reaches a terminal: drop control characters so a comment can't send escape sequences.
export const clean = (s) => String(s ?? "").replace(/[\u0000-\u001f\u007f-\u009f​-‏‪-‮⁦-⁩]/g, " ");

export function listLines(index, dir) {
  return index.map((m) => {
    const first = clean(String(m.comment ?? "").split(/\r?\n/).find((l) => l.trim()) ?? "").trim().slice(0, 100);
    const shots = (m.screenshotFiles ?? []).map((f) => join(dir, safe(m.folder), safe(f)));
    const what = first || (m.kind === "crash" ? "(crash, no comment)" : "(no comment)");
    const extra = m.kind === "crash" ? [m.crashLog ? join(dir, safe(m.folder), "crash.txt") : "(no crash log)"] : [];
    return [String(m.createdDate ?? "").slice(0, 16).replace("T", " "), clean(m.build ?? "?"), m.kind, what,
      ...shots, ...extra].join("  ");
  });
}

async function main() {
  const [cmd = "fetch", arg] = process.argv.slice(2);
  if (cmd === "list") {
    if (!arg) throw new FetchError("usage: list <dir>");
    const index = JSON.parse(readFileSync(join(arg, "index.json"), "utf8"));
    for (const line of listLines(index, arg)) console.log(line);
    return;
  }
  if (cmd !== "fetch") throw new FetchError(`unknown command ${cmd}`);
  const cfg = checkEnv(process.env);
  const jwt = makeJwt(cfg);
  console.log(`::add-mask::${jwt}`);
  mkdirSync(cfg.out, { recursive: true, mode: 0o700 });
  const { index, since } = await collect(cfg, { jwt });
  const line = totalsLine(index, since);
  console.log(line);
  if (process.env.GITHUB_STEP_SUMMARY) writeFileSync(process.env.GITHUB_STEP_SUMMARY, line + "\n", { flag: "a" });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((e) => {
    // FetchError messages are ours and hold no feedback. Anything else is reduced to its type.
    console.log(`::error::${e instanceof FetchError ? e.message : `failed: ${e?.name ?? "error"}`}`);
    process.exit(1);
  });
}
