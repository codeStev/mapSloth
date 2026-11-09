// WebGL2 map renderer for the Tauri benchmark. Same design as the native
// GL renderer: all instances uploaded once, one instanced draw per kind,
// only camera uniforms change per frame. Camera script mirrors
// bench-common/src/camera.rs.
const { invoke } = window.__TAURI__.core;

const WORLD = 200;
const PHASES = [
  t => ({ cx: WORLD / 2 + Math.sin(t * 0.8) * 4, cy: WORLD / 2, zoom: 4.5 }),
  t => ({ cx: WORLD / 2 + Math.cos(t * 0.5) * 60, cy: WORLD / 2 + Math.sin(t * 0.5) * 60, zoom: 32 }),
  t => ({ cx: WORLD / 2 + Math.cos(t * 0.4) * 30, cy: WORLD / 2 + t * 3, zoom: 128 }),
  t => ({ cx: WORLD / 2, cy: WORLD / 2, zoom: 4.5 * Math.pow(35, 0.5 - 0.5 * Math.cos(t * 1.1)) }),
];

const HEADER = '#version 300 es\nprecision highp float;\nprecision highp int;\n';
const CAMERA = `
uniform vec2 u_center; uniform float u_zoom; uniform vec2 u_viewport;
vec4 toClip(vec2 world) {
  vec2 screen = u_viewport * 0.5 + (world - u_center) * u_zoom;
  vec2 ndc = screen / u_viewport * 2.0 - 1.0;
  return vec4(ndc.x, -ndc.y, 0.0, 1.0);
}
const vec2 C[6] = vec2[6](vec2(-0.5,-0.5), vec2(0.5,-0.5), vec2(0.5,0.5),
                          vec2(-0.5,-0.5), vec2(0.5,0.5), vec2(-0.5,0.5));
`;

const SPRITE_VS = `${HEADER}${CAMERA}
layout(location=0) in vec2 pos; layout(location=1) in float size; layout(location=2) in float rot;
layout(location=3) in vec2 uv_min; layout(location=4) in vec2 uv_max; layout(location=5) in uint layer;
out vec2 v_uv; flat out uint v_layer;
void main() {
  vec2 c = C[gl_VertexID]; vec2 l = c * size; float cs = cos(rot), sn = sin(rot);
  gl_Position = toClip(pos + vec2(l.x * cs - l.y * sn, l.x * sn + l.y * cs));
  v_uv = mix(uv_min, uv_max, c + 0.5); v_layer = layer;
}`;
const SPRITE_FS = `${HEADER}
uniform highp sampler2DArray u_pages; in vec2 v_uv; flat in uint v_layer; out vec4 o;
void main() { vec4 c = texture(u_pages, vec3(v_uv, float(v_layer))); o = vec4(c.rgb * c.a, c.a); }`;

const LIGHT_VS = `${HEADER}${CAMERA}
layout(location=0) in vec2 pos; layout(location=1) in float radius; layout(location=2) in float intensity;
layout(location=3) in vec4 color;
out vec2 v_local; out vec3 v_color;
void main() {
  vec2 c = C[gl_VertexID] * 2.0;
  gl_Position = toClip(pos + c * radius); v_local = c; v_color = color.rgb * intensity;
}`;
const LIGHT_FS = `${HEADER}
in vec2 v_local; in vec3 v_color; out vec4 o;
void main() { float f = clamp(1.0 - length(v_local), 0.0, 1.0); o = vec4(v_color * f * f, 0.0); }`;

const WALL_VS = `${HEADER}${CAMERA}
layout(location=0) in vec4 seg; uniform float u_width;
void main() {
  vec2 a = seg.xy, b = seg.zw, d = normalize(b - a), n = vec2(-d.y, d.x);
  vec2 c = C[gl_VertexID];
  vec2 p = mix(a - d * u_width * 0.5, b + d * u_width * 0.5, c.x + 0.5) + n * c.y * u_width;
  gl_Position = toClip(p);
}`;
const WALL_FS = `${HEADER}
out vec4 o; void main() { o = vec4(0.17, 0.17, 0.17, 1.0); }`;

function program(gl, vs, fs) {
  const p = gl.createProgram();
  for (const [type, src] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]]) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    gl.attachShader(p, s);
  }
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
  const u = name => gl.getUniformLocation(p, name);
  return { p, center: u('u_center'), zoom: u('u_zoom'), viewport: u('u_viewport'), width: u('u_width') };
}

// attrs: [location, components, byteOffset, isUint]
function instancedVao(gl, bytes, stride, attrs) {
  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, bytes, gl.STATIC_DRAW);
  for (const [loc, n, off, isUint] of attrs) {
    gl.enableVertexAttribArray(loc);
    if (isUint) gl.vertexAttribIPointer(loc, n, gl.UNSIGNED_INT, stride, off);
    else gl.vertexAttribPointer(loc, n, gl.FLOAT, false, stride, off);
    gl.vertexAttribDivisor(loc, 1);
  }
  gl.bindVertexArray(null);
  return vao;
}

async function main() {
  const cfg = await invoke('config');
  const sceneBuf = await invoke('scene');
  const [nSprites, nLights, nSegs] = new Uint32Array(sceneBuf, 0, 4);
  let off = 16;
  const spriteBytes = new Uint8Array(sceneBuf, off, nSprites * 40); off += nSprites * 40;
  const lightBytes = new Uint8Array(sceneBuf, off, nLights * 32); off += nLights * 32;
  const wallBytes = new Uint8Array(sceneBuf, off, nSegs * 16);

  const canvas = document.getElementById('map');
  const hud = document.getElementById('hud');
  const gl = canvas.getContext('webgl2', { antialias: false, alpha: false, premultipliedAlpha: true });

  // Texture array with mips (generated on the GPU).
  const levels = Math.log2(cfg.tile) - 1;
  const tex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D_ARRAY, tex);
  gl.texStorage3D(gl.TEXTURE_2D_ARRAY, levels, gl.RGBA8, cfg.pageWidth, cfg.pageHeight, cfg.pages);
  for (let i = 0; i < cfg.pages; i++) {
    const px = new Uint8Array(await invoke('page', { index: i }));
    gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, i, cfg.pageWidth, cfg.pageHeight, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
  }
  gl.generateMipmap(gl.TEXTURE_2D_ARRAY);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.LINEAR);

  const sprite = program(gl, SPRITE_VS, SPRITE_FS);
  const light = program(gl, LIGHT_VS, LIGHT_FS);
  const wall = program(gl, WALL_VS, WALL_FS);
  const spriteVao = instancedVao(gl, spriteBytes, 40,
    [[0, 2, 0], [1, 1, 8], [2, 1, 12], [3, 2, 16], [4, 2, 24], [5, 1, 32, true]]);
  const lightVao = instancedVao(gl, lightBytes, 32, [[0, 2, 0], [1, 1, 8], [2, 1, 12], [3, 4, 16]]);
  const wallVao = instancedVao(gl, wallBytes, 16, [[0, 4, 0]]);

  const samples = { interval: PHASES.map(() => []), cpu: PHASES.map(() => []) };
  let start = null, last = null, fps = 0, lastVerify = 0;
  let cam = PHASES[0](0);

  function draw(cam) {
    const dpr = window.devicePixelRatio || 1;
    const w = Math.round(canvas.clientWidth * dpr), h = Math.round(canvas.clientHeight * dpr);
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    gl.viewport(0, 0, w, h);
    gl.clearColor(0.118, 0.165, 0.118, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.BLEND);
    const passes = [
      [sprite, spriteVao, nSprites, gl.ONE_MINUS_SRC_ALPHA],
      [wall, wallVao, nSegs, gl.ONE_MINUS_SRC_ALPHA],
      [light, lightVao, nLights, gl.ONE],
    ];
    for (const [prog, vao, count, dst] of passes) {
      gl.useProgram(prog.p);
      gl.uniform2f(prog.center, cam.cx, cam.cy);
      gl.uniform1f(prog.zoom, cam.zoom);
      gl.uniform2f(prog.viewport, canvas.clientWidth, canvas.clientHeight);
      if (prog.width) gl.uniform1f(prog.width, Math.max(0.15, 1 / cam.zoom));
      gl.blendFunc(gl.ONE, dst);
      gl.bindVertexArray(vao);
      gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, count);
    }
    gl.bindVertexArray(null);
  }

  function verify(now) {
    if (!cfg.verify || now - lastVerify < 1000) return;
    lastVerify = now;
    const w = canvas.width, h = canvas.height, px = new Uint8Array(w * h * 4);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, px);
    let differing = 0;
    for (let i = 0; i < px.length; i += 4) {
      if (px[i] !== px[0] || px[i + 1] !== px[1] || px[i + 2] !== px[2]) differing++;
    }
    invoke('verify', { msg: `${(differing * 100 / (w * h)).toFixed(1)}% of ${w}x${h} px differ from background ${px[0]},${px[1]},${px[2]}` });
  }

  function frame(now) {
    if (start === null) start = now;
    const interval = last === null ? null : now - last;
    last = now;
    if (interval) fps = fps * 0.9 + (1000 / interval) * 0.1;

    let record = false, phase = 0;
    if (!cfg.interactive) {
      const t = (now - start) / 1000;
      phase = Math.floor(t / cfg.phaseSecs);
      if (phase >= PHASES.length) {
        invoke('report', { samples });
        return;
      }
      const local = t - phase * cfg.phaseSecs;
      cam = PHASES[phase](local);
      record = local > 1 && interval !== null;
    }
    const t0 = performance.now();
    draw(cam);
    const cpu = performance.now() - t0;
    if (record) {
      samples.interval[phase].push(interval);
      samples.cpu[phase].push(cpu);
    }
    verify(now);
    hud.textContent = `${fps.toFixed(0)} fps | zoom ${cam.zoom.toFixed(1)} px/cell`;
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}

main().catch(e => {
  document.getElementById('hud').textContent = 'error: ' + e;
  invoke('verify', { msg: 'error: ' + e });
});
