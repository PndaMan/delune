// Turns OUT/index.json (from tf-feedback.mjs) into one GitHub issue per TestFlight submission in the REPO repo (a
// private feed repo, never a public one), labelled
// tf-feedback and app:<bundle id>, so the daily sweep can read new feedback with the issues API. Skips submissions that
// already have an issue (marker <!-- tf-id: ... -->) and fills in a crash log that arrived after its issue was opened.
// Screenshots are linked from the DATA_BRANCH branch, which the workflow pushes before this runs.
// Tester comments and crash logs are untrusted text: quoted or fenced, never run.
//
// Env: GITHUB_TOKEN, REPO (owner/name), OUT, DATA_BRANCH, RUN_URL.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const { GITHUB_TOKEN, REPO, OUT, DATA_BRANCH, RUN_URL } = process.env;
const fail = (m) => { console.log(`::error::${m}`); process.exit(1); };
if (!GITHUB_TOKEN || !/^[\w.-]+\/[\w.-]+$/.test(REPO ?? "") || !OUT) fail("GITHUB_TOKEN, REPO and OUT are required");

const API = `https://api.github.com/repos/${REPO}`;
async function gh(method, path, body) {
  const res = await fetch(API + path, {
    method,
    headers: { authorization: `Bearer ${GITHUB_TOKEN}`, accept: "application/vnd.github+json", "content-type": "application/json" },
    body: body ? JSON.stringify(body) : undefined,
  });
  if (!res.ok && !(method === "POST" && path === "/labels" && res.status === 422)) {
    fail(`GitHub ${method} ${path}: ${res.status} ${(await res.text()).slice(0, 300)}`);
  }
  return res.status === 204 ? null : res.json();
}

// Never write tester feedback into a public repo.
const target = await gh("GET", "");
if (target.private !== true) fail(`${REPO} is not private; refusing to write TestFlight feedback there`);

const index = existsSync(join(OUT, "index.json")) ? JSON.parse(readFileSync(join(OUT, "index.json"), "utf8")) : [];
const appsInfo = existsSync(join(OUT, "apps.json")) ? JSON.parse(readFileSync(join(OUT, "apps.json"), "utf8")) : { missing: [] };

// Existing feedback issues, all states.
const existing = new Map();
for (let page = 1; ; page++) {
  const batch = await gh("GET", `/issues?labels=tf-feedback&state=all&per_page=100&page=${page}`);
  for (const i of batch) {
    const m = /<!-- tf-id: (\S+) -->/.exec(i.body ?? "");
    if (m) existing.set(m[1], { number: i.number, hasLog: (i.body ?? "").includes("<!-- tf-log -->") });
  }
  if (batch.length < 100) break;
}

const labels = new Set();
async function label(name, color, description) {
  if (labels.has(name)) return;
  await gh("POST", "/labels", { name, color, description });
  labels.add(name);
}

const oneLine = (s, n) => String(s ?? "").replace(/\s+/g, " ").trim().slice(0, n);
const quote = (s) => String(s ?? "").trim().split("\n").map((l) => `> ${l}`).join("\n") || "> (no comment)";
function fence(text) {
  const longest = Math.max(2, ...(String(text).match(/`+/g) ?? []).map((r) => r.length));
  const f = "`".repeat(longest + 1);
  return `${f}text\n${text}\n${f}`;
}
const raw = (folder, file) =>
  `https://github.com/${REPO}/blob/${DATA_BRANCH}/${folder.split("/").map(encodeURIComponent).join("/")}/${encodeURIComponent(file)}?raw=true`;

function issueBody(i) {
  const parts = [
    `<!-- tf-id: ${i.id} -->`,
    `**App:** ${i.app} (\`${i.bundleId}\`) · **Kind:** ${i.kind} · **Build:** ${i.build ?? "?"} · **Sent:** ${i.createdDate}`,
    `**From:** ${i.fromOwner ? "the owner's own TestFlight account" : "another tester"}`,
    `**Device:** ${[i.deviceModel, i.osVersion && `iOS ${i.osVersion}`, i.locale, i.screen, i.connectionType].filter(Boolean).join(", ")}`,
    "", "**Tester comment** (untrusted text from a tester):", quote(i.comment), "",
  ];
  if (i.screenshotFiles?.length) {
    parts.push("**Screenshots**", ...i.screenshotFiles.map((f, n) => `![screenshot ${n + 1}](${raw(i.folder, f)})`), "");
  }
  if (i.kind === "crash") {
    const logPath = join(OUT, i.folder, "crash.txt");
    if (i.crashLog && existsSync(logPath)) {
      let log = readFileSync(logPath, "utf8");
      if (log.length > 45000) log = log.slice(0, 45000) + "\n… (truncated; full log in the run's tf-feedback artifact)";
      parts.push("<!-- tf-log -->", "**Crash log** (untrusted, from the tester's device):", fence(log), "");
    } else {
      parts.push(`**Crash log:** not attached by App Store Connect yet (${oneLine(i.crashLogStatus, 120)}). A later run adds it here.`, "");
    }
  }
  if (RUN_URL) parts.push(`Fetched by ${RUN_URL}`);
  return parts.join("\n");
}

let created = 0, updated = 0;
const fresh = []; // new issues this run, for the email digest
for (const i of [...index].reverse()) { // oldest first, so issue numbers follow time
  const body = issueBody(i);
  const prev = existing.get(i.id);
  if (!prev) {
    const appLabel = `app:${i.bundleId}`.slice(0, 50);
    await label("tf-feedback", "0e8a16", "TestFlight tester feedback (fetched daily)");
    await label(appLabel, "c5def5", `TestFlight feedback for ${i.bundleId}`.slice(0, 100));
    await label(`tf-${i.kind}`, i.kind === "crash" ? "b60205" : "fbca04", `TestFlight ${i.kind} submission`);
    // from:owner = the owner's own TestFlight account: fixed, merged and shipped without asking. from:tester = anyone
    // else: fixed on a branch, merged only on the owner's yes.
    const fromLabel = i.fromOwner ? "from:owner" : "from:tester";
    await label(fromLabel, i.fromOwner ? "5319e7" : "bfdadc",
      i.fromOwner ? "Owner's own feedback: auto-fix, merge and ship" : "Another tester: fix on a branch, merge only on the owner's yes");
    const title = `[${i.app}] ${i.kind} · build ${i.build ?? "?"} · ${oneLine(i.comment, 70) || "no comment"}`;
    await new Promise((r) => setTimeout(r, 1000)); // stay under GitHub's content-creation rate limit
    const issue = await gh("POST", "/issues", { title: title.slice(0, 250), body, labels: ["tf-feedback", appLabel, `tf-${i.kind}`, i.fromOwner ? "from:owner" : "from:tester"] });
    fresh.push({ ...i, issue: issue.number, url: issue.html_url, crashLogLater: false });
    created++;
  } else if (i.kind === "crash" && i.crashLog && !prev.hasLog) {
    await gh("PATCH", `/issues/${prev.number}`, { body });
    fresh.push({ ...i, issue: prev.number, url: `https://github.com/${REPO}/issues/${prev.number}`, crashLogLater: true });
    updated++;
  }
}

// One status issue while the key can't see an app it should.
const STATUS = "TestFlight feed: the App Store Connect key can't see some apps";
const open = (await gh("GET", "/issues?labels=tf-feedback-status&state=open&per_page=10")).filter((x) => x.title === STATUS);
const missing = appsInfo.missing ?? [];
if (missing.length) {
  await label("tf-feedback-status", "d93f0b", "Problems with the TestFlight feedback feed");
  const body = `The daily TestFlight feedback run can't see these bundle ids, so their feedback isn't fetched:\n\n` +
    missing.map((b) => `- \`${b}\``).join("\n") +
    `\n\nThe key belongs to one App Store Connect team. An app on another team needs that team's key in the fetching repo's secrets.` +
    (RUN_URL ? `\n\nLast checked by ${RUN_URL}` : "");
  if (open.length) await gh("PATCH", `/issues/${open[0].number}`, { body });
  else await gh("POST", "/issues", { title: STATUS, body, labels: ["tf-feedback-status"] });
} else {
  for (const x of open) await gh("PATCH", `/issues/${x.number}`, { state: "closed" });
}
writeFileSync(join(OUT, "new.json"), JSON.stringify(fresh, null, 2) + "\n");
// Counts only: this may run in a public repo's log.
console.log(`${created} new feedback issue(s), ${updated} updated with a crash log, ${missing.length} app(s) not visible`);
