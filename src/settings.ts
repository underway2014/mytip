import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const defaultTransparency = 20;

export interface Settings {
  transparency: number;
  cardRows: number;
  showLunar: boolean;
  pinned: boolean;
  autostart: boolean | null;
  defaultCentered: boolean;
  defaultManual: boolean;
}

export const readSettings = () => invoke<Settings>("read_settings");

// Subscribe first so an older initial read can never overwrite a newer change.
export async function watchSettings(apply: (settings: Settings) => void) {
  let changed = false;
  const stop = await listen<Settings>("settings-changed", ({ payload }) => {
    changed = true;
    apply(payload);
  });
  try {
    const initial = await readSettings();
    if (!changed) apply(initial);
    return stop;
  } catch (e) {
    stop();
    throw e;
  }
}
