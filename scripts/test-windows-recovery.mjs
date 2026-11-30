import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";

export async function exerciseRecovery({ child, dbPath, evaluate, waitFor, show, setTheme, request }) {
  const send = (action) => execFileSync("powershell.exe", [
    "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
    fileURLToPath(new URL("./test-window-message.ps1", import.meta.url)),
    "-TargetProcessId", String(child.pid), "-Action", action,
  ], { timeout: 15000 });
  const waitUI = (condition, label) => waitFor(() => evaluate(condition), label, child);
  // Only the test WebView sees this clock. SQLite and Windows use real time.
  const clock = async (date) => {
    await evaluate(`(() => {
      const start = performance.now(), base = +new Date(${date});
      Date.now = () => base + Math.floor(performance.now() - start);
    })()`);
    send("Clock");
  };
  const selected = (date) =>
    `document.querySelector('.grid .selected')?.id === 'day-' + (+new Date(${date}))`;
  await evaluate("window.originalDateNow = Date.now");
  try {
    await clock("2028, 1, 29, 23, 59, 53");
    await evaluate("document.querySelector('#date').click()");
    await waitUI(selected("2028, 1, 29"), "闰日");
    assert.equal(await evaluate("document.querySelector('.lunar').innerText"), "农历二月初五");
    await waitUI(selected("2028, 2, 1"), "午夜分钟定时器跨月");
    assert.ok(await evaluate("document.activeElement.matches('.today.selected')"));
    await evaluate("document.getElementById('day-' + (+new Date(2028,2,5))).click()");
    await waitUI("document.querySelector('.lunar').innerText === '农历二月初十 · 惊蛰'", "节气日");
    await evaluate("document.getElementById('day-' + (+new Date(2028,1,29))).click()");
    await clock("2029, 0, 1, 8");
    await waitUI("!document.querySelector('.grid .today')", "跨年的浏览日期");
    assert.ok(await evaluate(selected("2028, 1, 29")));
    await evaluate("document.querySelector('.todaybtn').click()");
    await waitUI(selected("2029, 0, 1"), "回到今天");
    await evaluate("document.querySelector('#day-add').focus(); document.activeElement.click()");
    await waitUI("document.activeElement?.id === 'title'", "新建表单");
    await evaluate(`(() => {
      const input = document.querySelector('#title');
      input.value = '保留跨日草稿';
      input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    for (const theme of ["light", "dark"]) {
      await setTheme(theme);
      await waitUI(`getComputedStyle(document.documentElement).colorScheme === "${theme}"`, "系统配色");
      assert.ok(await evaluate("document.activeElement.value === '保留跨日草稿'"));
    }
    send("Hide");
    await setTheme("light");
    await show();
    await waitUI("document.visibilityState === 'visible' && getComputedStyle(document.documentElement).colorScheme === 'light'", "托盘唤回配色");
    await setTheme(null);
    await clock("2029, 0, 2, 8");
    await waitUI(selected("2029, 0, 2"), "在编辑期间跨日");
    assert.ok(await evaluate("document.activeElement.value === '保留跨日草稿'"));
    await evaluate("document.querySelector('form').closest('section').querySelector('[aria-label=返回]').click()");
    await waitUI("document.querySelector('[role=alertdialog]') !== null", "草稿保护");
    await evaluate("document.querySelector('[role=alertdialog] .secondary').click()");
    await waitUI("document.activeElement?.id === 'day-add'", "草稿返回焦点");
    await evaluate("document.querySelector('[aria-label=收起月历]').click()");
  } finally {
    await evaluate("Date.now = window.originalDateNow; delete window.originalDateNow");
    send("Clock");
  }

  const db = new DatabaseSync(dbPath);
  try {
    db.exec("PRAGMA busy_timeout=3000");
    const overdue = db.prepare("SELECT COUNT(*) AS n FROM reminders WHERE done IS NULL AND due <= ?");
    const before = overdue.get(Date.now()).n;
    await waitUI("innerWidth === 240 && document.querySelector('#hide-to-tray')", "卡片布局就绪");
    const bounds = await evaluate("document.querySelector('#hide-to-tray').getBoundingClientRect().toJSON()");
    const pointer = { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 };
    await request("Input.dispatchMouseEvent", { type: "mouseMoved", ...pointer });
    await waitUI("getComputedStyle(document.querySelector('#hide-to-tray')).opacity === '1'", "悬停显示收起按钮");
    await request("Input.dispatchMouseEvent", { type: "mousePressed", ...pointer, button: "left", clickCount: 1 });
    await request("Input.dispatchMouseEvent", { type: "mouseReleased", ...pointer, button: "left", clickCount: 1 });
    send("WaitHidden");
    send("TrayClick");
    send("WaitShown");
    await waitUI("!document.hidden", "托盘左键唤回");
    await evaluate("document.querySelector('#quick-add').focus()");
    for (const key of ["Tab", "Enter"]) {
      const keyCode = key === "Tab" ? 9 : 13;
      const event = { key, code: key, windowsVirtualKeyCode: keyCode, nativeVirtualKeyCode: keyCode };
      await request("Input.dispatchKeyEvent", { ...event, type: "keyDown", text: key === "Enter" ? "\r" : "" });
      await request("Input.dispatchKeyEvent", { ...event, type: "keyUp" });
      if (key === "Tab") await waitUI("document.activeElement.id === 'hide-to-tray'", "键盘聚焦收起按钮");
    }
    send("WaitHidden");
    // Simulate two deadlines missed while the scheduler is asleep. Direct SQL
    // deliberately bypasses the normal command that wakes the scheduler.
    const at = Date.now();
    const insert = db.prepare(
      "INSERT INTO reminders(id,title,due,created,updated) VALUES(?,?,?,?,?)",
    );
    for (const id of ["resume-a", "resume-b"]) insert.run(id, id, at - 30000, at, at);
    const markers = db.prepare(
      "SELECT notified FROM reminders WHERE id IN ('resume-a','resume-b') ORDER BY id",
    );
    assert.ok(markers.all().every((r) => r.notified === null));
    const sent = Date.now();
    send("Resume");
    await waitFor(() => markers.all().every((r) => r.notified !== null), "恢复调度", child);
    const [a, b] = markers.all();
    assert.equal(a.notified, b.notified);
    assert.ok(a.notified >= sent);
    send("Resume");
    await show();
    await waitUI(`!document.hidden && document.querySelector('#overdue-link')?.textContent.includes('逾期 ${before + 2} 条')`, "恢复后的逾期汇总");
    assert.deepEqual(markers.all().map((r) => r.notified), [a.notified, b.notified]);
    return { missedReminders: 2, overdueAfterWake: before + 2 };
  } finally {
    db.close();
  }
}
