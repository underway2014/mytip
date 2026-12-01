import assert from "node:assert/strict";
import path from "node:path";
import { readFile } from "node:fs/promises";
import { once } from "node:events";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

function sampleColors(pid, point) {
  const path = fileURLToPath(new URL("./test-card-background.ps1", import.meta.url));
  const coordinates = point ? ["-X", String(point.x), "-Y", String(point.y)] : [];
  if (point?.width) coordinates.push("-Width", String(point.width), "-Height", String(point.height));
  if (point?.darkInk) coordinates.push("-DarkInk");
  return execFileSync("powershell.exe", ["-NoProfile","-ExecutionPolicy","Bypass","-File",path,
    "-TargetProcessId",String(pid), ...coordinates], { encoding:"utf8", windowsHide:true, timeout:15000 }).trim().split(",").map(Number);
}

export function sampleBackdrop(pid) {
  return sampleColors(pid).map(rgb => rgb >> 16);
}

function luminance(rgb) {
  const linear = rgb.map(channel => {
    const v = channel / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
}

async function checkCardContrast({ pid, evaluate, setTheme }) {
  try {
    for (const theme of ["light", "dark"]) {
      await setTheme(theme);
      await evaluate("new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))");
      const points = await evaluate(`[".weekday", ".bigdate > span:first-child", ".date-unit:last-child", "#overdue-link", ".lunar-label", ".agenda-copy .truncate", ".agenda time", ".card-footer"].map(text => {
        const el=document.querySelector(text);
        const range=document.createRange();
        range.selectNodeContents(el);
        const rect=range.getBoundingClientRect();
        // Resolve color-mix() into sRGB before comparing with physical screen pixels.
        const ctx=document.createElement("canvas").getContext("2d");
        ctx.fillStyle=getComputedStyle(el).color;
        ctx.fillRect(0,0,1,1);
        return {text,rgb:Array.from(ctx.getImageData(0,0,1,1).data).slice(0,3),
          x:rect.left/innerWidth,y:rect.top/innerHeight,width:rect.width/innerWidth,height:rect.height/innerHeight};
      })`);
      let minimum = Infinity;
      for (const point of points) {
        const ink = luminance(point.rgb);
        for (const pixel of sampleColors(pid, { ...point, darkInk: theme === "light" })) {
          const paper = luminance([pixel >> 16, (pixel >> 8) & 255, pixel & 255]);
          const contrast = (Math.max(paper, ink) + 0.05) / (Math.min(paper, ink) + 0.05);
          assert.ok(contrast >= 4.5, `${theme} ${point.text} 文字对比度 ${contrast.toFixed(2)}`);
          minimum = Math.min(minimum, contrast);
        }
      }
      console.log(`${theme} 桌角卡片最低采样对比度 ${minimum.toFixed(2)}:1`);
    }
  } finally { await setTheme(null); }
}

export async function exerciseSettings({ port, child, evaluate, waitFor, restarting, dbPath, setTheme }) {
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
    assert.equal((await value()).transparency, 20, "全新配置默认透明度");
    const version = await settings(invoke("plugin:app|version"));
    assert.match(version, /^\d+\.\d+\.\d+$/);
    await check(() => settings(`document.querySelector('.settings footer')?.textContent.trim() === ${JSON.stringify("当前版本　" + version)}`), "设置显示当前安装版本 " + version);
    await evaluate(invoke("open_settings"));
    assert.equal((await targets()).filter(selected).length, 1);
    await check(() => evaluate("!!document.querySelector('.card') && innerWidth === 240"), "月历切换为实物预览");
    const change = action => evaluate("window.__TAURI_INTERNALS__.invoke('change'," + JSON.stringify({action}) + ")");
    const ids = ["setting-row-1", "setting-row-2", "setting-row-3"];
    try {
      for (const id of ids) await change({kind: "create", id, title: id, due: Date.now() + 86400000});
      for (const [rows, height] of [[3,224], [1,140], [2,188]]) {
        await pick("#card-rows", String(rows));
        await check(() => evaluate("innerHeight === " + height + " && document.querySelectorAll('.agenda').length===" + rows), "卡片显示条数及高度");
      }
    } finally {
      for (const id of ids) await change({kind: "delete", id});
    }
    await check(() => evaluate("innerHeight===140"), "空状态自动收紧");
    for (const shown of [false, true]) {
      await settings("document.querySelector('#show-lunar').click()");
      await check(() => evaluate("!!document.querySelector('.lunar-label') === " + shown), "首页农历开关");
    }
    for (const n of [0, 50, 100]) {
      await slider(n);
      const [black, white] = sampleBackdrop(child.pid);
      assert.ok(Math.abs((white-black) - 2.55*n) <= 5, "桌面实际背景 " + [n,black,white]);
    }
    await change({kind: "create", id: "contrast-row", title: "项目评审", due: Date.now() + 600000});
    try {
      await check(() => evaluate("!!document.querySelector('#next-contrast-row')"), "提醒行已显示");
      await checkCardContrast({ pid: child.pid, evaluate, setTheme });
      assert.ok(await evaluate(`[...document.querySelectorAll(".card .bigdate, .date-meta span, .agenda-copy, .agenda-head button, .agenda time, .card-footer > *")]
        .every(el=>getComputedStyle(el).backgroundColor==="rgba(0, 0, 0, 0)" && getComputedStyle(el).boxShadow==="none")`), "文字区域应透出桌面");
    } finally { await change({ kind: "delete", id: "contrast-row" }); }
    await settings("document.querySelector('#transparency').dispatchEvent(new Event('change'))");
    await check(async () => (await value()).transparency === 100, "保存透明度");
    await settings("document.querySelector('.scale button').click()");
    await check(async () => (await value()).transparency === 20, "恢复默认透明度 20%");
    await slider(50);
    await settings("document.querySelector('#transparency').dispatchEvent(new Event('change'))");
    await check(async () => (await value()).transparency === 50, "保存 50%");
    const startup = "document.querySelector('#autostart')";
    const originalStartup = (await value()).autostart;
    try {
      await settings(startup + ".click()");
      await check(async () => (await value()).autostart === !originalStartup, "Windows 登录启动状态");
    } finally {
      await settings("window.__TAURI_INTERNALS__.invoke('write_setting',{setting:{key:'autostart',value:" + originalStartup + "}})");
    }
    const pin = "document.querySelector('#pinned')";
    assert.equal((await value()).pinned, true, "全新配置默认置顶");
    await settings(pin + ".click()");
    await check(async () => !(await value()).pinned, "置顶已关闭");
    if (restarting) assert.equal(send("TrayPinned").trim(), "False");
    await settings(pin + ".click()");
    await check(async () => (await value()).pinned, "置顶已开启");
    if (restarting) assert.equal(send("TrayPinned").trim(), "True");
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
      for (const [key, val] of [["defaultCentered",true],["defaultManual",true],["transparency",restarting ? 50 : 20]]) {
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
