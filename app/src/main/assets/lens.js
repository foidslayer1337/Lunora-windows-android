// Displace only the backdrop at the curved rim. The neutral center keeps labels and artwork sharp.
(() => {
  if (!window.ResizeObserver || !CSS.supports('backdrop-filter', 'url("#dock-lens")')) return;
  const dock = document.querySelector('footer');
  const ns = 'http://www.w3.org/2000/svg';
  function element(tag, attributes) {
    const node = document.createElementNS(ns, tag);
    for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
    return node;
  }
  const svg = element('svg', {width: 0, height: 0, 'aria-hidden': true});
  svg.style.position = 'absolute';
  const filter = element('filter', {id: 'dock-lens', x: '0%', y: '0%', width: '100%', height: '100%', 'color-interpolation-filters': 'sRGB'});
  const map = element('feImage', {result: 'lens', preserveAspectRatio: 'none'});
  filter.append(map, element('feDisplacementMap', {in: 'SourceGraphic', in2: 'lens', scale: 34, xChannelSelector: 'R', yChannelSelector: 'G'}));
  svg.append(filter);
  document.body.append(svg);
  let previous = '';
  function resize() {
    const w = dock.offsetWidth, h = dock.offsetHeight;
    if (!w || !h || previous === w + '/' + h) return;
    previous = w + '/' + h;
    const canvas = document.createElement('canvas');
    canvas.width = w; canvas.height = h;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const image = ctx.createImageData(w, h);
    const radius = Math.min(parseFloat(getComputedStyle(dock).borderRadius), h / 2);
    // Wider than before and strongest close to the edge, like the side of a thick lens.
    const rim = 17;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const dx = x - Math.max(radius, Math.min(w - radius, x));
        const dy = y - Math.max(radius, Math.min(h - radius, y));
        const length = Math.hypot(dx, dy);
        const depth = radius - length;
        const bend = depth >= 0 && depth < rim ? Math.sin(Math.PI * Math.sqrt(depth / rim)) : 0;
        const i = 4 * (y * w + x);
        image.data[i] = 128 - 127 * bend * dx / (length || 1);
        image.data[i + 1] = 128 - 127 * bend * dy / (length || 1);
        image.data[i + 3] = 255;
      }
    }
    ctx.putImageData(image, 0, 0);
    map.setAttribute('href', canvas.toDataURL());
    dock.classList.add('refracting');
  }
  new ResizeObserver(resize).observe(dock);
  resize();
})();