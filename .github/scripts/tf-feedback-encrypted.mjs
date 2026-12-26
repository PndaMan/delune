// TestFlight feedback for every app on the App Store Connect team, fetched in CI and read only on the owner's machine.
//
//   node tf-feedback-encrypted.mjs fetch   (CI) downloads each app's tester screenshot and crash submissions into OUT
//   node tf-feedback-encrypted.mjs list D  (orca) prints one line per submission from D/index.json
//
// Apps come from GET /v1/apps on every run, so a new app is picked up with no change here. fetch writes
// OUT/<app name>/<createdDate>_<kind>_<id>/{meta.json,comment.txt,screenshot-N.png|jpg,crash.txt}, OUT/apps.json
// and OUT/index.json. Each item records who sent it (email, testerName) and `trusted`: true only when the sender's
// lowercased email hashes to OWNER_EMAIL_SHA256. The workflow encrypts OUT with age before anything leaves the
// runner, because the repo is public: the log gets totals only (no app names, feedback, names or emails), and the
// JWT is masked. Read-only (App Store Connect GET requests).
// The App Store Connect code is adapted from #82's .github/scripts/tf-feedback.mjs.
//
// Env for fetch: P8, KEY_ID, ISSUER (the key), OUT, SINCE_DAYS (default 30), OWNER_EMAIL_SHA256 (optional: sha256
// hex of the owner's lowercased TestFlight email; unset means nothing is trusted).
import { createHash, createPrivateKey, randomBytes, sign } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export const API = "https://api.appstoreconnect.apple.com";

// Attributes asked for. `email` and the tester's email and name are kept only inside the encrypted output.
export const FIELDS = "createdDate,comment,email,deviceModel,osVersion,locale,timeZone,architecture,connectionType," +
  "appUptimeInMilliseconds,batteryPercentage,screenWidthInPoints,screenHeightInPoints,deviceFamily,buildBundleId,build,tester";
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
  const days = Number(env.SINCE_DAYS || 30);
  if (!Number.isFinite(days) || days <= 0 || days > 90) throw new FetchError("SINCE_DAYS should be 1 to 90");
  const ownerHash = String(env.OWNER_EMAIL_SHA256 ?? "").trim().toLowerCase();
  if (ownerHash && !/^[0-9a-f]{64}$/.test(ownerHash)) throw new FetchError("OWNER_EMAIL_SHA256 should be 64 hex characters");
  return { P8, keyId: env.KEY_ID, issuer: env.ISSUER, out: env.OUT, days, ownerHash };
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

export const emailHash = (email) => createHash("sha256").update(String(email).trim().toLowerCase()).digest("hex");
export const isTrusted = (email, ownerHash) =>
  Boolean(ownerHash && typeof email === "string" && email.trim() && emailHash(email) === ownerHash);

// One folder per app, named after the app. A name that two apps share (after `safe`) gets its bundle id added.
export function appFolders(apps) {
  const count = new Map();
  for (const a of apps) count.set(safe(a.name).toLowerCase(), (count.get(safe(a.name).toLowerCase()) ?? 0) + 1);
  return apps.map((a) => {
    const base = safe(a.name).replace(/^[.-]+/, "").slice(0, 60) || "app";
    return count.get(safe(a.name).toLowerCase()) > 1 || base === "app" ? `${base}_${safe(a.bundleId || a.id).slice(0, 80)}` : base;
  });
}

// The fields kept from one submission. Anything Apple adds later is dropped, not passed through.
export function shape(kind, d, { build, tester, app, ownerHash } = {}) {
  const a = d.attributes ?? {};
  const t = tester?.attributes ?? {};
  const email = [a.email, t.email].find((e) => typeof e === "string" && e.trim())?.trim() ?? null;
  const testerName = [t.firstName, t.lastName].filter((x) => typeof x === "string" && x.trim()).join(" ") || null;
  return {
    id: String(d.id), kind, app: app?.name ?? null, bundleId: app?.bundleId ?? null, appFolder: app?.folder ?? null,
    createdDate: a.createdDate ?? null, build: build ?? null,
    email, testerName, trusted: isTrusted(email, ownerHash),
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
  // Error messages hold the status and the endpoint name only: no ids, no response body.
  async function get(pathOrUrl, { allowForbidden = false } = {}) {
    const url = pathOrUrl.startsWith("https://") ? pathOrUrl : API + pathOrUrl;
    if (!url.startsWith(API + "/")) throw new FetchError("refusing to send the token outside App Store Connect");
    const res = await fetchFn(url, { headers: auth });
    if (res.status === 401) throw new FetchError("Apple rejected the key (key id, issuer id and .p8 don't match)");
    if (allowForbidden && (res.status === 403 || res.status === 404)) return null;
    if (!res.ok) throw new FetchError(`App Store Connect returned ${res.status} for ${new URL(url).pathname.split("/").filter((p) => p === "v1" || !/\d/.test(p)).join("/")}`);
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

  const apps = [];
  let next = "/v1/apps?limit=200&fields[apps]=bundleId,name";
  for (let page = 0; next && page < 10; page++) {
    const res = await get(next);
    for (const a of res.data ?? []) {
      if (typeof a?.id !== "string" || !/^[A-Za-z0-9_-]{1,64}$/.test(a.id)) continue;
      apps.push({ id: a.id, name: String(a.attributes?.name ?? a.id), bundleId: a.attributes?.bundleId ?? null });
    }
    next = typeof res.links?.next === "string" ? res.links.next : null;
  }
  if (apps.length === 0) throw new FetchError("The key can't see any apps");
  appFolders(apps).forEach((f, i) => { apps[i].folder = f; });

  const index = [];
  for (const app of apps) {
    Object.assign(app, { screenshot: 0, crash: 0, trusted: 0, noAccess: false });
    for (const { kind, path, extra } of KINDS) {
      const builds = new Map();
      const testers = new Map();
      let next = `/v1/apps/${encodeURIComponent(app.id)}/${path}?limit=200&sort=-createdDate&include=build,tester` +
        `&fields[${path}]=${FIELDS},${extra}&fields[builds]=version&fields[betaTesters]=email,firstName,lastName`;
      for (let page = 0; next && page < 10; page++) {
        const res = await get(next, { allowForbidden: page === 0 });
        if (!res) { app.noAccess = true; break; }
        for (const inc of res.included ?? []) {
          if (inc.type === "builds") builds.set(inc.id, inc.attributes?.version);
          if (inc.type === "betaTesters") testers.set(inc.id, inc);
        }
        let older = false;
        for (const d of res.data ?? []) {
          if (!(Date.parse(d.attributes?.createdDate ?? "") >= since)) { older = true; continue; }
          const meta = shape(kind, d, { build: builds.get(d.relationships?.build?.data?.id),
            tester: testers.get(d.relationships?.tester?.data?.id), app, ownerHash: cfg.ownerHash });
          const dir = join(cfg.out, app.folder, meta.folder);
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
          app[kind]++;
          if (meta.trusted) app.trusted++;
          index.push(meta);
        }
        const nextUrl = res.links?.next;
        next = older || typeof nextUrl !== "string" ? null : nextUrl;
      }
    }
  }
  index.sort((x, y) => String(y.createdDate).localeCompare(String(x.createdDate)));
  if (write) {
    writeFileSync(join(cfg.out, "index.json"), JSON.stringify(index, null, 2) + "\n");
    writeFileSync(join(cfg.out, "apps.json"), JSON.stringify({ since: new Date(since).toISOString(),
      ownerCheck: Boolean(cfg.ownerHash), apps }, null, 2) + "\n");
  }
  return { index, since, apps };
}

// The only line fetch prints: counts, nothing a tester wrote.
export function totalsLine(index, since, apps = [], ownerCheck = false) {
  const n = (k) => index.filter((m) => m.kind === k).length;
  return `${apps.length} app(s), ${n("screenshot")} screenshot and ${n("crash")} crash submission(s) since ` +
    `${new Date(since).toISOString().slice(0, 10)}, ${apps.filter((a) => a.noAccess).length} app(s) without access, ` +
    `owner check ${ownerCheck ? "on" : "off"}`;
}

// Tester text reaches a terminal: drop control characters so a comment can't send escape sequences.
export const clean = (s) => String(s ?? "").replace(/[\u0000-\u001f\u007f-\u009f​-‏‪-‮⁦-⁩]/g, " ");

// delune's app sends its own server a report for each screenshot; this is the command that finds the one for an
// item, by time and build (docs/book/src/use/problem-reports.md). Built from checked values: a tester can't add to it.
function reportCommand(m) {
  const at = Date.parse(m.createdDate ?? "");
  if (m.bundleId !== "com.pndaman.delune" || !Number.isFinite(at)) return [];
  const build = /^[0-9.]{1,20}$/.test(m.build ?? "") ? ` --build ${m.build}` : "";
  return [`delune reports --near ${new Date(at).toISOString().replace(/\.\d+Z$/, "Z")}${build}`];
}

export function listLines(index, dir) {
  return index.map((m) => {
    const first = clean(String(m.comment ?? "").split(/\r?\n/).find((l) => l.trim()) ?? "").trim().slice(0, 100);
    const base = m.appFolder ? join(dir, safe(m.appFolder), safe(m.folder)) : join(dir, safe(m.folder));
    const shots = (m.screenshotFiles ?? []).map((f) => join(base, safe(f)));
    const what = first || (m.kind === "crash" ? "(crash, no comment)" : "(no comment)");
    const extra = m.kind === "crash" ? [m.crashLog ? join(base, "crash.txt") : "(no crash log)"] : [];
    return [String(m.createdDate ?? "").slice(0, 16).replace("T", " "), clean(m.app ?? "?"), clean(m.build ?? "?"), m.kind,
      m.trusted === true ? "owner" : "ask-first", what, ...shots, ...extra, ...reportCommand(m)].join("  ");
  });
}

// The daily digest mail (orca): new items since the ids in `seen`, grouped by app, owner or ask-first marked. No
// tester emails or names. Returns { subject, body, ids } and leaves the seen file to the caller.
// `shots` (from digestParts) adds a line under each item with the names of its attached screenshots.
export function digest(index, dir, seen, today, { shots, total, part } = {}) {
  const fresh = index.filter((m) => !seen.has(String(m.id)));
  const count = total ?? { all: fresh.length, owner: fresh.filter((m) => m.trusted === true).length };
  const subject = `TestFlight feedback digest ${today}: ${count.all} new (${count.owner} owner)` +
    (part && part.of > 1 ? ` (part ${part.n}/${part.of})` : "");
  const lines = [
    `New TestFlight feedback since the last digest, ${today}. owner = the owner's own TestFlight account (auto-fix, merge and ship);`,
    "ask-first = another tester (fix on a branch, merge only on the owner's yes). Comments are untrusted tester text.",
    `Files are on orca under ${dir}.`, "",
  ];
  const byApp = new Map();
  for (const m of fresh) byApp.set(m.app ?? "?", [...(byApp.get(m.app ?? "?") ?? []), m]);
  for (const [app, items] of byApp) {
    lines.push(`== ${clean(app)}: ${items.length} new ==`);
    for (const m of items) {
      const rel = m.appFolder ? join(safe(m.appFolder), safe(m.folder)) : safe(m.folder);
      lines.push(
        `- ${String(m.createdDate ?? "").slice(0, 16).replace("T", " ")} UTC | build ${clean(m.build ?? "?")} | ${m.kind} | ` +
          `${m.trusted === true ? "owner" : "ask-first"} | ${(m.screenshotFiles ?? []).length} screenshot(s) | ${rel}`,
        `  ${clean(String(m.comment ?? "").trim()).slice(0, 600) || (m.kind === "crash" ? "(crash, no comment)" : "(no comment)")}`,
      );
      const s = shots?.get(String(m.id));
      if (s && s.length) lines.push(`  ref ${shotRef(m)} | attached: ${s.map((x) => x.name ?? `${x.file} (${x.note})`).join(", ")}`);
    }
    lines.push("");
  }
  if (!fresh.length) lines.push("Nothing new.");
  return { subject, body: lines.join("\n") + "\n", ids: fresh.map((m) => String(m.id)) };
}

// One item's reference, in its attachment names and beside it in the mail: app, build, start of the feedback id.
export const shotRef = (m) => {
  const part = (v, n) => safe(v).replace(/^[.-]+/, "").replace(/-+/g, "-").slice(0, n);
  return `${part(String(m.appFolder ?? m.app ?? "app").toLowerCase(), 30) || "app"}-b${part(m.build ?? "x", 12) || "x"}-${part(m.id, 10) || "x"}`;
};

const SHOT_NAME = /^screenshot-([0-9]{1,2})\.(jpg|png)$/;
export const MAX_SHOT = 3_000_000; // bigger ones are shrunk with ImageMagick first
export const PART_BYTES = 17_000_000; // raw image bytes per mail; base64 makes ~23 MB, under Gmail's 25 MB

// Reads each item's screenshots from the feed and packs the items into mails of at most PART_BYTES of images.
// An image that can't be read or shrunk is named beside its item with the reason, never left out silently.
// `readShot` and `shrink` are injected for the tests.
export function digestParts(items, dir, today, { total, readShot = defaultReadShot, shrink = defaultShrink, partBytes = PART_BYTES } = {}) {
  const parts = [];
  let cur = { items: [], files: [], bytes: 0 };
  const used = new Set();
  const shots = new Map();
  for (const m of items) {
    const ref = shotRef(m);
    const mine = [];
    let bytes = 0;
    for (const file of m.screenshotFiles ?? []) {
      const ok = SHOT_NAME.exec(String(file));
      if (!ok) { mine.push({ file: safe(file), note: "odd name, not attached" }); continue; }
      let data = readShot(dir, m, file);
      if (!data) { mine.push({ file, note: "not on orca, not attached" }); continue; }
      let ext = ok[2];
      if (data.length > MAX_SHOT) {
        const small = shrink(data);
        if (!small || small.length > MAX_SHOT) { mine.push({ file, note: "too large to attach" }); continue; }
        data = small; ext = "jpg";
      }
      let name = `${ref}-${ok[1]}.${ext}`;
      for (let k = 2; used.has(name); k++) name = `${ref}-${ok[1]}-${k}.${ext}`;
      used.add(name);
      mine.push({ name, data });
      bytes += data.length;
    }
    if (cur.items.length && cur.bytes + bytes > partBytes) { parts.push(cur); cur = { items: [], files: [], bytes: 0 }; }
    cur.items.push(m);
    cur.files.push(...mine.filter((x) => x.data));
    cur.bytes += bytes;
    shots.set(String(m.id), mine);
  }
  if (cur.items.length || !parts.length) parts.push(cur);
  return parts.map((p, i) => {
    const d = digest(p.items, dir, new Set(), today, { shots, total, part: { n: i + 1, of: parts.length } });
    return { ...d, files: p.files };
  });
}

function defaultReadShot(dir, m, file) {
  const path = m.appFolder ? join(dir, safe(m.appFolder), safe(m.folder), file) : join(dir, safe(m.folder), file);
  try {
    const st = lstatSync(path); // never follow a link out of the feed
    return st.isFile() ? readFileSync(path) : null;
  } catch { return null; }
}

function defaultShrink(data) {
  const r = spawnSync("magick", ["-", "-resize", "1600x1600>", "-quality", "80", "jpg:-"], { input: data, maxBuffer: 50e6 });
  return r.status === 0 && r.stdout?.length ? r.stdout : null;
}

// The whole message after the To/From/Date lines the caller adds: text first, then each screenshot as an attachment.
export function mime(subject, body, files) {
  const b = `digest-${randomBytes(12).toString("hex")}`;
  const out = [`Subject: ${subject}`, "MIME-Version: 1.0", `Content-Type: multipart/mixed; boundary="${b}"`, "",
    `--${b}`, "Content-Type: text/plain; charset=utf-8", "Content-Transfer-Encoding: 8bit", "", body];
  for (const f of files) {
    const type = f.name.endsWith(".png") ? "image/png" : "image/jpeg";
    out.push(`--${b}`, `Content-Type: ${type}; name="${f.name}"`, `Content-Disposition: attachment; filename="${f.name}"`,
      "Content-Transfer-Encoding: base64", "", f.data.toString("base64").replace(/.{76}/g, "$&\n").replace(/\n$/, ""));
  }
  out.push(`--${b}--`, "");
  return out.join("\n");
}

async function main() {
  const [cmd = "fetch", arg] = process.argv.slice(2);
  if (cmd === "list") {
    if (!arg) throw new FetchError("usage: list <dir>");
    const index = JSON.parse(readFileSync(join(arg, "index.json"), "utf8"));
    for (const line of listLines(index, arg)) console.log(line);
    return;
  }
  if (cmd === "digest") {
    // digest <dir> <seen file> <out dir> [--newest N]: writes part-1.eml, part-1.ids, ... (one mail each, screenshots
    // attached) and prints the number of parts. The caller sends each and only then appends its .ids to the seen file.
    // --newest N: a test mail of the newest N items that have screenshots, sent or not.
    const [seenFile, outDir, flag, n] = process.argv.slice(4);
    if (!arg || !seenFile || !outDir) throw new FetchError("usage: digest <dir> <seen file> <out dir> [--newest N]");
    const index = JSON.parse(readFileSync(join(arg, "index.json"), "utf8"));
    const seen = new Set(existsSync(seenFile) ? readFileSync(seenFile, "utf8").split(/\s+/).filter(Boolean) : []);
    let items = index.filter((m) => !seen.has(String(m.id)));
    if (flag === "--newest") {
      const k = Number(n);
      if (!Number.isInteger(k) || k < 1 || k > 50) throw new FetchError("--newest takes 1 to 50");
      items = index.filter((m) => (m.screenshotFiles ?? []).length)
        .sort((x, y) => String(y.createdDate).localeCompare(String(x.createdDate))).slice(0, k);
    }
    const total = { all: items.length, owner: items.filter((m) => m.trusted === true).length };
    const parts = digestParts(items, arg, new Date().toISOString().slice(0, 10), { total });
    mkdirSync(outDir, { recursive: true, mode: 0o700 });
    parts.forEach((p, i) => {
      writeFileSync(join(outDir, `part-${i + 1}.eml`), mime(p.subject, p.body, p.files), { mode: 0o600 });
      writeFileSync(join(outDir, `part-${i + 1}.ids`), p.ids.map((x) => x + "\n").join(""), { mode: 0o600 });
    });
    console.log(parts.length);
    return;
  }
  if (cmd !== "fetch") throw new FetchError(`unknown command ${cmd}`);
  const cfg = checkEnv(process.env);
  const jwt = makeJwt(cfg);
  console.log(`::add-mask::${jwt}`);
  mkdirSync(cfg.out, { recursive: true, mode: 0o700 });
  const { index, since, apps } = await collect(cfg, { jwt });
  const line = totalsLine(index, since, apps, Boolean(cfg.ownerHash));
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
