window.addEventListener("DOMContentLoaded", () => {
  // --- UI ELEMENTS ---
  const textPanel = document.getElementById("text-panel");
  const canvas = document.getElementById("trafficGraph");
  const ctx = canvas.getContext("2d");

  const upSpan = document.getElementById("speed-up");
  const downSpan = document.getElementById("speed-down");
  const upIcon = document.querySelector(".speed-row:nth-child(1) .arrow");
  const downIcon = document.querySelector(".speed-row:nth-child(2) .arrow");

  // --- STATE ---
  let viewMode = 0;
  let isHovering = false;
  let latestData = null;
  let savedTheme = "#00ffff";

  // Graph History
  const maxPoints = 60;
  let historyDown = new Array(maxPoints).fill(0);
  let historyUp = new Array(maxPoints).fill(0);

  // Tauri Check
  if (!window.__TAURI__) return;
  const { event, core } = window.__TAURI__;

  // --- THEME ENGINE ---
  function applyTheme(color) {
    savedTheme = color;
    document.documentElement.style.setProperty('--arrow-color', color);
    document.documentElement.style.setProperty('--text-color', color);
  }

  core.invoke('get_app_settings').then(s => applyTheme(s.theme_color)).catch(() => {});
  event.listen("theme-update", e => applyTheme(e.payload));

  // --- INTERACTION LOGIC ---
  // 1. LEFT CLICK: Mode Change
  document.body.addEventListener('click', () => {
    isHovering = false;
    viewMode = (viewMode + 1) % 3;
    renderView();
  });

  // 2. RIGHT CLICK: Show Native Context Menu
  document.body.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    core.invoke('show_context_menu');
  });

  // Hover Logic
  document.body.addEventListener('pointerenter', () => { isHovering = true; renderView(); });
  document.body.addEventListener('pointerleave', () => { isHovering = false; renderView(); });
  window.addEventListener('blur', () => { isHovering = false; renderView(); });

  // --- RENDER UI ---
  function renderView() {
    if (!latestData) return;

    document.documentElement.style.setProperty('--text-color', savedTheme);
    upIcon.style.color = savedTheme;
    downIcon.style.color = savedTheme;

    if (isHovering) {
      showTextPanel(true);
      upIcon.innerHTML = '<span style="font-size:10px; font-weight:900;">DATA</span>';
      downIcon.innerHTML = '<span style="font-size:10px; font-weight:900;">SYS</span>';

      upSpan.innerHTML = `<span style="color:var(--arrow-color);">${latestData.today_total}</span>`;
      downSpan.innerHTML = `
        <span style="color:var(--arrow-color);">C:${latestData.cpu}</span> 
        <span style="color:var(--arrow-color);">R:${latestData.ram}</span>
      `;
      return;
    }

    if (viewMode === 0) {
      showTextPanel(true);
      upIcon.innerHTML = '<img src="assets/up.png" style="width:14px;">';
      downIcon.innerHTML = '<img src="assets/down.png" style="width:14px;">';
      upSpan.innerText = latestData.up;
      downSpan.innerText = latestData.down;
    }
    else if (viewMode === 1) {
      showTextPanel(true);
      upIcon.innerHTML = '<img src="assets/cpu.png" style="width:14px;">';
      downIcon.innerHTML = '<img src="assets/ram.png" style="width:14px;">';
      upSpan.innerText = latestData.cpu;
      downSpan.innerText = latestData.ram;
    }
    else {
      showTextPanel(false);
      drawGraph();
    }
  }

  function showTextPanel(show) {
    if (show) {
      textPanel.style.display = "block";
      canvas.style.display = "none";
    } else {
      textPanel.style.display = "none";
      canvas.style.display = "block";
    }
  }

  event.listen("speed-update", (e) => {
    try {
      if (!e || !e.payload) return;

      const payload = typeof e.payload === "string" ? JSON.parse(e.payload) : e.payload;
      if (!payload || !payload.down || !payload.up) return;

      latestData = payload;

      const rawDown = parseSpeed(payload.down);
      const rawUp = parseSpeed(payload.up);

      historyDown.push(rawDown); historyDown.shift();
      historyUp.push(rawUp); historyUp.shift();

      renderView();
    } catch (err) {
      // Production me silent fail behtar hai agar data corrupt ho
    }
  });

  function parseSpeed(str) {
    if (!str) return 0;
    const val = parseFloat(str);
    if (isNaN(val)) return 0;
    if (str.includes("GB")) return val * 1024 * 1024;
    if (str.includes("MB")) return val * 1024;
    if (str.includes("KB")) return val;
    return 0;
  }

  function drawGraph() {
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    const maxVal = Math.max(...historyDown, ...historyUp, 20);

    const drawLine = (data, color) => {
      ctx.beginPath();
      ctx.lineWidth = 2;
      ctx.strokeStyle = color;
      ctx.lineJoin = "round";
      data.forEach((val, index) => {
        const x = (index / (maxPoints - 1)) * w;
        const y = h - ((val / maxVal) * (h - 15)) - 2;
        if (index === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      });
      ctx.stroke();
    };

    drawLine(historyUp, '#bd00ff');
    drawLine(historyDown, '#00ffff');

    ctx.fillStyle = "#ffffff";
    ctx.font = "bold 12px Segoe UI";
    ctx.textAlign = "right";
    ctx.fillText(`Ping: ${latestData.ping}`, w - 5, 14);

    ctx.fillStyle = "#666";
    ctx.font = "10px Segoe UI";
    ctx.textAlign = "left";
    ctx.fillText("LIVE", 5, 14);
  }
});