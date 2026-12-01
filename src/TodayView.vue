<script setup lang="ts">
import { ref, watch } from "vue";
import ItemList from "./ItemList.vue";
import { shortDate, type Reminder, type Summary } from "./model";

const props = defineProps<{ day: number; end: number; split: number; counts: Summary["today"]; revision: number }>();
const emit = defineEmits<{ open: [item: Reminder]; back: []; add: [] }>();
const completed = ref(false);
watch(() => props.day, () => { completed.value = false; });
</script>

<template>
  <section class="panel today-panel">
    <header class="bar">
      <button id="today-back" class="icon" aria-label="收起今日提醒" @click="emit('back')">‹</button>
      <h1>今日提醒</h1>
      <button class="icon" aria-label="今天添加提醒" title="为今天添加提醒" @click="emit('add')">＋</button>
    </header>
    <p class="today-date">{{ shortDate(new Date(day)) }} · {{ new Date(day).toLocaleDateString("zh-CN", { weekday: "long" }) }}</p>
    <h2>接下来</h2>
    <ItemList v-if="counts.total > counts.overdue + counts.completed" :start="split" :end="end" :completed="false" :revision="revision" @open="emit('open', $event)" />
    <p v-else class="empty">今天暂无后续安排</p>
    <template v-if="counts.overdue">
      <h2 class="late">今天已逾期 <small>{{ counts.overdue }}</small></h2>
      <ItemList :start="day" :end="split" :completed="false" :revision="revision" @open="emit('open', $event)" />
    </template>
    <template v-if="counts.completed">
      <button class="disclosure" :aria-expanded="completed" @click="completed = !completed">{{ completed ? '▾' : '▸' }} 已完成 · {{ counts.completed }}</button>
      <ItemList v-if="completed" :start="day" :end="end" :completed="true" :revision="revision" @open="emit('open', $event)" />
    </template>
  </section>
</template>

<style scoped>
.today-panel .bar { margin-bottom: 2px; }
.today-date { margin: 0 0 18px 32px; font-size: 12px; color: var(--muted); }
.today-panel h2 { margin: 13px 0 3px; color: var(--amber); font-size: 13px; }
.today-panel h2.late { color: var(--late); }
.today-panel h2 small { margin-left: 3px; font-weight: 500; }
.today-panel .empty { padding: 8px 0; }
</style>
