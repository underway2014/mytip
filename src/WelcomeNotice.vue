<script setup lang="ts">
import { onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";

const visible = ref(false);
const busy = ref(false);
const failure = ref("");

onMounted(async () => {
  visible.value = true;
  try { await invoke("center_ready"); }
  catch (e) { failure.value = String(e); }
});
async function finish(add: boolean) {
  if (busy.value) return;
  busy.value = true;
  try { await invoke("finish_welcome", { add }); }
  catch (e) { failure.value = String(e); busy.value = false; }
}
</script>
<template>
  <main class="center-notice" :class="{ visible }" aria-labelledby="welcome-title" @keydown.esc="finish(false)">
    <button class="icon close" aria-label="关闭欢迎提示" title="关闭欢迎提示" @click="finish(false)">×</button>
    <h1 id="welcome-title">欢迎使用桌角日历</h1>
    <p>点击桌角卡片上的「＋」，添加你的第一条提醒。</p>
    <p v-if="failure" role="alert" class="error">{{ failure }}</p>
    <div class="actions">
      <button class="secondary" :disabled="busy" @click="finish(false)">知道了</button>
      <button class="primary" :disabled="busy" @click="finish(true)">添加提醒</button>
    </div>
  </main>
</template>
<style scoped src="./center-card.css"></style>
<style scoped>
.close { align-self: flex-end; }
h1 { margin: auto 0 4px; }
p { margin: 0 0 auto; color: var(--muted); text-wrap: balance; }
</style>
