// WallKiln gives wallpapers the spectrum of the sound that is playing: 128 numbers, left then right, low notes first.
// A web page cannot hear your speakers, so here a made-up rhythm takes that place while window.wallkilnBeat is true.
(() => {
  const listeners = [];
  let sounding = false;
  window.wallpaperRegisterAudioListener = f => listeners.push(f);
  setInterval(() => {
    if (!window.wallkilnBeat && !sounding) return;
    sounding = !!window.wallkilnBeat;
    const t = performance.now() / 1000, beat = t * 1.9 % 1, bar = Math.floor(t * 1.9) % 4;
    const kick = Math.exp(-beat * 6), snare = bar % 2 ? Math.exp(-beat * 9) : 0;
    const heard = Array.from({ length: 128 }, (_, i) => {
      if (!sounding) return 0;
      const n = i % 64;
      const low = kick * Math.exp(-n / 5);
      const mid = .5 * Math.exp(-((n - 16 - 9 * Math.sin(t * .8 + bar)) ** 2) / 60) * (.6 + .4 * Math.sin(t * 7 + n));
      const high = snare * .45 * Math.exp(-((n - 40) ** 2) / 400) * (.5 + Math.random() * .5);
      return Math.min(1, low + Math.max(0, mid) + high + .04);
    });
    listeners.forEach(f => f(heard));
  }, 33);
})();
