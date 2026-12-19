// Downloads TestFlight beta feedback (screenshot and crash submissions) for every app this App Store Connect key can
// see, into OUT/<bundle id>/<submission>/: meta.json, comment.txt, screenshot-N.png|jpg, and crash.txt for crashes.
// Writes OUT/index.json (one entry per submission) and OUT/apps.json (apps seen, and wanted bundles it can't see).
// Read-only (App Store Connect GET requests). The JWT stays in memory and is masked. Tester names and emails are never
// requested. Adapted from Shutta's .github/scripts/tf-feedback.mjs.
//
// Apps are listed from App Store Connect on every run, so a new app is picked up with no change here.
//
// Env: P8, KEY_ID, ISSUER (the key), OUT, BUNDLES (optional comma list to report as missing when not visible),
// SINCE (ISO date; empty = SINCE_DAYS back, default 7), PUBLIC_LOG=1 (public repo: the log and job summary get only
// totals, never app names or feedback; the per-app table goes to OUT/summary.md), OWNER_EMAIL_SHA256 (sha256 of the
// owner's lowercased tester email: submissions from that address get fromOwner true; no email is ever written out).
import { createHash, createPrivateKey, sign } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const { KEY_ID, ISSUER, OUT, BUNDLES, SINCE, SINCE_DAYS } = process.env;
const P8 = (process.env.P8 ?? "").replace(/\\n/g, "\n");
const fail = (m) => { console.log(`::error::${m}`); process.exit(1); };
if (!P8.includes("BEGIN PRIVATE KEY")) fail("The App Store Connect private key secret is empty or not a .p8 key");
if (!/^[A-Z0-9]{10}$/.test(KEY_ID ?? "")) fail("The App Store Connect key id secret should be 10 uppercase letters/digits");
if (!/^[0-9a-f-]{36}$/.test(ISSUER ?? "")) fail("The App Store Connect issuer id secret should be a UUID");
if (!OUT) fail("OUT is not set");
const wanted = (BUNDLES ?? "").split(",").map((s) => s.trim()).filter(Boolean);
for (const b of wanted) if (!/^[A-Za-z0-9.-]+$/.test(b)) fail(`not a bundle id: ${b}`);
const days = Number(SINCE_DAYS || 7);
const since = SINCE ? Date.parse(SINCE) : Date.now() - days * 86400e3;
if (Number.isNaN(since)) fail("since must be an ISO date like 2026-11-20");

const API = "https://api.appstoreconnect.apple.com";
const b64 = (v) => Buffer.from(JSON.stringify(v)).toString("base64url");
let key;
try { key = createPrivateKey(P8); } catch { fail("The App Store Connect private key could not be parsed"); }
const now = Math.floor(Date.now() / 1000);
const head = b64({ alg: "ES256", kid: KEY_ID, typ: "JWT" });
const body = b64({ iss: ISSUER, iat: now, exp: now + 1200, aud: "appstoreconnect-v1" });
const sig = sign("sha256", Buffer.from(`${head}.${body}`), { key, dsaEncoding: "ieee-p1363" }).toString("base64url");
const jwt = `${head}.${body}.${sig}`;
console.log(`::add-mask::${jwt}`);

async function get(pathOrUrl) {
  const url = pathOrUrl.startsWith("https://") ? pathOrUrl : API + pathOrUrl;
  if (!url.startsWith(API + "/")) fail("refusing to send the token outside App Store Connect");
  const res = await fetch(url, { headers: { authorization: `Bearer ${jwt}` } });
  if (res.status === 401) fail("Apple rejected the key (key id, issuer id and .p8 don't match)");
  if (res.status === 403) return { forbidden: true };
  if (!res.ok) fail(`App Store Connect returned ${res.status} for ${new URL(url).pathname}`);
  return res.json();
}
async function tryGet(path) {
  try {
    const res = await fetch(API + path, { headers: { authorization: `Bearer ${jwt}` } });
    let json = null;
    try { json = await res.json(); } catch { json = null; }
    return { status: res.status, json };
  } catch { return { status: 0, json: null }; }
}
const logText = (json) => {
  const data = Array.isArray(json?.data) ? json.data[0] : json?.data;
  const text = data?.attributes?.logText;
  return typeof text === "string" && text.length > 0 ? text : null;
};
async function crashLog(id) {
  const sid = encodeURIComponent(id);
  const tried = [];
  const related = await tryGet(`/v1/betaFeedbackCrashSubmissions/${sid}/crashLog?fields[betaCrashLogs]=logText`);
  tried.push(`crashLog ${related.status}`);
  if (logText(related.json)) return { text: logText(related.json), status: tried.join(", ") };
  const rel = await tryGet(`/v1/betaFeedbackCrashSubmissions/${sid}/relationships/crashLog`);
  tried.push(`relationship ${rel.status}`);
  const logId = rel.json?.data?.id;
  if (typeof logId === "string" && /^[A-Za-z0-9_-]{1,200}$/.test(logId)) {
    const direct = await tryGet(`/v1/betaCrashLogs/${encodeURIComponent(logId)}?fields[betaCrashLogs]=logText`);
    tried.push(`betaCrashLogs ${direct.status}`);
    if (logText(direct.json)) return { text: logText(direct.json), status: tried.join(", ") };
  } else tried.push("no log id");
  return { text: null, status: tried.join(", ") };
}

// Every app the key can see.
const apps = [];
for (let next = "/v1/apps?limit=200&fields[apps]=bundleId,name"; next;) {
  const res = await get(next);
  if (res.forbidden) fail("The key can't list apps");
  apps.push(...res.data.map((a) => ({ id: a.id, bundleId: a.attributes?.bundleId, name: a.attributes?.name })));
  next = res.links?.next;
}
const seen = new Set(apps.map((a) => a.bundleId));
const missing = wanted.filter((b) => !seen.has(b));

// The tester's email is read only to compare its hash with the owner's; it's never stored or printed.
const ownerHash = (process.env.OWNER_EMAIL_SHA256 ?? "").toLowerCase();
const isOwner = (email) =>
  Boolean(ownerHash && email && createHash("sha256").update(String(email).trim().toLowerCase()).digest("hex") === ownerHash);
const FIELDS = "email,createdDate,comment,deviceModel,osVersion,locale,timeZone,architecture,connectionType," +
  "appUptimeInMilliseconds,batteryPercentage,screenWidthInPoints,screenHeightInPoints,deviceFamily,buildBundleId,build";
async function list(app, kind, extraField) {
  const items = [];
  const builds = new Map();
  let next = `/v1/apps/${app.id}/${kind}?limit=200&sort=-createdDate&include=build` +
    `&fields[${kind}]=${FIELDS},${extraField}&fields[builds]=version,uploadedDate`;
  for (let page = 0; next && page < 5; page++) {
    const res = await get(next);
    if (res.forbidden) { app.forbidden = true; return []; }
    for (const inc of res.included ?? []) if (inc.type === "builds") builds.set(inc.id, inc.attributes?.version);
    let older = false;
    for (const d of res.data) {
      if (Date.parse(d.attributes?.createdDate ?? 0) < since) { older = true; continue; }
      items.push(d);
    }
    next = older ? null : res.links?.next;
  }
  return items.map((d) => ({ d, build: builds.get(d.relationships?.build?.data?.id) ?? null }));
}

const safe = (s) => String(s ?? "").replace(/[^A-Za-z0-9._-]/g, "-");
mkdirSync(OUT, { recursive: true });
const index = [];

async function save(app, kind, { d, build }) {
  const a = d.attributes ?? {};
  const folder = join(safe(app.bundleId), `${safe(a.createdDate).slice(0, 19)}_${kind}_${safe(d.id).slice(0, 40)}`);
  const dir = join(OUT, folder);
  mkdirSync(dir, { recursive: true });
  const meta = {
    id: d.id, kind, app: app.name, bundleId: app.bundleId, createdDate: a.createdDate, build,
    buildBundleId: a.buildBundleId, deviceModel: a.deviceModel, deviceFamily: a.deviceFamily, osVersion: a.osVersion,
    locale: a.locale, timeZone: a.timeZone, connectionType: a.connectionType, batteryPercentage: a.batteryPercentage,
    appUptimeInMilliseconds: a.appUptimeInMilliseconds,
    screen: a.screenWidthInPoints ? `${a.screenWidthInPoints}x${a.screenHeightInPoints}` : null,
    comment: a.comment ?? "", fromOwner: isOwner(a.email), screenshotFiles: [],
  };
  writeFileSync(join(dir, "comment.txt"), (a.comment ?? "") + "\n");
  for (const [i, s] of (a.screenshots ?? []).entries()) {
    const url = s?.url ?? s?.templateUrl;
    if (!url || !url.startsWith("https://")) continue;
    const res = await fetch(url); // pre-signed CDN link: fetched without the token
    if (!res.ok) { console.log(`::warning::screenshot ${i + 1} of ${d.id}: HTTP ${res.status}`); continue; }
    const ext = (res.headers.get("content-type") ?? "").includes("png") ? "png" : "jpg";
    const file = `screenshot-${i + 1}.${ext}`;
    writeFileSync(join(dir, file), Buffer.from(await res.arrayBuffer()));
    meta.screenshotFiles.push(file);
  }
  if (kind === "crash") {
    // A tester device's crash report: untrusted text, written as a file only.
    const log = await crashLog(d.id);
    meta.crashLog = Boolean(log.text);
    meta.crashLogStatus = log.status;
    if (log.text) writeFileSync(join(dir, "crash.txt"), log.text);
  }
  writeFileSync(join(dir, "meta.json"), JSON.stringify(meta, null, 2) + "\n");
  index.push({ ...meta, folder });
}

for (const app of apps) {
  const shots = await list(app, "betaFeedbackScreenshotSubmissions", "screenshots");
  const crashes = await list(app, "betaFeedbackCrashSubmissions", "crashLog");
  for (const s of shots) await save(app, "screenshot", s);
  for (const c of crashes) await save(app, "crash", c);
  app.screenshotSubmissions = shots.length;
  app.crashSubmissions = crashes.length;
}
index.sort((x, y) => String(y.createdDate).localeCompare(String(x.createdDate)));
writeFileSync(join(OUT, "index.json"), JSON.stringify(index, null, 2) + "\n");
writeFileSync(join(OUT, "apps.json"), JSON.stringify({ since: new Date(since).toISOString(), apps, missing }, null, 2) + "\n");

const lines = [`### TestFlight feedback since ${new Date(since).toISOString().slice(0, 10)}`, "",
  "| App | Bundle | Screenshots | Crashes |", "| --- | --- | --- | --- |",
  ...apps.map((a) => `| ${a.name} | ${a.bundleId} | ${a.forbidden ? "no access" : a.screenshotSubmissions} | ${a.forbidden ? "no access" : a.crashSubmissions} |`)];
if (missing.length) lines.push("", `Not visible to this key: ${missing.join(", ")}`);
writeFileSync(join(OUT, "summary.md"), lines.join("\n") + "\n");
if (process.env.PUBLIC_LOG === "1") {
  const total = (k) => apps.reduce((n, a) => n + (a[k] ?? 0), 0);
  const line = `${apps.length} app(s) seen, ${total("screenshotSubmissions")} screenshot and ${total("crashSubmissions")} crash ` +
    `submission(s) since ${new Date(since).toISOString().slice(0, 10)}, ${apps.filter((a) => a.forbidden).length} app(s) ` +
    `without access, ${missing.length} expected app(s) not visible`;
  console.log(line);
  if (process.env.GITHUB_STEP_SUMMARY) writeFileSync(process.env.GITHUB_STEP_SUMMARY, line + "\n", { flag: "a" });
} else {
  console.log(lines.join("\n"));
  if (process.env.GITHUB_STEP_SUMMARY) writeFileSync(process.env.GITHUB_STEP_SUMMARY, lines.join("\n") + "\n", { flag: "a" });
  for (const m of missing) console.log(`::warning::This key can't see ${m}`);
}
