type SceneEvent =
  | "enter"
  | "counts"
  | "complete"
  | "snooze"
  | "dismiss"
  | "view";
interface SceneEnvironment {
  width: number;
  height: number;
  cornerX: number;
  cornerY: number;
  count: number;
  extra: number;
  reducedMotion: boolean;
}
interface ScenePose {
  x: number;
  y: number;
  size: number;
  moving: boolean;
  yaw?: number;
  pitch?: number;
  roll?: number;
  opacity?: number;
  nodes?: Record<string, [number, number, number]>;
  clip?: string;
  anchor?: [number, number];
}
declare function frame(
  event: SceneEvent,
  elapsed: number,
  env: SceneEnvironment,
): ScenePose;
// Optional lifecycle hook, invoked when the host releases an active scene.
declare function dispose(): void;
