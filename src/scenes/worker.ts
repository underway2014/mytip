// Only values cross this boundary; guest scripts get no browser or native host functions.
import {
  newQuickJSWASMModuleFromVariant,
  type QuickJSContext,
} from "quickjs-emscripten-core";
import variant from "@jitl/quickjs-singlefile-cjs-release-sync";

let vm: QuickJSContext;
let deadline = 0;
function run(code: string, result = false) {
  deadline = performance.now() + 32;
  const value = vm.evalCode(code, "scene.js", { type: "global" });
  if (value.error) {
    const reason = vm.dump(value.error);
    value.error.dispose();
    throw Error(String(reason?.message ?? reason).slice(0, 200));
  }
  try {
    return result ? JSON.parse(vm.getString(value.value)) : undefined;
  } finally {
    value.value.dispose();
  }
}
self.onmessage = async ({ data }) => {
  try {
    if (data.type === "init") {
      const engine = await newQuickJSWASMModuleFromVariant(variant);
      vm = engine.newContext();
      vm.runtime.setMemoryLimit(8 * 1024 * 1024);
      vm.runtime.setMaxStackSize(256 * 1024);
      vm.runtime.setInterruptHandler(() => performance.now() > deadline);
      run(data.script);
      run("if (typeof frame !== 'function') throw Error('缺少 frame 函数')");
      self.postMessage({ ready: true });
    } else if (data.type === "dispose") {
      try {
        run("if (typeof dispose === 'function') dispose()");
      } finally {
        vm.dispose();
        self.postMessage({ disposed: true });
        self.close();
      }
    } else {
      const args = [data.event, data.elapsed, data.env]
        .map((arg) => JSON.stringify(arg))
        .join(",");
      const pose = run(
        "JSON.stringify(frame(" + args + ")).slice(0,16384)",
        true,
      );
      self.postMessage({ pose, sequence: data.sequence });
    }
  } catch (e) {
    self.postMessage({ error: String(e) });
  }
};
