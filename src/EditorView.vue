<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import { db, localInput, midnight, padTimePart, repeatChoice, repeatLabels, type Reminder, type RepeatChoice } from "./model";
import ReminderDateTime from "./ReminderDateTime.vue";
const props = defineProps<{ item: Reminder | null; day: number; series: boolean; defaults: { centered: boolean; manual: boolean } }>();
const emit = defineEmits<{ back: []; saved: [] }>();
const day = new Date(props.day);
day.setHours(9, 0, 0, 0);
const initialMode =
  props.item || props.day !== +midnight(new Date()) ? "custom" : "10";
const initialDate = localInput(
  props.item
    ? new Date(props.item.due)
    : initialMode === "custom"
      ? day
      : new Date(Date.now() + 600000),
);
const [initialDay, initialTime] = initialDate.split("T");
const [initialHour, initialMinute] = initialTime.split(":");
const id = props.item?.id ?? crypto.randomUUID();
const title = ref(props.item?.title ?? ""),
  mode = ref(initialMode),
  date = ref(initialDay),
  hour = ref(initialHour),
  minute = ref(initialMinute);
const localDateTime = computed(() => date.value + "T" + padTimePart(hour.value) + ":" + padTimePart(minute.value));
const initialManual = props.item ? (!props.item.centered || props.item.manual) : props.defaults.manual;
const initialCentered = props.item?.centered ?? props.defaults.centered;
const manual = ref(initialManual);
const centered = ref(initialCentered);
const repeat = ref<RepeatChoice>(repeatChoice(props.item));
const error = ref(""),
  saving = ref(false),
  discard = ref(false),
  input = ref<HTMLInputElement>(),
  dueInput = ref<InstanceType<typeof ReminderDateTime>>();
const dirty = computed(
  () =>
    title.value !== (props.item?.title ?? "") ||
    mode.value !== initialMode ||
    repeat.value !== repeatChoice(props.item) ||
    centered.value !== initialCentered ||
    (centered.value && manual.value !== initialManual) ||
    localDateTime.value !== initialDate,
);
function focusField() { (props.series ? dueInput.value : input.value)?.focus(); }
onMounted(focusField);
async function back() {
  if (saving.value) return;
  if (discard.value) {
    discard.value = false;
    await nextTick();
    focusField();
    return;
  }
  if (dirty.value) {
    discard.value = true;
    await nextTick();
    document.getElementById("keep-editing")?.focus();
  } else emit("back");
}
defineExpose({ back });
// Let the IME handle Enter while suppressing any submit from the same key event.
let composingEnter = false;
function onEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229) {
    composingEnter = true;
    window.setTimeout(() => {
      composingEnter = false;
    }, 0);
  }
}
async function save() {
  if (saving.value || discard.value || composingEnter) return;
  const clean = title.value.trim();
  const due =
    mode.value === "custom"
      ? props.item && localDateTime.value === initialDate
        ? props.item.due
        : new Date(localDateTime.value).getTime()
      : Date.now() + Number(mode.value) * 60000;
  if (!clean || Array.from(clean).length > 120) {
    error.value = clean ? "提醒内容最多 120 个字符" : "请输入提醒内容";
    input.value?.focus();
    return;
  }
  if (mode.value === "custom") {
    if (!/^\d{1,2}$/.test(hour.value) || Number(hour.value) > 23) {
      error.value = "小时请输入 0–23 的整数";
      document.getElementById("due-hour")?.focus();
      return;
    }
    if (!/^\d{1,2}$/.test(minute.value) || Number(minute.value) > 59) {
      error.value = "分钟请输入 0–59 的整数";
      document.getElementById("due-minute")?.focus();
      return;
    }
    if (localInput(new Date(due)) !== localDateTime.value) {
      error.value = "请输入有效的本地日期和时间";
      return;
    }
  }
  if (!Number.isFinite(due) || due <= Date.now()) {
    error.value = "请选择未来的时间";
    return;
  }
  saving.value = true;
  error.value = "";
  try {
    if (props.series && props.item) {
      await db.change({ kind: "reschedule", id, due, expectedDue: props.item.due });
    } else {
      await db.change({
        kind: props.item ? "edit" : "create",
        id,
        title: clean,
        repeatDays: typeof repeat.value === "number" ? repeat.value : 0,
        hourly: repeat.value === "hourly",
        monthly: repeat.value === "monthly",
        due,
        centered: centered.value,
        manual: manual.value,
      });
    }
    emit("saved");
  } catch (e) {
    error.value = "保存失败，请重试。" + String(e);
  } finally {
    saving.value = false;
  }
}
</script>
<template>
  <section class="panel">
    <header class="bar editor-bar" data-tauri-drag-region="deep">
      <button class="icon" aria-label="返回" @click="back">‹</button>
      <h1>{{ series ? "从本次起修改" : item ? "编辑提醒" : "添加提醒" }}</h1>
    </header>
    <div
      v-if="discard"
      class="confirm"
      role="alertdialog"
      aria-label="放弃修改？"
    >
      <h2>放弃修改？</h2>
      <div class="actions">
        <button id="keep-editing" class="primary" @click="back">
          继续编辑
        </button>
        <button class="secondary" @click="emit('back')">放弃修改</button>
      </div>
    </div>
    <form
      v-else
      novalidate
      @submit.prevent="save"
      @keydown.enter="onEnter($event)"
    >
      <h2 v-if="series" class="fulltitle">{{ item?.title }}</h2>
      <label v-if="!series" for="title">提醒内容</label>
      <input
        v-if="!series"
        id="title"
        ref="input"
        v-model="title"
        autocomplete="off"
        placeholder="例如：拿快递"
        :disabled="saving"
      />
      <label v-if="!series">提醒时间</label>
      <div v-if="!series" class="choices">
        <button
          v-for="[value, label] in [
            ['10', '10 分钟后'],
            ['60', '1 小时后'],
            ['custom', '自定义'],
          ]"
          :key="value"
          type="button"
          :aria-pressed="mode === value"
          :class="{ active: mode === value }"
          @click="mode = value"
        >
          {{ label }}
        </button>
      </div>
      <ReminderDateTime v-if="mode === 'custom'" ref="dueInput" v-model:day="date" v-model:hour="hour" v-model:minute="minute" />
      <div v-if="!item" class="repeat-field">
        <label for="repeat">重复</label>
        <select id="repeat" v-model="repeat">
          <option :value="0">{{ repeatLabels[0] }}</option>
          <option value="hourly">{{ repeatLabels.hourly }}</option>
          <option :value="1">{{ repeatLabels[1] }}</option>
          <option :value="7">{{ repeatLabels[7] }}</option>
          <option value="monthly">{{ repeatLabels.monthly }}</option>
        </select>
      </div>
      <p v-else-if="series" class="detaildate">选择本次的新时间，后续待办按原周期顺延。已完成和更早的次数保留原时间。<template v-if="item?.monthDay">每月仍在 {{ item.monthDay }} 日提醒，短月请选择月末。</template></p>
      <p v-else-if="repeat" class="detaildate">修改仅对本次提醒生效</p>
      <p v-if="!item && repeat === 'monthly'" class="detaildate">当月没有该日期时，在月末提醒。</p>
      <div v-if="!series" class="repeat-field">
        <label for="delivery">提示方式</label>
        <select id="delivery" v-model="centered">
          <option :value="true">屏幕中央动效</option>
          <option :value="false">系统通知</option>
        </select>
      </div>
      <div v-if="centered && !series" class="repeat-field">
        <label for="dwell">停留方式</label>
        <select id="dwell" v-model="manual">
          <option :value="true">手动收起</option>
          <option :value="false">6 秒后自动收起</option>
        </select>
      </div>
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <div class="actions">
        <button class="primary" type="submit" :disabled="saving || (series && !dirty)">
          {{ saving ? "正在保存…" : "保存提醒" }}
        </button>
        <button type="button" class="secondary" @click="back">取消</button>
      </div>
    </form>
  </section>
</template>
