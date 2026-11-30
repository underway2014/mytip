<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { clock, repeatTag, type Reminder } from "./model";

declare global {
  interface Window { __MYTIP_CENTER__: { group: { count: number; first: Reminder; manual: boolean }; extra: number }; }
}
const { count, first, manual } = window.__MYTIP_CENTER__.group;
const extra = ref(window.__MYTIP_CENTER__.extra);
let unlisten: UnlistenFn | undefined;
const currentCount = ref(count);
const title = computed(() => count === 1 ? first.title : `有 ${currentCount.value} 条提醒到时间了`);
const cycle = count === 1 ? repeatTag(first) : "";
const panel = ref<HTMLElement>();
const open = ref(false), busy = ref(false), failure = ref("");
let timer: number | undefined, remaining = 6000, deadline = 0;

function pause() {
  if (timer === undefined) return;
  clearTimeout(timer);
  timer = undefined;
  remaining = Math.max(0, deadline - performance.now());
}
function resume() {
  if (manual || !open.value || busy.value || timer !== undefined ||
      panel.value?.matches(":hover, :focus-within")) return;
  deadline = performance.now() + remaining;
  timer = window.setTimeout(() => void act("dismiss"), remaining);
}
function afterFocus() { queueMicrotask(resume); }
async function act(action: "complete" | "snooze" | "dismiss" | "view") {
  if (busy.value) return;
  pause();
  busy.value = true;
  open.value = false;
  if (!matchMedia("(prefers-reduced-motion: reduce)").matches)
    await new Promise(resolve => window.setTimeout(resolve, 140));
  try {
    await invoke("center_action", { action, id: first.id });
  } catch (e) {
    failure.value = String(e);
    busy.value = false;
    open.value = true;
    remaining = 6000;
    resume();
  }
}
onMounted(async () => {
  await nextTick();
  unlisten = await listen<{ current: number; extra: number }>("center-counts", ({ payload }) => {
    currentCount.value = payload.current;
    extra.value = payload.extra;
  });
  await invoke("center_ready");
  open.value = true;
  resume();
  if (!matchMedia("(prefers-reduced-motion: reduce)").matches)
    void invoke("scene_start").catch(console.warn);
});
onUnmounted(() => { pause(); unlisten?.(); });
</script>
<template>
  <section ref="panel" class="center-notice" :class="{ visible: open }" aria-label="到期提醒"
    @pointerenter="pause" @pointerleave="resume" @focusin="pause" @focusout="afterFocus" @keydown.esc="act('dismiss')">
    <header><span>桌角日历</span><span class="extra" aria-live="polite">{{ extra ? "另有 " + extra + " 条" : "" }}</span><button class="icon" aria-label="收起本次提醒" title="收起本次提醒" @click="act('dismiss')">×</button></header>
    <h1 :title="count === 1 ? first.title : undefined">{{ title }}</h1>
    <p v-if="count === 1" class="detaildate">{{ clock(first.due) }}<template v-if="cycle"> · {{ cycle }}</template></p>
    <p v-if="failure" class="error" role="alert">{{ failure }}</p>
    <div class="actions">
      <template v-if="count === 1">
        <button class="primary" :disabled="busy" @click="act('complete')">{{ cycle ? '完成本次' : '完成' }}</button>
        <button class="secondary" :disabled="busy" @click="act('snooze')">稍后 10 分钟</button>
      </template>
      <button v-else class="primary" :disabled="busy" @click="act('view')">查看提醒</button>
    </div>
  </section>
</template>
<style scoped>
.center-notice {
  box-sizing: border-box; height: 100dvh; display: flex; flex-direction: column;
  padding: 12px 19px 16px; overflow: auto; border: 1px solid var(--line); border-radius: 12px;
  background: var(--paper); opacity: 0; transform-origin: center top;
  transform: perspective(600px) translateY(6px) rotateX(-4deg);
  transition: opacity 140ms ease-in, transform 140ms ease-in;
}
.center-notice.visible { opacity: 1; transform: none; animation: center-arrive 200ms ease-out; }
@keyframes center-arrive { from { opacity: 0; transform: perspective(600px) translateY(6px) rotateX(-4deg); } to { opacity: 1; transform: none; } }
header { display: flex; align-items: center; justify-content: space-between; color: var(--muted); font-size: 12px; }
.extra { margin-left: auto; margin-right: 8px; }
h1 { font-size: 20px; line-height: 1.35; margin-top: 8px; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; flex-shrink: 0; }
.detaildate { margin-top: 5px; }
.actions { margin-top: auto; padding-top: 9px; }
@media (prefers-reduced-motion: reduce) { .center-notice, .center-notice.visible { animation: none; transition: none; transform: none; } }
</style>
