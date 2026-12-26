// node --test .github/scripts/tf-feedback-encrypted.test.mjs
import assert from "node:assert/strict";
import { generateKeyPairSync, createPublicKey, verify } from "node:crypto";
import { mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { API, appFolders, checkEnv, clean, collect, digest, digestParts, emailHash, FetchError, isTrusted, listLines, makeJwt, mime, shape, shotRef, totalsLine } from "./tf-feedback-encrypted.mjs";

const { privateKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
const P8 = privateKey.export({ type: "pkcs8", format: "pem" });
const ENV = { P8, KEY_ID: "ABCDE12345", ISSUER: "00000000-0000-0000-0000-000000000000", OUT: "/x" };
const iso = (daysAgo) => new Date(Date.now() - daysAgo * 86400e3).toISOString();
const OWNER = "Owner@Example.com";
const OWNER_HASH = emailHash("owner@example.com");

test("checkEnv refuses bad secrets and defaults to 30 days with no owner check", () => {
  assert.throws(() => checkEnv({ ...ENV, P8: "" }), FetchError);
  assert.throws(() => checkEnv({ ...ENV, KEY_ID: "x" }), FetchError);
  assert.throws(() => checkEnv({ ...ENV, ISSUER: "nope" }), FetchError);
  assert.throws(() => checkEnv({ ...ENV, SINCE_DAYS: "0" }), FetchError);
  assert.throws(() => checkEnv({ ...ENV, OWNER_EMAIL_SHA256: OWNER }), (e) => e instanceof FetchError && !e.message.includes(OWNER));
  const cfg = checkEnv({ ...ENV, P8: P8.replace(/\n/g, "\\n") });
  assert.equal(cfg.days, 30);
  assert.equal(cfg.ownerHash, "");
  assert.ok(cfg.P8.includes("\n"));
  assert.equal(checkEnv({ ...ENV, OWNER_EMAIL_SHA256: ` ${OWNER_HASH.toUpperCase()}\n` }).ownerHash, OWNER_HASH);
});

test("trusted only for the owner's email, any case, and never without a hash", () => {
  assert.equal(isTrusted(" owner@EXAMPLE.com ", OWNER_HASH), true);
  assert.equal(isTrusted("other@example.com", OWNER_HASH), false);
  assert.equal(isTrusted(OWNER, ""), false);
  assert.equal(isTrusted(null, OWNER_HASH), false);
  assert.equal(isTrusted("", emailHash("")), false);
});

test("appFolders names folders after apps and splits clashes by bundle id", () => {
  assert.deepEqual(appFolders([
    { id: "1", name: "delune", bundleId: "com.a.delune" }, { id: "2", name: "Shutta Pro", bundleId: "com.a.s" },
    { id: "3", name: "Flutio", bundleId: "com.a.f1" }, { id: "4", name: "flutio", bundleId: "com.a.f2" },
    { id: "5", name: "../..", bundleId: "com.a.x" },
  ]), ["delune", "Shutta-Pro", "Flutio_com.a.f1", "flutio_com.a.f2", "app_com.a.x"]);
});

test("makeJwt signs an ES256 token for App Store Connect", () => {
  const jwt = makeJwt(checkEnv(ENV), 1000);
  const [h, b, s] = jwt.split(".");
  assert.deepEqual(JSON.parse(Buffer.from(h, "base64url")), { alg: "ES256", kid: "ABCDE12345", typ: "JWT" });
  assert.equal(JSON.parse(Buffer.from(b, "base64url")).exp, 2200);
  const ok = verify("sha256", Buffer.from(`${h}.${b}`), { key: createPublicKey(privateKey), dsaEncoding: "ieee-p1363" },
    Buffer.from(s, "base64url"));
  assert.ok(ok);
});

test("shape keeps only the listed fields and records who sent it", () => {
  const app = { name: "delune", bundleId: "com.pndaman.delune", folder: "delune" };
  const m = shape("screenshot", { id: "a/b", attributes: { createdDate: "2026-12-01T10:00:00Z", comment: "hi",
    email: OWNER, unknownField: "dropped-marker", screenWidthInPoints: 390, screenHeightInPoints: 844 } },
  { build: "42", app, ownerHash: OWNER_HASH });
  assert.equal(m.build, "42");
  assert.equal(m.screen, "390x844");
  assert.equal(m.folder, "2026-12-01T10-00-00_screenshot_a-b");
  assert.equal(m.app, "delune");
  assert.equal(m.email, OWNER);
  assert.equal(m.trusted, true);
  assert.ok(!JSON.stringify(m).includes("dropped-marker"));
  const t = shape("crash", { id: "c", attributes: {} },
    { tester: { attributes: { email: "t@example.com", firstName: "Sam", lastName: "Lee" } }, app, ownerHash: OWNER_HASH });
  assert.deepEqual([t.email, t.testerName, t.trusted], ["t@example.com", "Sam Lee", false]);
  assert.deepEqual([shape("crash", { id: "d" }, { app }).email, shape("crash", { id: "d" }, { app }).trusted], [null, false]);
});

function fakeAsc() {
  const calls = [];
  const json = (body, status = 200) => ({ ok: status < 400, status, json: async () => body, headers: new Headers() });
  const fetchFn = async (url, opts = {}) => {
    calls.push({ url, auth: opts.headers?.authorization });
    const u = new URL(url);
    if (u.host === "cdn.example") {
      return { ok: true, status: 200, headers: new Headers({ "content-type": "image/png" }), arrayBuffer: async () => new Uint8Array([1, 2]).buffer };
    }
    if (u.pathname === "/v1/apps") {
      if (u.searchParams.get("cursor") === "a2") return json({ data: [{ id: "app3", attributes: { bundleId: "com.x.locked", name: "Locked" } }] });
      return json({ data: [{ id: "app1", attributes: { bundleId: "com.pndaman.delune", name: "delune" } },
        { id: "app2", attributes: { bundleId: "com.pndaman.shutta", name: "Shutta" } }],
      links: { next: `${API}/v1/apps?cursor=a2` } });
    }
    if (u.pathname.startsWith("/v1/apps/app3/")) return json({ errors: [{ detail: "secret-body-marker" }] }, 403);
    if (u.pathname === "/v1/apps/app2/betaFeedbackScreenshotSubmissions") {
      return json({ data: [{ id: "x1", attributes: { createdDate: iso(1), comment: "shutta note" },
        relationships: { tester: { data: { type: "betaTesters", id: "t9" } } } }],
      included: [{ type: "betaTesters", id: "t9", attributes: { email: OWNER.toLowerCase(), firstName: "Aidan" } }] });
    }
    if (u.pathname === "/v1/apps/app2/betaFeedbackCrashSubmissions") return json({ data: [] });
    if (u.pathname.endsWith("/betaFeedbackScreenshotSubmissions")) {
      if (u.searchParams.get("cursor") === "2") {
        return json({ data: [{ id: "s3", attributes: { createdDate: iso(40), comment: "old" } }] });
      }
      return json({
        data: [
          { id: "s1", attributes: { createdDate: iso(1), comment: "Play button\u001b[31m dead\nmore", email: "tester@example.com",
            screenshots: [{ url: "https://cdn.example/1" }, { url: "http://insecure/2" }] },
            relationships: { build: { data: { id: "b1" } } } },
          { id: "s2", attributes: { createdDate: iso(3), comment: "" } },
        ],
        included: [{ type: "builds", id: "b1", attributes: { version: "57" } }],
        links: { next: `${API}/v1/apps/app1/betaFeedbackScreenshotSubmissions?cursor=2` },
      });
    }
    if (u.pathname.endsWith("/betaFeedbackCrashSubmissions")) {
      return json({ data: [{ id: "c1", attributes: { createdDate: iso(2), comment: "crashed" } }] });
    }
    if (u.pathname === "/v1/betaFeedbackCrashSubmissions/c1/crashLog") return json({ data: { attributes: { logText: "trace" } } });
    return json({}, 404);
  };
  return { fetchFn, calls };
}

test("collect walks every app, the last 30 days, per-app folders, with sender and trust", async () => {
  const out = mkdtempSync(join(tmpdir(), "tf-test-"));
  try {
    const cfg = checkEnv({ ...ENV, OUT: out, OWNER_EMAIL_SHA256: OWNER_HASH });
    const { fetchFn, calls } = fakeAsc();
    const { index, since, apps } = await collect(cfg, { fetchFn, jwt: "J" });
    assert.deepEqual(index.map((m) => m.id).sort(), ["c1", "s1", "s2", "x1"]);
    const by = Object.fromEntries(index.map((m) => [m.id, m]));
    assert.equal(by.s1.build, "57");
    assert.deepEqual(by.s1.screenshotFiles, ["screenshot-1.png"]);
    assert.equal(by.c1.crashLog, true);
    assert.deepEqual([by.s1.app, by.s1.email, by.s1.trusted], ["delune", "tester@example.com", false]);
    assert.deepEqual([by.x1.app, by.x1.email, by.x1.testerName, by.x1.trusted], ["Shutta", "owner@example.com", "Aidan", true]);
    assert.deepEqual(apps.map((a) => [a.folder, a.screenshot, a.crash, a.trusted, a.noAccess]),
      [["delune", 2, 1, 0, false], ["Shutta", 1, 0, 1, false], ["Locked", 0, 0, 0, true]]);
    for (const c of calls) {
      if (new URL(c.url).host === "cdn.example") assert.equal(c.auth, undefined);
      else assert.equal(c.auth, "Bearer J");
    }
    const feed = calls.find((c) => c.url.includes("/v1/apps/app1/betaFeedbackScreenshotSubmissions?")).url;
    assert.ok(feed.includes("include=build,tester") && feed.includes("fields[betaTesters]=email"));
    assert.ok(calls.some((c) => c.url.includes("cursor=2")) && calls.some((c) => c.url.includes("cursor=a2")));
    assert.deepEqual(readdirSync(out).sort(), ["Shutta", "apps.json", "delune", "index.json"]);
    assert.equal(readFileSync(join(out, "delune", by.c1.folder, "crash.txt"), "utf8"), "trace");
    assert.equal(JSON.parse(readFileSync(join(out, "Shutta", by.x1.folder, "meta.json"), "utf8")).trusted, true);
    const line = totalsLine(index, since, apps, true);
    assert.match(line, /^3 app\(s\), 3 screenshot and 1 crash submission\(s\) since .*, 1 app\(s\) without access, owner check on$/);
    for (const leak of ["Play", "shutta note", "@", "Aidan", "delune", "Shutta", "Locked", "secret-body-marker"]) {
      assert.ok(!line.includes(leak), leak);
    }
  } finally { rmSync(out, { recursive: true, force: true }); }
});

test("an error from App Store Connect names no ids and carries no body", async () => {
  const fetchFn = async (url) => {
    const u = new URL(url);
    if (u.pathname === "/v1/apps") return { ok: true, status: 200, json: async () => ({ data: [{ id: "123456", attributes: { name: "Secret App" } }] }) };
    return { ok: false, status: 500, json: async () => ({ errors: [{ detail: "secret-body-marker" }] }) };
  };
  await assert.rejects(collect(checkEnv(ENV), { fetchFn, jwt: "J", write: false }),
    (e) => e instanceof FetchError && e.message === "App Store Connect returned 500 for /v1/apps/betaFeedbackScreenshotSubmissions");
});

test("collect refuses to send the token off App Store Connect", async () => {
  const { fetchFn } = fakeAsc();
  const evil = async (url, opts) => {
    const res = await fetchFn(url, opts);
    if (new URL(url).pathname.endsWith("/betaFeedbackScreenshotSubmissions")) {
      const body = await res.json();
      body.links.next = "https://evil.example/steal";
      return { ...res, json: async () => body };
    }
    return res;
  };
  await assert.rejects(collect(checkEnv(ENV), { fetchFn: evil, jwt: "J", write: false }), /outside App Store Connect/);
});

test("listLines prints date, app, build, trust, first comment line and paths, without escapes", () => {
  const index = [
    { createdDate: "2026-12-20T09:30:00Z", app: "delune", appFolder: "delune", build: "57", kind: "screenshot",
      trusted: true, comment: "\n Play\u001b[2J dead\nsecond", folder: "f1", screenshotFiles: ["screenshot-1.png"] },
    { createdDate: "2026-12-19T08:00:00Z", app: "Shutta", appFolder: "Shutta", build: null, kind: "crash", trusted: false,
      comment: "", folder: "f2", crashLog: true },
  ];
  const [a, b] = listLines(index, "/d");
  assert.equal(a, "2026-12-20 09:30  delune  57  screenshot  owner  Play [2J dead  /d/delune/f1/screenshot-1.png");
  assert.equal(b, "2026-12-19 08:00  Shutta  ?  crash  ask-first  (crash, no comment)  /d/Shutta/f2/crash.txt");
  assert.equal(clean("a‮b"), "a b");
  const own = { ...index[0], bundleId: "com.pndaman.delune", createdDate: "2026-12-20T01:30:00.123-08:00" };
  assert.ok(listLines([own], "/d")[0].endsWith("  delune reports --near 2026-12-20T09:30:00Z --build 57"));
  const [odd] = listLines([{ ...own, build: "57; rm x" }], "/d");
  assert.ok(odd.endsWith("  delune reports --near 2026-12-20T09:30:00Z"));
});

test("digest lists only unseen items, per app, marked owner or ask-first, with no emails or names", () => {
  const item = (id, app, trusted, comment) => ({ id, kind: "screenshot", app, appFolder: app, folder: `f_${id}`, build: "27",
    createdDate: "2026-12-21T08:00:00Z", trusted, email: "someone@example.com", testerName: "Some One", comment, screenshotFiles: ["screenshot-1.png"] });
  const index = [item("1", "delune", true, "play button\u001b[31m hides"), item("2", "Shutta", false, "vote lags"), item("3", "delune", false, "old")];
  const d = digest(index, "/feed/2026-12-22", new Set(["3"]), "2026-12-22");
  assert.equal(d.subject, "TestFlight feedback digest 2026-12-22: 2 new (1 owner)");
  assert.deepEqual(d.ids, ["1", "2"]);
  assert.match(d.body, /== delune: 1 new ==/);
  assert.match(d.body, /== Shutta: 1 new ==/);
  assert.match(d.body, /build 27 \| screenshot \| owner \| 1 screenshot\(s\) \| delune\/f_1/);
  assert.match(d.body, /ask-first/);
  assert.doesNotMatch(d.body, /someone@example\.com|Some One|old|\u001b/);
  assert.match(digest(index, "/d", new Set(["1", "2", "3"]), "2026-12-22").body, /Nothing new\./);
});

test("digest attaches each item's screenshots under names that tie them to the item, and splits big mails", () => {
  const item = (id, files, build = "50") => ({ id, kind: "screenshot", app: "delune", appFolder: "Delune", folder: `f_${id}`, build,
    createdDate: "2026-12-21T08:00:00Z", trusted: true, comment: "x", screenshotFiles: files });
  const data = { "A1/screenshot-1.jpg": Buffer.alloc(600), "A1/screenshot-2.jpg": Buffer.alloc(600), "B2/screenshot-1.jpg": Buffer.alloc(600) };
  const readShot = (dir, m, f) => data[`${m.id}/${f}`] ?? null;
  const items = [item("A1", ["screenshot-1.jpg", "screenshot-2.jpg"]), item("B2", ["screenshot-1.jpg", "../../etc/passwd"]),
    item("C3", ["screenshot-1.jpg"]), item("D4", [])];
  const parts = digestParts(items, "/feed", "2026-12-26", { total: { all: 4, owner: 4 }, readShot, partBytes: 1500 });
  assert.equal(parts.length, 2);
  assert.equal(parts[0].subject, "TestFlight feedback digest 2026-12-26: 4 new (4 owner) (part 1/2)");
  assert.deepEqual(parts[0].ids, ["A1"]);
  assert.deepEqual(parts[1].ids, ["B2", "C3", "D4"]);
  assert.deepEqual(parts[0].files.map((f) => f.name), ["delune-b50-A1-1.jpg", "delune-b50-A1-2.jpg"]);
  assert.match(parts[0].body, /  ref delune-b50-A1 \| attached: delune-b50-A1-1\.jpg, delune-b50-A1-2\.jpg/);
  // A missing or odd file is named beside its item, never dropped silently.
  assert.match(parts[1].body, /attached: delune-b50-B2-1\.jpg, \.\.-\.\.-etc-passwd \(odd name, not attached\)/);
  assert.match(parts[1].body, /ref delune-b50-C3 \| attached: screenshot-1\.jpg \(not on orca, not attached\)/);
  // The first two lines of each item keep their layout.
  assert.match(parts[1].body, /build 50 \| screenshot \| owner \| 0 screenshot\(s\) \| Delune\/f_D4\n  x\n/);
  // Only safe characters reach a file name.
  assert.equal(shotRef({ appFolder: "Shutta Dev", build: "7; rm", id: "../x\"y" }), "shutta-dev-b7-rm-x-y");
  const m = mime(parts[0].subject, parts[0].body, parts[0].files);
  assert.match(m, /Content-Type: multipart\/mixed; boundary="digest-[0-9a-f]{24}"/);
  assert.match(m, /Content-Disposition: attachment; filename="delune-b50-A1-2\.jpg"/);
  assert.ok(m.split("\n").every((l) => l.length <= 998));
});

test("digest shrinks an image over the limit, and says so when it can't", () => {
  const item = { id: "Z9", kind: "screenshot", app: "delune", appFolder: "Delune", folder: "f", build: "1", trusted: false,
    comment: "", screenshotFiles: ["screenshot-1.png"] };
  const big = () => Buffer.alloc(3_100_000);
  const ok = digestParts([item], "/d", "2026-12-26", { readShot: big, shrink: () => Buffer.alloc(10) });
  assert.deepEqual(ok[0].files.map((f) => [f.name, f.data.length]), [["delune-b1-Z9-1.jpg", 10]]);
  const no = digestParts([item], "/d", "2026-12-26", { readShot: big, shrink: () => null });
  assert.match(no[0].body, /screenshot-1\.png \(too large to attach\)/);
  assert.equal(no[0].files.length, 0);
});
