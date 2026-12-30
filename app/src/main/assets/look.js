// Phones with an old WebView (before 86) lack this and would show an empty library.
if (!Element.prototype.replaceChildren) Element.prototype.replaceChildren = function(...nodes) {
  this.textContent = '';
  this.append(...nodes);
};
// Appearance settings and the light behind the glass. The numbers match the desktop apps.
const lookDefaults = {auto:true, mono:false, accent:155, tint:190, colour:50, light:50, glass:50};
const roomW = 16, roomH = 24, night = [9,14,21];
const lookLimits = {accent:360, tint:360, colour:100, light:100, glass:100};
let look = {...lookDefaults}, coverLight = null, lightRun = 0;
function cleanLook(value) {
  const clean = {...lookDefaults};
  if (!value || typeof value !== 'object') return clean;
  for (const key of ['auto','mono']) if (typeof value[key] === 'boolean') clean[key] = value[key];
  for (const [key, top] of Object.entries(lookLimits))
    if (Number.isFinite(value[key])) clean[key] = Math.max(0, Math.min(top, Math.round(value[key])));
  return clean;
}
function shade(hue, saturation, lightness) {
  const a = saturation * Math.min(lightness, 1 - lightness);
  return [0,8,4].map(n => {
    const k = (n + ((hue % 360 + 360) % 360) / 30) % 12;
    return 255 * (lightness - a * Math.max(-1, Math.min(k - 3, 9 - k, 1)));
  });
}
function soften(field) {
  for (let pass = 0; pass < 6; pass++) {
    const next = new Float32Array(field.length);
    for (let y = 0; y < roomH; y++) for (let x = 0; x < roomW; x++) for (let d = -2; d <= 2; d++) {
      const px = pass % 2 ? x : Math.max(0, Math.min(roomW - 1, x + d)), py = pass % 2 ? Math.max(0, Math.min(roomH - 1, y + d)) : y;
      for (let c = 0; c < 3; c++) next[(y * roomW + x) * 3 + c] += field[(py * roomW + px) * 3 + c] / 5;
    }
    field = next;
  }
  return field;
}
// The colours of the app icon, or the same scene around a chosen hue.
function hueLight(hue) {
  const [ground, left, right] = hue === undefined ? [[30,58,72],[52,130,110],[40,76,160]]
    : [shade(hue,.42,.2), shade(hue-24,.5,.34), shade(hue+30,.6,.38)];
  const field = new Float32Array(roomW * roomH * 3);
  for (let y = 0; y < roomH; y++) for (let x = 0; x < roomW; x++) {
    const a = Math.max(0, 1 - ((x-2)**2 / 60 + (y-3)**2 / 110)), b = Math.max(0, 1 - ((x-14)**2 / 70 + (y-20)**2 / 130));
    for (let c = 0; c < 3; c++) field[(y * roomW + x) * 3 + c] = ground[c] + a * left[c] + b * right[c];
  }
  return soften(field);
}
function paintRoom() {
  const field = look.auto ? coverLight || hueLight() : hueLight(look.tint);
  const vivid = .029 * look.colour, brightness = .5 + .01 * look.light;
  const small = document.createElement('canvas'); small.width = roomW; small.height = roomH;
  const ink = small.getContext('2d'), image = ink.createImageData(roomW, roomH);
  for (let i = 0; i < roomW * roomH; i++) {
    const rgb = field.subarray(i * 3, i * 3 + 3), grey = (rgb[0] + rgb[1] + rgb[2]) / 3;
    const colour = [0,1,2].map(c => look.mono ? .72 * grey : Math.max(0, grey + vivid * (rgb[c] - grey)));
    // Bright covers are pulled down so white text keeps its contrast.
    const gain = brightness * Math.min(.62, 74 / Math.max(1, ...colour));
    for (let c = 0; c < 3; c++) image.data[i * 4 + c] = (look.mono ? 8 : night[c]) + colour[c] * gain + .5;
    image.data[i * 4 + 3] = 255;
  }
  ink.putImageData(image, 0, 0);
  const room = byId('room').getContext('2d');
  room.imageSmoothingEnabled = true; room.imageSmoothingQuality = 'high';
  room.drawImage(small, .5, .5, roomW - 1, roomH - 1, 0, 0, 64, 96);
}
// Pictures from the catalog taint a canvas, so the app reads those. Embedded covers can be read here.
async function lightFrom(src) {
  if (src.startsWith('data:')) {
    const picture = new Image(); picture.src = src; await picture.decode();
    const canvas = document.createElement('canvas'); canvas.width = roomW; canvas.height = roomH;
    const ctx = canvas.getContext('2d'); ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(picture, 0, 0, roomW, roomH);
    const data = ctx.getImageData(0, 0, roomW, roomH).data;
    return Float32Array.from({length:roomW * roomH * 3}, (_, i) => data[Math.floor(i / 3) * 4 + i % 3]);
  }
  const {rgb} = await (await fetch('/light?w=' + roomW + '&h=' + roomH + '&src=' + encodeURIComponent(src))).json();
  if (!Array.isArray(rgb) || rgb.length !== roomW * roomH * 3) throw Error('light');
  return Float32Array.from(rgb);
}
async function lightRoom(src) {
  const run = ++lightRun;
  let field = null;
  if (/^(data:image|https:)/.test(src || '')) try { field = soften(await lightFrom(src)); } catch {}
  if (run !== lightRun) return;
  coverLight = field;
  if (look.auto) paintRoom();
}
function fillSlider(input) {
  input.style.setProperty('--fill', 100 * (input.value - input.min) / (input.max - input.min) + '%');
}
function applyLook() {
  const style = document.documentElement.style;
  style.setProperty('--hue', look.accent);
  style.setProperty('--frost', look.glass / 100);
  document.documentElement.classList.toggle('mono', look.mono);
  byId('lookAuto').setAttribute('aria-checked', String(look.auto));
  byId('lookMono').setAttribute('aria-checked', String(look.mono));
  for (const input of document.querySelectorAll('[data-look]')) {
    const key = input.dataset.look;
    input.value = look[key]; fillSlider(input);
    if (['accent','tint','colour'].includes(key)) { input.disabled = look.mono; input.parentElement.classList.add('unusedInMono'); }
    input.previousElementSibling.textContent = look[key] + (lookLimits[key] > 100 ? '°' : '%');
  }
  paintRoom();
  if (typeof drawEq === 'function' && !byId('playerPage').hidden) drawEq();
}
let lookTimer;
// Colour of the equaliser curve, with room for an alpha.
function mintInk(alpha) { return 'hsl(' + look.accent + (look.mono ? ' 0% 95% / ' : ' 100% 87% / ') + alpha + ')'; }
function changeLook(change) {
  look = cleanLook({...look, ...change}); applyLook();
  // Dragging fires many times a second. One write after it is enough.
  clearTimeout(lookTimer); lookTimer = setTimeout(() => keep('look', look), 300);
}
