// The site's files are served before this runs. What is left is the Discover catalogue and the update
// feed under /v1/, which live in the R2 bucket behind this hostname: pass them on untouched.
export default {
  fetch(request, env) {
    if (!new URL(request.url).pathname.startsWith('/v1/')) return env.ASSETS.fetch(request);
    // Uncompressed, as the bucket serves it: WallKiln compares sizes and checksums.
    const plain = new Request(request);
    plain.headers.set('Accept-Encoding', 'identity');
    return fetch(plain);
  },
};
