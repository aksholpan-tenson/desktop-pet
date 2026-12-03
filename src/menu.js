import { sprite, catFrames, CAT_BODY, CAT_LEGS_A, CAT_COLORS, fileSprite, CATEGORY_COLORS } from "./sprites.js";

const { getCurrentWindow } = window.__TAURI__.window;
const { emit } = window.__TAURI__.event;

const win = getCurrentWindow();

// Иконка в заголовке и котик в сцене — тот же спрайт, что и у питомца
document.getElementById("title-cat").innerHTML = sprite([...CAT_BODY, ...CAT_LEGS_A], CAT_COLORS);
document.getElementById("scene-cat").innerHTML = catFrames();

// Цвета категорий: такие же полоски на файле, который котик носит на спине
document.getElementById("legend").innerHTML = Object.keys(CATEGORY_COLORS)
  .map((name) => `<span class="legend-item">${fileSprite(name)}${name}</span>`)
  .join("");

// ---------- Навигация по разделам ----------
const items = [...document.querySelectorAll(".nav-item")];

function show(index) {
  items.forEach((btn, i) => {
    const active = i === index;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-current", active ? "page" : "false");
    document.getElementById(btn.dataset.section).classList.toggle("active", active);
  });
  items[index].focus({ preventScroll: true });
}

items.forEach((btn, i) => btn.addEventListener("click", () => show(i)));

document.addEventListener("keydown", (e) => {
  const current = items.findIndex((b) => b.classList.contains("active"));
  if (e.key === "Escape") win.close();
  else if (e.key === "ArrowDown") { e.preventDefault(); show((current + 1) % items.length); }
  else if (e.key === "ArrowUp") { e.preventDefault(); show((current - 1 + items.length) % items.length); }
  else if (/^[1-4]$/.test(e.key)) show(Number(e.key) - 1);
});

// ---------- Действия: выполняет сам котик ----------
const status = document.getElementById("status");
const LABELS = { tidy: "Котик ищет беспорядок…", undo: "Котик отменяет уборку…", open: "Открываю PetSorted…" };
let statusTimer;

document.querySelectorAll("[data-action]").forEach((btn) => {
  btn.addEventListener("click", async () => {
    await emit("menu-action", btn.dataset.action);
    status.textContent = LABELS[btn.dataset.action];
    clearTimeout(statusTimer);
    statusTimer = setTimeout(() => (status.textContent = ""), 3000);
  });
});

document.getElementById("close").addEventListener("click", () => win.close());
