import { catFrames, fileSprite, CAT_COLORS, CAT_SLEEP_COLORS } from "./sprites.js";

const { getCurrentWindow, currentMonitor, PhysicalPosition } = window.__TAURI__.window;
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const appWindow = getCurrentWindow();
const pet = document.getElementById("pet");
const bubble = document.getElementById("bubble");
const item = document.getElementById("item");
const spriteBox = document.getElementById("sprite");
const catBox = document.getElementById("cat");
const menuBtn = document.getElementById("menu-btn");

// ================= НАСТРОЙКИ =================
// Остальное (папки, dry_run, исключения) в settings.json:
// %APPDATA%\com.tente.desktop-pet\settings.json
const SPEED = 3;
const RESCAN_EVERY = 60_000; // периодическая проверка: пустые файлы «созревают» без событий

const ICONS = {
  Documents: "📄", Images: "🖼️", Archives: "🗜️", Installers: "💿",
  Video: "🎬", Music: "🎵", Code: "💻", Fonts: "🔤", Torrents: "🧲",
  Other: "📦", Empty: "🫙", "Empty folders": "📁", Duplicates: "👯",
};

// Котик нарисован так же, как на сайте-портфолио (см. sprites.js)
const CAT_AWAKE = catFrames(CAT_COLORS);
const CAT_ASLEEP = catFrames(CAT_SLEEP_COLORS);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ================= СОСТОЯНИЕ =================
let state = "idle";
let lastActive = Date.now();
let busy = false; // true, пока питомец занят (радуется, работает, отменяет)

function setState(name) {
  state = name;
  pet.className = name;
  const look = name === "sleep" ? "sleep" : "awake";
  if (catBox.dataset.look !== look) {
    catBox.innerHTML = look === "sleep" ? CAT_ASLEEP : CAT_AWAKE;
    catBox.dataset.look = look;
  }
  if (name === "walk") {
    dir = Math.random() < 0.5 ? 1 : -1;
    syncPosition();
  }
}

function say(text) {
  bubble.textContent = text;
  bubble.style.display = text ? "block" : "none";
}

function shorten(name) {
  return name.length > 14 ? name.slice(0, 12) + "…" : name;
}

// ================= ХОДЬБА (этап 3) =================
let x = 0, y = 0, dir = 1;
let bounds = null;
let moving = false;

async function initBounds() {
  const mon = await currentMonitor();
  const area = mon.workArea ?? { position: mon.position, size: mon.size };
  const win = await appWindow.outerSize();
  bounds = {
    left: area.position.x,
    right: area.position.x + area.size.width - win.width,
    bottom: area.position.y + area.size.height - win.height,
  };
}

async function syncPosition() {
  const p = await appWindow.outerPosition();
  x = p.x;
  y = p.y;
}

function updateFlip() {
  // Спрайт смотрит вправо, при ходьбе влево отражаем его
  spriteBox.style.scale = dir === 1 ? "1 1" : "-1 1";
}

async function tick() {
  if (state !== "walk" || !bounds || moving) return;
  moving = true;
  x += dir * SPEED;
  if (x <= bounds.left)  { x = bounds.left;  dir = 1; }
  if (x >= bounds.right) { x = bounds.right; dir = -1; }
  updateFlip();
  await appWindow.setPosition(new PhysicalPosition(Math.round(x), Math.round(y)));
  moving = false;
}

// ================= УБОРКА ФАЙЛОВ =================
// Rust сам находит беспорядок и раскладывает всё за один проход,
// а питомец потом коротко показывает, что сделал.
let scanTimer = null;
let tidyRunning = false;
let tidyAgain = false;
let lastDryKey = ""; // в режиме dry_run не повторяем один и тот же показ

function plural(n, one, few, many) {
  const m10 = n % 10, m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return one;
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return few;
  return many;
}
const filesWord = (n) => `${n} ${plural(n, "файл", "файла", "файлов")}`;
const iconOf = (m) => (m.duplicate ? ICONS.Duplicates : ICONS[m.category] ?? "📦");

// Изменения приходят пачками, поэтому ждём тишины 3.5 секунды
function scheduleScan() {
  clearTimeout(scanTimer);
  scanTimer = setTimeout(() => runTidy(false), 3500);
}

async function runTidy(manual) {
  if (tidyRunning) { tidyAgain = true; return; }
  tidyRunning = true;
  try {
    do {
      tidyAgain = false;
      while (busy) await sleep(200); // ждём, пока питомец освободится
      busy = true;
      try {
        if (manual) { setState("work"); say("Ищу беспорядок…"); }
        const report = await invoke("tidy_up");
        if (report.busy) { tidyAgain = true; await sleep(1000); }
        else await showReport(report, manual);
      } catch (e) {
        console.error("tidy error:", e);
        say("Не получилось 😿");
        await sleep(2000);
      }
      item.textContent = "";
      say("");
      busy = false;
      setState("idle");
      manual = false;
    } while (tidyAgain);
  } finally {
    tidyRunning = false;
  }
}

async function showReport(report, manual) {
  const { moved, errors, dry_run } = report;
  if (moved.length === 0 && errors.length === 0) {
    if (manual) { setState("happy"); say("Тут и так чисто ✨"); await sleep(1800); }
    return;
  }
  if (dry_run) {
    const k = moved.map((m) => m.to).join("|");
    if (k === lastDryKey && !manual) return;
    lastDryKey = k;
  }

  lastActive = Date.now();
  setState("work");
  if (moved.length > 0) {
    say(`${dry_run ? "Нашёл бы" : "Нашёл"} ${filesWord(moved.length)}`);
    await sleep(1200);
    // Пара файлов: показываем каждый. Много: быстро пролистываем первые
    const pause = moved.length <= 3 ? 1000 : 300;
    for (const m of moved.slice(0, 8)) {
      item.innerHTML = fileSprite(m.duplicate ? "Duplicates" : m.category);
      say(m.duplicate ? `Копия: ${shorten(m.name)}` : shorten(m.name));
      await sleep(pause);
    }
    item.textContent = "";
  }

  // Итог: 📄3 🖼️2 🫙1
  const counts = {};
  for (const m of moved) counts[iconOf(m)] = (counts[iconOf(m)] ?? 0) + 1;
  let summary = Object.entries(counts).map(([i, n]) => `${i}${n}`).join(" ");
  if (errors.length) {
    console.warn("Не удалось переместить:", errors);
    summary += ` ⚠️${errors.length}`;
  }
  setState(errors.length && !moved.length ? "idle" : "happy");
  say(`${dry_run ? "Разложил бы" : "Разложил"}: ${summary}`);
  await sleep(2800);
}

// Правый клик = отменить последнюю уборку целиком
async function undo() {
  if (busy) return;
  busy = true;
  try {
    const { restored, failed } = await invoke("undo_last");
    if (restored) {
      setState("happy");
      say(`Вернул ${filesWord(restored)}` + (failed ? `, ${failed} не нашёл` : ""));
    } else if (failed) {
      say("Файлов уже нет на месте");
    } else {
      say("Отменять нечего");
    }
  } catch (e) {
    console.error("undo error:", e);
    say("Не вышло отменить");
  }
  await sleep(2000);
  say("");
  busy = false;
  setState("idle");
}

pet.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  undo();
});

// Двойной клик = убраться прямо сейчас
pet.addEventListener("dblclick", () => {
  clearTimeout(scanTimer);
  runTidy(true);
});

// Средняя кнопка = открыть папку с разложенными файлами
pet.addEventListener("auxclick", (e) => {
  if (e.button === 1) invoke("open_sorted").catch((err) => console.error(err));
});

listen("files-changed", scheduleScan);

// ================= МЕНЮ =================
// Кнопка ≡ появляется при наведении и открывает окно с описанием и действиями
menuBtn.addEventListener("click", () => {
  invoke("open_menu").catch((err) => console.error("menu error:", err));
});

// Кнопки в окне меню присылают сюда команды, чтобы котик сам их показал
listen("menu-action", ({ payload }) => {
  lastActive = Date.now();
  if (payload === "tidy") { clearTimeout(scanTimer); runTidy(true); }
  else if (payload === "undo") undo();
  else if (payload === "open") invoke("open_sorted").catch((err) => console.error(err));
});
setInterval(scheduleScan, RESCAN_EVERY);

// ================= ПОВЕДЕНИЕ =================
pet.addEventListener("mouseenter", () => {
  lastActive = Date.now();
  if (busy) return;
  busy = true;
  setState("happy");
  setTimeout(() => { busy = false; setState("idle"); }, 1500);
});

setInterval(() => {
  if (busy) return;
  if (Date.now() - lastActive > 100000) { setState("sleep"); return; }
  setState(Math.random() < 0.5 ? "idle" : "walk");
}, 3000);

// ================= ЗАПУСК =================
(async () => {
  await initBounds();
  await syncPosition();
  y = bounds.bottom;
  x = Math.min(Math.max(x, bounds.left), bounds.right);
  await appWindow.setPosition(new PhysicalPosition(x, y));
  setState("idle");
  setInterval(tick, 33);
  runTidy(false); // убираемся сразу при старте
})();