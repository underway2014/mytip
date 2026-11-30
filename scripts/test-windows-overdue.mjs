// Runs against the regression runner's disposable database and real WebView.
import assert from "node:assert/strict";

export async function exerciseOverdue({ db, evaluate, waitFor, child }) {
  const past = Date.now() - 60000;
  const insert = db.prepare("INSERT INTO reminders(id,title,due,created,updated,notified,series_id,hourly) VALUES(?,?,?,?,?,?,?,?)");
  for (let i = 0; i < 45; i++) {
    insert.run("batch-hour-" + i, "喝水", past+i, past, past, past, "batch-hours", 1);
    insert.run("batch-once-" + i, "缴费", past+100+i, past, past, past, null, 0);
  }
  const refresh = () => evaluate("window.__TAURI_INTERNALS__.invoke('change',{action:{kind:'delete',id:'test-refresh'}})");
  const until = (expr, label) => waitFor(() => evaluate(expr), label, child);
  const click = selector => evaluate("document.querySelector(" + JSON.stringify(selector) + ").click()");
  const ready = "!document.querySelector('.overdue-panel [aria-busy=true]')";
  async function expect(expr, label) { await until(ready + " && (" + expr + ")", label); }
  await refresh();
  await until("document.querySelector('#overdue-link')?.textContent.includes('90 条')","逾期汇总");
  await click("#overdue-link");
  await expect("document.querySelector('#series-batch-hours')?.textContent.includes('45 次')","逾期分组");
  await click(".overdue-panel .bar .textbtn");
  await expect("document.querySelector('.select-all')?.textContent.includes('90 条')","批量模式");
  await click(".line input");
  await expect("document.querySelector('footer .secondary')?.textContent.includes('45 次')","整组勾选");
  await click("#series-batch-hours");
  await expect("document.querySelector('.pager span')?.textContent.includes('1 / 2')","组内分页");
  await click(".pager button:last-child");
  await expect("document.querySelector('.pager span')?.textContent.includes('2 / 2')","第二页次数");
  await click(".line input");
  await expect("document.querySelector('footer .secondary')?.textContent.includes('44 次')","跨页取消一次");
  await click("#overdue-back");
  await expect("document.querySelector('.line input')?.indeterminate","整组部分选中");
  await click("footer .secondary");
  await expect("!document.querySelector('footer') && !!document.querySelector('#row-batch-hour-40')","跳过所选并保留一次");
  assert.equal(db.prepare("SELECT count(*) AS n FROM reminders WHERE series_id='batch-hours'").get().n,1);
  await click(".overdue-panel .bar .textbtn");
  await expect("document.querySelector('.select-all')?.textContent.includes('46 条')","跨页全选范围");
  await click(".select-all input");
  await expect("document.querySelector('footer .primary')?.textContent.includes('46 条') && !document.querySelector('footer .secondary')","混选只可完成");
  insert.run("batch-arrival", "新到期", past+200, past, past, past, null, 0);
  await refresh();
  await click("footer .primary");
  await expect("!document.querySelector('footer') && !!document.querySelector('#row-batch-arrival')","新到提醒留待下次");
  assert.equal(db.prepare("SELECT count(*) AS n FROM reminders WHERE id LIKE 'batch-%' AND done IS NOT NULL").get().n,46);
  await click("#overdue-back");
  await until("!!document.querySelector('#date')","返回卡片");
  await evaluate("window.__TAURI_INTERNALS__.invoke('change',{action:{kind:'complete',id:'batch-arrival'}})");
}
