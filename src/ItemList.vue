<script setup lang="ts">
import { nextTick, onUnmounted, ref, watch } from "vue";
import { db, clock, repeatTag, shortDate, type Reminder } from "./model";
const props = defineProps<{
  start: number;
  end: number;
  completed: boolean;
  revision: number;
  overdue?: boolean;
}>();
const emit = defineEmits<{ open: [item: Reminder] }>();
const rows = ref<Reminder[]>([]);
const index = ref(0);
const pages = ref(0);
const list = ref<HTMLElement>();
const loading = ref(false);
const slow = ref(false);
const message = ref("");
let generation = 0;
let slowTimer: number | undefined;
let requestedPage = 0;

async function load(target: number, scrollToTop = false) {
  const token = ++generation;
  requestedPage = target;
  loading.value = true;
  message.value = "";
  slow.value = false;
  clearTimeout(slowTimer);
  slowTimer = window.setTimeout(() => {
    slow.value = true;
  }, 200);
  try {
    const page = await db.page(props.start, props.end, props.completed, target);
    if (token !== generation) return;
    const moved = index.value !== page.index;
    rows.value = page.items;
    index.value = page.index;
    requestedPage = page.index;
    pages.value = page.pages;
    if (scrollToTop || moved) {
      await nextTick();
      if (list.value && token === generation) list.value.scrollTop = 0;
    }
  } catch (e) {
    if (token === generation) message.value = String(e);
  } finally {
    if (token === generation) {
      clearTimeout(slowTimer);
      loading.value = false;
      slow.value = false;
    }
  }
}
watch(
  [
    () => props.start,
    () => props.end,
    () => props.completed,
    () => props.revision,
  ],
  ([start, end, completed], previous) => {
    const reset =
      start !== previous[0] ||
      completed !== previous[2] ||
      (!props.overdue && end !== previous[1]);
    if (reset) {
      rows.value = [];
      pages.value = 0;
      index.value = 0;
    }
    void load(reset ? 0 : requestedPage, reset);
  },
  { immediate: true },
);
onUnmounted(() => {
  generation++;
  clearTimeout(slowTimer);
});
</script>
<template>
  <div ref="list" class="items" :aria-busy="loading">
    <button
      v-for="item in rows"
      :key="item.id"
      :id="'row-' + item.id"
      class="item"
      @click="emit('open', item)"
    >
      <span class="item-time">
        <template v-if="overdue">{{ shortDate(new Date(item.due)) }}</template>
        {{ clock(item.due) }}
      </span>
      <span v-if="repeatTag(item)" class="repeat-tag">{{ repeatTag(item) }}</span>
      <span class="item-title">{{ item.title }}</span>
      <span class="item-mark" aria-hidden="true">
        {{ completed ? "✓" : "›" }}
      </span>
    </button>
    <p v-if="message" class="error" role="alert">
      {{ message }}
      <button @click="load(requestedPage)">重试</button>
    </p>
    <p v-else-if="slow" class="empty">正在读取…</p>
    <p v-else-if="!loading && !rows.length" class="empty">
      {{
        completed
          ? "当天没有已完成事项"
          : overdue
            ? "没有逾期提醒"
            : "当天没有待办提醒"
      }}
    </p>
  </div>
  <nav
    v-if="pages > 1"
    class="pager"
    :aria-label="completed ? '已完成事项分页' : '待办事项分页'"
  >
    <button
      class="textbtn"
      :disabled="loading || index === 0"
      @click="load(index - 1, true)"
    >
      上一页
    </button>
    <span aria-live="polite">第 {{ index + 1 }} / {{ pages }} 页</span>
    <button
      class="textbtn"
      :disabled="loading || index + 1 >= pages"
      @click="load(index + 1, true)"
    >
      下一页
    </button>
  </nav>
</template>
