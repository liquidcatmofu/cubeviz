import init, {
  RubikvizAnimator,
  RubikvizSimulator,
  renderGifAnimation,
  renderWebpAnimation,
} from "./pkg/rubikviz_wasm.js";

const FACE_COLORS = {
  U: "#FFFFFF",
  D: "#FFD500",
  R: "#B71234",
  L: "#FF5800",
  F: "#009B48",
  B: "#0046AD",
};

function moveSwatchStyle(token) {
  const faces = [];
  for (const ch of token) {
    if (FACE_COLORS[ch] && !faces.includes(ch)) faces.push(ch);
  }
  if (faces.length === 1) {
    return `background:${FACE_COLORS[faces[0]]}`;
  }
  if (faces.length >= 2) {
    return `background:linear-gradient(135deg, ${FACE_COLORS[faces[0]]} 50%, ${FACE_COLORS[faces[1]]} 50%)`;
  }
  return null;
}

const BASIC_MOVES = [
  "U", "U'", "U2", "D", "D'", "D2",
  "R", "R'", "R2", "L", "L'", "L2",
  "F", "F'", "F2", "B", "B'", "B2",
];

const EXTRA_MOVES = [
  "U1D3", "U3D1", "R2L1", "F1B3", "U2D2", "R1L3",
  "M", "M'", "E", "E'", "S", "S'",
  "x", "x'", "y", "y'", "z", "z'",
];

const SCRAMBLE_FACES = ["U", "D", "R", "L", "F", "B"];
const SCRAMBLE_SUFFIX = ["", "'", "2"];

function generateScramble(length = 20) {
  const moves = [];
  let prevFace = -1;
  for (let i = 0; i < length; i++) {
    let f;
    do {
      f = Math.floor(Math.random() * SCRAMBLE_FACES.length);
    } while (f === prevFace);
    prevFace = f;
    const s = SCRAMBLE_SUFFIX[Math.floor(Math.random() * SCRAMBLE_SUFFIX.length)];
    moves.push(SCRAMBLE_FACES[f] + s);
  }
  return moves.join(" ");
}

function downloadBlob(blob, filename) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.style.display = "none";
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 5000);
}

async function main() {
  try {
    await init();
  } catch (e) {
    const errEl = document.getElementById("error-msg");
    if (errEl) {
      errEl.hidden = false;
      errEl.textContent = `Failed to initialize WASM module: ${e}`;
    }
    return;
  }

  const canvas = document.getElementById("cube-canvas");
  const ctx = canvas.getContext("2d");
  const statusBadge = document.getElementById("status-badge");
  const fpsBadge = document.getElementById("fps-badge");
  const setupInput = document.getElementById("setup-input");
  const movesInput = document.getElementById("moves-input");
  const errorMsg = document.getElementById("error-msg");
  const speedSlider = document.getElementById("speed-slider");
  const speedValue = document.getElementById("speed-value");
  const togglePerspective = document.getElementById("toggle-perspective");
  const toggleNet2d = document.getElementById("toggle-net2d");
  const jsonEditor = document.getElementById("json-editor");
  const jsonGutter = document.getElementById("json-gutter");
  const jsonError = document.getElementById("json-error");
  const btnCopyJson = document.getElementById("btn-copy-json");
  const btnPlayPause = document.getElementById("btn-play-pause");
  const btnRec = document.getElementById("btn-rec");
  const playerScrubber = document.getElementById("player-scrubber");
  const playerTime = document.getElementById("player-time");
  const playerLoop = document.getElementById("player-loop");
  const playerReverse = document.getElementById("player-reverse");
  const animFps = document.getElementById("anim-fps");
  const animSize = document.getElementById("anim-size");
  const animStatus = document.getElementById("anim-status");
  const styleMask = document.getElementById("style-mask");
  const styleBgColor = document.getElementById("style-bg-color");
  const styleBgTransparent = document.getElementById("style-bg-transparent");
  const styleStroke = document.getElementById("style-stroke");
  const strokeValue = document.getElementById("stroke-value");
  const styleRadius = document.getElementById("style-radius");
  const radiusValue = document.getElementById("radius-value");

  const PRESETS = {
    solved: {
      state: {},
      view: { mode: "3d", projection: "perspective", camera: { azimuth_deg: 35, elevation_deg: 25, distance: 7.5 } },
      style: { width: 512, height: 512, background: "#0B1120", stroke_width: 2.0, corner_radius: 0.06 },
    },
    partial: {
      state: { moves: "R U R' U'" },
      layer_turn: { axis: "y", angles_deg: { neg: -35, mid: 0, pos: -35 } },
      view: { mode: "3d", projection: "perspective", camera: { azimuth_deg: 35, elevation_deg: 25, distance: 7.5 } },
      style: { width: 512, height: 512, background: "#0B1120", stroke_width: 2.0, corner_radius: 0.06 },
    },
    oll: {
      state: { moves: "R U R' U R U2 R'", mask: "oll" },
      view: { mode: "3d", projection: "orthographic", camera: { azimuth_deg: 35, elevation_deg: 30, distance: 7.5 } },
      style: { width: 512, height: 512, background: "#FFFFFF", stroke_width: 2.0, corner_radius: 0.08 },
      annotations: [
        { type: "face_arrow", face: "U", direction: "cw" },
        { type: "face_arrow", face: "R", direction: "180" },
      ],
    },
    net2d: {
      state: { moves: "U1D3 R2L1 F1B3" },
      view: { mode: "net2d" },
      style: { width: 512, height: 512, background: "transparent", stroke_width: 2.0, corner_radius: 0.06 },
    },
  };

  const sim = new RubikvizSimulator(canvas.width, canvas.height);
  sim.setBackground("#0B1120");
  sim.setMoveDurationMs(Number(speedSlider.value));

  let azimuth = 35;
  let elevation = 25;
  let distance = 7.5;
  sim.setCamera(azimuth, elevation, distance);

  let dirty = true;
  let editingJson = false;
  let lastLineCount = 0;
  let lastTime = performance.now();

  // Video-player & recorder state for Sequence playback & timeline scrubbing.
  let playerAnim = null;
  let playerPlaying = false;
  let playerTimeMs = 0;
  let playerBaseSpec = null;
  let recording = false;
  let recordedStartSpec = null;

  function setRecording(next) {
    recording = next;
    btnRec.textContent = recording ? "■ Stop Rec" : "● Rec";
    btnRec.className = recording ? "recording" : "secondary";
    updateStatus();
  }

  function updateGutter() {
    const lines = jsonEditor.value.split("\n").length;
    if (lines !== lastLineCount) {
      lastLineCount = lines;
      const nums = [];
      for (let i = 1; i <= lines; i++) nums.push(i);
      jsonGutter.textContent = nums.join("\n");
    }
    jsonGutter.scrollTop = jsonEditor.scrollTop;
  }

  function updatePlayerUi() {
    const dur = playerAnim ? playerAnim.durationMs() : 0;
    const clamped = Math.max(0, Math.min(playerTimeMs, dur));
    playerScrubber.max = String(Math.max(1, Math.round(dur)));
    playerScrubber.value = String(Math.round(clamped));
    playerTime.textContent = `${(clamped / 1000).toFixed(2)}s / ${(dur / 1000).toFixed(2)}s`;
    btnPlayPause.textContent = playerPlaying ? "⏸ Pause" : "▶ Play";
    btnPlayPause.className = playerPlaying ? "play-btn paused" : "play-btn";
  }

  function disposePlayer() {
    if (playerAnim) {
      playerAnim.free();
      playerAnim = null;
    }
    playerPlaying = false;
    playerTimeMs = 0;
    playerBaseSpec = null;
    updatePlayerUi();
  }

  function buildStartSpecObj(sizeOverride = null) {
    const specObj = JSON.parse(recordedStartSpec || sim.exportSceneJson());
    delete specObj.layer_turn;
    if (!recordedStartSpec) {
      const setup = setupInput.value.trim();
      const stateObj = {};
      if (setup) {
        stateObj.moves = setup;
      }
      const mask = sim.mask();
      if (mask) {
        stateObj.mask = mask;
      }
      specObj.state = stateObj;
    } else {
      const mask = sim.mask();
      if (mask) {
        specObj.state = { ...(specObj.state || {}), mask };
      } else if (specObj.state) {
        delete specObj.state.mask;
      }
    }
    // Always reflect current camera/view/style settings.
    const live = JSON.parse(sim.exportSceneJson());
    specObj.view = live.view;
    specObj.style = live.style;
    if (sizeOverride) {
      specObj.style = { ...(specObj.style || {}), width: sizeOverride, height: sizeOverride };
    }
    const moves = movesInput.value.trim();
    const moveMs = Number(speedSlider.value) || 260;
    const rev = playerReverse.checked;
    specObj.animation = {
      moves,
      reverse: rev,
      fps: 60,
      move_ms: moveMs,
      pause_ms: 40,
      start_hold_ms: 0,
      end_hold_ms: 0,
    };
    return specObj;
  }

  function ensurePlayer(resetStart = false) {
    const moves = movesInput.value.trim();
    const rev = playerReverse.checked;
    const specObj = buildStartSpecObj();
    const nextSpec = JSON.stringify(specObj);
    const nextAnim = new RubikvizAnimator(nextSpec, moves, rev);
    if (playerAnim) {
      playerAnim.free();
    }
    playerBaseSpec = nextSpec;
    playerAnim = nextAnim;
    if (resetStart) {
      playerTimeMs = 0;
    }
    updatePlayerUi();
  }

  function seekPlayer(ms) {
    try {
      showError(null);
      if (!playerAnim) ensurePlayer(true);
      const dur = playerAnim.durationMs();
      playerTimeMs = Math.max(0, Math.min(ms, dur));
      sim.applyAnimatorFrame(playerAnim, playerTimeMs);
      updatePlayerUi();
      dirty = true;
    } catch (e) {
      showError(e);
    }
  }

  function showError(err) {
    if (!err) {
      errorMsg.hidden = true;
      errorMsg.textContent = "";
      return;
    }
    errorMsg.hidden = false;
    errorMsg.textContent = String(err);
  }

  function showJsonError(err) {
    if (!err) {
      jsonError.hidden = true;
      jsonError.textContent = "";
      return;
    }
    jsonError.hidden = false;
    jsonError.textContent = String(err);
  }

  function updateStatus() {
    const solved = sim.isSolved();
    if (recording) {
      statusBadge.textContent = "● REC";
      statusBadge.className = "badge scrambled";
    } else if (playerPlaying) {
      statusBadge.textContent = "PLAYING";
      statusBadge.className = "badge scrambled";
    } else if (playerAnim && playerTimeMs > 0 && playerTimeMs < playerAnim.durationMs()) {
      statusBadge.textContent = "PAUSED";
      statusBadge.className = "badge scrambled";
    } else if (solved) {
      statusBadge.textContent = "SOLVED";
      statusBadge.className = "badge solved";
    } else if (sim.queuedMoves() > 0) {
      statusBadge.textContent = `MOVES: ${sim.queuedMoves()} queued`;
      statusBadge.className = "badge scrambled";
    } else {
      statusBadge.textContent = "SCRAMBLED";
      statusBadge.className = "badge scrambled";
    }
    if (!editingJson) {
      jsonEditor.value = sim.exportSceneJson();
      updateGutter();
      showJsonError(null);
    }
  }

  function syncUiFromSim() {
    azimuth = sim.azimuthDeg();
    elevation = sim.elevationDeg();
    distance = sim.distance();
    togglePerspective.checked = sim.isPerspective();
    toggleNet2d.checked = sim.isNet2d();
    styleMask.value = sim.mask();
    const bg = sim.background().trim();
    const isTrans = bg === "" || bg.toLowerCase() === "transparent";
    styleBgTransparent.checked = isTrans;
    if (/^#[0-9a-fA-F]{6}$/.test(bg)) {
      styleBgColor.value = bg.toLowerCase();
    }
    const sw = sim.strokeWidth();
    styleStroke.value = String(sw);
    strokeValue.textContent = sw.toFixed(1);
    const sr = sim.cornerRadius();
    styleRadius.value = String(sr);
    radiusValue.textContent = sr.toFixed(2);
    if (canvas.width !== sim.width() || canvas.height !== sim.height()) {
      canvas.width = sim.width();
      canvas.height = sim.height();
    }
  }

  function renderNow() {
    try {
      const t0 = performance.now();
      const rgba = sim.renderRgba();
      const dt = performance.now() - t0;
      const imageData = new ImageData(
        new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.byteLength),
        sim.width(),
        sim.height()
      );
      ctx.putImageData(imageData, 0, 0);
      fpsBadge.textContent = `${dt.toFixed(1)} ms`;
      updateStatus();
    } catch (e) {
      // Never let a transient render error (e.g. partial color while typing JSON)
      // break the requestAnimationFrame loop.
      showJsonError(e);
    }
  }

  function frame(now) {
    requestAnimationFrame(frame);
    const dt = Math.min(now - lastTime, 100);
    lastTime = now;
    if (playerPlaying && playerAnim) {
      const dur = playerAnim.durationMs();
      playerTimeMs += dt;
      if (playerTimeMs >= dur) {
        if (playerLoop.checked && dur > 0) {
          playerTimeMs = playerTimeMs % dur;
        } else {
          playerTimeMs = dur;
          playerPlaying = false;
        }
      }
      sim.applyAnimatorFrame(playerAnim, playerTimeMs);
      updatePlayerUi();
      dirty = true;
    } else if (sim.tick(dt)) {
      dirty = true;
    }
    if (dirty) {
      dirty = false;
      renderNow();
    }
  }

  function enqueue(moves, reverse = false) {
    try {
      showError(null);
      disposePlayer();
      if (recording && !reverse) {
        const token = moves.trim();
        if (token) {
          movesInput.value = movesInput.value.trim()
            ? `${movesInput.value.trim()} ${token}`
            : token;
        }
      }
      if (reverse) {
        sim.enqueueMovesReversed(moves);
      } else {
        sim.enqueueMoves(moves);
      }
      dirty = true;
    } catch (e) {
      showError(e);
    }
  }

  // Build move buttons with center-sticker color swatches.
  function populateGrid(id, moves) {
    const grid = document.getElementById(id);
    for (const m of moves) {
      const btn = document.createElement("button");
      btn.className = "secondary move-btn";
      const swatch = moveSwatchStyle(m);
      if (swatch) {
        const dot = document.createElement("span");
        dot.className = "move-swatch";
        dot.style.cssText = swatch;
        btn.appendChild(dot);
      }
      btn.appendChild(document.createTextNode(m));
      btn.addEventListener("click", () => enqueue(m));
      grid.appendChild(btn);
    }
  }
  populateGrid("grid-basic", BASIC_MOVES);
  populateGrid("grid-extra", EXTRA_MOVES);

  // Orbit camera via pointer drag.
  let dragging = false;
  let prevX = 0;
  let prevY = 0;

  canvas.addEventListener("pointerdown", (e) => {
    dragging = true;
    prevX = e.clientX;
    prevY = e.clientY;
    canvas.setPointerCapture(e.pointerId);
  });

  canvas.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    const dx = e.clientX - prevX;
    const dy = e.clientY - prevY;
    prevX = e.clientX;
    prevY = e.clientY;
    azimuth = (azimuth - dx * 0.6) % 360;
    elevation = Math.max(-85, Math.min(85, elevation + dy * 0.6));
    sim.setCamera(azimuth, elevation, distance);
    dirty = true;
  });

  canvas.addEventListener("pointerup", () => { dragging = false; });
  canvas.addEventListener("pointercancel", () => { dragging = false; });

  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    distance = Math.max(3.2, Math.min(18, distance + e.deltaY * 0.005));
    sim.setCamera(azimuth, elevation, distance);
    dirty = true;
  }, { passive: false });

  canvas.addEventListener("dblclick", () => {
    azimuth = 35;
    elevation = 25;
    distance = 7.5;
    sim.setCamera(azimuth, elevation, distance);
    dirty = true;
  });

  // Keyboard shortcuts when not focused on text input or JSON editor.
  window.addEventListener("keydown", (e) => {
    const tag = document.activeElement?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const key = e.key;
    if (key === " ") {
      e.preventDefault();
      document.getElementById("btn-scramble").click();
      return;
    }
    const lower = key.toLowerCase();
    if (lower === "p") {
      btnPlayPause.click();
      return;
    }
    if ("urfdlbmes".includes(lower)) {
      const base = lower.toUpperCase();
      enqueue(e.shiftKey ? `${base}'` : base);
    } else if ("xyz".includes(lower)) {
      enqueue(e.shiftKey ? `${lower}'` : lower);
    }
  });

  // Video-player transport controls.
  btnRec.addEventListener("click", () => {
    if (recording) {
      setRecording(false);
    } else {
      disposePlayer();
      showError(null);
      // Commit any in-flight turns so the recorded start state matches the final cube.
      try {
        sim.applyMovesInstant("");
      } catch (_) {}
      recordedStartSpec = sim.exportSceneJson();
      movesInput.value = "";
      setRecording(true);
      dirty = true;
    }
  });
  btnPlayPause.addEventListener("click", () => {
    try {
      showError(null);
      if (recording) setRecording(false);
      if (playerPlaying) {
        playerPlaying = false;
        updatePlayerUi();
        updateStatus();
        return;
      }
      if (!playerAnim) {
        ensurePlayer(true);
      } else if (playerTimeMs >= playerAnim.durationMs()) {
        playerTimeMs = 0;
      }
      playerPlaying = true;
      updatePlayerUi();
    } catch (e) {
      showError(e);
    }
  });
  document.getElementById("btn-seek-start").addEventListener("click", () => {
    playerPlaying = false;
    seekPlayer(0);
  });
  document.getElementById("btn-seek-end").addEventListener("click", () => {
    playerPlaying = false;
    try {
      if (!playerAnim) ensurePlayer(true);
      seekPlayer(playerAnim.durationMs());
    } catch (e) {
      showError(e);
    }
  });
  document.getElementById("btn-step-back").addEventListener("click", () => {
    playerPlaying = false;
    seekPlayer(playerTimeMs - 50);
  });
  document.getElementById("btn-step-fwd").addEventListener("click", () => {
    playerPlaying = false;
    seekPlayer(playerTimeMs + 50);
  });
  playerScrubber.addEventListener("input", () => {
    playerPlaying = false;
    seekPlayer(Number(playerScrubber.value));
  });
  function rebuildPlayerIfActive() {
    if (playerAnim) {
      try {
        ensurePlayer(false);
        seekPlayer(playerTimeMs);
      } catch (e) {
        showError(e);
      }
    }
  }
  setupInput.addEventListener("input", () => {
    recordedStartSpec = null;
    rebuildPlayerIfActive();
  });
  movesInput.addEventListener("input", rebuildPlayerIfActive);
  playerReverse.addEventListener("change", rebuildPlayerIfActive);

  document.getElementById("btn-scramble").addEventListener("click", () => {
    if (recording) setRecording(false);
    recordedStartSpec = null;
    disposePlayer();
    const s = generateScramble(20);
    setupInput.value = s;
    try {
      showError(null);
      sim.reset();
      sim.applyMovesInstant(s);
      syncUiFromSim();
      dirty = true;
    } catch (e) {
      showError(e);
    }
  });
  document.getElementById("btn-reset").addEventListener("click", () => {
    if (recording) setRecording(false);
    recordedStartSpec = null;
    disposePlayer();
    showError(null);
    setupInput.value = "";
    sim.reset();
    syncUiFromSim();
    dirty = true;
  });
  document.getElementById("btn-reset-view").addEventListener("click", () => {
    azimuth = 35;
    elevation = 25;
    distance = 7.5;
    sim.setCamera(azimuth, elevation, distance);
    dirty = true;
  });

  // Appearance & style controls (synced with JSON).
  styleMask.addEventListener("change", () => {
    try {
      sim.setMask(styleMask.value);
      rebuildPlayerIfActive();
      dirty = true;
    } catch (e) {
      showError(e);
    }
  });
  styleBgColor.addEventListener("input", () => {
    styleBgTransparent.checked = false;
    sim.setBackground(styleBgColor.value.toUpperCase());
    dirty = true;
  });
  styleBgTransparent.addEventListener("change", () => {
    sim.setBackground(styleBgTransparent.checked ? "transparent" : styleBgColor.value.toUpperCase());
    dirty = true;
  });
  styleStroke.addEventListener("input", () => {
    const v = Number(styleStroke.value);
    strokeValue.textContent = v.toFixed(1);
    sim.setStrokeWidth(v);
    dirty = true;
  });
  styleRadius.addEventListener("input", () => {
    const v = Number(styleRadius.value);
    radiusValue.textContent = v.toFixed(2);
    sim.setCornerRadius(v);
    dirty = true;
  });

  // Presets.
  for (const btn of document.querySelectorAll(".preset-btn")) {
    btn.addEventListener("click", () => {
      const preset = PRESETS[btn.dataset.preset];
      if (!preset) return;
      try {
        if (recording) setRecording(false);
        recordedStartSpec = null;
        disposePlayer();
        showError(null);
        showJsonError(null);
        sim.loadSceneJson(JSON.stringify(preset, null, 2));
        syncUiFromSim();
        dirty = true;
      } catch (e) {
        showJsonError(e);
      }
    });
  }

  togglePerspective.addEventListener("change", (e) => {
    sim.setPerspective(e.target.checked);
    dirty = true;
  });
  toggleNet2d.addEventListener("change", (e) => {
    sim.setNet2d(e.target.checked);
    dirty = true;
  });
  speedSlider.addEventListener("input", () => {
    const ms = Number(speedSlider.value);
    speedValue.textContent = `${ms} ms`;
    sim.setMoveDurationMs(ms);
    rebuildPlayerIfActive();
  });

  // Live bidirectional JSON editing + synced line numbers.
  jsonEditor.addEventListener("scroll", () => {
    jsonGutter.scrollTop = jsonEditor.scrollTop;
  });
  jsonEditor.addEventListener("focus", () => {
    editingJson = true;
    if (playerPlaying) {
      playerPlaying = false;
      updatePlayerUi();
    }
  });
  jsonEditor.addEventListener("blur", () => {
    editingJson = false;
    if (jsonError.hidden) {
      jsonEditor.value = sim.exportSceneJson();
      updateGutter();
    }
  });
  jsonEditor.addEventListener("input", () => {
    updateGutter();
    try {
      if (recording) setRecording(false);
      recordedStartSpec = null;
      disposePlayer();
      sim.loadSceneJson(jsonEditor.value);
      syncUiFromSim();
      showJsonError(null);
      dirty = true;
    } catch (e) {
      showJsonError(e);
    }
  });

  btnCopyJson.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(jsonEditor.value);
      btnCopyJson.textContent = "Copied!";
      setTimeout(() => { btnCopyJson.textContent = "Copy"; }, 1200);
    } catch (e) {
      showJsonError(e);
    }
  });
  document.getElementById("btn-download-json").addEventListener("click", () => {
    downloadBlob(new Blob([jsonEditor.value], { type: "application/json" }), "scene.json");
  });

  document.getElementById("btn-export-svg").addEventListener("click", () => {
    try {
      const svg = sim.renderSvg();
      downloadBlob(new Blob([svg], { type: "image/svg+xml" }), "rubikviz.svg");
    } catch (e) {
      showError(e);
    }
  });
  document.getElementById("btn-export-png").addEventListener("click", () => {
    try {
      const png = sim.renderPng();
      downloadBlob(new Blob([png], { type: "image/png" }), "rubikviz.png");
    } catch (e) {
      showError(e);
    }
  });
  document.getElementById("btn-export-webp").addEventListener("click", () => {
    try {
      const webp = sim.renderWebp();
      downloadBlob(new Blob([webp], { type: "image/webp" }), "rubikviz.webp");
    } catch (e) {
      showError(e);
    }
  });

  // Animation export (uses the exact same Setup + Sequence + Rev as Sequence Player).
  function exportAnimation(kind) {
    try {
      showError(null);
      const size = Number(animSize.value) || 320;
      const specJson = JSON.stringify(buildStartSpecObj(size));
      const moves = movesInput.value.trim();
      const reverse = playerReverse.checked;
      const fps = Math.max(5, Math.min(60, Number(animFps.value) || 24));
      const moveMs = Number(speedSlider.value) || 260;

      const t0 = performance.now();
      const bytes =
        kind === "gif"
          ? renderGifAnimation(specJson, moves, reverse, fps, moveMs, undefined)
          : renderWebpAnimation(specJson, moves, reverse, fps, moveMs, undefined);
      const dt = performance.now() - t0;
      const kb = (bytes.byteLength / 1024).toFixed(1);

      const mime = kind === "gif" ? "image/gif" : "image/webp";
      const ext = kind === "gif" ? "gif" : "webp";
      downloadBlob(new Blob([bytes], { type: mime }), `rubikviz-anim.${ext}`);

      animStatus.hidden = false;
      animStatus.textContent = `Exported ${ext.toUpperCase()} (${kb} KB in ${dt.toFixed(0)} ms)`;
    } catch (e) {
      showError(e);
    }
  }

  document.getElementById("btn-export-gif").addEventListener("click", () => exportAnimation("gif"));
  document
    .getElementById("btn-export-anim-webp")
    .addEventListener("click", () => exportAnimation("webp"));

  syncUiFromSim();
  updatePlayerUi();
  requestAnimationFrame(frame);
}

main();
