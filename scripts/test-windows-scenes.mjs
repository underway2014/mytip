// Runs inside the isolated test profile created by test-windows-calendar.mjs.
import assert from "node:assert/strict";
import { once } from "node:events";
import { execFileSync } from "node:child_process";
import { readFile, writeFile, readdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";
import {
  zipSync,
  unzipSync,
  strToU8,
  strFromU8,
} from "three/addons/libs/fflate.module.js";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as delay } from "node:timers/promises";

export async function exerciseScenes({
  port,
  child,
  evaluate,
  request,
  waitFor,
  dbPath,
}) {
  const pages = () =>
    fetch("http://127.0.0.1:" + port + "/json/list", {
      signal: AbortSignal.timeout(5000),
    }).then((r) => r.json());
  const check = (f, label) => waitFor(f, label, child);
  async function connect(query, previous) {
    const page = await check(
      async () => (await pages()).find(
        (p) => p.url.includes(query) && p.webSocketDebuggerUrl !== previous?.url,
      ),
      query,
    );
    const socket = new WebSocket(page.webSocketDebuggerUrl);
    await once(socket, "open", { signal: AbortSignal.timeout(5000) });
    return socket;
  }
  const call = (name, args = {}) =>
    "window.__TAURI_INTERNALS__.invoke(" +
    JSON.stringify(name) +
    "," +
    JSON.stringify(args) +
    ")";
  const read = new DatabaseSync(dbPath);
  const snapshot = () =>
    read
      .prepare("SELECT count(*) AS n,sum(done IS NOT NULL) AS d FROM reminders")
      .get();
  const profileResources = process.argv.includes("--scene-profile");
  const resources = (label) => {
    if (!profileResources) return;
    const output = execFileSync(
      "powershell.exe",
      [
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        fileURLToPath(new URL("./measure-scene.ps1", import.meta.url)),
        "-AppProcessId",
        String(child.pid),
      ],
      { encoding: "utf8", timeout: 45000, windowsHide: true },
    );
    console.log(label, output.trim());
  };
  const ordinaryDue = Date.now() + 200;
  await evaluate(
    call("change", {
      action: {
        kind: "create",
        id: "scene-baseline",
        title: "普通提醒基线",
        due: ordinaryDue,
      },
    }),
  );
  const ordinary = await connect("?center");
  try {
    await check(
      () =>
        evaluate(
          "!!document.querySelector('.center-notice.visible')",
          ordinary,
        ),
      "普通提醒基线",
    );
    console.log("普通提醒就绪毫秒", Date.now() - ordinaryDue);
    resources("普通提醒");
    await evaluate("document.querySelector('.primary').click()", ordinary);
  } finally {
    ordinary.close();
  }
  await check(
    async () => !(await pages()).some((p) => p.url.includes("?center")),
    "基线气泡关闭",
  );
  await evaluate(call("open_settings"));
  const settings = await connect("?settings");
  const run = (js) => evaluate(js, settings);
  const button = (txt) =>
    "Array.from(document.querySelectorAll('.scene-settings button')).find(b=>b.textContent.trim()===" +
    JSON.stringify(txt) +
    ").click()";
  async function waitReady(fn) {
    await check(async () => {
      const err = await fn(
        "document.querySelector('.scene-settings [role=alert]')?.textContent",
      );
      if (err) throw Error(err);
      return fn(
        "document.querySelector('.scene-canvas')?.dataset.state==='ready'",
      );
    }, "3D 场景已绘制");
  }
  const dialog = (title, file, folder = false) =>
    execFileSync(
      "powershell.exe",
      [
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        fileURLToPath(new URL("./test-settings-dialog.ps1", import.meta.url)),
        "-TargetProcessId",
        String(child.pid),
        "-DialogTitle",
        title,
        "-FileName",
        file,
        ...(folder ? ["-Folder"] : []),
      ],
      { windowsHide: true, timeout: 22000 },
    );
  const dir = path.dirname(dbPath);
  let imported;
  try {
    await check(
      () => run("document.querySelector('#scene-select')?.options.length===1 && document.querySelector('#scene-select').value==='ember-fox'"),
      "内置场景",
    );
    const before = snapshot();
    async function capture(name) {
      const folder = process.argv
        .find((s) => s.startsWith("--scene-previews="))
        ?.slice(17);
      if (!folder) return;
      await delay(1400);
      await run(
        "document.querySelector('.sample').scrollIntoView({block:'center'});document.querySelector('.bubble').style.visibility='hidden'",
      );
      // Capture the actual WebGL frame before the browser invalidates its drawing buffer.
      await run(`window.__posePng=null;{
        const proto=WebGL2RenderingContext.prototype, original=proto.drawElements;
        let pending=false;
        proto.drawElements=function(...args){
          original.apply(this,args);
          if(!pending){pending=true;queueMicrotask(()=>{window.__posePng=this.canvas.toDataURL();proto.drawElements=original;});}
        };
      }`);
      await run(button("追加"));
      const png = await check(() => run("window.__posePng"), "角色模型预览图");
      await writeFile(
        path.join(folder, name + ".png"),
        Buffer.from(png.split(",")[1], "base64"),
      );
      await run("document.querySelector('.bubble').style.visibility=''");
    }
    await run(button("预览"));
    await waitReady(run);
    await capture("ember-fox");
    await run(
      "document.querySelector('.sample canvas').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext()",
    );
    await check(
      () =>
        run(
          "document.querySelector('.scene-canvas')?.dataset.state==='failed'",
        ),
      "WebGL 故障时释放场景",
    );
    await run(button("重播"));
    await waitReady(run);
    for (const name of ["多条到期", "追加", "完成", "延后", "收起", "重播"])
      await run(button(name));
    await waitReady(run);
    await request(
      "Emulation.setEmulatedMedia",
      { features: [{ name: "prefers-reduced-motion", value: "reduce" }] },
      settings,
    );
    await check(
      () =>
        run(
          "document.querySelector('.scene-canvas')?.dataset.state==='static'",
        ),
      "减少动态效果",
    );
    await request("Emulation.setEmulatedMedia", { features: [] }, settings);
    assert.deepEqual(snapshot(), before);
    const create = call("scene_manage", { operation: "create", key: "ember-fox" });
    await run(
      "window.__draft=null;setTimeout(()=>" +
        create +
        ".then(p=>window.__draft=p),0);true",
    );
    dialog("选择示例项目的上级目录", dir, true);
    const draft = await check(() => run("window.__draft"), "创作文件夹");
    const draftFiles = await readdir(draft);
    assert.ok(
      draftFiles.includes("character.glb") &&
        draftFiles.includes("创作指南.md"),
    );
    const scriptPath = path.join(draft, "scene.js");
    const originalScript = await readFile(scriptPath, "utf8");
    await writeFile(
      scriptPath,
      "if (typeof window !== 'undefined' || typeof fetch !== 'undefined' || typeof __TAURI_INTERNALS__ !== 'undefined') throw Error('脚本环境未隔离');\n" +
        originalScript.replace("0.38", "0.45"),
    );
    await run("document.querySelector('.scene-settings details').open=true");
    await run(button("重新加载文件夹…"));
    dialog("重新加载场景文件夹", draft, true);
    await check(
      () => run("/^\\d+$/.test(document.querySelector('#scene-select').value)"),
      "创作文件夹已加载",
    );
    await waitReady(run);
    const archive = path.join(dir, "ember-fox.zip");
    await run(
      "setTimeout(()=>" +
        call("scene_manage", { operation: "export", key: "ember-fox" }) +
        ",0);true",
    );
    dialog("导出提醒场景", archive);
    await check(
      () =>
        readFile(archive)
          .then((b) => b.length > 1000)
          .catch(() => false),
      "导出 ZIP",
    );
    const authorKey = await run(
      "document.querySelector('#scene-select').value",
    );
    await run(button("导入 ZIP…"));
    dialog("导入提醒场景", archive);
    await check(
      () =>
        run(
          "document.querySelector('#scene-select').value!==" +
            JSON.stringify(authorKey),
        ),
      "新包已导入",
    );
    await check(
      () => run("/^\\d+$/.test(document.querySelector('#scene-select').value)"),
      "导入资产",
    );
    imported = await run("document.querySelector('#scene-select').value");
    await waitReady(run);
    const zip = unzipSync(new Uint8Array(await readFile(archive)));
    const invalid = path.join(dir, "incompatible.zip");
    const manifest = JSON.parse(strFromU8(zip["manifest.json"]));
    await writeFile(
      invalid,
      zipSync({
        ...zip,
        "manifest.json": strToU8(
          JSON.stringify({ ...manifest, apiVersion: 99 }),
        ),
      }),
    );
    await run(button("导入 ZIP…"));
    dialog("导入提醒场景", invalid);
    await check(
      () => run("!!document.querySelector('.scene-settings [role=alert]')"),
      "拒绝不兼容的包",
    );
    const broken = path.join(dir, "loop.zip");
    await writeFile(
      broken,
      zipSync({
        ...zip,
        "scene.js": strToU8("function frame(){while(true){}}"),
      }),
    );
    await run(button("导入 ZIP…"));
    dialog("导入提醒场景", broken);
    await check(
      () =>
        run(
          "document.querySelector('.scene-canvas')?.dataset.state==='failed'",
        ),
      "终止超时脚本",
    );
    await run(button("启用场景"));
    const badKey = await run("document.querySelector('#scene-select').value");
    await check(
      async () => (await run(call("scene_library"))).active === badKey,
      "测试故障插件",
    );
    const faultDue = Date.now() + 200;
    await evaluate(
      call("change", {
        action: {
          kind: "create",
          id: "scene-timeout",
          title: "故障时仍可操作",
          due: faultDue,
        },
      }),
    );
    const fallback = await connect("?center");
    try {
      await check(
        () =>
          evaluate(
            "!!document.querySelector('.center-notice.visible')",
            fallback,
          ),
        "故障气泡",
      );
      await connect("?stage=").then((s) => s.close());
      await check(
        async () => !(await pages()).some((p) => p.url.includes("?stage=")),
        "超时角色已清理",
      );
      await evaluate("document.querySelector('.primary').click()", fallback);
      await check(
        () =>
          read
            .prepare("SELECT done FROM reminders WHERE id='scene-timeout'")
            .get()?.done,
        "故障时完成提醒",
      );
    } finally {
      fallback.close();
    }
    await run(
      "const el=document.querySelector('#scene-select');el.value=" +
        JSON.stringify(imported) +
        ";el.dispatchEvent(new Event('change'))",
    );
    await run(button("启用场景"));
    await check(
      async () => (await run(call("scene_library"))).active === imported,
      "启用插件",
    );
    await run(
      "setTimeout(()=>window.__TAURI_INTERNALS__.invoke('plugin:window|close'),0);true",
    );
  } catch (e) {
    read.close();
    throw e;
  } finally {
    settings.close();
  }
  await check(
    async () => !(await pages()).some((p) => p.url.includes("?settings")),
    "关闭设置",
  );
  const cycles = Number(
    process.argv.find((x) => x.startsWith("--scene-stress="))?.split("=")[1] ??
      2,
  );
  const timings = [];
  try {
    // A second arrival updates the current scene. Only the host advances the queue.
    const simultaneous = Date.now() + 650;
    for (const id of ["scene-group-a", "scene-group-b"])
      await evaluate(
        call("change", {
          action: { kind: "create", id, title: id, due: simultaneous },
        }),
      );
    const grouped = await connect("?center");
    const character = await connect("?stage=");
    try {
      await waitReady((js) => evaluate(js, character));
      assert.equal(
        await evaluate("document.querySelector('h1').textContent", grouped),
        "有 2 条提醒到时间了",
      );
      const stageId = (await pages()).find((p) => p.url.includes("?stage=")).id;
      await evaluate(
        call("change", {
          action: {
            kind: "create",
            id: "scene-later",
            title: "追加事项",
            due: Date.now() + 200,
          },
        }),
      );
      await check(
        () =>
          evaluate(
            "document.querySelector('.extra')?.textContent==='另有 1 条'",
            grouped,
          ),
        "真实提醒追加计数",
      );
      assert.deepEqual(
        (await pages())
          .filter((p) => p.url.includes("?stage="))
          .map((p) => p.id),
        [stageId],
      );
      await evaluate(
        "document.querySelector('[aria-label=收起本次提醒]').click()",
        grouped,
      );
    } finally {
      grouped.close();
      character.close();
    }
    const next = await connect("?center", grouped);
    try {
      await check(
        () => evaluate("document.querySelector('h1')?.textContent==='追加事项'", next),
        "队列下一项",
      );
      await evaluate("document.querySelector('.secondary').click()", next);
    } finally {
      next.close();
    }
    await check(
      async () => !(await pages()).some((p) => /\?(center|stage)/.test(p.url)),
      "分组与排队窗口已释放",
    );
    const later = read
      .prepare("SELECT due,done FROM reminders WHERE id='scene-later'")
      .get();
    assert.ok(later.due > simultaneous + 599000 && later.done === null);
    await evaluate(
      call("change", { action: { kind: "delete", id: "scene-later" } }),
    );
    for (let i = 0; i < cycles; i++) {
      const id = "scene-qa-" + i,
        due = Date.now() + 200;
      await evaluate(
        call("change", {
          action: { kind: "create", id, title: "角色测试", due },
        }),
      );
      const card = await connect("?center");
      let stage;
      try {
        await check(
          () =>
            evaluate(
              "!!document.querySelector('.center-notice.visible')",
              card,
            ),
          "气泡可用",
        );
        const bubbleMs = Date.now() - due;
        stage = await connect("?stage=");
        await waitReady((js) => evaluate(js, stage));
        const scheduled = read
          .prepare("SELECT notified FROM reminders WHERE id=?")
          .get(id).notified;
        timings.push({
          bubbleMs,
          sceneMs: Date.now() - due,
          dispatchMs: scheduled - due,
        });
        assert.ok(scheduled >= due && scheduled - due < 2000, "调度超过 2 秒");
        assert.ok(await evaluate("innerWidth>340 && innerHeight>202", stage));
        if (i === 0) {
          assert.equal(
            await evaluate(
              `(()=>{
            const el=document.querySelector('.scene-canvas');
            el.classList.remove('scene-canvas');
            const color=getComputedStyle(document.documentElement).backgroundColor;
            el.classList.add('scene-canvas');return color;
          })()`,
              stage,
            ),
            "rgba(0, 0, 0, 0)",
            "角色退场后窗口仍须透明",
          );
          await delay(1300);
          const probe = execFileSync(
            "powershell.exe",
            [
              "-NoProfile",
              "-ExecutionPolicy",
              "Bypass",
              "-File",
              fileURLToPath(
                new URL("./test-scene-window.ps1", import.meta.url),
              ),
              "-TargetProcessId",
              String(child.pid),
            ],
            { encoding: "utf8", windowsHide: true },
          );
          const secondMonitor = execFileSync(
            "powershell.exe",
            [
              "-NoProfile",
              "-ExecutionPolicy",
              "Bypass",
              "-File",
              fileURLToPath(
                new URL("./test-scene-window.ps1", import.meta.url),
              ),
              "-TargetProcessId",
              String(child.pid),
              "-OtherDisplay",
            ],
            { encoding: "utf8", windowsHide: true },
          );
          console.log(secondMonitor.trim());
          console.log(probe.trim());
          await delay(2300); // Allow the entrance and grooming motion to finish on the new monitor.
          resources("角色停稳");
          await evaluate(
            `window.__sceneDraws=0;{
            const gl=document.querySelector("canvas").getContext("webgl2");
            const draw=gl.drawElements.bind(gl);gl.drawElements=(...args)=>{window.__sceneDraws++;draw(...args);};
          }`,
            stage,
          );
          await delay(300);
          assert.equal(
            await evaluate("window.__sceneDraws", stage),
            0,
            "角色停稳后仍在逐帧绘制",
          );
          const point = await evaluate(
            "({x:innerWidth-5,y:innerHeight-5})",
            stage,
          );
          await request(
            "Emulation.setDeviceMetricsOverride",
            {
              width: 3840,
              height: 2160,
              deviceScaleFactor: 1.5,
              mobile: false,
            },
            stage,
          );
          assert.equal(await evaluate("innerWidth", stage), 3840);
          await request("Emulation.clearDeviceMetricsOverride", {}, stage);
          await evaluate(call("scene_anchor", point), stage);
        }
        await evaluate("document.querySelector('.primary').click()", card);
      } finally {
        card.close();
        stage?.close();
      }
      await check(
        async () =>
          !(await pages()).some((p) => /\?(center|stage)/.test(p.url)),
        "两个窗口均已释放",
      );
      assert.ok(
        read.prepare("SELECT done FROM reminders WHERE id=?").get(id).done,
      );
      if (i === 0 || i + 1 === cycles) {
        await delay(1200);
        resources("已关闭 " + (i + 1) + " 轮");
      }
      if (
        process.argv.includes("--scene-steady") &&
        (i === 9 || i + 1 === cycles)
      ) {
        const sample = execFileSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            fileURLToPath(new URL("./measure-idle.ps1", import.meta.url)),
            "-AppProcessId",
            String(child.pid),
            "-Seconds",
            "300",
          ],
          { encoding: "utf8", windowsHide: true, timeout: 330000 },
        );
        console.log("关闭后稳态采样，轮数 " + (i + 1), sample.trim());
      }
      if ((i + 1) % 10 === 0) console.log("3D 提醒关闭轮数", i + 1);
    }
    console.log(
      JSON.stringify({
        cycles,
        first: timings[0],
        last: timings.at(-1),
        maxDispatchMs: Math.max(...timings.map((t) => t.dispatchMs)),
        maxBubbleMs: Math.max(...timings.map((t) => t.bubbleMs)),
        p95SceneMs: timings.map((t) => t.sceneMs).sort((a, b) => a - b)[
          Math.ceil(timings.length * 0.95) - 1
        ],
      }),
    );
    await evaluate(call("open_settings"));
    const again = await connect("?settings");
    try {
      assert.equal(
        (await evaluate(call("scene_library"), again)).active,
        imported,
      );
      await evaluate(
        call("scene_manage", { operation: "enable", key: "" }),
        again,
      );
      assert.equal((await evaluate(call("scene_library"), again)).active, "");
      await evaluate(
        call("scene_manage", { operation: "enable", key: imported }),
        again,
      );
      await evaluate(
        call("scene_manage", { operation: "remove", key: imported }),
        again,
      );
      assert.equal((await evaluate(call("scene_library"), again)).active, "");
    } finally {
      again.close();
    }
  } finally {
    read.close();
  }
}
