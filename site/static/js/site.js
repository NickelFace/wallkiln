const $ = (s, from = document) => from.querySelector(s), $$ = (s, from = document) => [...from.querySelectorAll(s)];
const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;

// ---- the wallpaper behind the first screen ----
const sky = $('#sky');
const setSky = time => {
  sky.contentWindow?.wallpaperPropertyListener?.applyUserProperties({ time: { value: time } });
  $$('[data-time]').forEach(b => b.setAttribute('aria-pressed', b.dataset.time === time));
};
if (calm) $('#hours').hidden = true;
else {
  sky.addEventListener('load', () => { if (sky.contentWindow.wallpaperPropertyListener) { sky.classList.add('on'); $('#hours').hidden = false; } });
  sky.src = '/live/vesper/';
  $$('[data-time]').forEach(b => b.addEventListener('click', () => setSky(b.dataset.time)));
}
// A hidden frame draws nothing, so what is off the screen costs nothing.
const whenSeen = (box, frame) => new IntersectionObserver(([e]) => { frame.style.display = e.isIntersecting ? '' : 'none'; }, { rootMargin: '-1px' }).observe(box);
whenSeen($('.hero'), sky);

// ---- the stage ----
const stage = $('#stage'), frame = $('iframe', stage), still = $('img', stage), run = $('#run'), beat = $('#beat'), note = $('#still-note');
let now = $('#tiles [aria-pressed="true"]');
const play = () => {
  if (!now.dataset.src) return;
  run.hidden = true;
  frame.hidden = false;
  frame.src = now.dataset.src;
};
const setBeat = on => {
  beat.setAttribute('aria-pressed', on);
  if (frame.contentWindow) frame.contentWindow.wallkilnBeat = on;
};
frame.addEventListener('load', () => {
  if (!now.dataset.src || !frame.contentWindow.location.pathname.startsWith('/live/')) return;
  frame.classList.add('on');
  setBeat(beat.getAttribute('aria-pressed') === 'true');
});
beat.addEventListener('click', () => { if (frame.hidden) play(); setBeat(beat.getAttribute('aria-pressed') !== 'true'); });
run.addEventListener('click', play);
const show = tile => {
  now.setAttribute('aria-pressed', false);
  now = tile;
  now.setAttribute('aria-pressed', true);
  const d = now.dataset, title = $('span', now).textContent;
  frame.classList.remove('on');
  frame.hidden = true;
  frame.src = 'about:blank';
  frame.title = `${title}, running`;
  still.src = $('img', now).src;
  $('#w-title').textContent = title;
  $('#w-text').textContent = d.text;
  const get = $('#w-get');
  get.href = d.zip;
  get.textContent = `Download ZIP, ${d.size}`;
  beat.hidden = !d.sound;
  note.hidden = !!d.src;
  run.hidden = !d.src;
  play();
};
const choose = b => {
  show(b);
  const top = stage.getBoundingClientRect().top;
  if (top < 0 || top > innerHeight * .6) stage.scrollIntoView({ behavior: calm ? 'auto' : 'smooth', block: 'start' });
};
$$('#tiles button').forEach(b => b.addEventListener('click', () => choose(b)));
// Buttons elsewhere on the page that put a wallpaper on the stage.
$$('[data-show]').forEach(b => {
  const tile = $(`#tiles [data-src="/live/${b.dataset.show}/"]`);
  b.hidden = !tile;
  b.addEventListener('click', () => choose(tile));
});
run.hidden = false;
whenSeen(stage, frame);

// ---- downloads ----
const linux = /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent), windows = /Windows/.test(navigator.userAgent);
if (linux || windows) {
  const from = $(linux ? '#get-deb' : '#get-exe'), to = $('#get');
  to.href = from.href;
  to.textContent = linux ? 'Download for Kubuntu' : 'Download for Windows';
}
$$('[data-copy]').forEach(b => {
  b.hidden = false;
  b.addEventListener('click', async () => {
    try { await navigator.clipboard.writeText($('code', b.parentElement).textContent); b.textContent = 'Copied'; }
    catch { b.textContent = 'Select and copy'; }
    setTimeout(() => { b.textContent = 'Copy'; }, 1600);
  });
});
