import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Built into web/dist and embedded in the tankobon binary (hashed assets cached forever, index.html never).
// In development, API calls go to a running tankobon (TB_SERVER, default tankobon's own 127.0.0.1:4567).
export default defineConfig({
  plugins: [svelte()],
  base: "/",
  // Fonts are referenced from the stylesheet relatively, so the same CSS works under /assets/ and /s/assets/ (guest
  // links: the proxy lets only /s/ through without signing in).
  experimental: { renderBuiltUrl: (_file, { hostType }) => (hostType === "css" ? { relative: true } : undefined) },
  build: { outDir: "dist", emptyOutDir: true, target: "es2022" },
  server: {
    proxy: Object.fromEntries(["/api", "/health"].map((p) => [p, process.env.TB_SERVER || "http://127.0.0.1:4567"])),
  },
});
