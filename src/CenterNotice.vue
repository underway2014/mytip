<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { clock, repeatTag, type Reminder } from "./model";

declare global {
  interface Window { __MYTIP_CENTER__: { stamp: number; group: { count: number; first: Reminder; manual: boolean }; extra: number }; }
}
const { count, first, manual } = window.__MYTIP_CENTER__.group;
const extra = ref(window.__MYTIP_CENTER__.extra);
let unlisten: UnlistenFn | undefined;
const currentCount = ref(count);
const title = computed(() => count === 1 ? first.title : `${currentCount.value} 条提醒到时间了`);
const displayTime = clock(count === 1 ? first.due : window.__MYTIP_CENTER__.stamp);
const cycle = count === 1 ? repeatTag(first) : "";
const panel = ref<HTMLElement>();
const open = ref(false), busy = ref(false), failure = ref("");
const autoDismissMs = 6000;
const timer = ref<number>();
let remaining = autoDismissMs, deadline = 0;

function pause() {
  if (timer.value === undefined) return;
  clearTimeout(timer.value);
  timer.value = undefined;
  remaining = Math.max(0, deadline - performance.now());
}
function resume() {
  if (manual || !open.value || busy.value || timer.value !== undefined ||
      panel.value?.matches(":hover, :focus-within")) return;
  deadline = performance.now() + remaining;
  timer.value = window.setTimeout(() => void act("dismiss"), remaining);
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
    remaining = autoDismissMs;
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
    <header>
      <span class="clock-face" aria-hidden="true"></span>
      <time>{{ displayTime }}</time>
      <span v-if="cycle" class="cycle">· {{ cycle }}</span>
      <span class="extra" aria-live="polite">{{ extra ? "另有 " + extra + " 条" : "" }}</span>
      <button class="icon" aria-label="收起本次提醒" title="收起本次提醒" @click="act('dismiss')">×</button>
    </header>
    <h1 :title="count === 1 ? first.title : undefined">{{ title }}</h1>
    <p v-if="failure" class="error" role="alert">{{ failure }}</p>
    <div class="actions">
      <template v-if="count === 1">
        <button class="primary" :disabled="busy" @click="act('complete')">{{ cycle ? '完成本次' : '完成' }}</button>
        <button class="secondary" :disabled="busy" @click="act('snooze')">稍后 10 分钟</button>
      </template>
      <button v-else class="primary" :disabled="busy" @click="act('view')">查看提醒</button>
    </div>
    <div v-if="!manual && open" class="countdown" aria-hidden="true">
      <span :style="{ animationDuration: autoDismissMs + 'ms', animationPlayState: timer === undefined ? 'paused' : 'running' }"></span>
    </div>
  </section>
</template>
<style scoped>
.center-notice {
  position: relative;
  display: flex;
  flex-direction: column;
  height: 100dvh;
  padding: 16px 21px 20px;
  overflow: auto;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--paper);
  opacity: 0;
  transform: translateY(4px);
  transition: opacity 140ms ease-in, transform 140ms ease-in;
}
.center-notice.visible {
  opacity: 1;
  transform: none;
  animation: center-arrive 180ms ease-out;
}
@keyframes center-arrive {
  from { opacity: 0; transform: translateY(4px); }
  to { opacity: 1; transform: none; }
}
header { display: flex; align-items: center; gap: 7px; color: var(--muted); font-size: 13px; }
time { color: var(--amber); font-size: 15px; font-weight: 600; }
.clock-face {
  position: relative;
  width: 15px;
  height: 15px;
  border: 1.5px solid var(--amber);
  border-radius: 50%;
}
.clock-face::after {
  content: "";
  position: absolute;
  left: 5px;
  top: 2px;
  width: 4px;
  height: 5px;
  border-left: 1.5px solid var(--amber);
  border-bottom: 1.5px solid var(--amber);
}
.extra { margin-left: auto; font-size: 12px; }
.icon { width: 28px; height: 28px; }
h1 {
  margin: auto 0;
  padding: 0;
  font-size: 22px;
  font-weight: 600;
  line-height: 1.35;
  overflow-wrap: anywhere;
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
  flex-shrink: 0;
}
.actions { margin: 0; gap: 10px; }
.actions button { padding-inline: 18px; border-radius: 8px; }
.primary { min-width: 80px; font-weight: 600; }
.secondary { border-color: color-mix(in srgb, var(--edge) 45%, var(--paper)); }
.countdown {
  position: absolute;
  inset: auto 13px 0;
  height: 2px;
  overflow: hidden;
  background: var(--line);
}
.countdown span {
  display: block;
  height: 100%;
  background: var(--amber);
  transform-origin: left;
  animation: countdown linear forwards;
}
@keyframes countdown { to { transform: scaleX(0); } }
@media (prefers-reduced-motion: reduce) {
  .center-notice, .center-notice.visible { animation: none; transition: none; transform: none; }
  .countdown span { animation-timing-function: steps(6, end); }
}
</style>
