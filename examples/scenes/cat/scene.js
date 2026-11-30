// elapsed is in seconds; positions and sizes are logical pixels in the work area.
function frame(event, elapsed, env) {
  const t = Math.min(1, elapsed / 0.8);
  const left = env.cornerX < env.width / 2;
  const landing = env.width * (left ? 0.36 : 0.64);
  const floor = env.height * 0.66;
  const x = landing + (1 - t) ** 2 * ((left ? -80 : env.width + 80) - landing);
  const hop = Math.sin(Math.PI * t);
  const finished = event === "complete";
  const leaving = ["complete", "snooze", "dismiss", "view"].includes(event);
  const reaction = Math.min(1, elapsed / 0.55);
  return {
    x: leaving || event === "counts" ? landing : x,
    y:
      floor -
      (event === "enter" ? 105 * hop : 0) +
      (leaving ? reaction * 32 : 0),
    size: 150,
    yaw: left ? 0.22 : -0.22,
    nodes: {
      Head: [
        finished ? 0.28 * Math.sin(reaction * Math.PI * 2) : 0,
        0,
        event === "counts" ? 0.15 : 0,
      ],
      Tail: [0, 0, event === "snooze" ? -0.6 : 0.18 * hop],
    },
    opacity: leaving ? 1 - reaction : 1,
    moving: leaving ? reaction < 1 : event === "enter" && t < 1,
    anchor: [landing, floor - 83],
  };
}
