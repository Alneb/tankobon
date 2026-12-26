import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Styles are written in px at the size of a 16px root and built as rem, so the whole UI grows and shrinks with the root's
// font size (app.css). Lines of 1 or 2px stay lines.
const rem = {
  postcssPlugin: "px-to-rem",
  Declaration(decl) {
    decl.value = decl.value.replace(/(?<![\w.#])(-?\d*\.?\d+)px\b/g, (px, n) => (Math.abs(n) < 3 ? px : `${n / 16}rem`));
  },
};

// Built into web/dist and embedded in the tankobon binary (hashed assets cached forever, index.html never).
// In development, API calls go to a running tankobon (TB_SERVER, default tankobon's own 127.0.0.1:4567).
export default defineConfig({
  plugins: [svelte()],
  css: { postcss: { plugins: [rem] } },
  base: "/",
  // Fonts are referenced from the stylesheet relatively, so the same CSS works under /assets/ and /s/assets/ (guest
  // links: the proxy lets only /s/ through without signing in).
  experimental: { renderBuiltUrl: (_file, { hostType }) => (hostType === "css" ? { relative: true } : undefined) },
  build: { outDir: "dist", emptyOutDir: true, target: "es2022" },
  server: {
    proxy: Object.fromEntries(["/api", "/health"].map((p) => [p, process.env.TB_SERVER || "http://127.0.0.1:4567"])),
  },
});
