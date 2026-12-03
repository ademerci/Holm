// Christmas: a Santa hat on the Holm logo and falling snow, from 1 December to 4 January (visitor's local date).
export const isChristmas = (d = new Date()) =>
  d.getMonth() === 11 || (d.getMonth() === 0 && d.getDate() <= 4);

if (typeof document !== 'undefined' && isChristmas()) {
  document.documentElement.classList.add('christmas');
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) snow();
}

function snow() {
  const canvas = document.createElement('canvas');
  canvas.className = 'snow';
  canvas.setAttribute('aria-hidden', 'true');
  document.body.append(canvas);
  const ctx = canvas.getContext('2d');
  let flakes = [];
  let color = '#fff';
  const resize = () => {
    const dpr = Math.min(devicePixelRatio || 1, 2);
    canvas.width = innerWidth * dpr;
    canvas.height = innerHeight * dpr;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const count = Math.min(140, Math.round(innerWidth / 11));
    flakes = Array.from({ length: count }, () => ({
      x: Math.random() * innerWidth,
      y: Math.random() * innerHeight,
      r: 1 + Math.random() * 2.4,
      v: 0.35 + Math.random() * 0.9,
      p: Math.random() * Math.PI * 2,
    }));
  };
  // Snow must stay visible on the light theme too.
  const pickColor = () => {
    const [r = 0] = getComputedStyle(document.body).backgroundColor.match(/\d+/g) || [];
    color = r > 128 ? 'rgba(150, 165, 185, 0.8)' : 'rgba(255, 255, 255, 0.85)';
  };
  resize();
  pickColor();
  addEventListener('resize', resize);
  setInterval(pickColor, 1000);
  const frame = (t) => {
    ctx.clearRect(0, 0, innerWidth, innerHeight);
    ctx.fillStyle = color;
    ctx.beginPath();
    for (const f of flakes) {
      f.y += f.v;
      f.x += Math.sin(t / 1600 + f.p) * 0.35;
      if (f.y > innerHeight + 4) {
        f.y = -4;
        f.x = Math.random() * innerWidth;
      }
      ctx.moveTo(f.x + f.r, f.y);
      ctx.arc(f.x, f.y, f.r, 0, Math.PI * 2);
    }
    ctx.fill();
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}
