// Motion for the home page (home.mjs, home.css). The page reads fine without it; with reduced motion, nothing
// moves. Scroll effects use at most one animation frame per scroll.
const clocks = document.querySelectorAll('[data-local-clock]');
const clockFormat = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' });
let clockTimer;
function refreshClocks() {
  clearTimeout(clockTimer);
  if (document.hidden || !clocks.length) return;
  const now = new Date();
  const time = clockFormat.format(now);
  for (const clock of clocks) clock.textContent = time;
  clockTimer = setTimeout(refreshClocks, 60000 - (now.getTime() % 60000));
}
refreshClocks();
document.addEventListener('visibilitychange', refreshClocks);
const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
const compactMotion = matchMedia('(max-width: 900px), (hover: none), (pointer: coarse)');
const watch = 'IntersectionObserver' in window;
document.documentElement.classList.add('h-js');
const clamp = (v) => Math.min(1, Math.max(0, v));

// The pinned screen shows the chapter in the middle of the window, and is sized to fit its column.
const stage = document.querySelector('[data-stage]');
const chapters = [...document.querySelectorAll('.chapter')];
let activeStep;
function fit() {
  const scale = Math.min(stage.clientWidth / 960, stage.clientHeight / 600);
  stage.style.setProperty('--fit', String(Math.min(1.1, Math.max(0.25, scale))));
}
function show(step) {
  if (step === activeStep) return;
  activeStep = step;
  const value = String(step);
  stage.dataset.step = value;
  chapters.forEach((c) => c.classList.toggle('on', c.dataset.step === value));
}
if (stage) {
  fit();
  addEventListener('resize', fit, { passive: true });
  show(0);
  if (watch) {
    const reading = new IntersectionObserver(
      (entries) => entries.forEach((e) => e.isIntersecting && show(Number(e.target.dataset.step))),
      { rootMargin: '-45% 0px -45% 0px' },
    );
    chapters.forEach((c) => reading.observe(c));
  }
}

// Size the notch once per viewport width, outside the scroll animation.
const pill = document.querySelector('.h-hero .pill');
const pillMiddle = pill?.querySelector('.pill-middle');
let pillViewportWidth;
function fitPill() {
  const viewportWidth = innerWidth;
  if (viewportWidth === pillViewportWidth) return;
  pillViewportWidth = viewportWidth;
  const extra = Math.max(0, Math.min(560, viewportWidth * 0.92) - pill.offsetWidth);
  const middleWidth = Math.max(1, pillMiddle.offsetWidth);
  pill.style.setProperty('--pill-travel', `${extra / 2}px`);
  pill.style.setProperty('--pill-stretch', String(extra / middleWidth));
}
// Scroll-linked parts: the hero recedes, the big Beam line grows in, the sentence lights up word by word.
const scrubbed = [...document.querySelectorAll('[data-scrub]')];
const onScreen = new Set();
let frame = 0;
function progress(el) {
  const r = el.getBoundingClientRect();
  const vh = innerHeight;
  if (el.dataset.scrub === 'hero') return clamp(-r.top / Math.max(1, r.height - vh));
  if (el.dataset.scrub === 'words') {
    // From when the sentence's top reaches 70 % of the window until its end passes 40 %.
    const text = el.firstElementChild.getBoundingClientRect();
    return clamp((vh * 0.7 - text.top) / (vh * 0.3 + text.height));
  }
  return clamp((vh - r.top) / (vh * 0.85));
}
function light(el, p) {
  el.words ??= [...el.querySelectorAll('.w')];
  const lit = Math.round(p * el.words.length);
  if (lit === el.lit) return;
  el.lit = lit;
  el.words.forEach((w, i) => w.classList.toggle('lit', i < lit));
}
function update() {
  frame = 0;
  // Read positions together before changing anything that could invalidate the next read.
  const positions = Array.from(onScreen, (el) => [el, progress(el)]);
  for (const [el, p] of positions) {
    if (el.dataset.scrub === 'words') light(el, p);
    else {
      const value = p.toFixed(3);
      if (el.style.getPropertyValue('--p') !== value) el.style.setProperty('--p', value);
    }
  }
}
const schedule = () => {
  if (!frame && onScreen.size) frame = requestAnimationFrame(update);
};
if (!still && watch) {
  const near = new IntersectionObserver((entries) => {
    for (const e of entries) {
      if (e.isIntersecting) onScreen.add(e.target);
      else onScreen.delete(e.target);
      e.target.classList.toggle('off', !e.isIntersecting);
    }
    schedule();
  });
  function configureScrollMotion() {
    if (compactMotion.matches) {
      near.disconnect();
      onScreen.clear();
      cancelAnimationFrame(frame);
      frame = 0;
      removeEventListener('scroll', schedule);
      removeEventListener('resize', schedule);
      removeEventListener('resize', fitPill);
      return;
    }
    if (pillMiddle) {
      fitPill();
      addEventListener('resize', fitPill, { passive: true });
    }
    scrubbed.forEach((el) => near.observe(el));
    addEventListener('scroll', schedule, { passive: true });
    addEventListener('resize', schedule, { passive: true });
  }
  configureScrollMotion();
  compactMotion.addEventListener('change', configureScrollMotion);
  if (stage)
    new IntersectionObserver(([e]) => stage.classList.toggle('off', !e.isIntersecting)).observe(
      stage,
    );
} else scrubbed.forEach((el) => el.dataset.scrub === 'words' && light(el, 1));

// Sections below the fold rise in as they arrive.
if (!still && watch && !compactMotion.matches) {
  const arriving = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        e.target.classList.remove('pending');
        arriving.unobserve(e.target);
      }
    },
    { rootMargin: '0px 0px -8% 0px' },
  );
  for (const el of document.querySelectorAll('.reveal-up')) {
    if (el.getBoundingClientRect().top < innerHeight) continue;
    el.classList.add('pending');
    arriving.observe(el);
  }
  addEventListener('beforeprint', () =>
    document.querySelectorAll('.pending').forEach((el) => el.classList.remove('pending')),
  );
}
