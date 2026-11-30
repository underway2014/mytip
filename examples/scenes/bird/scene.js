function frame(event, elapsed, env) {
  const t = Math.min(1, elapsed);
  const landing = env.width * 0.38;
  const perch = env.height * 0.62;
  const leave = ["snooze", "complete", "dismiss", "view"].includes(event);
  const flight = event === "enter" ? 1 - t : 0;
  const flap = Math.sin(elapsed * 24) * (flight + (leave ? 0.6 : 0));
  return {
    x: landing + flight * env.width * 0.46,
    y: perch - flight * (perch + 60) - (leave ? 160 * elapsed : 0),
    size: 136,
    yaw: -0.35,
    roll: 0.24 * flight,
    nodes: {
      LeftWing: [0, 0, -flap],
      RightWing: [0, 0, flap],
      Head: [0, event === "counts" ? 0.4 : 0, 0],
    },
    moving: leave ? elapsed < 0.65 : flight > 0,
    opacity: leave ? Math.max(0, 1 - elapsed / 0.65) : 1,
    anchor: [landing, perch - 75],
  };
}
