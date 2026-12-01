<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  db,
  clock,
  midnight,
  daysAfter,
  weekdays,
  relative,
  repeatChoice,
  repeatLabels,
  repeatTag,
  type Summary,
  type Reminder,
  type View,
} from "./model";
import { defaultTransparency, watchSettings } from "./settings";
import { almanac } from "./almanac";
import UpdateOffer, { type AppUpdate } from "./UpdateOffer.vue";
import TodayView from "./TodayView.vue";
import CalendarView from "./CalendarView.vue";
import EditorView from "./EditorView.vue";
import OverdueView from "./OverdueView.vue";

const update = ref<AppUpdate | null>(null);
const updateDialog = ref<HTMLDialogElement>();
const showingUpdate = ref(false);
function showUpdate() {
  if (!update.value || updateDialog.value?.open) return;
  showingUpdate.value = true;
  updateDialog.value?.showModal();
  void resize();
}
function closeUpdate() {
  showingUpdate.value = false;
  void resize();
}

const transparency = ref(defaultTransparency);
const cardRows = ref(2);
const showLunar = ref(true);
const defaults = ref({ centered: true, manual: true });
const previewCard = ref(false);
let previewFocus: HTMLElement | null = null;
async function openSettings() {
  try { await invoke("open_settings"); } catch (e) { failure.value = String(e); }
}
const view = ref<View>("card"),
  now = ref(Date.now());
const displayed = computed(() => previewCard.value ? "card" : view.value);
// An explicit choice denotes a local calendar date, even after a time zone change.
const browsedDay = ref<[number, number, number] | null>(null);
const today = computed(() => +midnight(new Date(now.value)));
const selected = computed(() => {
  const currentDay = today.value;
  return browsedDay.value ? +new Date(...browsedDay.value) : currentDay;
});
const summary = ref<Summary>({ upcoming: [], overdue: 0, today: { total: 0, completed: 0, overdue: 0 } }),
  active = ref<Reminder | null>(null);
const listView = ref<"calendar" | "overdue" | "today" | null>(null);
const overdueView = ref<InstanceType<typeof OverdueView>>();
const revision = ref(0),
  day = computed(() => new Date(now.value)),
  tomorrow = computed(() => +daysAfter(new Date(today.value), 1));
const lunar = computed(() => showLunar.value ? almanac(day.value).split(" · ") : []);
const upcoming = computed(() => summary.value.upcoming.slice(0, cardRows.value));
const split = computed(() => Math.min(tomorrow.value, Math.max(today.value, summary.value.upcoming[0]?.due ?? tomorrow.value)));
function when(due: number) {
  const d = new Date(due);
  const date = +midnight(d);
  if (date === today.value) return relative(due, now.value);
  if (date === tomorrow.value) return "明天";
  const year = d.getFullYear() !== day.value.getFullYear() ? d.getFullYear() + "年" : "";
  return year + (d.getMonth() + 1) + "月" + d.getDate() + "日 " + weekdays[d.getDay()];
}
const failure = ref(""),
  notice = ref(""),
  busy = ref(false),
  deleting = ref(false),
  menu = ref(false);
const activeRepeat = computed(() => repeatChoice(active.value));
const detailRule = ref("");
const endingSeries = computed(() => !!activeRepeat.value && active.value?.done === null);
const editor = ref<InstanceType<typeof EditorView>>(),
  editorDay = ref(selected.value);
let formOrigin: View = "card",
  detailOrigin: View = "card",
  formFocus = "",
  detailFocus = "";
let visible = true,
  seq = 0,
  minuteTimer: number | undefined,
  noticeTimer: number | undefined;
let layoutQueue: Promise<unknown> = Promise.resolve();
const unlisten: UnlistenFn[] = [];
function resize(moved = false) {
  const target = showingUpdate.value ? "update" : displayed.value;
  layoutQueue = layoutQueue
    .catch(() => {})
    .then(() => {
      if ((showingUpdate.value ? "update" : displayed.value) === target && isTauri())
        return invoke("layout", { view: target, moved });
    })
    .catch((e) => {
      failure.value = String(e);
    });
  return layoutQueue;
}
watch(() => upcoming.value.length, () => {
  if (visible && displayed.value === "card") void resize();
});
async function refresh() {
  if (!visible) return;
  const token = ++seq;
  try {
    const at = new Date(Date.now());
    const data = await db.summary([+midnight(at), +daysAfter(at, 1)]);
    if (token === seq) {
      summary.value = data;
      now.value = +at;
      revision.value++;
    }
  } catch (e) {
    if (token === seq) failure.value = String(e);
  }
}
function tick() {
  clearTimeout(minuteTimer);
  if (!visible) return;
  const previous = now.value;
  now.value = Date.now();
  const due = summary.value.upcoming[0]?.due;
  if ((due && previous < due && due <= now.value) || +midnight(new Date(previous)) !== today.value) {
    void refresh();
  }
  let delay = 60000 - (now.value % 60000);
  if (due && due > now.value - 60000 && due < now.value + 1800000) {
    const boundary = (((due - now.value) % 60000) + 60000) % 60000;
    delay = Math.min(delay, boundary || 60000);
  }
  minuteTimer = window.setTimeout(tick, delay + 3);
}
let checkingWelcome = false;
async function openWelcome() {
  if (checkingWelcome) return;
  checkingWelcome = true;
  try { await invoke("open_welcome"); }
  catch (e) { failure.value = String(e); }
  finally { checkingWelcome = false; }
}
function setVisible(value: boolean) {
  if (visible === value) return;
  visible = value;
  if (value) {
    void resize();
    void refresh().then(tick);
  } else {
    clearTimeout(minuteTimer);
    seq++;
  }
}
function flash(text: string) {
  notice.value = text;
  clearTimeout(noticeTimer);
  noticeTimer = window.setTimeout(() => (notice.value = ""), 1600);
}
async function go(target: View, focus = "") {
  previewCard.value = false;
  if (target === "card") listView.value = null;
  if (target === "calendar" || target === "overdue" || target === "today") listView.value = target;
  view.value = target;
  menu.value = false;
  deleting.value = false;
  failure.value = "";
  await nextTick();
  await resize();
  if (view.value !== target) return;
  if (focus) {
    const fallback = target === "calendar" ? "day-" + selected.value : target === "today" ? "today-back" : target === "card" ? "date" : "overdue-back";
    (document.getElementById(focus) ?? document.getElementById(fallback))?.focus();
  }
}
function openCalendar() {
  now.value = Date.now();
  browsedDay.value = null;
  void go("calendar", "day-" + selected.value);
}
function selectDay(time: number) {
  const date = new Date(time);
  browsedDay.value = time === today.value
    ? null
    : [date.getFullYear(), date.getMonth(), date.getDate()];
}
async function openItem(item: Reminder) {
  detailOrigin = view.value;
  detailFocus = (view.value === "card" ? "next-" : "row-") + item.id;
  active.value = item;
  const choice = repeatChoice(item);
  detailRule.value = repeatLabels[choice];
  void go("detail", "detail-back");
  if (choice) {
    try {
      const rule = await db.repeatRule(item.id);
      if (active.value?.id === item.id) detailRule.value = rule;
    } catch (e) {
      if (view.value === "detail" && active.value?.id === item.id) failure.value = String(e);
    }
  }
}
function add(fromDay = false) {
  if (update.value?.required) return showUpdate();
  if (view.value === "editor") {
    document.getElementById("title")?.focus();
    return;
  }
  formOrigin = view.value;
  formFocus = document.activeElement?.id ?? "";
  if (view.value !== "detail") active.value = null;
  editorDay.value = fromDay ? selected.value : +midnight(new Date());
  editing.value = false;
  editingSeries.value = false;
  void go("editor");
}
const editing = ref(false);
const editingSeries = ref(false);
function edit(series = false) {
  if (update.value?.required) return showUpdate();
  editingSeries.value = series;
  editing.value = true;
  formOrigin = "detail";
  formFocus = "more";
  editorDay.value = +midnight(new Date(active.value!.due));
  void go("editor");
}
async function leaveEditor(saved = false) {
  if (saved) {
    await refresh();
    if (editing.value && detailOrigin === "overdue" && !summary.value.overdue)
      await go("card", "overdue-link");
    else if (editing.value) await go(detailOrigin, detailFocus);
    else await go(formOrigin, formFocus);
    flash(editing.value ? "已保存" : "已添加");
  } else await go(formOrigin, formFocus);
}
async function back() {
  if (view.value === "overdue") { await overdueView.value?.back(); return; }
  if (view.value === "detail" && busy.value) return;
  if (view.value === "editor") {
    await editor.value?.back();
    return;
  }
  if (view.value === "detail") {
    if (deleting.value || menu.value) {
      deleting.value = false;
      menu.value = false;
      await nextTick();
      document.getElementById("more")?.focus();
      return;
    }
    await go(detailOrigin, detailFocus);
    return;
  }
  if (view.value !== "card")
    await go("card", view.value === "today" ? "today-link" : "date");
}
async function act(kind: "snooze" | "complete" | "delete" | "skip" | "endseries") {
  if (busy.value || !active.value) return;
  busy.value = true;
  try {
    await db.change({ kind, id: active.value.id });
    await refresh();
    const target =
      detailOrigin === "overdue" && !summary.value.overdue
        ? "card"
        : detailOrigin;
    await go(
      target,
      target === "calendar"
        ? "day-" + selected.value
        : target === "overdue"
          ? "overdue-back"
          : target === "today" ? "today-back" : "date",
    );
    flash({
      snooze: "已延后 10 分钟", complete: "已完成", delete: "已删除",
      skip: "已跳过本次", endseries: "已结束重复",
    }[kind]);
  } catch (e) {
    failure.value = "操作失败，请重试。" + String(e);
  } finally {
    busy.value = false;
  }
}
function key(e: KeyboardEvent) {
  if (updateDialog.value?.open) return;
  if (e.key === "Escape" && !e.isComposing) {
    e.preventDefault();
    void back();
  }
}
async function hideToTray() {
  try {
    await getCurrentWindow().close();
  } catch (e) {
    failure.value = "无法收起到托盘。" + String(e);
  }
}
function pageVisibility() {
  setVisible(!document.hidden);
}
let datePress: { id: number; x: number; y: number } | null = null;
let dateDragged = false;
function pressDate(e: PointerEvent) {
  if (!e.isPrimary || !isTauri()) return;
  dateDragged = false;
  datePress = { id: e.pointerId, x: e.screenX, y: e.screenY };
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
}
function dragDate(e: PointerEvent) {
  if (datePress?.id !== e.pointerId || !(e.buttons & 1)) return;
  if (Math.hypot(e.screenX - datePress.x, e.screenY - datePress.y) < 5) return;
  datePress = null;
  dateDragged = true;
  void getCurrentWindow().startDragging().catch(e => { failure.value = String(e); });
}
function clickDate(e: MouseEvent) {
  if (!dateDragged || e.detail === 0) openCalendar();
}
onMounted(async () => {
  document.addEventListener("keydown", key);
  document.addEventListener("visibilitychange", pageVisibility);
  if (!isTauri()) {
    failure.value = "请从桌角日历桌面应用打开";
    return;
  }
  try {
    unlisten.push(
      await listen("reminders-changed", () => {
        void refresh().then(tick);
      }),
    );
    unlisten.push(
      await listen<boolean>("calendar-visible", ({ payload }) => {
        setVisible(payload);
        if (payload) void openWelcome();
      }),
    );
    unlisten.push(
      await listen("clock-changed", () => {
        if (visible) void refresh().then(tick);
      }),
    );
    unlisten.push(await listen<string>("desktop-error", e => { failure.value = e.payload; }));
    unlisten.push(await listen("screen-changed", () => void resize()));
    unlisten.push(
      await listen("drag-ended", () => {
        if (view.value === "card") void resize(true);
      }),
    );
    unlisten.push(await listen<number>("transparency-preview", ({ payload }) => { transparency.value = payload; }));
    unlisten.push(await listen("settings-preview-card", async () => {
      if (view.value !== "card" && !previewCard.value) {
        previewFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        previewCard.value = true;
        await resize();
      }
    }));
    unlisten.push(await listen("settings-closed", async () => {
      if (previewCard.value) {
        previewCard.value = false;
        await nextTick();
        await resize();
        previewFocus?.focus();
      }
      previewFocus = null;
    }));
    unlisten.push(await watchSettings(s => {
      transparency.value = s.transparency;
      showLunar.value = s.showLunar;
      if (cardRows.value !== s.cardRows) {
        cardRows.value = s.cardRows;
        void resize();
      }
      defaults.value = { centered: s.defaultCentered, manual: s.defaultManual };
    }));
    unlisten.push(await listen("backup-restored", async () => {
      previewCard.value = false;
      active.value = null;
      browsedDay.value = null;
      await go("card", "date");
      await refresh();
      tick();
    }));
    unlisten.push(await listen("view-due", async () => {
      await refresh();
      if (view.value !== "editor" && summary.value.overdue) {
        await go("overdue", "overdue-back");
      }
    }));
    unlisten.push(await listen<AppUpdate | null>("update-checked", ({ payload }) => {
      const wasRequired = update.value?.required;
      update.value = payload;
      if (!payload) updateDialog.value?.close();
      if (payload?.required && !wasRequired) showUpdate();
    }));
    unlisten.push(await listen("open-editor", () => add()));
    await refresh();
    tick();
  } catch (e) {
    failure.value = String(e);
  } finally {
    await invoke("ready");
    // Offline starts remain usable. Settings offers an explicit retry with error details.
    void invoke("check_update").catch(() => {});
  }
});
onUnmounted(() => {
  for (const stop of unlisten) stop();
  clearTimeout(minuteTimer);
  clearTimeout(noticeTimer);
  document.removeEventListener("keydown", key);
  document.removeEventListener("visibilitychange", pageVisibility);
});
</script>
<template>
  <main :class="['sheet', displayed === 'card' ? 'compact' : 'expanded', { translucent: transparency > 0 }]" :style="{ '--paper-opacity': (100 - transparency) + '%', '--card-clear': transparency / 100 }">
    <section v-if="displayed === 'card'" class="card" :class="{ roomy: upcoming.length > 1 }" :inert="previewCard" :data-tauri-drag-region="previewCard ? undefined : 'deep'">
      <div class="date-block">
        <header class="cardhead">
          <button id="date" class="bigdate" :aria-label="day.toLocaleDateString('zh-CN', {month:'long', day:'numeric', weekday:'long'}) + '，打开月历'"
            title="点击打开月历，拖动移动卡片" @pointerdown.left="pressDate" @pointermove="dragDate"
            @lostpointercapture="datePress = null" @click="clickDate">
            <span>{{ day.getMonth() + 1 }}</span><span class="date-unit">月</span>
            <span>{{ day.getDate() }}</span><span class="date-unit">日</span>
          </button>
          <button class="quick icon" id="quick-add" aria-label="添加提醒" title="添加提醒" @click="add()">＋</button>
          <button id="hide-to-tray" class="quick icon" aria-label="收起到托盘" title="收起到托盘" @click="hideToTray">×</button>
        </header>
        <div class="date-meta">
          <span class="weekday">{{ day.toLocaleDateString('zh-CN', { weekday: 'long' }) }}</span>
          <span v-if="lunar[0]" class="lunar-label">{{ lunar[0] }}</span>
          <span v-if="lunar[1]" class="solar-term">{{ lunar[1] }}</span>
        </div>
      </div>
      <div class="agenda-block">
        <div class="agenda-head"><span>接下来</span>
          <button v-if="summary.overdue" id="overdue-link" class="late" @click="go('overdue', 'overdue-back')">逾期 {{ summary.overdue }} 条 ›</button>
        </div>
        <button v-for="item in upcoming" :id="'next-' + item.id" :key="item.id" class="agenda" @click="openItem(item)">
          <time :class="{ soon: item.due - now <= 1800000 }">{{ clock(item.due) }}</time>
          <span class="agenda-copy"><span class="truncate" :title="item.title">{{ item.title }}</span>
            <small>{{ when(item.due) }}<span v-if="repeatTag(item)" class="repeat-tag"> · {{ repeatTag(item) }}</span></small>
          </span>
        </button>
        <div v-if="!upcoming.length" class="no-upcoming"><span>暂无后续安排</span><button title="添加提醒" @click="add()">＋ 添加提醒</button></div>
      </div>
      <footer class="card-footer" :class="{ 'with-update': update }">
        <button v-if="summary.today.total" id="today-link" @click="go('today', 'today-back')">查看今日全部 {{ summary.today.total }} 条 <span aria-hidden="true">›</span></button>
        <span v-else>今天没有提醒</span>
        <button v-if="update" class="update-link" @click="showUpdate">{{ update.required ? "需要更新" : "发现新版" }}</button>
      </footer>
    </section>
    <TodayView v-if="listView === 'today'" v-show="displayed === 'today'" :day="today" :end="tomorrow" :split="split"
      :counts="summary.today" :revision="revision" @back="back" @add="add()" @open="openItem" />
    <CalendarView
      v-if="listView === 'calendar'"
      v-show="displayed === 'calendar'"
      :selected="selected"
      :now="now"
      :revision="revision"
      @settings="openSettings"
      @select="selectDay"
      @open="openItem"
      @add="add(true)"
      @back="back"
    />
    <EditorView
      v-if="view === 'editor'"
      v-show="!previewCard"
      ref="editor"
      :item="editing ? active : null"
      :series="editingSeries"
      :defaults="defaults"
      :day="editorDay"
      @back="leaveEditor()"
      @saved="leaveEditor(true)"
    />
    <OverdueView
      v-if="listView === 'overdue'"
      v-show="displayed === 'overdue'"
      ref="overdueView"
      :revision="revision"
      @open="openItem"
      @notice="flash"
      @back="go('card', 'overdue-link')"
    />
    <section v-if="view === 'detail' && active" v-show="!previewCard" class="panel detail">
      <header class="bar">
        <button id="detail-back" class="icon" aria-label="返回" @click="back">
          ‹
        </button>
        <h1>提醒详情</h1>
        <button
          id="more"
          class="icon"
          aria-label="更多操作"
          :aria-expanded="menu"
          @click="menu = !menu"
        >
          ⋯
        </button>
      </header>
      <div v-if="menu" class="more">
        <button v-if="!active.done" @click="edit()">{{ activeRepeat ? "编辑本次" : "编辑" }}</button>
        <button v-if="endingSeries" :disabled="busy" @click="edit(true)">从本次起修改</button>
        <button v-if="endingSeries" :disabled="busy" @click="act('skip')">跳过本次</button>
        <button
          @click="
            deleting = true;
            menu = false;
          "
        >
          {{ endingSeries ? "结束重复" : "删除" }}
        </button>
      </div>
      <template v-if="deleting">
        <h2>{{ endingSeries ? "结束这组重复提醒？" : "删除这条提醒？" }}</h2>
        <p v-if="endingSeries" class="detaildate">将移除这组尚未完成的提醒，保留已完成记录。</p>
        <div class="actions">
          <button class="secondary" @click="back">取消</button>
          <button class="danger" :disabled="busy" @click="act(endingSeries ? 'endseries' : 'delete')">
            {{ endingSeries ? "结束重复" : "确认删除" }}
          </button>
        </div>
      </template>
      <template v-else>
        <h2 class="fulltitle">{{ active.title }}</h2>
        <p class="detaildate">
          {{
            new Date(active.due).toLocaleDateString("zh-CN", {
              year: "numeric",
              month: "long",
              day: "numeric",
              weekday: "short",
            })
          }}
          · {{ clock(active.due) }}
        </p>
        <p class="detaildate repeat-rule">{{ detailRule }}</p>
        <p v-if="active.notificationFailed" class="error">请检查系统通知设置</p>
        <p v-if="active.done" class="status">✓ 已完成</p>
        <div v-else class="actions">
          <button class="primary" :disabled="busy" @click="act('complete')">
            {{ activeRepeat ? "完成本次" : "完成" }}
          </button>
          <button class="secondary" :disabled="busy" @click="act('snooze')">
            稍后 10 分钟
          </button>
        </div>
      </template>
    </section>
    <dialog ref="updateDialog" class="update-dialog" aria-label="应用更新" @close="closeUpdate">
      <UpdateOffer v-if="update" :key="update.version" :update="update" />
      <button class="secondary" @click="updateDialog?.close()">{{ update?.required ? "返回日历" : "稍后" }}</button>
    </dialog>
    <div v-if="failure" role="alert" class="alert">
      {{ failure }}
      <button aria-label="关闭提示" @click="failure = ''">×</button>
    </div>
    <div role="status" class="toast" :class="{ on: notice }">{{ notice }}</div>
  </main>
</template>

<style scoped>
.card-footer.with-update { display: flex; align-items: center; justify-content: space-between; gap: 4px; }
.with-update button { width: auto; }
.with-update .update-link { color: var(--amber); }
.update-dialog { margin: auto; width: min(300px, 94vw); max-height: 92vh; overflow: auto; padding: 14px; color: var(--ink); background: var(--paper); border: 1px solid var(--line); border-radius: 8px; font-size: 14px; }
.update-dialog::backdrop { background: rgb(0 0 0 / 25%); }
.update-dialog > button { margin-top: 6px; }
</style>
