// Mineradio 风格粒子氛围 Canvas + 歌词滚动 + 3D 歌单架交互
export function initParticles(canvas) {
  const ctx = canvas.getContext('2d');
  if (!ctx) return { start() {}, stop() {} };

  let raf = 0;
  let running = false;
  const particles = Array.from({ length: 46 }, (_, i) => ({
    x: Math.random(),
    y: Math.random(),
    r: 1 + Math.random() * 2.2,
    vx: (Math.random() - 0.5) * 0.00028,
    vy: -0.00018 - Math.random() * 0.00035,
    a: 0.14 + Math.random() * 0.36,
    tint: i % 3 === 0 ? '230,211,148' : '156,194,192',
  }));

  const resize = () => {
    canvas.width = window.innerWidth * Math.min(window.devicePixelRatio || 1, 2);
    canvas.height = window.innerHeight * Math.min(window.devicePixelRatio || 1, 2);
  };
  window.addEventListener('resize', resize);
  resize();

  const tick = () => {
    if (!running) return;
    const { width: w, height: h } = canvas;
    ctx.clearRect(0, 0, w, h);
    for (const p of particles) {
      p.x += p.vx;
      p.y += p.vy;
      if (p.y < -0.04) { p.y = 1.04; p.x = Math.random(); }
      if (p.x < -0.04) p.x = 1.04;
      if (p.x > 1.04) p.x = -0.04;
      ctx.beginPath();
      ctx.arc(p.x * w, p.y * h, p.r * (w > 1200 ? 1.4 : 1), 0, Math.PI * 2);
      ctx.fillStyle = `rgba(${p.tint},${p.a})`;
      ctx.fill();
    }
    raf = requestAnimationFrame(tick);
  };

  return {
    start() {
      if (running) return;
      running = true;
      resize();
      tick();
    },
    stop() {
      running = false;
      cancelAnimationFrame(raf);
    },
  };
}
