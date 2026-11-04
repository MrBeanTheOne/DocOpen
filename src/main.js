const path = require("node:path");
const fs = require("node:fs/promises");
const { app, BrowserWindow, Menu, Tray, clipboard, dialog, globalShortcut, ipcMain, nativeImage, shell } = require("electron");
const { openDocument, SUPPORTED_EXTENSIONS, IMAGE_EXTENSIONS } = require("./documentReader");
const { saveDocument } = require("./documentWriter");
const { captureScreenshot } = require("./screenshot");

// Linux window/tray icons must be PNG; .ico only renders reliably on Windows.
const APP_ICON = path.join(__dirname, "assets", process.platform === "win32" ? "icon.ico" : "icon-256.png");

// Tray RAM: software rendering shrinks the always-alive GPU process ~90MB → ~21MB,
// and running the network service in the main process drops its 14MB utility
// process entirely. Measured tray-only total: 174MB → 92MB private.
// Software rendering is the default; the Settings "Hardware acceleration" toggle
// opts back into GPU rendering. It must be decided here, before app ready and
// before any renderer exists, so the toggle persists as a marker file in
// userData (settings:sync maintains it) rather than in the renderer's localStorage.
const hwAccelMarkerPath = path.join(app.getPath("userData"), "hardware-acceleration");
if (!require("node:fs").existsSync(hwAccelMarkerPath)) {
  app.disableHardwareAcceleration();
}
app.commandLine.appendSwitch("enable-features", "NetworkServiceInProcess2");

let mainWindow;
let pendingFilePath = findSupportedFileArg(process.argv);
let documentDirty = false;
let allowClose = false;
let tray = null;
let screenshotDelayMs = 0;
let screenshotBusy = false;
let trayRecentFiles = [];
let quitRequested = false;
// Mirrored from the renderer (localStorage is the source of truth, same deal as
// the recent-files list); main only needs the ones it enforces itself.
let settings = { closeToTray: true, windowBackground: "#101114" };

const gotSingleInstanceLock = app.requestSingleInstanceLock();

if (!gotSingleInstanceLock) {
  app.quit();
}

app.on("second-instance", (_event, argv) => {
  const filePath = findSupportedFileArg(argv);
  if (mainWindow) {
    if (mainWindow.isMinimized()) {
      mainWindow.restore();
    }
    mainWindow.focus();
    if (filePath) {
      openPathInWindow(filePath);
    }
  } else {
    // App is tray-only; relaunching (with or without a file) reopens the window.
    pendingFilePath = filePath || pendingFilePath;
    createWindow();
  }
});

function createWindow() {
  mainWindow = new BrowserWindow({
    width: 1180,
    height: 780,
    minWidth: 900,
    minHeight: 620,
    backgroundColor: settings.windowBackground,
    title: "DocOpen",
    icon: APP_ICON,
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, "preload.js"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true
    }
  });

  // Previews keep http/https/mailto links. A click must open the browser, never
  // navigate this window — the preload bridge would follow it to the remote page.
  // Also blocks a stray file drop from replacing the app with file://… (tabs lost).
  mainWindow.webContents.on("will-navigate", (event, url) => {
    event.preventDefault();
    openExternalLink(url);
  });
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    openExternalLink(url);
    return { action: "deny" };
  });

  mainWindow.loadFile(path.join(__dirname, "index.html"));

  mainWindow.on("close", (event) => {
    if (!settings.closeToTray) {
      // A cancelled unsaved-changes prompt clears this again via
      // "document:closeCancelled", so a cancelled quit does not linger.
      quitRequested = true;
    }

    if (allowClose || !documentDirty) {
      return;
    }

    // Let the renderer handle it with the in-app styled dialog, then close via
    // the "document:closeConfirmed" message once the user has decided.
    event.preventDefault();
    mainWindow.webContents.send("document:requestClose");
  });

  mainWindow.webContents.once("did-finish-load", () => {
    if (pendingFilePath) {
      openPathInWindow(pendingFilePath);
      pendingFilePath = null;
    }
  });

  mainWindow.on("closed", () => {
    // Destroy-on-close: the renderer's ~350MB is freed; the app stays alive in
    // the tray (main process only) and the window is recreated on demand.
    mainWindow = null;
    documentDirty = false;
    allowClose = false;
    // A graceful close is not a crash — don't offer recovery on next open.
    fs.unlink(autosaveFilePath()).catch(() => {});
    if (quitRequested) {
      app.quit();
    }
  });
}

function openExternalLink(url) {
  if (/^(https?|mailto):/i.test(url)) {
    shell.openExternal(url);
  }
}

app.whenReady().then(() => {
  createWindow();
  createTray();

  // Global snip hotkey; registration can fail if another app owns it — non-fatal.
  globalShortcut.register("Ctrl+Alt+S", () => takeScreenshot("region"));

  app.on("activate", () => {
    if (BrowserWindow.getAllWindows().length === 0) {
      createWindow();
    }
  });
});

app.on("will-quit", () => {
  globalShortcut.unregisterAll();
});

// Shows the window, recreating it if it was closed to tray. onReady runs once
// the renderer is loaded and able to receive IPC.
function showMainWindow(onReady) {
  if (!mainWindow) {
    createWindow();
    if (typeof onReady === "function") {
      mainWindow.webContents.once("did-finish-load", onReady);
    }
  } else {
    if (mainWindow.isMinimized()) {
      mainWindow.restore();
    }
    if (onReady) {
      onReady();
    }
  }
  mainWindow.show();
  mainWindow.focus();
}

function createTray() {
  tray = new Tray(APP_ICON);
  tray.setToolTip("DocOpen");
  tray.on("double-click", () => showMainWindow());
  rebuildTrayMenu();
}

function rebuildTrayMenu() {
  if (!tray) {
    return;
  }

  const delayItem = (label, ms) => ({
    label,
    type: "radio",
    checked: screenshotDelayMs === ms,
    click: () => {
      screenshotDelayMs = ms;
      rebuildTrayMenu();
    }
  });

  const newDocItem = (label, kind) => ({
    label,
    click: () => {
      showMainWindow(() => mainWindow.webContents.send("document:newRequest", kind));
    }
  });

  const recentItems = trayRecentFiles.slice(0, 10).map((file) => ({
    label: file.fileName || path.basename(file.filePath),
    click: () => {
      showMainWindow(() => openPathInWindow(file.filePath));
    }
  }));

  tray.setContextMenu(
    Menu.buildFromTemplate([
      {
        label: "Take Screenshot",
        submenu: [
          { label: "Region\tCtrl+Alt+S", click: () => takeScreenshot("region") },
          { label: "Full Screen", click: () => takeScreenshot("fullscreen") },
          { label: "All Screens", click: () => takeScreenshot("all") },
          { type: "separator" },
          delayItem("No delay", 0),
          delayItem("3 second delay", 3000),
          delayItem("5 second delay", 5000),
          delayItem("10 second delay", 10000)
        ]
      },
      {
        label: "New Document",
        submenu: [
          newDocItem("Word document", "word"),
          newDocItem("Excel workbook", "workbook"),
          newDocItem("CSV", "csv"),
          newDocItem("Markdown", "markdown"),
          newDocItem("Text file", "text"),
          newDocItem("Image", "image")
        ]
      },
      {
        label: "Recently Opened",
        enabled: recentItems.length > 0,
        submenu: recentItems
      },
      { type: "separator" },
      { label: "Open DocOpen", click: () => showMainWindow() },
      {
        label: "Quit",
        click: () => {
          quitRequested = true;
          app.quit();
        }
      }
    ])
  );
}

async function takeScreenshot(mode) {
  if (screenshotBusy) {
    return;
  }
  screenshotBusy = true;

  const win = mainWindow; // may be null in tray-only state
  const wasVisible = Boolean(win && win.isVisible() && !win.isMinimized());
  try {
    if (wasVisible) {
      win.hide();
      // Give the compositor a beat to actually remove the window from screen.
      await new Promise((r) => setTimeout(r, 250));
    }

    const image = await captureScreenshot(mode, screenshotDelayMs);
    if (wasVisible && !win.isDestroyed()) {
      win.show();
    }
    if (!image || image.isEmpty()) {
      return;
    }

    clipboard.writeImage(image);
    const size = image.getSize();
    showMainWindow(() =>
      mainWindow.webContents.send("screenshot:new", {
        dataUrl: image.toDataURL(),
        width: size.width,
        height: size.height
      })
    );
  } catch (error) {
    if (wasVisible && win && !win.isDestroyed()) {
      win.show();
    }
    console.error("Screenshot failed:", error);
  } finally {
    screenshotBusy = false;
  }
}

ipcMain.handle("screenshot:capture", async (_event, mode, delayMs) => {
  if (typeof delayMs === "number" && delayMs >= 0 && delayMs <= 60000) {
    screenshotDelayMs = delayMs;
    rebuildTrayMenu();
  }
  await takeScreenshot(["region", "fullscreen", "all"].includes(mode) ? mode : "region");
  return { ok: true };
});

// Renderer owns the recent-files list (localStorage); it mirrors changes here
// so the tray menu stays in sync.
ipcMain.on("recent:sync", (_event, files) => {
  trayRecentFiles = Array.isArray(files)
    ? files.filter((f) => f && typeof f.filePath === "string").slice(0, 10)
    : [];
  rebuildTrayMenu();
});

app.on("window-all-closed", () => {
  // Keep the app alive in the tray; quitting happens via the tray menu.
});

ipcMain.on("document:dirty", (_event, isDirty) => {
  documentDirty = Boolean(isDirty);
});

ipcMain.on("document:closeConfirmed", () => {
  allowClose = true;
  if (mainWindow) {
    mainWindow.close();
  }
});

// The user cancelled the unsaved-changes dialog; if this close came from the
// tray's Quit, forget that intent so a later plain window close parks in tray.
ipcMain.on("document:closeCancelled", () => {
  quitRequested = false;
});

ipcMain.handle("document:open", async () => {
  const result = await dialog.showOpenDialog(mainWindow, {
    title: "Open a document",
    properties: ["openFile"],
    filters: [
      { name: "Documents", extensions: ["docx", "xlsx", "csv", "pdf", "md", "markdown", "txt", "log", "json", "jsonl", "yaml", "yml", "xml", "ini", "cfg", "conf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico", "avif"] },
      { name: "Word", extensions: ["docx"] },
      { name: "Excel", extensions: ["xlsx", "csv"] },
      { name: "Markdown", extensions: ["md", "markdown"] },
      { name: "Text", extensions: ["txt", "log", "json", "jsonl", "yaml", "yml", "xml", "ini", "cfg", "conf"] },
      { name: "Images", extensions: ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico", "avif"] },
      { name: "PDF", extensions: ["pdf"] }
    ]
  });

  if (result.canceled || result.filePaths.length === 0) {
    return { canceled: true };
  }

  return openVerifiedPath(result.filePaths[0]);
});

ipcMain.handle("document:openPath", async (_event, filePath) => {
  return openVerifiedPath(filePath);
});

ipcMain.handle("document:save", async (_event, payload) => {
  const validation = validateSavePayload(payload);
  if (!validation.ok) {
    return validation;
  }

  return saveDocument(validation.payload);
});

ipcMain.handle("document:saveAs", async (_event, payload) => {
  const validation = validateSavePayload(payload, { allowMissingPath: true });
  if (!validation.ok) {
    return validation;
  }

  const safePayload = validation.payload;
  const defaultExtension = safePayload.kind === "word" ? "docx" : safePayload.extension?.replace(".", "") || "xlsx";
  const result = await dialog.showSaveDialog(mainWindow, {
    title: "Save document",
    defaultPath: safePayload.filePath || safePayload.defaultFileName || `Untitled.${defaultExtension}`,
    filters: getSaveFilters(safePayload.kind, defaultExtension)
  });

  if (result.canceled || !result.filePath) {
    return { canceled: true };
  }

  const savePayload = {
    ...safePayload,
    filePath: result.filePath,
    extension: path.extname(result.filePath).toLowerCase() || `.${defaultExtension}`
  };
  const saveValidation = validateSavePayload(savePayload);
  if (!saveValidation.ok) {
    return saveValidation;
  }

  return saveDocument(saveValidation.payload);
});

// Crash-recovery snapshot: renderer writes dirty tabs periodically, reads it
// back on launch, and a normal quit wipes it — so it only survives a crash.
function autosaveFilePath() {
  return path.join(app.getPath("userData"), "autosave.json");
}

ipcMain.handle("autosave:write", async (_event, data) => {
  try {
    await fs.writeFile(autosaveFilePath(), JSON.stringify(data));
    return { ok: true };
  } catch (error) {
    return { ok: false, error: error.message };
  }
});

ipcMain.handle("autosave:read", async () => {
  try {
    return JSON.parse(await fs.readFile(autosaveFilePath(), "utf8"));
  } catch {
    return null;
  }
});

ipcMain.handle("autosave:clear", async () => {
  await fs.unlink(autosaveFilePath()).catch(() => {});
  return { ok: true };
});

app.on("before-quit", () => {
  try {
    require("node:fs").unlinkSync(autosaveFilePath());
  } catch {}
});

ipcMain.handle("clipboard:writeImage", (_event, dataUrl) => {
  if (typeof dataUrl !== "string" || !dataUrl.startsWith("data:image/")) {
    return { ok: false };
  }
  clipboard.writeImage(nativeImage.createFromDataURL(dataUrl));
  return { ok: true };
});

ipcMain.handle("clipboard:writeImageFromPath", async (_event, filePath) => {
  const validation = await validateOpenPath(filePath);
  if (!validation.ok) {
    return { ok: false };
  }
  const image = nativeImage.createFromPath(validation.filePath);
  if (image.isEmpty()) {
    return { ok: false };
  }
  clipboard.writeImage(image);
  return { ok: true };
});

ipcMain.handle("clipboard:readImage", () => {
  const image = clipboard.readImage();
  return image.isEmpty() ? null : image.toDataURL();
});

ipcMain.handle("document:revealPath", async (_event, filePath) => {
  // Only ever used for backups, which keep the original's (supported) extension.
  const validation = await validateOpenPath(filePath);
  if (!validation.ok) {
    return validation;
  }

  shell.showItemInFolder(validation.filePath);
  return { ok: true };
});

function getSaveFilters(kind, defaultExtension) {
  if (kind === "word") {
    return [
      { name: "Word document", extensions: ["docx"] },
      { name: "Markdown", extensions: ["md"] },
      { name: "Text file", extensions: ["txt"] }
    ];
  }

  if (kind === "markdown") {
    return [
      { name: "Markdown", extensions: ["md", "markdown"] },
      { name: "Word document", extensions: ["docx"] },
      { name: "Text file", extensions: ["txt"] }
    ];
  }

  if (kind === "text") {
    return [
      { name: "Current format", extensions: [defaultExtension] },
      { name: "Text file", extensions: ["txt"] },
      { name: "Log file", extensions: ["log"] },
      { name: "JSON", extensions: ["json"] },
      { name: "Markdown", extensions: ["md"] }
    ];
  }

  if (kind === "image") {
    return [
      { name: "PNG image", extensions: ["png"] },
      { name: "JPEG image", extensions: ["jpg", "jpeg"] }
    ];
  }

  return [
    { name: "Excel workbook", extensions: ["xlsx"] },
    { name: "CSV", extensions: ["csv"] },
    { name: "Current format", extensions: [defaultExtension] }
  ];
}

async function openPathInWindow(filePath) {
  const result = await openVerifiedPath(filePath);
  // The window can close to tray while the file is still being read.
  if (mainWindow && !mainWindow.isDestroyed()) {
    mainWindow.webContents.send("document:openedFromSystem", result);
  }
}

function findSupportedFileArg(argv) {
  return argv.find((arg) => !arg.startsWith("-") && SUPPORTED_EXTENSIONS.has(path.extname(arg).toLowerCase()));
}

async function openVerifiedPath(filePath) {
  const validation = await validateOpenPath(filePath);
  if (!validation.ok) {
    return validation;
  }

  // Feeds the Windows taskbar jump list ("Recent" on right-click).
  app.addRecentDocument(validation.filePath);
  return openDocument(validation.filePath);
}

async function validateOpenPath(filePath) {
  if (typeof filePath !== "string" || filePath.trim() === "") {
    return { ok: false, error: "No document path was provided." };
  }

  const resolvedPath = path.resolve(filePath);
  const extension = path.extname(resolvedPath).toLowerCase();
  if (!SUPPORTED_EXTENSIONS.has(extension)) {
    return { ok: false, error: "Unsupported file type. Open a document, text, PDF, or image file." };
  }

  try {
    const stats = await fs.stat(resolvedPath);
    if (!stats.isFile()) {
      return { ok: false, error: "Choose a document file, not a folder." };
    }
  } catch {
    return { ok: false, error: "The document could not be found." };
  }

  return { ok: true, filePath: resolvedPath };
}

function validateSavePayload(payload, options = {}) {
  if (!payload || typeof payload !== "object") {
    return { ok: false, error: "The save request was invalid." };
  }

  if (payload.kind === "pdf") {
    return { ok: false, error: "This file type is read-only in this version." };
  }

  if (!["word", "workbook", "markdown", "text", "image"].includes(payload.kind)) {
    return { ok: false, error: "Unsupported document type." };
  }

  const requestedExtension = path.extname(payload.filePath || "").toLowerCase() || payload.extension || "";
  const extension = String(requestedExtension).toLowerCase();
  const allowedExtensions = {
    word: [".docx", ".md", ".txt"],
    workbook: [".xlsx", ".csv"],
    markdown: [".md", ".markdown", ".docx", ".txt"],
    text: [".txt", ".log", ".json", ".jsonl", ".yaml", ".yml", ".xml", ".ini", ".cfg", ".conf", ".md"]
  };
  if (allowedExtensions[payload.kind] && extension && !allowedExtensions[payload.kind].includes(extension)) {
    return {
      ok: false,
      error: `This document can only be saved as ${allowedExtensions[payload.kind].join(", ")} files.`
    };
  }

  if (payload.kind === "image" && extension && ![".png", ".jpg", ".jpeg"].includes(extension)) {
    return { ok: false, error: "Images can only be saved as .png or .jpg files." };
  }

  if (!options.allowMissingPath && (typeof payload.filePath !== "string" || payload.filePath.trim() === "")) {
    return { ok: false, error: "Choose a save location before saving." };
  }

  const safePayload = {
    ...payload,
    filePath: payload.filePath ? path.resolve(payload.filePath) : "",
    extension: extension || defaultExtensionForKind(payload.kind)
  };

  if (payload.kind === "word" || payload.kind === "markdown" || payload.kind === "text") {
    safePayload.html = String(payload.html || "");
    safePayload.text = String(payload.text || "");
    safePayload.markdown = String(payload.markdown || "");
  } else if (payload.kind === "image") {
    const dataUrl = typeof payload.dataUrl === "string" && /^data:image\/(png|jpeg);base64,/.test(payload.dataUrl) ? payload.dataUrl : "";
    // sourcePath is byte-copied on an unedited Save As — never let it name a non-image file.
    const sourcePath =
      typeof payload.sourcePath === "string" && IMAGE_EXTENSIONS.has(path.extname(payload.sourcePath).toLowerCase())
        ? path.resolve(payload.sourcePath)
        : "";
    if (!dataUrl && !sourcePath) {
      return { ok: false, error: "There is no image data to save." };
    }
    safePayload.dataUrl = dataUrl;
    safePayload.sourcePath = sourcePath;
  } else {
    safePayload.sheets = Array.isArray(payload.sheets) ? payload.sheets : [];
  }

  return { ok: true, payload: safePayload };
}

function defaultExtensionForKind(kind) {
  if (kind === "word") {
    return ".docx";
  }
  if (kind === "markdown") {
    return ".md";
  }
  if (kind === "text") {
    return ".txt";
  }
  if (kind === "image") {
    return ".png";
  }
  return ".xlsx";
}

// --- Auto-update -----------------------------------------------------------
// electron-updater reads latest.yml from the GitHub release feed. Main only
// relays its events; the renderer owns the UI (sidebar foot) and decides when
// to check and when to restart. The renderer checks once per window load.

function sendUpdateStatus(state, extra = {}) {
  if (mainWindow && !mainWindow.isDestroyed()) {
    mainWindow.webContents.send("update:status", { state, ...extra });
  }
}

// electron-updater costs ~16MB RSS, so it loads on the first real check — and
// never in dev runs, or when check-on-launch is off and the button is unused.
let autoUpdater = null;
function getAutoUpdater() {
  if (!autoUpdater) {
    ({ autoUpdater } = require("electron-updater"));
    autoUpdater.on("checking-for-update", () => sendUpdateStatus("checking"));
    // autoDownload is on by default, so "available" already means "downloading".
    autoUpdater.on("update-available", (info) => sendUpdateStatus("downloading", { version: info.version, percent: 0 }));
    autoUpdater.on("update-not-available", () => sendUpdateStatus("current"));
    autoUpdater.on("download-progress", (progress) => sendUpdateStatus("downloading", { percent: Math.round(progress.percent) }));
    autoUpdater.on("update-downloaded", (info) => sendUpdateStatus("ready", { version: info.version }));
    autoUpdater.on("error", (error) => {
      const message = String((error && error.message) || error);
      // Feeds are per-platform (latest.yml vs latest-linux.yml), so a release
      // published for the other platform only has no feed here. That means "no
      // update for this platform", not a failure worth an error banner.
      if (/cannot find latest.*\.yml/i.test(message)) {
        sendUpdateStatus("current");
        return;
      }
      sendUpdateStatus("error", { message });
    });
  }
  return autoUpdater;
}

ipcMain.handle("update:check", () => {
  if (!app.isPackaged) {
    // Dev runs report Electron's own version and have no feed to compare to.
    sendUpdateStatus("dev");
    return;
  }
  // Failures arrive on the "error" event; the rejection here is the same one.
  getAutoUpdater().checkForUpdates().catch(() => {});
});

ipcMain.handle("update:install", () => {
  // The renderer already handled unsaved work, so bypass the dirty-close guard
  // — otherwise the close handler would cancel the quit half-way through.
  allowClose = true;
  quitRequested = true;
  // (silent, relaunch): the defaults pop the full NSIS wizard and leave the
  // app closed, which is not what a button labelled "Restart" promises.
  getAutoUpdater().quitAndInstall(true, true);
});

ipcMain.handle("app:version", () => app.getVersion());

ipcMain.handle("settings:sync", (_event, next) => {
  // windowBackground pre-paints recreated windows in the theme's color so
  // reopening from the tray doesn't flash dark on light themes.
  const background = /^#[0-9a-f]{6}$/i.test(String(next?.windowBackground)) ? next.windowBackground : "#101114";
  settings = { closeToTray: next?.closeToTray !== false, windowBackground: background };
  // Hardware acceleration is read before app ready, so it lives in a marker
  // file, not in memory; it only takes effect on the next launch.
  try {
    if (next?.hardwareAcceleration === true) {
      require("node:fs").writeFileSync(hwAccelMarkerPath, "");
    } else {
      require("node:fs").unlinkSync(hwAccelMarkerPath);
    }
  } catch {
    // ENOENT when the marker is already absent — nothing to do.
  }
  return settings;
});
