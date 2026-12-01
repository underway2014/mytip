// Serialized by the runner and executed inside the isolated WebView.
export async function exerciseSeries() {
  const el = selector => document.querySelector(selector);
  const byText = (selector, text) => Array.from(document.querySelectorAll(selector))
    .find(node => node.textContent.trim() === text);
  async function until(condition) {
    const start = performance.now();
    while (!condition()) {
      if (performance.now() - start > 5000) throw Error(document.body.innerText);
      await new Promise(done => setTimeout(done, 12));
    }
  }
  const now = new Date();
  const date = offset => new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset);
  async function select(day) {
    const id = "day-" + Number(day);
    if (!document.getElementById(id)) {
      el('[aria-label="下个月"]').click();
      await until(() => document.getElementById(id));
    }
    document.getElementById(id).click();
    await until(() => el(".selected")?.id === id);
  }
  async function openOccurrence(day, title, tag, rule, time) {
    await select(day);
    const row = () => byText(".item-title", title)?.closest("button");
    await until(() => row()?.querySelector(".item-time").textContent.trim() === time &&
      el(".items").getAttribute("aria-busy") === "false");
    await until(() => row().querySelector(".repeat-tag")?.textContent === tag);
    row().click();
    await until(() => el(".repeat-rule")?.textContent === rule);
  }

  const first = date(1);
  const monthlyDates = [0, 1, 2].map(offset => {
    const last = new Date(first.getFullYear(), first.getMonth() + offset + 1, 0);
    last.setDate(Math.min(first.getDate(), last.getDate()));
    return last;
  });
  for (let [value, title, tag, rule, days, times] of [
    ["hourly", "喝水测试", "每小时", "每小时一次", [first, first, first], ["09:00", "10:00", "11:00"]],
    ["1", "每日测试", "每天", "每天 09:00", [first, date(2), date(3)], ["09:00", "09:00", "09:00"]],
    ["7", "周报测试", "每周", "每周" + "日一二三四五六"[first.getDay()] + " 09:00", [first, date(8), date(15)], ["09:00", "09:00", "09:00"]],
    ["monthly", "月账单测试", "每月", "每月 " + first.getDate() + " 日 09:00" + (first.getDate() > 28 ? "，短月在月末提醒" : ""), monthlyDates, ["09:00", "09:00", "09:00"]],
  ]) {
    el("#date").click();
    await until(() => el("#day-add"));
    await select(first);
    el("#day-add").click();
    await until(() => document.activeElement?.id === "title");
    if (el("#delivery").selectedOptions[0].textContent !== "屏幕中央动效") throw Error("新建提醒默认提示方式错误");
    if (el("#dwell").selectedOptions[0].textContent !== "手动收起") throw Error("停留方式默认值错误");
    el("#title").value = title;
    el("#title").dispatchEvent(new Event("input"));
    el("#repeat").value = value;
    el("#repeat").dispatchEvent(new Event("change"));
    if (value === "7") {
      el("#delivery").value = "false";
      el("#delivery").dispatchEvent(new Event("change"));
    }
    el('button[type="submit"]').click();
    await until(() => !el("#title") && el(".calendar"));
    await openOccurrence(days[0], title, tag, rule, times[0]);
    if (value === "7") {
      el("#more").click();
      await until(() => byText(".more button", "编辑本次"));
      byText(".more button", "编辑本次").click();
      await until(() => el("#delivery"));
      if (el("#delivery").selectedOptions[0].textContent !== "系统通知") throw Error("未保留系统通知选择");
      el('[aria-label="返回"]').click();
      await until(() => byText(".detail button", "完成本次"));
      el("#more").click();
      await until(() => byText(".more button", "从本次起修改"));
      byText(".more button", "从本次起修改").click();
      await until(() => document.activeElement?.id === "due");
      el("#due-hour").value = "16";
      el("#due-hour").dispatchEvent(new Event("input"));
      el("#due-minute").value = "0";
      el("#due-minute").dispatchEvent(new Event("input"));
      await until(() => !el('button[type="submit"]').disabled);
      el('button[type="submit"]').click();
      await until(() => !el("#due") && el(".calendar"));
      rule = rule.replace("09:00", "16:00");
      times = times.map(() => "16:00");
      await openOccurrence(days[0], title, tag, rule, times[0]);
    }
    byText(".detail button", "完成本次").click();
    await until(() => !el(".detail"));
    await openOccurrence(days[1], title, tag, rule, times[1]);
    el("#more").click();
    await until(() => byText(".more button", "跳过本次"));
    byText(".more button", "跳过本次").click();
    await until(() => !el(".detail"));
    await openOccurrence(days[2], title, tag, rule, times[2]);
    el("#more").click();
    await until(() => byText(".more button", "结束重复"));
    byText(".more button", "结束重复").click();
    await until(() => el(".danger"));
    el(".danger").click();
    await until(() => !el(".detail") && !byText(".item-title", title));
    el('[aria-label="收起月历"]').click();
    await until(() => el("#date"));
  }
}

// Render each cadence in the real 240px card, including a title that must truncate.
export async function exerciseCardLabels() {
  const change = action => window.__TAURI_INTERNALS__.invoke("change", { action });
  for (const [suffix, label, cadence] of [
    ["once", "", {}], ["hour", "每小时", { hourly: true }], ["day", "每天", { repeatDays: 1 }],
    ["week", "每周", { repeatDays: 7 }], ["month", "每月", { monthly: true }],
  ]) {
    const id = "test-card-" + suffix;
    const title = "检查长标题下的提醒周期和到期状态 " + suffix;
    await change({ kind: "create", id, title, due: Date.now() + 600000, ...cadence });
    const limit = performance.now() + 5000;
    while (document.getElementById("next-" + id)?.querySelector(".truncate")?.textContent !== title) {
      if (performance.now() > limit) throw Error(document.body.innerText);
      await new Promise(done => setTimeout(done, 15));
    }
    const card = document.getElementById("next-" + id);
    const tag = card.querySelector(".repeat-tag");
    const status = card.querySelector(".soon");
    const name = card.querySelector(".truncate");
    if ((tag?.textContent.replace("·", "").trim() ?? "") !== label || !status || status.getBoundingClientRect().right > card.getBoundingClientRect().right + 1 ||
        name.clientWidth < 20 || name.scrollWidth <= name.clientWidth) throw Error("卡片排版错误 " + suffix);
    await change({ kind: label ? "endseries" : "delete", id });
  }
}
