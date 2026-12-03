<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import UpdateOffer, { type AppUpdate } from "./UpdateOffer.vue";
import SceneSettings from "./scenes/SceneSettings.vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { defaultTransparency, readSettings, watchSettings, type Settings } from "./settings";

const settings = ref<Settings>();
const appVersion = ref("");
const update = ref<AppUpdate | null>(null);
const updateMessage = ref("");
const checking = ref(false);
const exportingSkill = ref(false);
const skillMessage = ref("");
const transparency = ref(defaultTransparency);
const failure = ref("");
const saving = ref(false);
let stop: UnlistenFn | undefined;
let previewing = false;

function sync(value: Settings) {
  settings.value = value;
  if (!previewing) transparency.value = value.transparency;
}
onMounted(async () => {
  try { stop = await watchSettings(sync); } catch (e) { failure.value = String(e); }
});
onMounted(async () => {
  try { appVersion.value = await getVersion(); }
  catch { appVersion.value = "无法读取"; }
});
onUnmounted(() => stop?.());

async function save(key: keyof Settings, value: number | boolean) {
  saving.value = true;
  failure.value = "";
  try {
    await invoke("write_setting", { setting: { key, value } });
  } catch (e) {
    failure.value = "设置未能保存。" + String(e);
    try {
      sync(await readSettings());
      if (key === "transparency") await invoke("preview_transparency", { value: transparency.value });
    } catch (readError) { failure.value += " 无法重新读取设置。" + String(readError); }
  } finally { saving.value = false; }
}
function preview(event: Event) {
  previewing = true;
  transparency.value = (event.target as HTMLInputElement).valueAsNumber;
  void invoke("preview_transparency", { value: transparency.value }).catch(e => failure.value = String(e));
}
function setTransparency(value: number) {
  previewing = false;
  transparency.value = value;
  void save("transparency", value);
}
async function backup(importing: boolean) {
  try { await invoke("settings_backup", { importing }); } catch (e) { failure.value = String(e); }
}

async function exportSkill() {
  exportingSkill.value = true;
  skillMessage.value = "";
  try {
    const path = await invoke<string | null>("export_reminder_skill");
    if (path) skillMessage.value = "已导出到 " + path;
  } catch (e) {
    skillMessage.value = "导出失败。" + String(e);
  } finally { exportingSkill.value = false; }
}

async function checkUpdate() {
  if (checking.value) return;
  checking.value = true;
  updateMessage.value = "";
  try {
    update.value = await invoke<AppUpdate | null>("check_update");
    if (!update.value) updateMessage.value = "已是最新版本。";
  } catch (e) {
    updateMessage.value = "检查失败。" + String(e);
  } finally { checking.value = false; }
}

</script>
<template>
  <main class="settings">
    <h1>设置</h1>
    <p v-if="failure" role="alert" class="error">{{ failure }}</p>
    <template v-if="settings">
      <section>
        <h2>外观</h2>
        <div class="row">
          <label for="transparency">桌角卡片背景透明度</label>
          <output for="transparency">{{ transparency }}%</output>
        </div>
        <input id="transparency" type="range" min="0" max="100" step="1" :value="transparency"
          :aria-valuetext="transparency + '%'" @input="preview" @change="setTransparency(($event.target as HTMLInputElement).valueAsNumber)" />
        <div class="scale"><span>实色</span><button :disabled="saving || transparency === defaultTransparency" @click="setTransparency(defaultTransparency)">恢复默认</button><span>全透明</span></div>
      </section>
      <section>
        <h2>桌角卡片</h2>
        <div class="row"><label for="card-rows">首页显示条数</label>
          <select id="card-rows" v-model="settings.cardRows" :disabled="saving" @change="save('cardRows', settings.cardRows)">
            <option v-for="n in 3" :key="n" :value="n">{{ n }} 条</option>
          </select>
        </div>
        <label class="row">显示农历和节气<input id="show-lunar" type="checkbox" v-model="settings.showLunar" :disabled="saving" @change="save('showLunar', settings.showLunar)" /></label>
      </section>
      <section>
        <h2>窗口与启动</h2>
        <label class="row">窗口置顶<input id="pinned" type="checkbox" v-model="settings.pinned" :disabled="saving" @change="save('pinned', settings.pinned)" /></label>
        <label v-if="settings.autostart !== null" class="row">登录 Windows 时启动<input id="autostart" type="checkbox" v-model="settings.autostart" :disabled="saving" @change="save('autostart', settings.autostart)" /></label>
      </section>
      <section>
        <h2>新建提醒默认值</h2>
        <div class="row"><label for="default-delivery">提示方式</label>
          <select id="default-delivery" v-model="settings.defaultCentered" :disabled="saving" @change="save('defaultCentered', settings.defaultCentered)">
            <option :value="true">屏幕中央动效</option><option :value="false">系统通知</option>
          </select>
        </div>
        <div v-if="settings.defaultCentered" class="row"><label for="default-dwell">中央卡片停留方式</label>
          <select id="default-dwell" v-model="settings.defaultManual" :disabled="saving" @change="save('defaultManual', settings.defaultManual)">
            <option :value="true">手动收起</option><option :value="false">6 秒后自动收起</option>
          </select>
        </div>
      </section>
      <SceneSettings/>
      <section>
        <h2>AI 管理提醒</h2>
        <p>将 ZIP 中的 mytip-reminders 文件夹解压到本机 AI 助手的技能目录。加载后，就能在对话中添加、编辑和删除提醒。助手需支持运行本机程序。</p>
        <p>提醒保存在本机。查找时，AI 助手会收到匹配提醒的标题和时间。</p>
        <button class="secondary" :disabled="exportingSkill" @click="exportSkill">导出 AI Skill…</button>
        <p v-if="skillMessage" role="status">{{ skillMessage }}</p>
      </section>
      <section>
        <h2>数据与备份</h2>
        <div class="actions"><button class="secondary" @click="backup(false)">导出全部数据…</button><button class="secondary" @click="backup(true)">导入备份…</button></div>
      </section>
    </template>
    <footer>
      <div class="row">
        <span id="app-version">当前版本　{{ appVersion || "读取中…" }}</span>
        <button class="secondary" :disabled="checking" @click="checkUpdate">{{ checking ? "检查中…" : "检查更新" }}</button>
      </div>
      <div aria-live="polite">
        <UpdateOffer v-if="update" :key="update.version" :update="update" />
        <p v-if="updateMessage">{{ updateMessage }}</p>
      </div>
    </footer>
  </main>
</template>
<style scoped>
.settings { margin: 0 auto; padding: 18px 24px 24px; max-width: 540px; }
h1 { font-size: 24px; }
section { padding: 14px 0; border-bottom: 1px solid var(--line); }
footer { margin-top: 14px; color: var(--muted); font-size: 12px; }
footer p { margin: 8px 0; }
[role=status] { overflow-wrap: anywhere; }
h2 { font-size: 15px; color: var(--amber); margin: 0 0 7px; }
.row, .scale { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
.row { min-height: 34px; font-size: 14px; }
label { margin: 0; }
output { font-variant-numeric: tabular-nums; }
input[type=range] { padding: 0; width: 100%; height: 22px; accent-color: var(--amber); }
input[type=checkbox] { width: 18px; height: 18px; margin: 0; accent-color: var(--amber); }
.scale, .scale button { color: var(--muted); font-size: 12px; }
.scale button { text-decoration: underline; }
select { font: inherit; color: var(--ink); background: var(--paper); border: 1px solid var(--edge); border-radius: 5px; padding: 4px; }
</style>
