<script lang="ts">
export interface AppUpdate {
  version: string;
  notes: string;
  required: boolean;
  minSupportedVersion: string | null;
}
</script>

<script setup lang="ts">
import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
const props = defineProps<{ update: AppUpdate }>();
const opening = ref(false);
const message = ref("");

async function download() {
  if (opening.value) return;
  opening.value = true;
  message.value = "";
  try {
    await invoke("open_update_download", { version: props.update.version });
    message.value = "已打开浏览器。下载完成后，退出桌角日历并运行安装包。";
  } catch (e) { message.value = String(e); }
  finally { opening.value = false; }
}
</script>

<template>
  <div class="offer">
    <strong>{{ update.required ? "需要更新至" : "发现新版本" }} {{ update.version }}</strong>
    <p v-if="update.required">最低支持版本为 {{ update.minSupportedVersion }}。更新后可继续新增和编辑提醒。</p>
    <p v-if="update.notes" class="notes">{{ update.notes }}</p>
    <button class="primary" :disabled="opening" @click="download">下载安装包</button>
    <p role="status" v-if="message">{{ message }}</p>
  </div>
</template>

<style scoped>
.offer p { margin: 5px 0; }
.notes { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 5em; overflow: auto; }
.offer button { margin-top: 4px; }
</style>
