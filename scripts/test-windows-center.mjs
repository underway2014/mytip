// Exercise the separate reminder WebView using the runner's isolated profile.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { once } from "node:events";
import { DatabaseSync } from "node:sqlite";

export async function exerciseCenter({ port, mainId, child, dbPath, evaluate, request, waitFor }) {
  const targets = () => fetch("http://127.0.0.1:" + port + "/json/list").then(r => r.json());
  const db = new DatabaseSync(dbPath);
  const read = id => db.prepare("SELECT done,due,notified,centered FROM reminders WHERE id=?").get(id);
  try {
    for (const action of ["snooze", "complete", "overlap", "timeout", "hover", "dismiss", "group"]) {
      const ids = action === "group" ? ["center-g1", "center-g2"] : ["center-" + action];
      const due = Date.now() + 900;
      const title = action === "complete" ? "起来走走，喝杯水" : ids[0];
      for (const id of ids) {
        const change = { kind:"create", id, title:ids.length === 1 ? title : id, due };
        if (action === "complete") change.repeatDays = 1;
        if (action === "timeout" || action === "hover") change.manual = false;
        await evaluate("window.__TAURI_INTERNALS__.invoke('change',{action:" + JSON.stringify(change) + "})");
      }
      const popup = await waitFor(async () => (await targets()).find(p => p.type === "page" &&
        p.id !== mainId && p.url.startsWith("http://tauri.localhost")), "中央提醒窗口 " + action, child);
      const socket = new WebSocket(popup.webSocketDebuggerUrl);
      await once(socket, "open");
      const run = expr => evaluate(expr, socket);
      try {
        await waitFor(() => run("!!document.querySelector('.center-notice.visible')"), "中央提醒内容", child);
        assert.equal(await run("document.querySelector('h1').textContent"),
          ids.length === 1 ? title : "2 条提醒到时间了");
        assert.match(await run("document.querySelector('header time').textContent"), /^\d{2}:\d{2}$/);
        assert.equal(await run("!!document.querySelector('.countdown')"), ["timeout", "hover"].includes(action));
        if (action === "complete") {
          assert.equal(await run("document.querySelector('header .cycle').textContent"), "· 每天");
          assert.equal(await run("document.querySelector('.primary').textContent"), "完成本次");
        }
        if (action === "snooze") {
          const geometry = execFileSync("powershell.exe", ["-NoProfile","-ExecutionPolicy","Bypass","-File",
            fileURLToPath(new URL("./test-center-window.ps1",import.meta.url)),"-TargetProcessId",String(child.pid)],
            {encoding:"utf8",windowsHide:true}).trim();
          const [dx,dy,visible,foreground] = geometry.split(",").map(Number);
          assert.ok(Math.abs(dx) <= 4 && Math.abs(dy) <= 4 && visible === 1 && foreground === 0, geometry);
        }
        if (action === "overlap") {
          const bounds = () => run("document.querySelector('.primary').getBoundingClientRect().toJSON()");
          await run("Promise.all(document.querySelector('.center-notice').getAnimations().map(animation => animation.finished))");
          const original = await bounds();
          const next = { kind:"create", id:"center-next", title:"排队提醒", due:Date.now()+450 };
          await evaluate("window.__TAURI_INTERNALS__.invoke('change',{action:" + JSON.stringify(next) + "})");
          await waitFor(() => run("document.querySelector('.extra').textContent === '另有 1 条'"), "同窗追加提醒", child);
          const y = await run("document.querySelector('.center-notice').style.width='calc(100% - 8px)'; innerHeight - 3");
          await request("Input.dispatchMouseEvent",{type:"mouseMoved",x:338,y},socket);
          await new Promise(resolve => setTimeout(resolve, 6600));
          await run("document.querySelector('.center-notice').style.width=''");
          assert.equal(await run("document.querySelector('h1').textContent"),ids[0]);
          assert.deepEqual(await bounds(),original);
          assert.equal((await targets()).filter(p => p.url.includes("?center")).length,1);
          await run("document.querySelector('.primary').click()");
        } else if (action === "hover") {
          await waitFor(async () => {
            await request("Input.dispatchMouseEvent", {type:"mouseMoved",x:50,y:40}, socket);
            return run("document.querySelector('.center-notice.visible')?.matches(':hover')");
          }, "鼠标进入中央提醒", child);
          await new Promise(resolve => setTimeout(resolve, 6300));
          assert.ok(await run("document.querySelector('.center-notice.visible')?.matches(':hover')"));
          await run("document.querySelector('[aria-label=收起本次提醒]').click()");
        } else if (action === "timeout") {
          await request("Emulation.setFocusEmulationEnabled", {enabled:true}, socket);
          await run("document.querySelector('.primary').focus()");
          assert.ok(await run("document.querySelector('.center-notice').matches(':focus-within')"));
          const countdownState = () => run("document.querySelector('.countdown span').getAnimations()[0].playState");
          await waitFor(async () => await countdownState() === "paused", "倒计时线随焦点暂停", child);
          await new Promise(resolve => setTimeout(resolve, 6300));
          assert.ok(await run("!!document.querySelector('.center-notice.visible')"));
          await run("document.activeElement.blur()");
          // WebView2 ignores synthetic moves outside its viewport. Reserve a narrow
          // strip in this test page so a real pointerleave is dispatched to the card.
          const y = await run("document.querySelector('.center-notice').style.height='calc(100dvh - 8px)'; innerHeight - 2");
          await request("Input.dispatchMouseEvent", {type:"mouseMoved",x:50,y:40}, socket);
          await request("Input.dispatchMouseEvent", {type:"mouseMoved",x:50,y}, socket);
          await waitFor(async () => await countdownState() === "running", "倒计时线恢复", child);
        } else {
          const selector = action === "snooze" ? ".secondary" : action === "dismiss" ? "[aria-label=收起本次提醒]" : ".primary";
          await run("document.querySelector('" + selector + "').click()");
        }
        await waitFor(async () => !(await targets()).some(p => p.id === popup.id), "关闭并释放中央提醒 " + action, child)
          .catch(async error => {
            const state = await run("JSON.stringify([document.activeElement?.outerHTML, document.querySelector('.center-notice')?.matches(':hover'), document.body.innerText])");
            throw Error(error.message + " " + state);
          });
      } finally {
        socket.close();
      }
      const item = read(ids[0]);
      assert.equal(item.centered, 1);
      if (action === "snooze") {
        assert.ok(item.due >= due + 600000 && item.notified === null && item.done === null);
      } else if (action === "complete" || action === "overlap") {
        assert.ok(item.done >= due);
      } else {
        assert.ok(item.done === null && item.notified >= due);
      }
      if (action === "overlap") {
        const next = await waitFor(async () => (await targets()).find(p => p.url.includes("?center") && p.id !== popup.id), "下一条提醒",child);
        const other = new WebSocket(next.webSocketDebuggerUrl);
        await once(other,"open");
        try {
          await waitFor(() => evaluate("document.querySelector('.center-notice.visible h1')?.textContent === '排队提醒'",other), "排队提醒标题",child);
          assert.equal(read("center-next").done,null);
          await evaluate("document.querySelector('[aria-label=收起本次提醒]').click()",other);
          await waitFor(async () => !(await targets()).some(p => p.id === next.id),"收起排队提醒",child);
        } finally { other.close(); }
      }
      if (action === "group") await waitFor(() => evaluate("!!document.querySelector('#overdue-back')"), "分组提醒列表", child);
    }
  } finally {
    db.close();
  }
}
