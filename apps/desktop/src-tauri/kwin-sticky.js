var lumardWindowTitles = [
  "Lumard · Launcher",
  "Lumard · Mini chat",
  "Lumard · Agentes",
];

function pinLumardWindow(window) {
  function applyPinning() {
    if (lumardWindowTitles.indexOf(String(window.caption)) !== -1) {
      window.onAllDesktops = true;
      window.excludeFromCapture = String(window.caption) === "Lumard · Launcher";
    }
  }

  applyPinning();
  window.captionChanged.connect(applyPinning);
}

workspace.windowAdded.connect(pinLumardWindow);

var existingWindows = workspace.stackingOrder;
for (var index = 0; index < existingWindows.length; index += 1) {
  pinLumardWindow(existingWindows[index]);
}
