<script setup lang="ts">
import { computed, nextTick, onMounted, ref, shallowRef, watch } from "vue";
import { daysAfter, db, midnight, shortDate, type Reminder } from "./model";
import ItemList from "./ItemList.vue";
const props = defineProps<{
  selected: number;
  now: number;
  revision: number;
}>();
const emit = defineEmits<{
  select: [time: number];
  open: [item: Reminder];
  add: [];
  back: [];
  settings: [];
}>();
const day = computed(() => new Date(props.selected));
const formatAlmanac = shallowRef<typeof import("./almanac").almanac>();
const lunar = computed(() => formatAlmanac.value?.(day.value) ?? "");
onMounted(async () => {
  try {
    formatAlmanac.value = (await import("./almanac")).almanac;
  } catch {
    failure.value = "无法读取农历资料";
  }
});
const first = computed(
  () => +new Date(day.value.getFullYear(), day.value.getMonth(), 1),
);
const grid = computed(() => {
  const month = new Date(first.value);
  const start = daysAfter(month, -((month.getDay() + 6) % 7));
  return Array.from({ length: 43 }, (_, i) => +daysAfter(start, i));
});
const cells = computed(() =>
  grid.value.slice(0, 42).map((time) => {
    const date = new Date(time);
    return {
      time,
      number: date.getDate(),
      month: date.getMonth(),
      label: date.toLocaleDateString("zh-CN"),
    };
  }),
);
const today = computed(() => +midnight(new Date(props.now)));
const marks = ref<number[]>([]),
  failure = ref(""),
  completed = ref(false);
watch(
  [() => grid.value[0], () => props.revision],
  async (_, __, cleanup) => {
    let active = true;
    cleanup(() => {
      active = false;
    });
    marks.value = [];
    failure.value = "";
    try {
      const counts = await db.counts(grid.value);
      if (active) marks.value = counts;
    } catch (e) {
      if (active) failure.value = String(e);
    }
  },
  { immediate: true },
);
watch(
  () => props.selected,
  async (selected, previous) => {
    completed.value = false;
    if (document.activeElement?.id === "day-" + previous) {
      await nextTick();
      document.getElementById("day-" + selected)?.focus();
    }
  },
);
function month(offset: number) {
  const d = day.value;
  const last = new Date(
    d.getFullYear(),
    d.getMonth() + offset + 1,
    0,
  ).getDate();
  emit(
    "select",
    +new Date(
      d.getFullYear(),
      d.getMonth() + offset,
      Math.min(d.getDate(), last),
    ),
  );
}
async function arrow(e: KeyboardEvent, t: number) {
  const delta: Record<string, number> = {
    ArrowLeft: -1,
    ArrowRight: 1,
    ArrowUp: -7,
    ArrowDown: 7,
  };
  if (!(e.key in delta)) return;
  e.preventDefault();
  const target = +daysAfter(new Date(t), delta[e.key]);
  emit("select", target);
  await nextTick();
  document.getElementById("day-" + target)?.focus();
}
</script>
<template>
  <section class="panel calendar">
    <header class="bar">
      <button class="icon" aria-label="收起月历" @click="emit('back')">
        ‹
      </button>
      <h1>{{ day.getFullYear() }} 年 {{ day.getMonth() + 1 }} 月</h1>
      <button
        class="todaybtn"
        @click="emit('select', +midnight(new Date(now)))"
      >
        今天
      </button>
      <button class="icon" aria-label="上个月" @click="month(-1)">‹</button>
      <button class="icon" aria-label="下个月" @click="month(1)">›</button>
      <button id="open-settings" class="icon" title="设置" aria-label="设置" @click="emit('settings')">⚙</button>
    </header>
    <div class="week">
      <span v-for="w in '一二三四五六日'" :key="w">{{ w }}</span>
    </div>
    <div class="grid" aria-label="选择日期">
      <button
        v-for="(cell, i) in cells"
        :key="cell.time"
        :id="'day-' + cell.time"
        :class="{
          other: cell.month !== day.getMonth(),
          selected: cell.time === selected,
          today: cell.time === today,
        }"
        :aria-pressed="cell.time === selected"
        :aria-current="cell.time === today ? 'date' : undefined"
        :aria-label="
          cell.label +
          '，' +
          (marks[i] ?? 0) +
          ' 条事项'
        "
        :tabindex="cell.time === selected ? 0 : -1"
        @keydown="arrow($event, cell.time)"
        @click="emit('select', cell.time)"
      >
        <span>{{ cell.number }}</span>
        <i v-if="marks[i]" />
      </button>
    </div>
    <p v-if="failure" role="alert" class="error">{{ failure }}</p>
    <div class="listhead">
      <div><h2>{{ shortDate(day) }}</h2><p v-if="lunar" class="lunar">{{ lunar }}</p></div>
      <button
        id="day-add"
        class="icon"
        aria-label="当天添加提醒"
        @click="emit('add')"
      >
        ＋
      </button>
    </div>
    <ItemList
      :start="selected"
      :end="+daysAfter(day, 1)"
      :completed="false"
      :revision="revision"
      @open="emit('open', $event)"
    />
    <button
      class="disclosure"
      :aria-expanded="completed"
      @click="completed = !completed"
    >
      {{ completed ? "▾" : "▸" }} 已完成
    </button>
    <ItemList
      v-if="completed"
      :start="selected"
      :end="+daysAfter(day, 1)"
      :completed="true"
      :revision="revision"
      @open="emit('open', $event)"
    />
  </section>
</template>
