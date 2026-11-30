function ease(t) {
  const u = Math.max(0, Math.min(1, t));
  return u * u * (3 - 2 * u);
}

function frame(event, elapsed, env) {
  const fromLeft = env.cornerX < env.width / 2;
  const landing = env.width * (fromLeft ? 0.40 : 0.60);
  const size = Math.min(208, env.height * 0.67, env.width * 0.72);
  const floor = Math.min(env.height * 0.69, env.height - size / 2);
  const pose = {
    x: landing, y: floor, size, yaw: -0.16, opacity: 1,
    anchor: [landing, floor - size * 0.46],
    nodes: { NeckPivot: [0, 0, 0], PawPivot: [0, 0, 0], TailPivot: [0, 0, 0] },
    moving: false,
  };

  if (event === "enter") {
    const t = Math.min(1, elapsed / 0.65);
    const start = fromLeft ? -size / 2 : env.width + size / 2;
    pose.x += (start - landing) * (1 - t) ** 2;
    const hop = Math.sin(t * Math.PI);
    pose.y -= size * 0.38 * hop;
    pose.roll = (fromLeft ? -0.10 : 0.10) * hop;
  }

  // Raise the paw, brush the cheek twice, then settle back into the sitting pose.
  if (event === "enter" || event === "counts") {
    const time = elapsed - (event === "enter" ? 0.65 : 0);
    const lift = ease(time / 0.32) * (1 - ease((time - 0.99) / 0.35));
    const stroke = Math.sin(4 * Math.PI * ease((time - 0.28) / 0.76));
    pose.nodes.NeckPivot = [0.48 * lift, 0.30 * lift, -0.16 * lift];
    pose.nodes.PawPivot = [-(2.35 + 0.28 * stroke) * lift, 0, 0.12 * lift];
    pose.nodes.TailPivot = [0, 0.16 * lift, 0.08 * stroke * lift];
    pose.moving = time < 1.34;
    return pose;
  }

  const t = Math.min(1, elapsed / 0.58);
  const beat = Math.sin(Math.PI * t);
  const happy = event === "complete";
  pose.nodes.NeckPivot = [0.23 * beat, 0, 0];
  pose.nodes.TailPivot = [0, (happy ? 0.30 : 0.10) * Math.sin(2 * Math.PI * t), 0];
  pose.y += (happy ? -0.12 : 0.08) * size * beat;
  pose.opacity = 1 - ease((t - 0.45) / 0.55);
  pose.moving = t < 1;
  return pose;
}
