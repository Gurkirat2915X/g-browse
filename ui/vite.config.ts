import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import { viteSingleFile } from "vite-plugin-singlefile";

export default defineConfig(({ mode }) => {
  const isHome = mode === "home";
  const input = isHome ? "home.html" : "toolbar.html";

  return {
    plugins: [solid(), viteSingleFile()],
    build: {
      outDir: "dist",
      emptyOutDir: !isHome,
      target: "es2022",
      minify: "esbuild",
      rollupOptions: {
        input,
      },
    },
  };
});
