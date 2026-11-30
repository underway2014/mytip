<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
const SceneCanvas = defineAsyncComponent(() => import("./SceneCanvas.vue"));
interface Library {
  active: string;
  items: { key: string; name: string; version: string }[];
}
const library = ref<Library>({ active: "", items: [] }),
  selected = ref(""),
  busy = ref(false);
const message = ref(""),
  failure = ref(""),
  preview = ref(false),
  event = ref("enter"),
  serial = ref(0),
  run = ref(0);
const count = ref(1),
  extra = ref(0),
  anchorPoint = ref<number[]>([]);
const current = computed(() =>
  library.value.items.find((i) => i.key === selected.value),
);
const templateName = computed(() =>
  /^\d+$/.test(selected.value) ? "小猫" : current.value?.name ?? "小猫",
);
async function refresh() {
  library.value = await invoke<Library>("scene_library");
}
onMounted(async () => {
  try {
    await refresh();
    selected.value = library.value.active || "cat";
  } catch (e) {
    failure.value = String(e);
  }
});
function choose() {
  preview.value = false;
  failure.value = "";
  message.value = "";
}
async function manage(operation: string, key = selected.value) {
  busy.value = true;
  failure.value = "";
  message.value = "";
  try {
    const value = await invoke<string | null>("scene_manage", {
      operation,
      key,
    });
    await refresh();
    if (operation === "create" && value)
      message.value = "示例已创建于 " + value;
    if ((operation === "import" || operation === "reload") && value) {
      selected.value = value;
      show();
      message.value = "已载入，可预览后启用。";
    }
    if (operation === "remove") {
      selected.value = library.value.active || "cat";
      preview.value = false;
    }
    if (operation === "enable")
      message.value = key ? "下次中央提醒将使用此场景。" : "已切换为普通提醒。";
  } catch (e) {
    failure.value = String(e);
  } finally {
    busy.value = false;
  }
}
function show() {
  failure.value = "";
  preview.value = true;
  run.value++;
  count.value = 1;
  extra.value = 0;
  anchorPoint.value = [];
  play("enter");
}
function play(e: string) {
  if (e === "counts") extra.value++;
  event.value = e;
  serial.value++;
}
function group() {
  count.value = 3;
  extra.value = 0;
  play("counts");
}
const title = computed(() =>
  count.value > 1 ? "有 3 条提醒到时间了" : "项目周会",
);
</script>
<template>
  <section class="scene-settings">
    <h2>提醒外观</h2>
    <p class="active">
      正在使用　{{
        library.items.find((i) => i.key === library.active)?.name ?? "普通提醒"
      }}
    </p>
    <label for="scene-select">角色场景</label>
    <select id="scene-select" v-model="selected" @change="choose">
      <option v-for="item in library.items" :key="item.key" :value="item.key">
        {{ item.name }} · {{ item.version
        }}{{ /^\d+$/.test(item.key) ? "（本地 " + item.key + "）" : "" }}
      </option>
    </select>
    <div class="tools">
      <button class="secondary" :disabled="busy || !current" @click="show">
        预览
      </button>
      <button
        class="primary"
        :disabled="busy || !current || library.active === selected"
        @click="manage('enable')"
      >
        启用场景
      </button>
      <button
        v-if="library.active"
        :disabled="busy"
        @click="manage('enable', '')"
      >
        使用普通提醒
      </button>
    </div>
    <template v-if="preview">
      <div class="sample">
        <SceneCanvas
          :key="run"
          :pack="selected"
          :event="event"
          :serial="serial"
          :count="count"
          :extra="extra"
          :corner-x="0"
          :corner-y="0"
          @anchor="(x, y) => (anchorPoint = [x, y])"
          @fault="(e) => (failure = e)"
        />
        <div
          class="bubble"
          :style="
            anchorPoint.length
              ? {
                  left:
                    'clamp(4px,' + (anchorPoint[0] - 58) + 'px,100% - 120px)',
                  top: 'clamp(4px,' + (anchorPoint[1] - 43) + 'px,100% - 46px)',
                }
              : {}
          "
        >
          <b>{{ title }}</b
          ><small>{{ extra ? "另有 " + extra + " 条" : "09:30" }}</small>
        </div>
      </div>
      <div class="tools events" aria-label="模拟提醒事件">
        <button @click="show">重播</button
        ><button @click="group">多条到期</button
        ><button @click="play('counts')">追加</button>
        <button @click="play('complete')">完成</button
        ><button @click="play('snooze')">延后</button
        ><button @click="play('dismiss')">收起</button>
        <button @click="preview = false">结束预览</button>
      </div>
    </template>
    <div class="tools">
      <button class="secondary" :disabled="busy" @click="manage('import')">
        导入 ZIP…
      </button>
      <button
        class="secondary"
        :disabled="busy || !current"
        @click="manage('export')"
      >
        导出 ZIP…
      </button>
      <button
        v-if="/^\d+$/.test(selected)"
        :disabled="busy"
        @click="manage('remove')"
      >
        移除本地版本
      </button>
    </div>
    <details>
      <summary>创作工具</summary>
      <p>复制内置角色，编辑 scene.js 或替换模型，再选择项目文件夹预览。</p>
      <div class="tools">
        <button class="secondary" :disabled="busy" @click="manage('create')">
          从{{ templateName }}示例创建…
        </button>
        <button class="secondary" :disabled="busy" @click="manage('reload')">
          重新加载文件夹…
        </button>
      </div>
    </details>
    <p v-if="message" role="status">{{ message }}</p>
    <p v-if="failure" role="alert" class="error">{{ failure }}</p>
  </section>
</template>
<style scoped>
.scene-settings {
  padding: 14px 0;
  border-bottom: 1px solid var(--line);
}
h2 {
  font-size: 15px;
  color: var(--amber);
  margin: 0 0 7px;
}
.active,
p,
small {
  color: var(--muted);
  font-size: 12px;
}
label {
  display: block;
  margin: 8px 0 4px;
}
select {
  width: 100%;
  font: inherit;
  color: var(--ink);
  background: var(--paper);
  border: 1px solid var(--edge);
  border-radius: 5px;
  padding: 5px;
}
.tools {
  display: flex;
  gap: 5px;
  flex-wrap: wrap;
  margin: 8px 0;
  align-items: center;
}
.tools button {
  font-size: 12px;
}
.sample {
  height: 226px;
  position: relative;
  overflow: hidden;
  border-radius: 7px;
  background: linear-gradient(
    150deg,
    var(--wash),
    var(--hover) 65%,
    var(--line)
  );
}
.bubble {
  position: absolute;
  left: 8px;
  top: 8px;
  display: grid;
  min-width: 106px;
  background: var(--paper);
  color: var(--ink);
  border: 1px solid var(--line);
  border-radius: 6px;
  padding: 4px 8px;
}
summary {
  cursor: pointer;
}
p {
  overflow-wrap: anywhere;
}
p.error {
  color: var(--late);
}
</style>
