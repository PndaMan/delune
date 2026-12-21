// node --test .github/scripts/tf-feedback-encrypted.test.mjs
import assert from "node:assert/strict";
import { generateKeyPairSync, createPublicKey, verify } from "node:crypto";
import { mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { API, checkEnv, clean, collect, FetchError, listLines, makeJwt, shape, totalsLine } from "./tf-feedback-encrypted.mjs";

const { privateKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
const P8 = privateKey.export({ type: "pkcs8", format: "pem" });
const ENV = { P8, KEY_ID: "ABCDE12345", ISSUER: "00000000-0000-0000-0000-000000000000", OUT: "/x" };
const iso = (daysAgo) => new Date(Date.now() - daysAgo * 86400e3).toISOString();

test("checkEnv refuses bad secrets and defaults to delune for 30 days", () => {
  assert.throws(() => checkEnv({ ...ENV, P8: "" }), FetchError);
  assert.throws(() => checkEnv({ ...ENV, KEY_ID: "x" }), FetchError);
  assert.throws(() => checkEnv({ ...ENV, ISSUER: "nope" }), FetchError);
  assert.throws(() => checkEnv({ ...ENV, BUNDLE: "a/b" }), FetchError);
  assert.throws(() => checkEnv({ ...ENV, SINCE_DAYS: "0" }), FetchError);
  const cfg = checkEnv({ ...ENV, P8: P8.replace(/\n/g, "\\n") });
  assert.equal(cfg.bundle, "com.pndaman.delune");
  assert.equal(cfg.days, 30);
  assert.ok(cfg.P8.includes("\n"));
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

test("shape keeps only the listed fields", () => {
  const m = shape("screenshot", { id: "a/b", attributes: { createdDate: "2026-12-01T10:00:00Z", comment: "hi",
    email: "secret-mail-marker", testerName: "T", screenWidthInPoints: 390, screenHeightInPoints: 844 } }, "42");
  assert.equal(m.build, "42");
  assert.equal(m.screen, "390x844");
  assert.equal(m.folder, "2026-12-01T10-00-00_screenshot_a-b");
  assert.ok(!JSON.stringify(m).includes("secret-mail-marker"));
  assert.ok(!("testerName" in m) && !("email" in m));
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
    if (u.pathname === "/v1/apps") return json({ data: [{ id: "app1", attributes: { bundleId: "com.pndaman.delune" } }] });
    if (u.pathname.endsWith("/betaFeedbackScreenshotSubmissions")) {
      if (u.searchParams.get("cursor") === "2") {
        return json({ data: [{ id: "s3", attributes: { createdDate: iso(40), comment: "old" } }] });
      }
      return json({
        data: [
          { id: "s1", attributes: { createdDate: iso(1), comment: "Play button\u001b[31m dead\nmore",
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

test("collect fetches the app's last 30 days, writes files and never asks for email", async () => {
  const out = mkdtempSync(join(tmpdir(), "tf-test-"));
  try {
    const cfg = checkEnv({ ...ENV, OUT: out });
    const { fetchFn, calls } = fakeAsc();
    const { index, since } = await collect(cfg, { fetchFn, jwt: "J" });
    assert.deepEqual(index.map((m) => m.id), ["s1", "c1", "s2"]);
    assert.equal(index[0].build, "57");
    assert.deepEqual(index[0].screenshotFiles, ["screenshot-1.png"]);
    assert.equal(index[1].crashLog, true);
    for (const c of calls) {
      assert.ok(!/email|tester/i.test(c.url), c.url);
      if (new URL(c.url).host === "cdn.example") assert.equal(c.auth, undefined);
      else assert.equal(c.auth, "Bearer J");
    }
    assert.ok(calls.some((c) => c.url.includes("cursor=2")));
    const files = readdirSync(out).sort();
    assert.ok(files.includes("index.json"));
    assert.equal(readFileSync(join(out, index[1].folder, "crash.txt"), "utf8"), "trace");
    assert.equal(totalsLine(index, since).split(" ")[0], "2");
    assert.ok(!totalsLine(index, since).includes("Play"));
  } finally { rmSync(out, { recursive: true, force: true }); }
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

test("listLines prints date, build, first comment line and screenshot paths, without escapes", () => {
  const index = [
    { createdDate: "2026-12-20T09:30:00Z", build: "57", kind: "screenshot", comment: "\n Play\u001b[2J dead\nsecond",
      folder: "f1", screenshotFiles: ["screenshot-1.png"] },
    { createdDate: "2026-12-19T08:00:00Z", build: null, kind: "crash", comment: "", folder: "f2", crashLog: false },
  ];
  const [a, b] = listLines(index, "/d");
  assert.equal(a, "2026-12-20 09:30  57  screenshot  Play [2J dead  /d/f1/screenshot-1.png");
  assert.equal(b, "2026-12-19 08:00  ?  crash  (crash, no comment)  (no crash log)");
  assert.equal(clean("a‮b"), "a b");
});
