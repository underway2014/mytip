<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import { daysAfter, localInput, midnight, monthBoundaries, padTimePart } from "./model";

const day = defineModel<string>("day", { required: true });
const hour = defineModel<string>("hour", { required: true });
const minute = defineModel<string>("minute", { required: true });
const minuteField = ref<HTMLInputElement>();
const field = ref<HTMLInputElement>();
const toggle = ref<HTMLButtonElement>();
const cursor = ref<Date | null>(null);
const picker = ref<HTMLElement>();
const isoDay = (date: Date) => localInput(date).split("T")[0];
const cells = computed(() => {
  if (!cursor.value) return [];
  const month = cursor.value.getMonth();
  return monthBoundaries(cursor.value).slice(0, 42).map(stamp => {
    const date = new Date(stamp);
    return {
      stamp,
      number: date.getDate(),
      other: date.getMonth() !== month,
      selected: isoDay(date) === day.value,
      label: date.toLocaleDateString("zh-CN", { dateStyle: "long" }),
    };
  });
});
defineExpose({ focus: () => field.value?.focus() });

function selectDigits(event: FocusEvent) {
  (event.target as HTMLInputElement).select();
}
async function advanceToMinutes(event: Event) {
  const input = event.target as HTMLInputElement;
  const edit = event as InputEvent;
  if (edit.isComposing || !edit.inputType?.startsWith("insert") || !/^([01]\d|2[0-3])$/.test(input.value)) return;
  await nextTick();
  if (document.activeElement === input) minuteField.value?.focus();
}

async function open() {
  const selected = new Date(day.value + "T00:00");
  cursor.value = isoDay(selected) === day.value ? selected : midnight(new Date());
  await focusDay();
  picker.value?.scrollIntoView({ block: "nearest" });
}
async function focusDay() {
  await nextTick();
  document.getElementById("due-day-" + Number(cursor.value))?.focus();
}
function close() {
  cursor.value = null;
  toggle.value?.focus();
}
function moveMonth(offset: number) {
  const d = cursor.value!;
  cursor.value = new Date(d.getFullYear(), d.getMonth() + offset, 1);
}
function moveDay(event: KeyboardEvent, stamp: number) {
  const offsets: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };
  if (!(event.key in offsets)) return;
  event.preventDefault();
  cursor.value = daysAfter(new Date(stamp), offsets[event.key]);
  focusDay();
}
function select(stamp: number) {
  day.value = isoDay(new Date(stamp));
  close();
}
</script>

<template>
  <div class="due-fields">
    <div class="date-entry">
      <input id="due" ref="field" v-model="day" aria-label="日期" placeholder="YYYY-MM-DD" maxlength="10" autocomplete="off" required />
      <button ref="toggle" type="button" aria-label="选择日期" :aria-expanded="!!cursor"
        @click="cursor ? close() : open()">▾</button>
    </div>
    <div class="time-part">
      <input id="due-hour" v-model="hour" inputmode="numeric" maxlength="2" autocomplete="off" required
        title="小时（0–23）" @focus="selectDigits" @input="advanceToMinutes" @blur="hour = padTimePart(hour)" />
      <label for="due-hour">时</label>
    </div>
    <div class="time-part">
      <input id="due-minute" ref="minuteField" v-model="minute" inputmode="numeric" maxlength="2" autocomplete="off" required
        title="分钟（0–59）" @focus="selectDigits" @blur="minute = padTimePart(minute)" />
      <label for="due-minute">分</label>
    </div>
    <section v-if="cursor" ref="picker" class="picker" aria-label="日期选择"
      @keydown.esc.stop.prevent="close">
      <header>
        <button type="button" class="icon" aria-label="上个月" @click="moveMonth(-1)">‹</button>
        <strong aria-live="polite">{{ cursor.getFullYear() }} 年 {{ cursor.getMonth() + 1 }} 月</strong>
        <button type="button" class="icon" aria-label="下个月" @click="moveMonth(1)">›</button>
      </header>
      <div class="week"><span v-for="w in '一二三四五六日'" :key="w">{{ w }}</span></div>
      <div class="grid">
        <button v-for="cell in cells" :id="'due-day-' + cell.stamp" :key="cell.stamp" type="button"
          :class="{ other: cell.other, selected: cell.selected }"
          :aria-label="cell.label"
          :aria-pressed="cell.selected" :tabindex="cell.stamp === +cursor ? 0 : -1"
          @keydown="moveDay($event, cell.stamp)" @click="select(cell.stamp)">{{ cell.number }}</button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.due-fields { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; gap: 8px; margin-top: 12px; }
.time-part { display: flex; align-items: center; gap: 4px; }
.time-part input { width: 2.8em; padding-inline: 3px; text-align: center; }
.time-part label { margin: 0; font-weight: normal; }
.date-entry { display: flex; align-items: center; position: relative; }
.date-entry input { padding-right: 32px; }
.date-entry button { position: absolute; right: 2px; height: 30px; width: 28px; border-radius: 4px; color: var(--muted); }
.picker { grid-column: 1 / -1; padding: 8px; border: 1px solid var(--line); border-radius: 6px; }
.picker header { display: flex; align-items: center; justify-content: space-between; margin-bottom: 6px; }
</style>
