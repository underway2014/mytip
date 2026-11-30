import assert from "node:assert/strict";
import path from "node:path";
import { writeFile } from "node:fs/promises";
import { DatabaseSync } from "node:sqlite";

export async function exerciseHome({ dbPath, evaluate, request, waitFor, child }) {
  const db = new DatabaseSync(dbPath);
  const wait = (expression, label) => waitFor(() => evaluate(expression), label, child);
  const change = action => evaluate("window.__TAURI_INTERNALS__.invoke('change'," + JSON.stringify({ action }) + ")");
  const now = Date.now();
  const day = new Date(now);
  const start = +new Date(day.getFullYear(), day.getMonth(), day.getDate());
  const far = +new Date(day.getFullYear(), day.getMonth(), day.getDate() + 4, 9);
  const soon = Math.min(now + 3600000, +new Date(day.getFullYear(), day.getMonth(), day.getDate() + 1) - 1);
  const early = Math.max(start, now - 300000);
  try {
    await wait("!!document.querySelector('.no-upcoming') && !document.querySelector('#today-link') && !!document.querySelector('#overdue-link')", "只有旧逾期时的首页");
    await change({ kind: "create", id: "home-far", title: "下周的工作安排", due: far });
    await wait("document.querySelector('#next-home-far small')?.textContent.includes('周') && !document.querySelector('#today-link')", "今明无安排时显示之后的下一条");
    const insert = db.prepare("INSERT INTO reminders(id,title,due,done,notified,created,updated) VALUES(?,?,?,?,?,?,?)");
    insert.run("home-late", "归档会议纪要", early, null, early, early, early);
    insert.run("home-done", "晨间计划", early, early, early, early, early);
    await change({ kind: "create", id: "home-soon", title: "项目评审与本周交付安排", due: soon });
    await wait("document.querySelector('#today-link')?.textContent.includes('3 条') && document.querySelectorAll('.agenda').length===2", "逾期与后续安排同时显示");
    assert.ok(await evaluate("document.querySelector('#next-home-far small').textContent.includes('周')"));
    assert.ok(await evaluate("document.querySelector('.lunar-label').textContent.startsWith('农历')"));
    assert.ok(await evaluate("document.querySelector('.sheet').scrollHeight <= innerHeight && document.querySelector('.date-meta').scrollWidth <= document.querySelector('.date-meta').clientWidth"));
    const preview = process.argv.find(arg => arg.startsWith("--home-preview="))?.slice(15);
    if (preview) {
      const shot = await request("Page.captureScreenshot", { format: "png" });
      await writeFile(preview, Buffer.from(shot.data, "base64"));
    }
    await evaluate("document.querySelector('#today-link').click()");
    await wait("!!document.querySelector('#row-home-late') && !!document.querySelector('#row-home-soon')", "直接展开今日列表");
    assert.ok(await evaluate("!document.querySelector('#row-home-far') && !document.querySelector('#row-home-done')"));
    if (preview) {
      await wait("innerWidth===336 && innerHeight===400", "今日清单布局");
      const shot = await request("Page.captureScreenshot", { format: "png" });
      const file = path.parse(preview);
      await writeFile(path.join(file.dir, file.name + "-today.png"), Buffer.from(shot.data, "base64"));
    }
    await evaluate("document.querySelector('.today-panel .disclosure').click()");
    await wait("!!document.querySelector('#row-home-done')", "今日已完成事项");
    await evaluate("document.querySelector('#row-home-soon').click()");
    await wait("!!document.querySelector('#detail-back')", "今日事项详情");
    await evaluate("document.querySelector('#detail-back').click()");
    await wait("document.activeElement.id==='row-home-soon'", "从详情返回今日列表");
    await evaluate("document.querySelector('#today-back').click()");
    await wait("document.activeElement.id==='today-link'", "收起今日列表");
  } finally {
    try {
      for (const id of ["home-soon","home-far","home-done","home-late"]) {
        if (db.prepare("SELECT 1 FROM reminders WHERE id=?").get(id)) await change({ kind: "delete", id });
      }
    } finally { db.close(); }
  }
}
