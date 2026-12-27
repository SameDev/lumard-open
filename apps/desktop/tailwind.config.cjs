/** @type {import('tailwindcss').Config} */
module.exports = {
  content: ["./index.html", "./src/**/*.{vue,ts}"],
  corePlugins: { preflight: false },
  plugins: [require("daisyui")],
  daisyui: {
    logs: false,
    themes: [
      {
        lumard: {
          primary: "#db582a",
          "primary-content": "#170e09",
          secondary: "#1c2024",
          "secondary-content": "#ef9868",
          accent: "#db582a",
          neutral: "#12161a",
          "neutral-content": "#e7e2d9",
          "base-100": "#07080a",
          "base-200": "#0a0c0f",
          "base-300": "#1c2024",
          "base-content": "#e7e2d9",
          info: "#7f9fb4",
          success: "#5fb37a",
          warning: "#c99a4a",
          error: "#c96b5c",
          "--rounded-btn": "0.1875rem",
          "--rounded-box": "0.25rem",
          "--rounded-badge": "0.1875rem"
        }
      }
    ]
  }
};
