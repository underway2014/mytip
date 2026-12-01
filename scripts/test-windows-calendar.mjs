// Run against the dedicated build from qa.tauri.json. All reminders and WebView
// data live in a temporary directory owned by this run.
import { exerciseSeries, exerciseCardLabels } from "./test-windows-series.mjs";
import { exerciseSettings, sampleBackdrop } from "./test-windows-settings.mjs";
import { exerciseHome } from "./test-windows-home.mjs";
import { exerciseScenes } from "./test-windows-scenes.mjs";
import { exerciseCenter } from "./test-windows-center.mjs";
import { exerciseOverdue } from "./test-windows-overdue.mjs";
import { exerciseRecovery } from "./test-windows-recovery.mjs";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { copyFile, mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as delay } from "node:timers/promises";

async function waitFor(read, label, child) {
  const until = Date.now() + 20000;
  while (Date.now() < until) {
    if (child.exitCode !== null || child.signalCode)
      throw Error("测试实例已退出");
    const value = await read();
    if (value) return value;
    await delay(40);
  }
  throw Error("等待超时：" + label);
}

function seed(filename) {
  const db = new DatabaseSync(filename);
  try {
    db.exec("BEGIN IMMEDIATE");
    assert.equal(db.prepare("SELECT count(*) AS n FROM reminders").get().n, 0);
    const insert = db.prepare(
      "INSERT INTO reminders(id,title,due,done,created,updated) VALUES(?,?,?,?,?,?)",
    );
    const today = new Date();
    const busyDay = +new Date(today.getFullYear(), today.getMonth() - 1, 15);
    const history = +new Date(today.getFullYear(), today.getMonth() - 3, 1);
    for (let i = 0; i < 10000; i++) {
      const time = history + i * 60000;
      insert.run("history-" + i, "历史提醒 " + i, time, time, history, history);
    }
    for (let i = 0; i < 200; i++) {
      insert.run(
        "busy-" + i,
        "当日事项 " + i,
        busyDay + i,
        null,
        busyDay,
        busyDay,
      );
    }
    db.exec("COMMIT");
    return busyDay;
  } finally {
    db.close();
  }
}

async function exerciseCalendar(busyDay) {
  // This function runs inside the test WebView. Wait for actual content as well
  // as its corresponding month marker before sampling a presented frame.
  const el = (selector) => document.querySelector(selector);
  const frames = () =>
    new Promise((resolve) =>
      requestAnimationFrame(() => requestAnimationFrame(resolve)),
    );
  async function until(check) {
    const limit = performance.now() + 5000;
    while (!check()) {
      if (performance.now() > limit)
        throw Error("界面未就绪：" + document.body.innerText);
      await new Promise((resolve) => setTimeout(resolve, 8));
    }
  }
  function verify(condition, message) {
    if (!condition) throw Error(message);
  }
  el("#date").click();
  await until(() => el(".grid .selected"));
  const currentMonth = new Date().getMonth();
  const from = new Date(busyDay);
  const distance =
    (new Date().getFullYear() - from.getFullYear()) * 12 +
    currentMonth -
    from.getMonth();
  for (let i = 0; i < distance; i++) {
    const previous = el(".calendar h1").textContent;
    el('[aria-label="上个月"]').click();
    await until(() => el(".calendar h1").textContent !== previous);
  }
  const selectedDay = "#day-" + busyDay;
  el(selectedDay).click();
  await until(() => el("#row-busy-0") && el(selectedDay + ".selected i"));
  const times = [];
  for (let i = 0; i < 30; i++) {
    el('[aria-label="上个月"]').click();
    await until(
      () =>
        !el(selectedDay + ".selected") &&
        !el(".item") &&
        el(".items").getAttribute("aria-busy") === "false",
    );
    const start = performance.now();
    el('[aria-label="下个月"]').click();
    await until(
      () =>
        el(selectedDay + ".selected i") &&
        el("#row-busy-0") &&
        el(".items").getAttribute("aria-busy") === "false",
    );
    await frames();
    times.push(performance.now() - start);
  }
  async function nextPage() {
    const previous = el(".pager span").textContent;
    el(".pager button:last-child").click();
    await until(() => el(".pager span").textContent !== previous);
  }
  for (let i = 0; i < 4; i++) await nextPage();
  verify(
    document.querySelectorAll(".item").length === 40,
    "列表应只渲染当前页",
  );
  const last = el("#row-busy-199");
  last.focus();
  await frames();
  const scroll = el(".items").scrollTop;
  verify(!last.querySelector(".repeat-tag"), "单次提醒省略周期标签");
  last.click();
  await until(() => el("#detail-back") && innerWidth === 320);
  verify(el(".repeat-rule").textContent === "不重复", "单次详情应注明不重复");
  el("#detail-back").click();
  await until(() => document.activeElement === last && innerWidth === 336);
  verify(scroll === el(".items").scrollTop, "返回时应保留列表位置");
  el("#day-add").focus();
  el("#day-add").click();
  await until(() => document.activeElement?.id === "title");
  el('[aria-label="返回"]').click();
  await until(() => document.activeElement?.id === "day-add");
  verify(
    el(".pager span").textContent.includes("5 / 5"),
    "返回表单来源时应保留页码",
  );
  el('[aria-label="收起月历"]').click();
  await until(() => el("#date") && !el(".items"));
  el("#overdue-link").click();
  await until(() => el("#overdue-back") && el(".pager span"));
  await nextPage();
  const overdue = el(".item");
  overdue.click();
  await until(() => el("#detail-back"));
  el("#detail-back").click();
  await until(() => document.activeElement === overdue);
  overdue.click();
  await until(() => el("#detail-back"));
  el(".detail .primary").click();
  await until(
    () => !el("#detail-back") && !document.getElementById(overdue.id),
  );
  verify(
    el(".pager span").textContent.includes("2 / 5"),
    "处理逾期事项后应保留页码",
  );
  el("#overdue-back").click();
  await until(() => el("#date") && !el(".items"));
  return {
    monthSamples: times.length,
    monthReadyP95ms: Math.round(times.sort((a, b) => a - b)[28] * 10) / 10,
  };
}

async function main() {
  if (process.platform !== "win32" || !process.argv[2])
    throw Error("请传入 Windows QA 构建的 mytip.exe 路径");
  const source = path.resolve(process.argv[2]);
  const dir = await mkdtemp(path.join(tmpdir(), "mytip-calendar-qa-"));
  const exe = path.join(dir, "mytip.exe");
  const dbPath = path.join(dir, "test-profile", "calendar.sqlite3");
  const profile = path.join(dir, "webview");
  let child, socket;
  async function start(debug) {
    const env = { ...process.env, WEBVIEW2_USER_DATA_FOLDER: profile };
    if (debug)
      env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS =
        "--remote-debugging-port=0 --remote-debugging-address=127.0.0.1";
    else delete env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS;
    child = spawn(exe, [], { cwd: dir, env, stdio: "ignore" });
    await once(child, "spawn");
  }
  async function stop() {
    if (child?.pid && child.exitCode === null && !child.signalCode) {
      const exit = once(child, "exit");
      child.kill();
      await exit;
    }
    child = undefined;
  }

  try {
    await copyFile(source, exe);
    const loader = path.join(path.dirname(source), "WebView2Loader.dll");
    if (await stat(loader).catch(() => null))
      await copyFile(loader, path.join(dir, "WebView2Loader.dll"));
    await start(false);
    await waitFor(
      () => stat(dbPath).catch(() => null),
      "隔离数据库（请检查 QA 构建配置）",
      child,
    );
    // Opening the database may precede its schema transaction.
    await waitFor(
      () => {
        const db = new DatabaseSync(dbPath, { readOnly: true });
        try {
          db.exec("PRAGMA busy_timeout=1000");
          return db.prepare("PRAGMA user_version").get().user_version === 7 &&
            !db.prepare("SELECT 1 FROM preferences WHERE key='welcomePending'").get();
        } finally {
          db.close();
        }
      },
      "首次启动并显示欢迎提示",
      child,
    );
    await stop();
    const busyDay = seed(dbPath);
    await start(true);
    const portFile = path.join(profile, "EBWebView", "DevToolsActivePort");
    const port = await waitFor(
      async () =>
        Number(
          (await readFile(portFile, "utf8").catch(() => "")).split(/\s/)[0],
        ),
      "测试 WebView",
      child,
    );
    const page = await waitFor(
      async () => {
        const targets = await fetch("http://127.0.0.1:" + port + "/json/list")
          .then((r) => r.json())
          .catch(() => []);
        return targets.find((t) => t.url === "http://tauri.localhost/");
      },
      "桌角日历页面",
      child,
    );
    socket = new WebSocket(page.webSocketDebuggerUrl);
    await once(socket, "open");
    let sequence = 0;
    function request(method, params, connection = socket) {
      const id = ++sequence;
      return new Promise((resolve, reject) => {
        if (connection.readyState !== WebSocket.OPEN) {
          reject(Error("测试 WebView 已关闭：" + method));
          return;
        }
        const timer = setTimeout(() => fail("界面回归测试超时"), 60000);
        function cleanup() {
          clearTimeout(timer);
          connection.removeEventListener("message", receive);
          connection.removeEventListener("close", closed);
        }
        function fail(message) {
          cleanup();
          reject(Error(message + " " + method));
        }
        function closed() { fail("测试 WebView 已关闭"); }
        function receive({ data }) {
          const reply = JSON.parse(data);
          if (reply.id !== id) return;
          cleanup();
          if (reply.error || reply.result.exceptionDetails)
            reject(Error(JSON.stringify(reply)));
          else resolve(reply.result);
        }
        connection.addEventListener("close", closed);
        connection.addEventListener("message", receive);
        connection.send(JSON.stringify({ id, method, params }));
      });
    }
    const evaluate = async (expression, connection = socket) => {
      const response = await request("Runtime.evaluate", {
        expression, awaitPromise: true, returnByValue: true, userGesture: true,
      }, connection);
      if (response.exceptionDetails) {
        throw Error(response.exceptionDetails.exception?.description ?? response.exceptionDetails.text);
      }
      return response.result.value;
    };
    const setTheme = value => request("Emulation.setEmulatedMedia", {
      features: value ? [{ name: "prefers-color-scheme", value }] : [],
    });
    await waitFor(
      () =>
        evaluate(
          "!document.hidden && document.querySelector('#overdue-link')?.textContent.includes('200 条')",
        ).catch(() => false),
      "已装入测试数据的卡片",
      child,
    );
    if (process.argv.includes("--scenes-only")) {
      await exerciseScenes({port,child,dbPath,evaluate,request,waitFor});
      return;
    }
    if (process.argv.includes("--center-only")) {
      await exerciseCenter({ port, mainId:page.id, child, dbPath, evaluate, request, waitFor });
      console.log("中央提醒窗口回归通过");
      return;
    }
    await exerciseHome({ dbPath, evaluate, request, waitFor, child });
    if (process.argv.includes("--home-only")) return;
    const restarting = process.argv.includes("--settings-only");
    await exerciseSettings({ port, child, evaluate, waitFor, restarting, dbPath, setTheme });
    if (restarting) {
      socket.close();
      await stop();
      await start(false);
      await waitFor(() => {
        try {
          const [black, white] = sampleBackdrop(child.pid);
          return Math.abs(white-black-127) <= 5;
        } catch { return false; }
      }, "应用重启后仍为 50% 透明度", child);
      console.log("设置窗口、桌面像素、提醒默认值、草稿和重启回归通过");
      return;
    }
    const result = await evaluate(
      "(" + exerciseCalendar.toString() + ")(" + busyDay + ")",
    );
    await evaluate("(" + exerciseSeries.toString() + ")()");
    const recovery = await exerciseRecovery({
      child, dbPath, evaluate, waitFor, setTheme, request,
      show: async () => {
        const second = spawn(exe, [], { cwd: dir, stdio: "ignore" });
        const [code] = await once(second, "exit");
        assert.equal(code, 0);
      },
    });
    const fixture = new DatabaseSync(dbPath);
    try {
      fixture.exec("UPDATE reminders SET done=due WHERE (id LIKE 'busy-%' OR id LIKE 'resume-%') AND done IS NULL");
      await exerciseOverdue({ db: fixture, evaluate, waitFor, child });
    } finally {
      fixture.close();
    }
    await evaluate("(" + exerciseCardLabels.toString() + ")()");
    await exerciseCenter({ port, mainId:page.id, child, dbPath, evaluate, request, waitFor });
    console.log(JSON.stringify({ ...result, ...recovery }));
    assert.ok(result.monthReadyP95ms <= 200, "繁忙日翻月 P95 超过 200 毫秒");
  } finally {
    socket?.close();
    await stop();
    await rm(dir, {
      recursive: true,
      force: true,
      maxRetries: 15,
      retryDelay: 200,
    });
  }
}
await main();
