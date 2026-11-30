<script setup lang="ts">
import { ref, onMounted, onUnmounted, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import * as T from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";

const props = defineProps<{
  pack: string;
  event: string;
  serial: number;
  count: number;
  extra: number;
  cornerX: number;
  cornerY: number;
}>();
const emit = defineEmits<{
  anchor: [number, number];
  fault: [string];
  ready: [];
}>();
const root = ref<HTMLDivElement>(),
  status = ref("loading"),
  preview = ref("");
const motion = matchMedia("(prefers-reduced-motion: reduce)");
let worker: Worker | undefined,
  renderer: T.WebGLRenderer | undefined,
  asset: T.Group | undefined;
let mixer: T.AnimationMixer | undefined, action: T.AnimationAction | undefined;
const world = new T.Scene(),
  pivot = new T.Group();
const camera = new T.PerspectiveCamera(32, 1, 0.1, 20);
const nodes = new Map<string, { node: T.Object3D; rotation: T.Euler }>();
let clips: T.AnimationClip[] = [];
let mounted = true,
  ready = false,
  busy = false,
  sequence = 0,
  scheduled = 0,
  watchdog = 0,
  started = 0,
  lastTick = 0;
let size = 0,
  generation = 0;
function contextLost() {
  fail("3D 绘制上下文已释放");
}
let observer: ResizeObserver | undefined;
function releaseAsset(model: T.Object3D) {
  const textures = new Set<T.Texture>();
  model.traverse((o) => {
    if (!(o instanceof T.Mesh)) return;
    o.geometry.dispose();
    for (const material of [o.material].flat()) {
      for (const value of Object.values(material))
        if (value instanceof T.Texture) textures.add(value);
      material.dispose();
    }
  });
  for (const texture of textures) {
    texture.dispose();
    if (texture.source.data instanceof ImageBitmap) texture.source.data.close();
  }
}
function cleanup() {
  const running = worker;
  if (running) {
    if (ready) {
      const timer = window.setTimeout(() => running.terminate(), 100);
      running.onmessage = ({ data }) => {
        if (data.disposed) {
          clearTimeout(timer);
          running.terminate();
        }
      };
      running.onerror = () => {
        clearTimeout(timer);
        running.terminate();
      };
      running.postMessage({ type: "dispose" });
    } else {
      running.terminate();
    }
  }
  generation++;
  ready = false;
  busy = false;
  size = 0;
  renderer?.domElement.removeEventListener("webglcontextlost", contextLost);
  clearTimeout(watchdog);
  cancelAnimationFrame(scheduled);
  worker = undefined;
  mixer?.stopAllAction();
  if (asset) {
    mixer?.uncacheRoot(asset);
    releaseAsset(asset);
    asset = undefined;
  }
  mixer = undefined;
  clips = [];
  renderer?.dispose();
  renderer?.forceContextLoss();
  renderer?.domElement.remove();
  renderer = undefined;
  nodes.clear();
  pivot.clear();
  world.clear();
  action = undefined;
}
function fail(reason: unknown) {
  if (!mounted || status.value === "failed") return;
  status.value = "failed";
  cleanup();
  emit("fault", String(reason).slice(0, 240));
}
function finite(v: unknown, fallback: number, min: number, max: number) {
  return typeof v === "number" && Number.isFinite(v)
    ? Math.max(min, Math.min(max, v))
    : fallback;
}
interface Pose {
  x: number;
  y: number;
  size: number;
  moving: boolean;
  yaw?: number;
  pitch?: number;
  roll?: number;
  opacity?: number;
  clip?: string;
  nodes?: Record<string, number[]>;
  anchor?: number[];
}
function render(p: Pose, time: number) {
  const el = root.value!;
  if (!p || !Number.isFinite(p.x) || !Number.isFinite(p.y))
    throw Error("frame 须返回有效的 x、y 坐标");
  const extent = Math.min(
    320,
    Math.max(48, Math.min(el.clientWidth, el.clientHeight)),
  );
  const nextSize = Math.round(finite(p.size, 140, 32, extent));
  if (nextSize !== size) {
    size = nextSize;
    renderer!.setSize(size, size);
  }
  const canvas = renderer!.domElement;
  const x = finite(p.x, 0, -size, el.clientWidth + size),
    y = finite(p.y, 0, -size, el.clientHeight + size);
  canvas.style.transform = `translate(${x - size / 2}px,${y - size / 2}px)`;
  canvas.style.opacity = String(finite(p.opacity, 1, 0, 1));
  pivot.rotation.set(
    finite(p.pitch, 0, -7, 7),
    finite(p.yaw, 0, -7, 7),
    finite(p.roll, 0, -7, 7),
  );
  const clip = clips.find((c) => c.name === p.clip);
  const nextAction = clip ? mixer!.clipAction(clip) : undefined;
  if (nextAction !== action) {
    action?.stop();
    action = nextAction;
    action?.reset().play();
  }
  for (const { node, rotation } of nodes.values()) node.rotation.copy(rotation);
  if (action) mixer!.setTime(time);
  for (const [name, angles] of Object.entries(p.nodes ?? {})) {
    const entry = nodes.get(name);
    if (entry && Array.isArray(angles)) {
      entry.node.rotateX(finite(angles[0], 0, -7, 7));
      entry.node.rotateY(finite(angles[1], 0, -7, 7));
      entry.node.rotateZ(finite(angles[2], 0, -7, 7));
    }
  }
  renderer!.render(world, camera);
  // Hold the interaction target still while the character is travelling or exiting.
  if (
    !p.moving &&
    Array.isArray(p.anchor) &&
    ["enter", "counts"].includes(props.event)
  )
    emit(
      "anchor",
      finite(p.anchor[0], x, 0, el.clientWidth),
      finite(p.anchor[1], y, 0, el.clientHeight),
    );
}
function tick(now: number) {
  if (!ready || busy || !worker) return;
  if (now - lastTick < 32) {
    scheduled = requestAnimationFrame(tick);
    return;
  }
  lastTick = now;
  busy = true;
  const el = root.value!;
  worker.postMessage({
    type: "frame",
    event: props.event,
    sequence,
    elapsed: (now - started) / 1000,
    env: {
      width: el.clientWidth,
      height: el.clientHeight,
      cornerX: props.cornerX,
      cornerY: props.cornerY,
      count: props.count,
      extra: props.extra,
      reducedMotion: motion.matches,
    },
  });
  watchdog = window.setTimeout(() => fail("角色脚本响应超时"), 1500);
}
function replay() {
  sequence++;
  started = performance.now();
  cancelAnimationFrame(scheduled);
  if (ready && !busy) scheduled = requestAnimationFrame(tick);
}
watch(() => [props.serial, props.cornerX, props.cornerY], replay);
async function start() {
  const token = ++generation;
  try {
    const pack = await invoke<{
      script: string;
      model: string;
      preview: string | null;
    }>("scene_payload", { key: props.pack });
    if (!mounted || token !== generation) return;
    preview.value = pack.preview ? "data:image/png;base64," + pack.preview : "";
    if (motion.matches) {
      status.value = "static";
      emit("ready");
      return;
    }
    const binary = atob(pack.model);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    const manager = new T.LoadingManager();
    manager.setURLModifier((url) => {
      if (!url.startsWith("blob:")) throw Error("模型素材必须内嵌");
      return url;
    });
    const model = await new GLTFLoader(manager).parseAsync(bytes.buffer, "");
    if (!mounted || token !== generation || status.value === "failed") {
      releaseAsset(model.scene);
      return;
    }
    asset = model.scene;
    clips = model.animations;
    const box = new T.Box3().setFromObject(asset),
      center = box.getCenter(new T.Vector3()),
      dimensions = box.getSize(new T.Vector3());
    const scale =
      1.75 / Math.max(dimensions.x, dimensions.y, dimensions.z, 0.001);
    asset.position.sub(center).multiplyScalar(scale);
    asset.scale.multiplyScalar(scale);
    asset.traverse((node) =>
      nodes.set(node.name, { node, rotation: node.rotation.clone() }),
    );
    mixer = new T.AnimationMixer(asset);
    pivot.add(asset);
    world.add(pivot, new T.HemisphereLight(0xfff6e8, 0xd6dbe9, 2.3));
    const sun = new T.DirectionalLight(0xfff5e8, 2.6);
    sun.position.set(-3, 5, 5);
    world.add(sun);
    camera.position.set(0, 0, 3.7);
    renderer = new T.WebGLRenderer({
      alpha: true,
      antialias: true,
      powerPreference: "low-power",
    });
    renderer.setClearColor(0, 0);
    renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    root.value!.appendChild(renderer.domElement);
    renderer.domElement.addEventListener("webglcontextlost", contextLost, {
      once: true,
    });
    worker = new Worker(new URL("./worker.ts", import.meta.url), {
      type: "module",
    });
    worker.onerror = (e) => fail(e.message);
    worker.onmessage = ({ data }) => {
      clearTimeout(watchdog);
      if (data.error) {
        fail(data.error);
        return;
      }
      if (data.ready) {
        ready = true;
        replay();
        return;
      }
      busy = false;
      if (data.sequence !== sequence) {
        scheduled = requestAnimationFrame(tick);
        return;
      }
      try {
        render(data.pose, (lastTick - started) / 1000);
        if (status.value !== "ready") {
          status.value = "ready";
          emit("ready");
        }
        if (data.pose.moving && lastTick - started < 8000)
          scheduled = requestAnimationFrame(tick);
      } catch (e) {
        fail(e);
      }
    };
    watchdog = window.setTimeout(() => fail("脚本加载超时"), 5000);
    worker.postMessage({ type: "init", script: pack.script });
  } catch (e) {
    if (token === generation) fail(e);
  }
}
function reduce() {
  cleanup();
  status.value = "loading";
  void start();
}
onMounted(() => {
  observer = new ResizeObserver(replay);
  observer.observe(root.value!);
  motion.addEventListener("change", reduce);
  void start();
});
onUnmounted(() => {
  mounted = false;
  observer?.disconnect();
  motion.removeEventListener("change", reduce);
  cleanup();
});
</script>
<template>
  <div ref="root" class="scene-canvas" :data-state="status" aria-hidden="true">
    <img v-if="status === 'static' && preview" :src="preview" alt="" />
  </div>
</template>
<style scoped>
.scene-canvas {
  position: absolute;
  inset: 0;
  overflow: hidden;
  pointer-events: none;
}
.scene-canvas :deep(canvas) {
  position: absolute;
  top: 0;
  left: 0;
}
.scene-canvas img {
  position: absolute;
  width: 96px;
  left: 40%;
  top: 35%;
}
</style>
