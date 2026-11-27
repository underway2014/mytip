<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, shallowRef, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { clock, repeatTag, shortDate, type Reminder } from "./model";

const props = defineProps<{ revision: number }>();
const emit = defineEmits<{ open: [item: Reminder]; back: []; notice: [text: string] }>();
interface Group { item: Reminder; series: string | null; count: number; picked: number }
interface Page { rows: Group[]; pages: number; index: number; total: number; picked: number; singles: number }
type Selection = { kind: "begin" | "close" | "complete" | "skip" }
  | { kind: "all"; checked: boolean }
  | { kind: "series" | "item"; id: string; checked: boolean };
const page = shallowRef<Page>({ rows: [], pages: 0, index: 0, total: 0, picked: 0, singles: 0 });
const series = ref<string | null>(null), title = ref("");
const token = ref<string | null>(null), busy = ref(false), loading = ref(false), error = ref("");
const list = ref<HTMLElement>();
let rootPage = 0, requestedPage = 0, sequence = 0, mounted = true;
const allPicked = computed(() => page.value.total > 0 && page.value.total === page.value.picked);

async function load(index = requestedPage, scroll = false) {
  requestedPage = index;
  const request = ++sequence;
  loading.value = true;
  error.value = "";
  try {
    const result = await invoke<Page>("overdue_page", { index, series: series.value, token: token.value });
    if (!mounted || request !== sequence) return;
    requestedPage = result.index;
    page.value = result;
    if (scroll && list.value) list.value.scrollTop = 0;
  } catch (e) {
    if (request === sequence) error.value = String(e);
  } finally {
    if (request === sequence) loading.value = false;
  }
}
const select = (key: string, action: Selection) => invoke<number>("overdue_select", { token: key, action });

async function change(action: Selection) {
  if (busy.value) return;
  const key = action.kind === "begin" ? crypto.randomUUID() : token.value;
  if (!key) return;
  busy.value = true;
  ++sequence;
  try {
    const affected = await select(key, action);
    if (!mounted) {
      if (action.kind === "begin") await select(key, { kind: "close" });
      return;
    }
    if (action.kind === "begin") token.value = key;
    if (action.kind === "close" || action.kind === "complete" || action.kind === "skip") {
      token.value = null;
      if (action.kind !== "close") {
        emit("notice", action.kind === "skip" ? `已跳过 ${affected} 次` : `已完成 ${affected} 条`);
        if (series.value !== null) {
          series.value = null;
          await load(rootPage, true);
          return;
        }
      }
    }
    await load();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
    loading.value = false;
  }
}
function groupRow(row: Group) { return series.value === null && row.series !== null && row.count > 1; }
function toggle(row: Group) {
  return change({ kind: groupRow(row) ? "series" : "item", id: groupRow(row) ? row.series! : row.item.id, checked: row.picked !== row.count });
}
async function open(row: Group) {
  if (groupRow(row)) {
    rootPage = page.value.index;
    series.value = row.series;
    title.value = row.item.title;
    await load(0, true);
    document.getElementById("overdue-back")?.focus();
  } else if (token.value) await toggle(row);
  else emit("open", row.item);
}
async function back() {
  if (busy.value) return;
  if (series.value !== null) {
    const id = series.value;
    series.value = null;
    await load(rootPage, true);
    await nextTick();
    (document.getElementById("series-" + id) ?? document.getElementById("overdue-back"))?.focus();
  } else if (token.value) await change({ kind: "close" });
  else emit("back");
}
defineExpose({ back });
watch(() => props.revision, () => { if (!busy.value) void load(); }, { immediate: true });
onUnmounted(() => {
  mounted = false;
  ++sequence;
  if (token.value) void select(token.value, { kind: "close" }).catch(() => {});
});
</script>
<template>
  <section class="panel overdue-panel">
    <header class="bar">
      <button id="overdue-back" class="icon" aria-label="返回" :disabled="busy" @click="back">‹</button>
      <h1 class="truncate" :title="series ? title : undefined">{{ series ? title : '逾期提醒' }}</h1>
      <button class="textbtn" :disabled="busy || (!token && !page.total)" @click="change({ kind: token ? 'close' : 'begin' })">
        {{ token ? '取消批量' : '批量处理' }}
      </button>
    </header>
    <label v-if="token" class="select-all">
      <input type="checkbox" :checked="allPicked" :indeterminate="page.picked > 0 && !allPicked"
        :disabled="busy || !page.total" @change="change({ kind: 'all', checked: !allPicked })" />
      全选当前 {{ page.total }} 条逾期
    </label>
    <div ref="list" class="items" :aria-busy="loading || busy">
      <div v-for="row in page.rows" :key="groupRow(row) ? 's-' + row.series : 'i-' + row.item.id" class="line">
        <input v-if="token" type="checkbox" :aria-label="'选择' + row.item.title + (groupRow(row) ? '整组' : '本次')"
          :checked="row.picked === row.count" :indeterminate="row.picked > 0 && row.picked < row.count"
          :disabled="busy || loading" @change="toggle(row)" />
        <button :id="groupRow(row) ? 'series-' + row.series : 'row-' + row.item.id" class="item" :disabled="busy || loading" @click="open(row)">
          <span v-if="!groupRow(row)" class="item-time">{{ shortDate(new Date(row.item.due)) }} {{ clock(row.item.due) }}</span>
          <span v-if="repeatTag(row.item)" class="repeat-tag">{{ repeatTag(row.item) }}</span>
          <span class="item-title">{{ row.item.title }}</span>
          <span v-if="groupRow(row)" class="times">{{ row.count }} 次</span>
          <span v-if="groupRow(row) || !token" class="item-mark" aria-hidden="true">›</span>
        </button>
      </div>
      <p v-if="!error && !loading && !page.rows.length" class="empty">{{ series ? '本组没有逾期提醒' : '没有逾期提醒' }}</p>
    </div>
    <p v-if="error" class="error" role="alert">{{ error }} <button class="textbtn" @click="load()">刷新</button></p>
    <nav v-if="page.pages > 1" class="pager" aria-label="逾期提醒分页">
      <button class="textbtn" :disabled="busy || loading || !page.index" @click="load(page.index - 1, true)">上一页</button>
      <span aria-live="polite">第 {{ page.index + 1 }} / {{ page.pages }} 页</span>
      <button class="textbtn" :disabled="busy || loading || page.index + 1 >= page.pages" @click="load(page.index + 1, true)">下一页</button>
    </nav>
    <footer v-if="token" class="actions">
      <button class="primary" :disabled="busy || !page.picked" @click="change({ kind: 'complete' })">{{ page.picked ? '完成 ' + page.picked + ' 条' : '完成所选' }}</button>
      <button v-if="!page.singles" class="secondary" :disabled="busy || !page.picked" @click="change({ kind: 'skip' })">{{ page.picked ? '跳过 ' + page.picked + ' 次' : '跳过所选次数' }}</button>
    </footer>
  </section>
</template>
<style scoped>
.overdue-panel { height: 100%; display: flex; flex-direction: column; }
.bar { margin-bottom: 8px; }
.items { flex: 1; max-height: none; }
.line, .select-all { display: flex; align-items: center; gap: 5px; }
.line .item { min-width: 0; }
.times { flex: none; font-size: 12px; color: var(--muted); }
input[type=checkbox] { width: 16px; height: 16px; margin: 3px; padding: 0; flex: none; accent-color: var(--amber); }
.select-all, footer { padding: 8px 0; font-size: 13px; }
.select-all { border-bottom: 1px solid var(--line); }
footer { margin-top: 6px; border-top: 1px solid var(--line); }
</style>
