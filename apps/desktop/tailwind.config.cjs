const { addDynamicIconSelectors } = require("@iconify/tailwind");

/** @type {import('tailwindcss').Config} */
module.exports = {
  content: { relative: true, files: ["./index.html", "./src/**/*.{vue,ts}"] },
  corePlugins: { preflight: false },
  plugins: [
    addDynamicIconSelectors({ scale: 1.15, customise: (content) => content.replace(/stroke-width="[^"]*"/g, 'stroke-width="1.5"') })
  ]
};
