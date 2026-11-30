<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import SceneCanvas from "./SceneCanvas.vue";

const pack = new URLSearchParams(location.search).get("stage")!;
const info = ref<{
  count: number;
  extra: number;
  cornerX: number;
  cornerY: number;
}>();
const event = ref("enter"),
  serial = ref(0);
const stops: UnlistenFn[] = [];
let exiting = false,
  timeout: number,
  retireTimer: number;
let latestCounts: { current: number; extra: number } | undefined;
function stop() {
  void invoke("scene_stop").catch(() => {});
}
async function fit() {
  const before = latestCounts;
  const updated =
    await invoke<NonNullable<typeof info.value>>("scene_environment");
  if (latestCounts && before !== latestCounts) {
    updated.count = latestCounts.current;
    updated.extra = latestCounts.extra;
  }
  info.value = updated;
}
function ready() {
  clearTimeout(timeout);
  void invoke("scene_reveal").catch(stop);
}
function anchor(x: number, y: number) {
  if (!exiting) void invoke("scene_anchor", { x, y }).catch(() => {});
}
onMounted(async () => {
  try {
    timeout = window.setTimeout(stop, 8000);
    stops.push(
      await listen<string>("stage-result", ({ payload }) => {
        exiting = true;
        event.value = payload;
        serial.value++;
      }),
    );
    stops.push(
      await listen("stage-retire", () => {
        if (!exiting) {
          exiting = true;
          event.value = "dismiss";
          serial.value++;
        }
        retireTimer = window.setTimeout(() => {
          info.value = undefined;
        }, 690);
      }),
    );
    stops.push(
      await listen<{ current: number; extra: number }>(
        "stage-counts",
        ({ payload }) => {
          latestCounts = payload;
          if (
            exiting ||
            !info.value ||
            (info.value.count === payload.current &&
              info.value.extra === payload.extra)
          )
            return;
          info.value.count = payload.current;
          info.value.extra = payload.extra;
          event.value = "counts";
          serial.value++;
        },
      ),
    );
    stops.push(await listen("screen-changed", () => void fit().catch(stop)));
    await fit();
  } catch {
    stop();
  }
});
onUnmounted(() => {
  clearTimeout(timeout);
  clearTimeout(retireTimer);
  for (const fn of stops) fn();
});
</script>
<template>
  <SceneCanvas
    v-if="info"
    :pack="pack"
    v-bind="info"
    :event="event"
    :serial="serial"
    @anchor="anchor"
    @fault="stop"
    @ready="ready"
  />
</template>
<style>
html.scene-stage {
  background: transparent;
  overflow: hidden;
}
</style>
