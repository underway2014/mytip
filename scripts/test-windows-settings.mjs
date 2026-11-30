import assert from "node:assert/strict";
import path from "node:path";
import { readFile } from "node:fs/promises";
import { once } from "node:events";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

export function sampleBackdrop(pid) {
  const path = fileURLToPath(new URL("./test-card-background.ps1", import.meta.url));
  return execFileSync("powershell.exe", ["-NoProfile","-ExecutionPolicy","Bypass","-File",path,
    "-TargetProcessId",String(pid)], { encoding:"utf8", windowsHide:true, timeout:15000 }).trim().split(",").map(Number);
}

export async function exerciseSettings({ port, child, evaluate, waitFor, restarting, dbPath }) {
  const send = action => execFileSync("powershell.exe",["-NoProfile","-ExecutionPolicy","Bypass","-File",
        fileURLToPath(new URL("./test-window-message.ps1",import.meta.url)),
        "-TargetProcessId",String(child.pid),"-Action",action], { windowsHide:true, encoding:"utf8", timeout:15000 });
  const confirm = (title, filename) => {
    const args = ["-NoProfile","-ExecutionPolicy","Bypass","-File",
      fileURLToPath(new URL("./test-settings-dialog.ps1",import.meta.url)),
      "-TargetProcessId",String(child.pid),"-DialogTitle",title];
    if (filename) args.push("-FileName",filename);
    execFileSync("powershell.exe", args, { windowsHide:true, timeout:20000 });
  };
  const check = (test, label) => waitFor(test, label, child);
  const targets = () => fetch("http://127.0.0.1:" + port + "/json/list").then(r => r.json());
  const selected = page => page.url.includes("?settings");
  const invoke = name => "window.__TAURI_INTERNALS__.invoke('" + name + "')";
  const value = async () => evaluate(invoke("read_settings"));
  await evaluate("document.querySelector('#date').click()");
  await check(() => evaluate("!!document.querySelector('#open-settings')"), "月历设置入口");
  await evaluate("document.querySelector('#open-settings').click()");
  const page = await check(async () => (await targets()).find(selected), "独立设置窗口");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await once(socket, "open");
  const settings = js => evaluate(js, socket);
  async function pick(selector, value) {
    await check(() => settings("!document.querySelector(" + JSON.stringify(selector) + ").disabled"), "设置可编辑");
    await settings(`{ const el=document.querySelector(${JSON.stringify(selector)}); el.value=${JSON.stringify(value)}; el.dispatchEvent(new Event('change')); }`);
  }
  async function slider(n) {
    await settings(`{ const el=document.querySelector('#transparency'); el.value=${n}; el.dispatchEvent(new Event('input')); }`);
    await check(() => evaluate("document.querySelector('.compact')?.style.getPropertyValue('--paper-opacity') === '" + (100-n) + "%'"), "即时预览 " + n);
  }
  try {
    await check(() => settings("!!document.querySelector('#transparency')"), "设置已载入");
    await evaluate(invoke("open_settings"));
    assert.equal((await targets()).filter(selected).length, 1);
    await check(() => evaluate("!!document.querySelector('.card') && innerWidth === 240"), "月历切换为实物预览");
    for (const n of [0, 50, 100]) {
      await slider(n);
      const [black, white] = sampleBackdrop(child.pid);
      assert.ok(Math.abs((white-black) - 2.55*n) <= 5, "桌面实际背景 " + [n,black,white]);
    }
    await settings("document.querySelector('#transparency').dispatchEvent(new Event('change'))");
    await check(async () => (await value()).transparency === 100, "保存透明度");
    await settings("document.querySelector('.scale button').click()");
    await check(async () => (await value()).transparency === 0, "恢复实色");
    await slider(50);
    await settings("document.querySelector('#transparency').dispatchEvent(new Event('change'))");
    await check(async () => (await value()).transparency === 50, "保存 50%");
    const startup = "document.querySelectorAll('input[type=checkbox]')[1]";
    const originalStartup = (await value()).autostart;
    try {
      await settings(startup + ".click()");
      await check(async () => (await value()).autostart === !originalStartup, "Windows 登录启动状态");
    } finally {
      await settings("window.__TAURI_INTERNALS__.invoke('write_setting',{setting:{key:'autostart',value:" + originalStartup + "}})");
    }
    const pin = "document.querySelectorAll('input[type=checkbox]')[0]";
    await settings(pin + ".click()");
    await check(async () => (await value()).pinned, "置顶已开启");
    if (restarting) assert.equal(send("TrayPinned").trim(), "True");
    await settings(pin + ".click()");
    await check(async () => !(await value()).pinned, "置顶已关闭");
    await pick("#default-dwell", "false");
    await check(async () => !(await value()).defaultManual, "自动收起默认值");
    await pick("#default-delivery", "false");
    await check(async () => !(await value()).defaultCentered, "系统通知默认值");
    await settings("setTimeout(() => window.__TAURI_INTERNALS__.invoke('plugin:window|close'), 50); true");
    await check(async () => !(await targets()).some(selected), "设置窗口已释放");
    await check(() => evaluate("innerWidth === 336 && document.querySelector('.calendar')?.offsetWidth > 0"), "恢复原月历");
    await evaluate("document.querySelector('#day-add').click()");
    await check(() => evaluate("document.querySelector('#delivery')?.value === 'false'"), "表单使用默认提示");
    await evaluate("document.querySelector('#delivery').value='true'; document.querySelector('#delivery').dispatchEvent(new Event('change'))");
    await check(() => evaluate("document.querySelector('#dwell')?.value === 'false'"), "单条可覆盖且保留默认停留方式");
    await evaluate("document.querySelector('#title').value='设置草稿'; document.querySelector('#title').dispatchEvent(new Event('input'))");
    await evaluate(invoke("open_settings"));
    const again = await check(async () => (await targets()).find(selected), "从表单重新打开设置");
    const second = new WebSocket(again.webSocketDebuggerUrl);
    await once(second,"open");
    try {
      await check(() => evaluate("document.querySelector('#transparency')?.value === '50'", second), "重开保留设置");
      if (restarting) {
        const backup = path.join(path.dirname(dbPath), "settings-qa.json");
        await evaluate("document.querySelector('.settings .actions button').click()", second);
        confirm("导出全部数据（提醒正文以明文保存）", backup);
        confirm("备份与恢复");
        const records = JSON.parse(await readFile(backup, "utf8"));
        assert.equal(records[0].preferences.transparency, "50");
        assert.equal(records[0].preferences.defaultCentered, "false");
        assert.ok(!("autostart" in records[0].preferences));
      }
      for (const [key, val] of [["defaultCentered",true],["defaultManual",true],["transparency",restarting ? 50 : 0]]) {
        await evaluate("window.__TAURI_INTERNALS__.invoke('write_setting',{setting:" + JSON.stringify({key,value:val}) + "})", second);
      }
      await evaluate("setTimeout(() => window.__TAURI_INTERNALS__.invoke('plugin:window|close'), 50); true", second);
    } finally { second.close(); }
    await check(() => evaluate("document.querySelector('#title')?.value === '设置草稿' && innerWidth === 320"), "预览保留表单草稿");
    await evaluate("document.querySelector('form').closest('section').querySelector('[aria-label=返回]').click()");
    await check(() => evaluate("!!document.querySelector('[role=alertdialog] .secondary')"), "退出草稿确认");
    await evaluate("document.querySelector('[role=alertdialog] .secondary').click()");
    await check(() => evaluate("document.querySelector('#day-add')?.offsetWidth > 0"), "返回月历");
    await evaluate("document.querySelector('[aria-label=收起月历]').click()");
    await check(() => evaluate("!!document.querySelector('.card') && innerWidth === 240"), "返回卡片");
    if (restarting) {
      send("Hide");
      send("TraySettings");
      const last = await check(async () => (await targets()).find(selected), "打开备份设置");
      const client = new WebSocket(last.webSocketDebuggerUrl);
      await once(client,"open");
      try {
        await check(() => evaluate("!!document.querySelector('#transparency')",client), "设置已就绪");
        await evaluate("window.__TAURI_INTERNALS__.invoke('write_setting',{setting:{key:'transparency',value:0}})",client);
        await evaluate("document.querySelector('.settings .actions button:last-child').click()",client);
        confirm("导入备份", path.join(path.dirname(dbPath), "settings-qa.json"));
        confirm("确认替换本机数据");
        confirm("备份与恢复");
        const restored = await value();
        assert.equal(restored.transparency,50);
        assert.equal(restored.defaultCentered,false);
        assert.equal(restored.defaultManual,false);
        assert.equal(restored.autostart,originalStartup);
        await check(() => evaluate("document.querySelector('#transparency')?.value==='50' && innerWidth>320",client),"恢复后的设置窗口");
        await evaluate("setTimeout(() => window.__TAURI_INTERNALS__.invoke('plugin:window|close'),50);true",client);
        await check(async () => !(await targets()).some(selected), "恢复后关闭设置");
      } finally { client.close(); }
      send("Hide"); send("TrayClick"); send("WaitShown");
      const [black, white] = sampleBackdrop(child.pid);
      assert.ok(Math.abs(white-black-127)<=5, "托盘唤回保留 50% 透明度");
    }
  } finally { socket.close(); }
}
