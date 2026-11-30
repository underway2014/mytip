// Run on a clean Windows CI user after downloading the two NSIS installers.
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as delay } from "node:timers/promises";

const [previous, current] = process.argv.slice(2);
const profile = path.join(process.env.APPDATA, "app.mytip.calendar");
assert.ok(process.platform === "win32" && previous && current && !existsSync(profile),
  "升级测试需要干净的 Windows 用户环境和两个安装包");
const dir = mkdtempSync(path.join(tmpdir(), "MyTip-upgrade-"));
const filename = path.join(profile, "calendar.sqlite3");
const due = Date.now() + 86400000;
const nominal = new Date(due).toISOString().slice(0, -1); // UTC for the hourly rule.
const history = due - 172800000;

async function installAndRun(installer, check) {
  execFileSync(installer, ["/S", "/D=" + dir], { timeout: 180000 });
  const child = spawn(path.join(dir, "mytip.exe"), [], { cwd: dir });
  const exit = once(child, "exit");
  try {
    for (let i = 0; i < 150; i++) {
      assert.equal(child.exitCode, null, "安装后的应用提前退出");
      if (existsSync(filename)) {
        const db = new DatabaseSync(filename);
        try {
          db.exec("PRAGMA busy_timeout=3000");
          if (db.prepare("PRAGMA user_version").get().user_version >= 6 && check(db)) return;
        } finally { db.close(); }
      }
      await delay(200);
    }
    throw Error("等待安装版打开数据库超时");
  } finally {
    if (child.exitCode === null) child.kill();
    await exit;
  }
}

await installAndRun(previous, () => true);
const fixture = new DatabaseSync(filename);
try {
  fixture.prepare("INSERT INTO reminders(id,title,due,created,updated,hourly,series_id,nominal) VALUES('plan','喝水',?,?,?,1,'plan',?)")
    .run(due, history, history, nominal);
  fixture.prepare("INSERT INTO reminders(id,title,due,done,created,updated,hourly,series_id) VALUES('past','喝水',?,?,?,?,1,'plan')")
    .run(history, history, history, history);
  fixture.prepare("INSERT INTO reminders(id,title,due,created,updated) VALUES('missed','取件',?,?,?)")
    .run(history, history, history);
} finally { fixture.close(); }
await installAndRun(current, db => {
  if (db.prepare("SELECT notified FROM reminders WHERE id='missed'").get()?.notified == null) return false;
  const rows = db.prepare("SELECT id,title,due,done,series_id,hourly,nominal FROM reminders ORDER BY id").all();
  assert.deepEqual(rows.map(r => Object.values(r)), [
    ["missed", "取件", history, null, null, 0, null],
    ["past", "喝水", history, history, "plan", 1, null],
    ["plan", "喝水", due, null, "plan", 1, nominal],
  ]);
  return true;
});
console.log("Windows 安装包覆盖升级后，待办、已完成记录和每小时计划均已核对");
