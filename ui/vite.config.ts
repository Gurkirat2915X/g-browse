import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import { viteSingleFile } from "vite-plugin-singlefile";

export default defineConfig(({ mode }) => {
  const input =
    mode === "home"
      ? "home.html"
      : mode === "gblock"
        ? "gblock.html"
        : mode === "downloads"
          ? "downloads.html"
          : mode === "settings"
            ? "settings.html"
            : "toolbar.html";

  return {
    plugins: [solid(), viteSingleFile()],
    build: {
      outDir: "dist",
      emptyOutDir: mode === "toolbar",
      target: "es2022",
      minify: "esbuild",
      rollupOptions: {
        input,
      },
    },
  };
});
