const path = require("path");

/** @type {import('tailwindcss').Config} */
module.exports = {
  content: [
    path.resolve(__dirname, "../../../apps/{graph-editor,turnbased-rpg,svo-demo}/{index.html,src/**/*.rs}"),
    path.resolve(__dirname, "../../../crates/ui-shell/src/**/*.rs"),
    path.resolve(__dirname, "../../../crates/editor-tools/src/**/*.rs"),
    path.resolve(__dirname, "../../../apps/econ-rts/src/**/*.rs"),
    path.resolve(__dirname, "../../../apps/econ-rts/index.html"),
    path.resolve(__dirname, "../../../apps/level-editor/src/**/*.rs"),
    path.resolve(__dirname, "../../../apps/level-editor/index.html"),
  ],
  theme: {
    extend: {},
  },
  plugins: [],
};
